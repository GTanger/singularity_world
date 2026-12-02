//! 銀鷗外島認證雙向 WebSocket 連線插座（`/api/island/ws`）：
//! - 嚴格掛載於 Zone 2 `authed_router`，未登入請求一律 401 拒絕升級；
//! - 連線建立立即推送完整 `snapshot`（含玩家視角、門戶訊號與 56m+LOS 可見人物基準），斷線重連無縫自癒；
//! - 8 Hz（125ms）伺服器端推進玩家 A* 路徑或持續方向向量（`vel_5m`），自動處理抵達門前對接與 PG 提交；
//! - 伺服器端計算 `spawn / move / despawn` 視線差分，走出 56m、躲到牆後或進門立即下發 `despawn`，不可見對象絕不進封包；
//! - 內建 20s WebSocket Ping 保活（防代理／Cloudflare 閒置斷線）與 55s 無回應殭屍連線回收。

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::MissedTickBehavior;

use crate::grid::outer_island::clock_and_lang::current_solar_clock;
use crate::grid::outer_island::global_island;
use crate::grid::outer_island::indoor_1m_runtime::{
    Move1mIntentInput, Player1mWsSample, Walk1mStatePayload, sample_player_1m_ws_frame,
};
use crate::grid::outer_island::live_tide::{boot_epoch_ms, touch_client_lease};
use crate::grid::outer_island::town_5m_visibility::{
    Player5mWsSample, sample_player_5m_ws_frame,
};
use crate::grid::outer_island::town_5m_world::compiled_town_5m_world;

use super::island_ws_delta::VisibilityDeltaTracker;
use super::rim_auth::resolve_viewer_pid_async;

const DELTA_TICK_MS: u64 = 125;
const WS_PING_INTERVAL_SECS: u64 = 20;
const WS_DEAD_TIMEOUT_SECS: u64 = 55;
const WS_WRITE_TIMEOUT_SECS: u64 = 8;
const BG_SNAPSHOT_MIN_MS: u64 = 12_000;
const HELD_VEL_STALE_MS: u64 = 700;
const AMBIENT_PUSH_MS: u64 = 3_200;
const LEASE_TOUCH_MS: u64 = 10_000;

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum ClientWsCmd {
    #[serde(rename = "intent_5m")]
    Intent5m {
        gx: f32,
        gy: f32,
        #[serde(default)]
        run: bool,
    },
    #[serde(rename = "vel_5m")]
    Vel5m {
        dx: f32,
        dy: f32,
        #[serde(default)]
        run: bool,
    },
    #[serde(rename = "stop_5m")]
    Stop5m {},
    #[serde(rename = "door_dock")]
    DoorDock {
        to: String,
        #[serde(default)]
        run: bool,
    },
    #[serde(rename = "intent_1m")]
    Intent1m {
        gx: f32,
        gy: f32,
        #[serde(default)]
        run: bool,
    },
    #[serde(rename = "vel_1m")]
    Vel1m {
        dx: f32,
        dy: f32,
        #[serde(default)]
        run: bool,
    },
    #[serde(rename = "stop_1m")]
    Stop1m {},
    #[serde(rename = "door_1m")]
    Door1m {
        to: String,
        #[serde(default)]
        door_dir: String,
        #[serde(default)]
        run: bool,
    },
    #[serde(rename = "ping")]
    Ping {
        #[serde(default)]
        ts: u64,
    },
    #[serde(rename = "resync")]
    Resync {},
}

#[derive(Debug, Clone, Copy)]
struct HeldVelocity {
    dx: f32,
    dy: f32,
    run: bool,
    updated_ms: u64,
}

fn is_same_held_vel(prev: Option<HeldVelocity>, dx: f32, dy: f32, run: bool, now_ms: u64) -> bool {
    prev.is_some_and(|hv| {
        hv.run == run
            && (hv.dx - dx).abs() < 0.02
            && (hv.dy - dy).abs() < 0.02
            && now_ms.saturating_sub(hv.updated_ms) < HELD_VEL_STALE_MS
    })
}

#[derive(Debug, Clone)]
struct LastSentPlayerFrame {
    x: f32,
    y: f32,
    angle: f32,
    moving: bool,
    blocked: bool,
    goal: Option<[f32; 2]>,
    active_door_node: Option<String>,
}

struct IslandWsSession {
    pid: String,
    seq: u64,
    last_persist_seq: u64,
    last_actor_rev: u64,
    last_settled_bell: i64,
    last_bg_snapshot_ms: u64,
    last_node_id: String,
    last_indoor: bool,
    last_in_transit: bool,
    last_player: Option<LastSentPlayerFrame>,
    held_vel: Option<HeldVelocity>,
    tracker: VisibilityDeltaTracker,
    last_indoor_player: Option<LastSentPlayerFrame>,
    held_vel_1m: Option<HeldVelocity>,
    indoor_tracker: VisibilityDeltaTracker,
    last_ambient_ms: u64,
    last_lease_ms: u64,
}

