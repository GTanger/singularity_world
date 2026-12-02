//! 輕量版 2D 開放世界 HTTP Cookie 帳號認證與開譜曆時間共用輸出。

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use axum::Json;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::db;
use crate::entity::{EntityKind, Gender};
use crate::game::{self, now_unix};
use crate::gametext;
use crate::grid::substrate::rim_sim::global_rim;
use crate::pg::{self, rim_persist};

const SESSION_COOKIE_NAME: &str = "sw_rim_sid";
/// 是否開放新旅人帳號登記（目前暫停開放，需改回 true 才會解鎖前後端註冊）。
const REGISTRATION_OPEN: bool = false;
/// 伺服器端工作階段絕對硬上限（12 小時）。
const SESSION_HARD_TTL_SECS: i64 = 12 * 3600;
/// 伺服器端背景／閒置逾時上限（30 分鐘；前端切分頁或背景時不送心跳，超時自動失效）。
const SESSION_IDLE_TTL_SECS: i64 = 30 * 60;
/// 資料庫活動時間寫回節流間隔（秒），避免高頻心跳造成無謂寫鎖。
const SESSION_DB_TOUCH_INTERVAL_SECS: i64 = 300;
/// 登入失敗滑動視窗限流（5 分鐘內最多 10 次失敗，防暴力猜密語）。
const AUTH_RATE_WINDOW_SECS: i64 = 300;
const AUTH_RATE_MAX_FAILS: usize = 10;

#[derive(Clone, Debug)]
struct RimSessionRecord {
    player_id: String,
    created_unix: i64,
    last_active_unix: i64,
    last_db_touch_unix: i64,
}

impl RimSessionRecord {
    fn is_expired(&self, now: i64) -> bool {
        now >= self.created_unix.saturating_add(SESSION_HARD_TTL_SECS)
            || now >= self.last_active_unix.saturating_add(SESSION_IDLE_TTL_SECS)
    }
}

static RIM_SESSIONS: LazyLock<RwLock<HashMap<String, RimSessionRecord>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));
static AUTH_FAILURES: LazyLock<RwLock<HashMap<String, Vec<i64>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

fn is_https_request(headers: &HeaderMap) -> bool {
    if headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"))
    {
        return true;
    }
    headers
        .get("cf-visitor")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("\"https\""))
}

fn extract_client_ip_key(headers: &HeaderMap) -> String {
    if let Some(ip) = headers
        .get("cf-connecting-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return ip.to_string();
    }
    if let Some(ip) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return ip.to_string();
    }
    "local".to_string()
}

fn is_auth_rate_limited(keys: &[String], now: i64) -> bool {
    let Ok(mut guard) = AUTH_FAILURES.write() else {
        return false;
    };
    let cutoff = now.saturating_sub(AUTH_RATE_WINDOW_SECS);
    for key in keys {
        if let Some(ts) = guard.get_mut(key) {
            ts.retain(|&t| t > cutoff);
            if ts.len() >= AUTH_RATE_MAX_FAILS {
                return true;
            }
        }
    }
    false
}

fn record_auth_failure(keys: &[String], now: i64) {
    let Ok(mut guard) = AUTH_FAILURES.write() else {
        return;
    };
    let cutoff = now.saturating_sub(AUTH_RATE_WINDOW_SECS);
    if guard.len() > 2048 {
        guard.retain(|_, ts| {
            ts.retain(|&t| t > cutoff);
            !ts.is_empty()
        });
    }
    for key in keys {
        let entry = guard.entry(key.clone()).or_default();
        entry.retain(|&t| t > cutoff);
        entry.push(now);
    }
}

fn clear_auth_failures(keys: &[String]) {
    if let Ok(mut guard) = AUTH_FAILURES.write() {
        for key in keys {
            guard.remove(key);
        }
    }
}

pub(crate) fn ws_login_check_rate_limited(player_id: &str) -> bool {
    let key = format!("ws_pid:{}", player_id.trim());
    is_auth_rate_limited(&[key], now_unix())
}

pub(crate) fn ws_login_record_failure(player_id: &str) {
    let key = format!("ws_pid:{}", player_id.trim());
    record_auth_failure(&[key], now_unix());
}