impl IslandWsSession {
    fn new(pid: String) -> Self {
        Self {
            pid,
            seq: 0,
            last_persist_seq: 0,
            last_actor_rev: 0,
            last_settled_bell: 0,
            last_bg_snapshot_ms: 0,
            last_node_id: String::new(),
            last_indoor: false,
            last_in_transit: false,
            last_player: None,
            held_vel: None,
            tracker: VisibilityDeltaTracker::new(),
            last_indoor_player: None,
            held_vel_1m: None,
            indoor_tracker: VisibilityDeltaTracker::new(),
            last_ambient_ms: 0,
            last_lease_ms: 0,
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.seq = self.seq.saturating_add(1);
        self.seq
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn sample_for_pid(pid: &str) -> Option<Player5mWsSample> {
    let eng = global_island();
    let world = compiled_town_5m_world();
    let guard = eng.delta.read().ok()?;
    sample_player_5m_ws_frame(world, &eng.doc, &guard, pid)
}

fn sample_indoor_for_pid(pid: &str) -> Option<Player1mWsSample> {
    let eng = global_island();
    let guard = eng.delta.read().ok()?;
    sample_player_1m_ws_frame(&eng.doc, &guard, pid)
}

fn build_snapshot_frame(
    sess: &mut IslandWsSession,
    precomputed_view: Option<Value>,
    msg: Option<String>,
    background: bool,
) -> Value {
    let clock = current_solar_clock();
    let now_ms = now_unix_ms();
    let view = precomputed_view.unwrap_or_else(|| {
        let eng = global_island();
        eng.build_player_view(&sess.pid, &sess.pid)
    });
    if let Some(sample) = sample_for_pid(&sess.pid) {
        sess.last_persist_seq = sample.persist_seq;
        sess.last_actor_rev = sample.actor_rev;
        sess.last_settled_bell = sample.last_settled_bell;
        sess.last_bg_snapshot_ms = now_ms;
        sess.last_node_id = sample.node_id;
        sess.last_indoor = sample.indoor;
        sess.last_in_transit = sample.in_transit;
        sess.last_player = Some(LastSentPlayerFrame {
            x: sample.x,
            y: sample.y,
            angle: sample.angle,
            moving: sample.moving,
            blocked: false,
            goal: sample.goal,
            active_door_node: sample.active_door.as_ref().map(|d| d.node_id.clone()),
        });
        sess.tracker.reset_from(&sample.visible_actors);
        if sample.indoor {
            if let Some(in_s) = sample_indoor_for_pid(&sess.pid) {
                sess.last_indoor_player = Some(LastSentPlayerFrame {
                    x: in_s.x,
                    y: in_s.y,
                    angle: in_s.angle,
                    moving: in_s.moving,
                    blocked: false,
                    goal: in_s.goal,
                    active_door_node: in_s
                        .active_door
                        .as_ref()
                        .map(|d| format!("{}@{}", d.to, d.dir)),
                });
                sess.indoor_tracker.reset_from(&in_s.visible_actors);
            }
        } else {
            sess.last_indoor_player = None;
            sess.held_vel_1m = None;
            sess.indoor_tracker.reset_from(&[]);
        }
    }
    sess.last_lease_ms = now_ms;
    let seq = sess.next_seq();
    let mut out = json!({
        "type": "snapshot",
        "seq": seq,
        "boot_epoch": boot_epoch_ms(),
        "persist_seq": sess.last_persist_seq,
        "server_unix": clock.real_unix,
        "server_unix_ms": now_ms,
        "background": background,
        "view": view,
    });
    if let Some(m) = msg
        && !m.is_empty()
        && let Some(obj) = out.as_object_mut()
    {
        obj.insert("msg".to_string(), Value::String(m));
    }
    out
}

fn player_frame_changed(
    prev: Option<&LastSentPlayerFrame>,
    sample: &Player5mWsSample,
    eff_moving: bool,
    blocked: bool,
) -> bool {
    let Some(p) = prev else {
        return true;
    };
    let door_node = sample.active_door.as_ref().map(|d| d.node_id.as_str());
    let goal_changed = match (p.goal, sample.goal) {
        (None, None) => false,
        (Some(a), Some(b)) => (a[0] - b[0]).abs() > 0.02 || (a[1] - b[1]).abs() > 0.02,
        _ => true,
    };
    (p.x - sample.x).abs() > 0.006
        || (p.y - sample.y).abs() > 0.006
        || (p.angle - sample.angle).abs() > 0.03
        || p.moving != eff_moving
        || p.blocked != blocked
        || goal_changed
        || p.active_door_node.as_deref() != door_node
}

fn build_delta_if_needed(
    sess: &mut IslandWsSession,
    sample: &Player5mWsSample,
    blocked: bool,
    force_emit: bool,
    msg: Option<String>,
) -> Option<Value> {
    let eff_moving = sample.moving || (sess.held_vel.is_some() && !blocked);
    let actors_delta = sess.tracker.diff(&sample.visible_actors);
    let p_changed = player_frame_changed(sess.last_player.as_ref(), sample, eff_moving, blocked);
    let has_msg = msg.as_deref().is_some_and(|m| !m.is_empty());
    if !force_emit && !p_changed && actors_delta.is_empty() && !has_msg {
        return None;
    }
    sess.last_player = Some(LastSentPlayerFrame {
        x: sample.x,
        y: sample.y,
        angle: sample.angle,
        moving: eff_moving,
        blocked,
        goal: sample.goal,
        active_door_node: sample.active_door.as_ref().map(|d| d.node_id.clone()),
    });
    let clock = current_solar_clock();
    let now_ms = now_unix_ms();
    let seq = sess.next_seq();
    let mut out = json!({
        "type": "delta",
        "seq": seq,
        "server_unix": clock.real_unix,
        "server_unix_ms": now_ms,
        "pos_5m": {
            "x": sample.x,
            "y": sample.y,
            "angle": sample.angle,
            "moving": eff_moving,
            "blocked": blocked,
            "goal": sample.goal,
        },
        "active_door": sample.active_door,
        "actors": actors_delta,
    });
    if let Some(m) = msg
        && !m.is_empty()
        && let Some(obj) = out.as_object_mut()
    {
        obj.insert("msg".to_string(), Value::String(m));
    }
    Some(out)
}

struct WsIntentArgs {
    mode: &'static str,
    target_node: String,
    gx: Option<f32>,
    gy: Option<f32>,
    run: bool,
    now_ms: u64,
}

async fn run_intent_on_engine(
    pid: String,
    args: WsIntentArgs,
) -> Option<(
    Result<crate::grid::outer_island::town_5m_walk::Walk5mStatePayload, String>,
    Option<Value>,
)> {
    tokio::task::spawn_blocking(move || {
        global_island().move_player_5m_intent(
            &pid,
            args.mode,
            &args.target_node,
            args.gx,
            args.gy,
            args.run,
            args.now_ms,
        )
    })
    .await
    .ok()
}

struct WsIndoorIntentArgs {
    mode: &'static str,
    target_node: String,
    door_dir: String,
    gx: Option<f32>,
    gy: Option<f32>,
    run: bool,
    now_ms: u64,
}

async fn run_indoor_intent_on_engine(
    pid: String,
    args: WsIndoorIntentArgs,
) -> Option<(Result<Walk1mStatePayload, String>, Option<Value>)> {
    tokio::task::spawn_blocking(move || {
        global_island().move_player_1m_intent(
            &pid,
            Move1mIntentInput {
                mode: args.mode,
                target_node: &args.target_node,
                door_dir: &args.door_dir,
                gx: args.gx,
                gy: args.gy,
                run: args.run,
                now_ms: args.now_ms,
            },
        )
    })
    .await
    .ok()
}

fn build_indoor_delta_if_needed(
    sess: &mut IslandWsSession,
    sample: &Player1mWsSample,
    blocked: bool,
    force_emit: bool,
    msg: Option<String>,
) -> Option<Value> {
    let eff_moving = sample.moving || (sess.held_vel_1m.is_some() && !blocked);
    let actors_delta = sess.indoor_tracker.diff(&sample.visible_actors);
    let door_key = sample
        .active_door
        .as_ref()
        .map(|d| format!("{}@{}", d.to, d.dir));
    let p_changed = match sess.last_indoor_player.as_ref() {
        None => true,
        Some(p) => {
            let goal_changed = match (p.goal, sample.goal) {
                (None, None) => false,
                (Some(a), Some(b)) => (a[0] - b[0]).abs() > 0.02 || (a[1] - b[1]).abs() > 0.02,
                _ => true,
            };
            (p.x - sample.x).abs() > 0.01
                || (p.y - sample.y).abs() > 0.01
                || (p.angle - sample.angle).abs() > 0.03
                || p.moving != eff_moving
                || p.blocked != blocked
                || goal_changed
                || p.active_door_node != door_key
        }
    };
    let has_msg = msg.as_deref().is_some_and(|m| !m.is_empty());
    if !force_emit && !p_changed && actors_delta.is_empty() && !has_msg {
        return None;
    }
    sess.last_indoor_player = Some(LastSentPlayerFrame {
        x: sample.x,
        y: sample.y,
        angle: sample.angle,
        moving: eff_moving,
        blocked,
        goal: sample.goal,
        active_door_node: door_key,
    });
    let clock = current_solar_clock();
    let now_ms = now_unix_ms();
    let seq = sess.next_seq();
    let mut out = json!({
        "type": "indoor_delta",
        "seq": seq,
        "server_unix": clock.real_unix,
        "server_unix_ms": now_ms,
        "pos_1m": {
            "x": sample.x,
            "y": sample.y,
            "angle": sample.angle,
            "moving": eff_moving,
            "blocked": blocked,
            "goal": sample.goal,
        },
        "active_door": sample.active_door,
        "actors": actors_delta,
    });
    if let Some(m) = msg
        && !m.is_empty()
        && let Some(obj) = out.as_object_mut()
    {
        obj.insert("msg".to_string(), Value::String(m));
    }
    Some(out)
}

async fn apply_indoor_intent_and_emit(
    socket: &mut WebSocket,
    sess: &mut IslandWsSession,
    args: WsIndoorIntentArgs,
) -> bool {
    let Some((res, view_opt)) = run_indoor_intent_on_engine(sess.pid.clone(), args).await else {
        return true;
    };
    match res {
        Ok(ps) => {
            if ps.transitioned || view_opt.is_some() {
                sess.held_vel_1m = None;
                let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg), false);
                return send_json(socket, &frame).await;
            }
            if let Some(sample) = sample_indoor_for_pid(&sess.pid)
                && let Some(delta) =
                    build_indoor_delta_if_needed(sess, &sample, ps.blocked, true, Some(ps.msg))
            {
                return send_json(socket, &delta).await;
            }
            true
        }
        Err(err) => {
            sess.held_vel_1m = None;
            let err_frame = json!({ "type": "notice", "ok": false, "msg": err });
            send_json(socket, &err_frame).await
        }
    }
}

async fn send_ws_msg(ws: &mut WebSocket, msg: Message) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(WS_WRITE_TIMEOUT_SECS), ws.send(msg)).await,
        Ok(Ok(()))
    )
}