pub(crate) fn ws_login_clear_failures(player_id: &str) {
    let key = format!("ws_pid:{}", player_id.trim());
    clear_auth_failures(&[key]);
}

pub(crate) fn is_session_still_valid(sid: &str) -> bool {
    let now = now_unix();
    let cached = RIM_SESSIONS.read().ok().and_then(|g| g.get(sid).cloned());
    if let Some(rec) = cached {
        if rec.is_expired(now) {
            if let Ok(mut guard) = RIM_SESSIONS.write() {
                guard.remove(sid);
            }
            return false;
        }
        return true;
    }
    false
}

fn build_session_cookie(sid: &str, secure: bool) -> String {
    // 故意不設 Max-Age / Expires，維持瀏覽器 Session Cookie（關閉瀏覽器即失效）
    let sec = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE_NAME}={sid}; Path=/; HttpOnly; SameSite=Lax{sec}")
}

fn build_clear_cookie(secure: bool) -> String {
    let sec = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE_NAME}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax{sec}")
}

#[derive(Deserialize)]
pub struct RimAuthBody {
    pub action: String,
    pub player_id: String,
    pub password: String,
    #[serde(default)]
    pub display_char: String,
    #[serde(default)]
    pub gender: String,
}

/// 統一產出權威開譜曆日時辰 JSON 與顯示標題（供登入頁、狀態頁與晝夜天色系統共用）。
pub(super) fn build_sky_time_payload() -> (String, Value) {
    let real_unix = now_unix();
    let (epoch, scale) = game::game_time_cfg();
    let (sec_since_midnight, hour, min, days) = game::game_time_now(real_unix, epoch, scale);
    let date_label = game::format_kaipu_date_label(days);
    let period = game::time_period_label(hour);
    let world_clock = format!("{date_label}・{period}");
    let sky_time = json!({
        "date_label": date_label,
        "period": period,
        "hour": hour,
        "min": min,
        "sec_since_midnight": sec_since_midnight,
        "server_unix": real_unix,
        "scale": scale,
    });
    (world_clock, sky_time)
}

pub(super) fn extract_sid_from_headers(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix("sw_rim_sid=") {
            let sid = val.trim();
            if !sid.is_empty() && sid.len() <= 96 {
                return Some(sid.to_string());
            }
        }
    }
    None
}

const UNIFIED_LOGIN_ERR: &str = "帳號或密碼不正確，請重新確認。";

pub(crate) async fn resolve_viewer_pid_async(headers: &HeaderMap) -> Option<String> {
    let sid = extract_sid_from_headers(headers)?;
    let now = now_unix();
    let cached = RIM_SESSIONS.read().ok().and_then(|g| g.get(&sid).cloned());
    if let Some(mut rec) = cached {
        if rec.is_expired(now) {
            if let Ok(mut guard) = RIM_SESSIONS.write() {
                guard.remove(&sid);
            }
            if let Some(pool) = pg::pool() {
                let sid_del = sid.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = rim_persist::delete_session(&pool, &sid_del);
                });
            }
            return None;
        }
        let pid = rec.player_id.clone();
        if now.saturating_sub(rec.last_active_unix) >= 60 {
            let need_db_touch =
                now.saturating_sub(rec.last_db_touch_unix) >= SESSION_DB_TOUCH_INTERVAL_SECS;
            rec.last_active_unix = now;
            if need_db_touch {
                rec.last_db_touch_unix = now;
            }
            if let Ok(mut guard) = RIM_SESSIONS.write() {
                guard.insert(sid.clone(), rec);
            }
            if need_db_touch && let Some(pool) = pg::pool() {
                let sid_touch = sid.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = rim_persist::touch_session(&pool, &sid_touch);
                });
            }
        }
        return Some(pid);
    }

    let pool = pg::pool()?;
    let sid_q = sid.clone();
    let db_row = tokio::task::spawn_blocking(move || {
        rim_persist::resolve_session(&pool, &sid_q, SESSION_IDLE_TTL_SECS, SESSION_HARD_TTL_SECS)
    })
    .await
    .ok()
    .flatten()?;
    let (pid, created_unix, updated_unix) = db_row;
    let rec = RimSessionRecord {
        player_id: pid.clone(),
        created_unix,
        last_active_unix: updated_unix.max(now),
        last_db_touch_unix: updated_unix,
    };
    if rec.is_expired(now) {
        if let Some(pool2) = pg::pool() {
            let sid_del = sid.clone();
            tokio::task::spawn_blocking(move || {
                let _ = rim_persist::delete_session(&pool2, &sid_del);
            });
        }
        return None;
    }
    if let Ok(mut guard) = RIM_SESSIONS.write() {
        guard.insert(sid, rec);
    }
    Some(pid)
}