async fn send_json(ws: &mut WebSocket, val: &Value) -> bool {
    match serde_json::to_string(val) {
        Ok(text) => send_ws_msg(ws, Message::Text(text.into())).await,
        Err(_) => false,
    }
}

/// 認證 WebSocket 升級端點：`GET /api/island/ws`。
/// 已掛載於 Zone 2 `authed_router`，此處雙重驗證 session Cookie、Origin 與同站來源以防誤掛或跨站劫持。
pub async fn island_ws_get(headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.eq_ignore_ascii_case("cross-site"))
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "msg": "拒絕跨站連線。" })),
        )
            .into_response();
    }
    if let Some(orig_val) = headers.get(axum::http::header::ORIGIN) {
        let Ok(orig_str) = orig_val.to_str() else {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "msg": "拒絕無效來源連線。" })),
            )
                .into_response();
        };
        let without_scheme = orig_str
            .split_once("://")
            .map_or(orig_str, |(_, rest)| rest)
            .split('/')
            .next()
            .unwrap_or("");
        if !super::chronicle_api::is_allowed_host_authority(without_scheme) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "msg": "拒絕未授權網域連線。" })),
            )
                .into_response();
        }
    }
    let Some(pid) = resolve_viewer_pid_async(&headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "msg": "請先向港務官核對通行身分。" })),
        )
            .into_response();
    };
    let sid = super::rim_auth::extract_sid_from_headers(&headers);
    ws.on_upgrade(move |socket| handle_island_socket(socket, pid, sid))
}

async fn handle_island_socket(mut socket: WebSocket, pid: String, sid: Option<String>) {
    let mut sess = IslandWsSession::new(pid.clone());
    let init_snap = tokio::task::spawn_blocking({
        let p = pid.clone();
        move || global_island().build_player_view(&p, &p)
    })
    .await
    .ok();
    let snap_frame = build_snapshot_frame(&mut sess, init_snap, None, false);
    if !send_json(&mut socket, &snap_frame).await {
        return;
    }

    if let Ok(amb) = tokio::task::spawn_blocking({
        let p = pid.clone();
        move || global_island().build_tread_traces_payload(&p)
    })
    .await
    {
        sess.last_ambient_ms = now_unix_ms();
        let amb_frame = json!({
            "type": "ambient",
            "tread_traces": amb.get("tread_traces").cloned().unwrap_or_else(|| json!([])),
            "vehicles": amb.get("vehicles").cloned().unwrap_or_else(|| json!([])),
        });
        if !send_json(&mut socket, &amb_frame).await {
            return;
        }
    }

    let mut delta_tick = tokio::time::interval(Duration::from_millis(DELTA_TICK_MS));
    delta_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut ping_tick = tokio::time::interval(Duration::from_secs(WS_PING_INTERVAL_SECS));
    ping_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    ping_tick.tick().await;

    let mut last_client_activity = Instant::now();

    loop {
        tokio::select! {
            incoming = socket.next() => {
                let Some(frame_res) = incoming else {
                    break;
                };
                let Ok(frame) = frame_res else {
                    break;
                };
                last_client_activity = Instant::now();
                match frame {
                    Message::Text(txt) => {
                        let cmd = match serde_json::from_str::<ClientWsCmd>(txt.as_str()) {
                            Ok(c) => c,
                            Err(err) => {
                                tracing::warn!(
                                    pid = %sess.pid,
                                    error = %err,
                                    payload = %txt.chars().take(120).collect::<String>(),
                                    "[island_ws] ignored malformed client command"
                                );
                                continue;
                            }
                        };
                        if !handle_client_cmd(&mut socket, &mut sess, cmd).await {
                            break;
                        }
                    }
                    Message::Ping(payload) => {
                        if !send_ws_msg(&mut socket, Message::Pong(payload)).await {
                            break;
                        }
                    }
                    Message::Pong(_) => {}
                    Message::Close(_) => break,
                    Message::Binary(_) => {}
                }
            }

            _ = delta_tick.tick() => {
                if !handle_server_tick(&mut socket, &mut sess).await {
                    break;
                }
            }

            _ = ping_tick.tick() => {
                if let Some(ref s) = sid
                    && !super::rim_auth::is_session_still_valid(s)
                {
                    let _ = send_ws_msg(&mut socket, Message::Close(None)).await;
                    break;
                }
                if last_client_activity.elapsed() > Duration::from_secs(WS_DEAD_TIMEOUT_SECS) {
                    let _ = send_ws_msg(&mut socket, Message::Close(None)).await;
                    break;
                }
                if !send_ws_msg(&mut socket, Message::Ping(Vec::new().into())).await {
                    break;
                }
            }
        }
    }
}