fn json_err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "ok": false, "msg": msg }))).into_response()
}

fn authenticate_or_create_entity(
    body: RimAuthBody,
) -> Result<(String, String, String, i64), (StatusCode, String)> {
    let pid = body.player_id.trim().to_string();
    let password = body.password;
    let is_create = body.action == "create";

    if is_create && !REGISTRATION_OPEN {
        return Err((
            StatusCode::FORBIDDEN,
            "目前暫停開放新帳號登記，請使用既有旅人帳號登入。".to_string(),
        ));
    }

    if pid.is_empty() {
        let key = if is_create {
            "create_need_id"
        } else {
            "login_need_id"
        };
        return Err((StatusCode::BAD_REQUEST, gametext::client(key)));
    }
    if password.is_empty() {
        let key = if is_create {
            "create_need_password"
        } else {
            "login_need_password"
        };
        return Err((StatusCode::BAD_REQUEST, gametext::client(key)));
    }

    if is_create {
        if password.chars().count() < 6 || password.len() > 72 {
            return Err((
                StatusCode::BAD_REQUEST,
                gametext::client("create_password_short"),
            ));
        }
        let pid_len = pid.chars().count();
        if !(2..=32).contains(&pid_len)
            || pid.contains(':')
            || pid.chars().any(|c| c.is_control() || c.is_whitespace())
            || matches!(
                pid.as_str(),
                "municipal_treasury"
                    | "silver_bank"
                    | "mainland_clearing"
                    | "dropped_loot_escrow"
                    | "system"
                    | "admin"
            )
        {
            return Err((StatusCode::BAD_REQUEST, gametext::client("create_id_len")));
        }
        let existing = db::get_entity(&pid).map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                gametext::client("create_failed"),
            )
        })?;
        if existing.is_some() {
            return Err((StatusCode::CONFLICT, gametext::client("create_id_taken")));
        }
        let mut display_char = body.display_char.trim().to_string();
        if display_char.is_empty() {
            display_char = pid.chars().next().map_or_else(
                || gametext::client("display_char_default"),
                |c| c.to_string(),
            );
        } else if let Some(first) = display_char.chars().next() {
            display_char = first.to_string();
        }
        let gender = if body.gender == "女" || body.gender == "F" {
            "F"
        } else {
            "M"
        };
        db::insert_entity(&pid, &display_char, gender).map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                gametext::client("create_entity_failed"),
            )
        })?;
        db::create_auth(&pid, &password).map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                gametext::client("create_auth_failed"),
            )
        })?;
    } else {
        let ent = db::get_entity(&pid).map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                gametext::client("login_verify_failed"),
            )
        })?;
        let Some(ent) = ent else {
            return Err((StatusCode::UNAUTHORIZED, UNIFIED_LOGIN_ERR.to_string()));
        };
        if !matches!(ent.kind, EntityKind::Player) {
            return Err((StatusCode::UNAUTHORIZED, UNIFIED_LOGIN_ERR.to_string()));
        }
        if !db::has_password_for_entity(&pid) {
            return Err((StatusCode::UNAUTHORIZED, UNIFIED_LOGIN_ERR.to_string()));
        }
        let ok = db::verify_password(&pid, &password).map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                gametext::client("login_verify_failed"),
            )
        })?;
        if !ok {
            return Err((StatusCode::UNAUTHORIZED, UNIFIED_LOGIN_ERR.to_string()));
        }
    }

    let ent = db::get_entity(&pid).ok().flatten().ok_or_else(|| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            gametext::client("login_verify_failed"),
        )
    })?;
    let glyph = if ent.display_char.trim().is_empty() {
        pid.chars()
            .next()
            .map_or_else(|| "我".into(), |c| c.to_string())
    } else {
        ent.display_char
    };
    let gender = match ent.gender {
        Some(Gender::F) => "F".to_string(),
        _ => "M".to_string(),
    };
    let seed = ent.soul_seed.unwrap_or(0);
    Ok((pid, glyph, gender, seed))
}