async fn handle_client_cmd(
    socket: &mut WebSocket,
    sess: &mut IslandWsSession,
    cmd: ClientWsCmd,
) -> bool {
    let now_ms = now_unix_ms();
    match cmd {
        ClientWsCmd::Ping { ts } => {
            let clock = current_solar_clock();
            let pong = json!({
                "type": "pong",
                "ts": ts,
                "server_unix": clock.real_unix,
                "server_unix_ms": now_ms,
            });
            send_json(socket, &pong).await
        }
        ClientWsCmd::Resync {} => {
            let view = tokio::task::spawn_blocking({
                let p = sess.pid.clone();
                move || global_island().build_player_view(&p, &p)
            })
            .await
            .ok();
            let frame = build_snapshot_frame(sess, view, None, false);
            send_json(socket, &frame).await
        }
        ClientWsCmd::Intent5m { gx, gy, run } => {
            sess.held_vel = None;
            apply_intent_and_emit(
                socket,
                sess,
                WsIntentArgs {
                    mode: "intent_5m",
                    target_node: String::new(),
                    gx: Some(gx),
                    gy: Some(gy),
                    run,
                    now_ms,
                },
            )
            .await
        }
        ClientWsCmd::Vel5m { dx, dy, run } => {
            if dx.is_finite() && dy.is_finite() && (dx.abs() > 1e-4 || dy.abs() > 1e-4) {
                let same_vel = is_same_held_vel(sess.held_vel, dx, dy, run, now_ms);
                sess.held_vel = Some(HeldVelocity {
                    dx,
                    dy,
                    run,
                    updated_ms: now_ms,
                });
                if same_vel {
                    return true;
                }
                apply_intent_and_emit(
                    socket,
                    sess,
                    WsIntentArgs {
                        mode: "vel_5m",
                        target_node: String::new(),
                        gx: Some(dx),
                        gy: Some(dy),
                        run,
                        now_ms,
                    },
                )
                .await
            } else {
                sess.held_vel = None;
                apply_intent_and_emit(
                    socket,
                    sess,
                    WsIntentArgs {
                        mode: "stop_5m",
                        target_node: String::new(),
                        gx: None,
                        gy: None,
                        run: false,
                        now_ms,
                    },
                )
                .await
            }
        }
        ClientWsCmd::Stop5m {} => {
            sess.held_vel = None;
            apply_intent_and_emit(
                socket,
                sess,
                WsIntentArgs {
                    mode: "stop_5m",
                    target_node: String::new(),
                    gx: None,
                    gy: None,
                    run: false,
                    now_ms,
                },
            )
            .await
        }
        ClientWsCmd::DoorDock { to, run } => {
            sess.held_vel = None;
            apply_intent_and_emit(
                socket,
                sess,
                WsIntentArgs {
                    mode: "door_dock",
                    target_node: to,
                    gx: None,
                    gy: None,
                    run,
                    now_ms,
                },
            )
            .await
        }
        ClientWsCmd::Intent1m { gx, gy, run } => {
            sess.held_vel_1m = None;
            apply_indoor_intent_and_emit(
                socket,
                sess,
                WsIndoorIntentArgs {
                    mode: "intent_1m",
                    target_node: String::new(),
                    door_dir: String::new(),
                    gx: Some(gx),
                    gy: Some(gy),
                    run,
                    now_ms,
                },
            )
            .await
        }
        ClientWsCmd::Vel1m { dx, dy, run } => {
            if dx.is_finite() && dy.is_finite() && (dx.abs() > 1e-4 || dy.abs() > 1e-4) {
                let same_vel = is_same_held_vel(sess.held_vel_1m, dx, dy, run, now_ms);
                sess.held_vel_1m = Some(HeldVelocity {
                    dx,
                    dy,
                    run,
                    updated_ms: now_ms,
                });
                if same_vel {
                    return true;
                }
                apply_indoor_intent_and_emit(
                    socket,
                    sess,
                    WsIndoorIntentArgs {
                        mode: "vel_1m",
                        target_node: String::new(),
                        door_dir: String::new(),
                        gx: Some(dx),
                        gy: Some(dy),
                        run,
                        now_ms,
                    },
                )
                .await
            } else {
                sess.held_vel_1m = None;
                apply_indoor_intent_and_emit(
                    socket,
                    sess,
                    WsIndoorIntentArgs {
                        mode: "stop_1m",
                        target_node: String::new(),
                        door_dir: String::new(),
                        gx: None,
                        gy: None,
                        run: false,
                        now_ms,
                    },
                )
                .await
            }
        }
        ClientWsCmd::Stop1m {} => {
            sess.held_vel_1m = None;
            apply_indoor_intent_and_emit(
                socket,
                sess,
                WsIndoorIntentArgs {
                    mode: "stop_1m",
                    target_node: String::new(),
                    door_dir: String::new(),
                    gx: None,
                    gy: None,
                    run: false,
                    now_ms,
                },
            )
            .await
        }
        ClientWsCmd::Door1m { to, door_dir, run } => {
            sess.held_vel_1m = None;
            apply_indoor_intent_and_emit(
                socket,
                sess,
                WsIndoorIntentArgs {
                    mode: "door_1m",
                    target_node: to,
                    door_dir,
                    gx: None,
                    gy: None,
                    run,
                    now_ms,
                },
            )
            .await
        }
    }
}

async fn apply_intent_and_emit(
    socket: &mut WebSocket,
    sess: &mut IslandWsSession,
    args: WsIntentArgs,
) -> bool {
    let prev_rev = sample_for_pid(&sess.pid).map(|s| s.actor_rev);
    let Some((res, view_opt)) = run_intent_on_engine(sess.pid.clone(), args).await else {
        return true;
    };
    match res {
        Ok(ps) => {
            if ps.entered_door || ps.waiting_cancelled || view_opt.is_some() {
                sess.held_vel = None;
                let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg), false);
                return send_json(socket, &frame).await;
            }
            if let Some(sample) = sample_for_pid(&sess.pid) {
                if prev_rev.is_some_and(|r| r == sess.last_actor_rev)
                    && sample.node_id == sess.last_node_id
                    && sample.indoor == sess.last_indoor
                    && sample.in_transit == sess.last_in_transit
                {
                    sess.last_actor_rev = sample.actor_rev;
                }
                if let Some(delta) =
                    build_delta_if_needed(sess, &sample, ps.blocked, true, Some(ps.msg))
                {
                    return send_json(socket, &delta).await;
                }
            }
            true
        }
        Err(err) => {
            sess.held_vel = None;
            let err_frame = json!({ "type": "notice", "ok": false, "msg": err });
            send_json(socket, &err_frame).await
        }
    }
}