pub async fn rim_auth_post(headers: HeaderMap, Json(body): Json<RimAuthBody>) -> Response {
    let now = now_unix();
    let secure_cookie = is_https_request(&headers);
    let ip_key = format!("ip:{}", extract_client_ip_key(&headers));
    let pid_trim = body.player_id.trim().to_string();
    let mut rate_keys = vec![ip_key];
    if !pid_trim.is_empty() {
        rate_keys.push(format!("pid:{pid_trim}"));
    }
    if is_auth_rate_limited(&rate_keys, now) {
        return json_err(
            StatusCode::TOO_MANY_REQUESTS,
            "嘗試次數過多，請稍候 5 分鐘後再試。",
        );
    }

    let res = tokio::task::spawn_blocking(move || authenticate_or_create_entity(body)).await;
    let (pid, glyph, gender, soul_seed) = match res {
        Ok(Ok(info)) => {
            clear_auth_failures(&rate_keys);
            info
        }
        Ok(Err((st, msg))) => {
            record_auth_failure(&rate_keys, now);
            return json_err(st, &msg);
        }
        Err(_) => return json_err(StatusCode::INTERNAL_SERVER_ERROR, "認證執行逾時"),
    };

    {
        let pid_rim = pid.clone();
        let glyph_rim = glyph.clone();
        let gender_rim = gender.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(mut world) = global_rim().lock() {
                world.ensure_player_actor(&pid_rim, &glyph_rim, &gender_rim, soul_seed);
                world.persist_if_needed(true);
            }
        })
        .await;
    }

    let sid = Uuid::new_v4().simple().to_string();
    let now = now_unix();
    if let Ok(mut guard) = RIM_SESSIONS.write() {
        guard.insert(
            sid.clone(),
            RimSessionRecord {
                player_id: pid.clone(),
                created_unix: now,
                last_active_unix: now,
                last_db_touch_unix: now,
            },
        );
    }
    if let Some(pool) = pg::pool() {
        let sid_clone = sid.clone();
        let pid_clone = pid.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(err) = rim_persist::save_session(
                &pool,
                &sid_clone,
                &pid_clone,
                SESSION_IDLE_TTL_SECS,
                SESSION_HARD_TTL_SECS,
            ) {
                tracing::warn!(pid = %pid_clone, error = %err, "[rim_auth] save_session failed");
            }
        })
        .await;
    }

    let (world_clock, sky_time) = build_sky_time_payload();
    let cookie = build_session_cookie(&sid, secure_cookie);
    let mut resp = Json(json!({
        "ok": true,
        "player_id": pid,
        "glyph": glyph,
        "gender": gender,
        "soul_seed": soul_seed.to_string(),
        "world_clock": world_clock,
        "sky_time": sky_time,
    }))
    .into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, val);
    }
    resp
}

pub async fn rim_auth_me(headers: HeaderMap) -> Response {
    let (world_clock, sky_time) = build_sky_time_payload();
    let Some(pid) = resolve_viewer_pid_async(&headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "world_clock": world_clock,
                "sky_time": sky_time,
            })),
        )
            .into_response();
    };

    let pid_lookup = pid.clone();
    let ent_opt = tokio::task::spawn_blocking(move || db::get_entity(&pid_lookup).ok().flatten())
        .await
        .ok()
        .flatten();
    let Some(ent) = ent_opt else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "world_clock": world_clock,
                "sky_time": sky_time,
            })),
        )
            .into_response();
    };

    let glyph = if ent.display_char.trim().is_empty() {
        pid.chars()
            .next()
            .map_or_else(|| "我".into(), |c| c.to_string())
    } else {
        ent.display_char
    };
    let gender = match ent.gender {
        Some(Gender::F) => "F".to_string(),
        _ => "M".to_string(),
    };
    let soul_seed = ent.soul_seed.unwrap_or(0);
    {
        let pid_rim = pid.clone();
        let glyph_rim = glyph.clone();
        let gender_rim = gender.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(mut world) = global_rim().lock() {
                world.ensure_player_actor(&pid_rim, &glyph_rim, &gender_rim, soul_seed);
            }
        })
        .await;
    }

    Json(json!({
        "ok": true,
        "player_id": pid,
        "glyph": glyph,
        "gender": gender,
        "soul_seed": soul_seed.to_string(),
        "world_clock": world_clock,
        "sky_time": sky_time,
    }))
    .into_response()
}

pub async fn rim_auth_logout(headers: HeaderMap) -> Response {
    if let Some(pid) = resolve_viewer_pid_async(&headers).await {
        crate::grid::outer_island::live_tide::revoke_client_lease(&pid);
    }
    if let Some(sid) = extract_sid_from_headers(&headers) {
        if let Ok(mut guard) = RIM_SESSIONS.write() {
            guard.remove(&sid);
        }
        if let Some(pool) = pg::pool() {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = rim_persist::delete_session(&pool, &sid);
            })
            .await;
        }
    }
    let clear_cookie = build_clear_cookie(is_https_request(&headers));
    let mut resp = Json(json!({ "ok": true })).into_response();
    if let Ok(val) = HeaderValue::from_str(&clear_cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, val);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_cookie_omits_max_age_and_expires() {
        let cookie = build_session_cookie("abc123", false);
        assert!(cookie.contains("sw_rim_sid=abc123"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(!cookie.contains("Max-Age"));
        assert!(!cookie.contains("Expires"));
        assert!(!cookie.contains("Secure"));

        let https_cookie = build_session_cookie("abc123", true);
        assert!(https_cookie.contains("; Secure"));
    }

    #[test]
    fn session_record_enforces_idle_and_hard_ttl() {
        let base = 1_700_000_000_i64;
        let rec = RimSessionRecord {
            player_id: "tester".to_string(),
            created_unix: base,
            last_active_unix: base,
            last_db_touch_unix: base,
        };
        assert!(!rec.is_expired(base + SESSION_IDLE_TTL_SECS - 1));
        assert!(rec.is_expired(base + SESSION_IDLE_TTL_SECS));

        let active_near_cap = RimSessionRecord {
            player_id: "tester".to_string(),
            created_unix: base,
            last_active_unix: base + SESSION_HARD_TTL_SECS - 60,
            last_db_touch_unix: base,
        };
        assert!(!active_near_cap.is_expired(base + SESSION_HARD_TTL_SECS - 1));
        assert!(active_near_cap.is_expired(base + SESSION_HARD_TTL_SECS));
    }

    #[test]
    fn registration_is_closed_when_flag_disabled() {
        let res = authenticate_or_create_entity(RimAuthBody {
            action: "create".to_string(),
            player_id: "new_traveler".to_string(),
            password: "password123".to_string(),
            display_char: String::new(),
            gender: String::new(),
        });
        assert!(!REGISTRATION_OPEN);
        let err = res.expect_err("registration must reject create while closed");
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[test]
    fn auth_rate_limiter_blocks_after_max_failures_and_clears_on_success() {
        let now = 1_800_000_000_i64;
        let keys = vec![
            "ip:test_rl_198.51.100.7".to_string(),
            "pid:test_rl_user".to_string(),
        ];
        clear_auth_failures(&keys);
        for i in 0..AUTH_RATE_MAX_FAILS {
            assert!(!is_auth_rate_limited(&keys, now + i as i64));
            record_auth_failure(&keys, now + i as i64);
        }
        assert!(is_auth_rate_limited(&keys, now + AUTH_RATE_MAX_FAILS as i64));
        // 視窗期滿自動解鎖
        assert!(!is_auth_rate_limited(
            &keys,
            now + AUTH_RATE_MAX_FAILS as i64 + AUTH_RATE_WINDOW_SECS + 1
        ));
        record_auth_failure(&keys, now + 20);
        clear_auth_failures(&keys);
        assert!(!is_auth_rate_limited(&keys, now + 21));
    }
}

#[cfg(test)]
pub(crate) fn insert_test_session_for_router(sid: &str, player_id: &str) {
    let now = now_unix();
    if let Ok(mut guard) = RIM_SESSIONS.write() {
        guard.insert(
            sid.to_string(),
            RimSessionRecord {
                player_id: player_id.to_string(),
                created_unix: now,
                last_active_unix: now,
                last_db_touch_unix: now,
            },
        );
    }
}