async fn handle_server_tick(socket: &mut WebSocket, sess: &mut IslandWsSession) -> bool {
    let now_ms = now_unix_ms();
    if now_ms.saturating_sub(sess.last_lease_ms) >= LEASE_TOUCH_MS {
        let clock = current_solar_clock();
        let _ = touch_client_lease(&sess.pid, clock.real_unix, false);
        sess.last_lease_ms = now_ms;
    }

    let Some(pre) = sample_for_pid(&sess.pid) else {
        return true;
    };

    // 若已過期未收到持續按住的 vel_5m / vel_1m 保活，自動歸零防卡鍵
    if let Some(hv) = sess.held_vel
        && now_ms.saturating_sub(hv.updated_ms) > HELD_VEL_STALE_MS
    {
        sess.held_vel = None;
    }
    if let Some(hv) = sess.held_vel_1m
        && now_ms.saturating_sub(hv.updated_ms) > HELD_VEL_STALE_MS
    {
        sess.held_vel_1m = None;
    }

    // 伺服器主動推進玩家連續移動（5m 戶外與 1m 室內雙向統一，完全取代前端 100ms HTTP 輪詢）
    let mut blocked_flag = false;
    let mut indoor_blocked_flag = false;
    let mut stepped_any = false;
    if pre.setup_done && !pre.indoor && !pre.in_transit {
        sess.held_vel_1m = None;
        if let Some(hv) = sess.held_vel {
            stepped_any = true;
            match run_intent_on_engine(
                sess.pid.clone(),
                WsIntentArgs {
                    mode: "vel_5m",
                    target_node: String::new(),
                    gx: Some(hv.dx),
                    gy: Some(hv.dy),
                    run: hv.run,
                    now_ms,
                },
            )
            .await
            {
                Some((Ok(ps), view_opt)) => {
                    blocked_flag = ps.blocked;
                    if ps.entered_door || ps.waiting_cancelled || view_opt.is_some() {
                        sess.held_vel = None;
                        let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg), false);
                        return send_json(socket, &frame).await;
                    }
                }
                Some((Err(err), _)) => {
                    sess.held_vel = None;
                    let err_frame = json!({ "type": "notice", "ok": false, "msg": err });
                    return send_json(socket, &err_frame).await;
                }
                None => {}
            }
        } else if pre.moving {
            stepped_any = true;
            match run_intent_on_engine(
                sess.pid.clone(),
                WsIntentArgs {
                    mode: "step_5m",
                    target_node: String::new(),
                    gx: None,
                    gy: None,
                    run: pre.walk_5m_run,
                    now_ms,
                },
            )
            .await
            {
                Some((Ok(ps), view_opt)) => {
                    blocked_flag = ps.blocked;
                    if ps.entered_door || ps.waiting_cancelled || view_opt.is_some() {
                        let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg), false);
                        return send_json(socket, &frame).await;
                    }
                }
                Some((Err(err), _)) => {
                    let err_frame = json!({ "type": "notice", "ok": false, "msg": err });
                    return send_json(socket, &err_frame).await;
                }
                None => {}
            }
        }
    } else if pre.setup_done && pre.indoor {
        sess.held_vel = None;
        if let Some(hv) = sess.held_vel_1m {
            stepped_any = true;
            match run_indoor_intent_on_engine(
                sess.pid.clone(),
                WsIndoorIntentArgs {
                    mode: "vel_1m",
                    target_node: String::new(),
                    door_dir: String::new(),
                    gx: Some(hv.dx),
                    gy: Some(hv.dy),
                    run: hv.run,
                    now_ms,
                },
            )
            .await
            {
                Some((Ok(ps), view_opt)) => {
                    indoor_blocked_flag = ps.blocked;
                    if ps.transitioned || view_opt.is_some() {
                        sess.held_vel_1m = None;
                        let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg), false);
                        return send_json(socket, &frame).await;
                    }
                }
                Some((Err(err), _)) => {
                    sess.held_vel_1m = None;
                    let err_frame = json!({ "type": "notice", "ok": false, "msg": err });
                    return send_json(socket, &err_frame).await;
                }
                None => {}
            }
        } else if let Some(in_pre) = sample_indoor_for_pid(&sess.pid)
            && in_pre.moving
        {
            stepped_any = true;
            match run_indoor_intent_on_engine(
                sess.pid.clone(),
                WsIndoorIntentArgs {
                    mode: "step_1m",
                    target_node: String::new(),
                    door_dir: String::new(),
                    gx: None,
                    gy: None,
                    run: in_pre.run,
                    now_ms,
                },
            )
            .await
            {
                Some((Ok(ps), view_opt)) => {
                    indoor_blocked_flag = ps.blocked;
                    if ps.transitioned || view_opt.is_some() {
                        let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg), false);
                        return send_json(socket, &frame).await;
                    }
                }
                Some((Err(err), _)) => {
                    let err_frame = json!({ "type": "notice", "ok": false, "msg": err });
                    return send_json(socket, &err_frame).await;
                }
                None => {}
            }
        }
    } else {
        sess.held_vel = None;
        sess.held_vel_1m = None;
    }

    let external_rev_changed = pre.actor_rev != sess.last_actor_rev;
    let post = if stepped_any {
        match sample_for_pid(&sess.pid) {
            Some(p) => p,
            None => return true,
        }
    } else {
        pre
    };
    if stepped_any
        && !external_rev_changed
        && post.node_id == sess.last_node_id
        && post.indoor == sess.last_indoor
        && post.in_transit == sess.last_in_transit
    {
        sess.last_actor_rev = post.actor_rev;
    }

    // 玩家自身結構變化（節點／室內外／上下車／非步行角色修訂／時辰推進）立即送完整 snapshot；
    // 連續步行僅推輕量 8Hz delta，全服例行 persist_seq 改為低頻背景同步（帶 background: true 防洗刷開啟中抽屜）
    let structural_change = post.node_id != sess.last_node_id
        || post.indoor != sess.last_indoor
        || post.in_transit != sess.last_in_transit
        || post.actor_rev != sess.last_actor_rev
        || post.last_settled_bell != sess.last_settled_bell;
    let bg_sync_due = post.persist_seq > sess.last_persist_seq
        && now_ms.saturating_sub(sess.last_bg_snapshot_ms) >= BG_SNAPSHOT_MIN_MS;
    if structural_change || bg_sync_due {
        let is_bg = !structural_change;
        let view = tokio::task::spawn_blocking({
            let p = sess.pid.clone();
            move || global_island().build_player_view(&p, &p)
        })
        .await
        .ok();
        let frame = build_snapshot_frame(sess, view, None, is_bg);
        if !send_json(socket, &frame).await {
            return false;
        }
    } else if post.setup_done
        && !post.indoor
        && !post.in_transit
        && let Some(delta) = build_delta_if_needed(sess, &post, blocked_flag, false, None)
        && !send_json(socket, &delta).await
    {
        return false;
    } else if post.setup_done
        && post.indoor
        && let Some(in_post) = sample_indoor_for_pid(&sess.pid)
        && let Some(in_delta) =
            build_indoor_delta_if_needed(sess, &in_post, indoor_blocked_flag, false, None)
        && !send_json(socket, &in_delta).await
    {
        return false;
    }

    // 每 3.2 秒於單一 WebSocket 管線推送 AOI 車船與輪跡（取代前端 3.2s HTTP 輪詢）
    if post.setup_done
        && !post.indoor
        && now_ms.saturating_sub(sess.last_ambient_ms) >= AMBIENT_PUSH_MS
    {
        sess.last_ambient_ms = now_ms;
        if let Ok(amb) = tokio::task::spawn_blocking({
            let p = sess.pid.clone();
            move || global_island().build_tread_traces_payload(&p)
        })
        .await
        {
            let amb_frame = json!({
                "type": "ambient",
                "tread_traces": amb.get("tread_traces").cloned().unwrap_or_else(|| json!([])),
                "vehicles": amb.get("vehicles").cloned().unwrap_or_else(|| json!([])),
            });
            if !send_json(socket, &amb_frame).await {
                return false;
            }
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::{ClientWsCmd, HeldVelocity, is_same_held_vel};

    #[test]
    fn client_ws_cmd_deserializes_all_wire_command_types() {
        let samples = [
            r#"{"type":"intent_5m","gx":28566.5,"gy":18199.5,"run":false}"#,
            r#"{"type":"vel_5m","dx":-1.0,"dy":0.0,"run":true}"#,
            r#"{"type":"stop_5m"}"#,
            r#"{"type":"door_dock","to":"oi:white_gull_harbor:saltwave_shack","run":false}"#,
            r#"{"type":"intent_1m","gx":4.5,"gy":6.5,"run":false}"#,
            r#"{"type":"vel_1m","dx":0.0,"dy":1.0,"run":true}"#,
            r#"{"type":"stop_1m"}"#,
            r#"{"type":"door_1m","to":"oi:white_gull_harbor:dock","door_dir":"S","run":false}"#,
            r#"{"type":"ping","ts":123456}"#,
            r#"{"type":"resync"}"#,
        ];
        for raw in samples {
            let parsed = serde_json::from_str::<ClientWsCmd>(raw);
            assert!(parsed.is_ok(), "failed to parse WS wire command: {raw} -> {parsed:?}");
        }
        let hv = Some(HeldVelocity { dx: 1.0, dy: 0.0, run: false, updated_ms: 1000 });
        assert!(is_same_held_vel(hv, 1.0, 0.0, false, 1300));
        assert!(!is_same_held_vel(hv, 1.0, 0.0, true, 1300));
        assert!(!is_same_held_vel(hv, 0.0, 1.0, false, 1300));
        assert!(!is_same_held_vel(hv, 1.0, 0.0, false, 1800));
    }
}

