//! 銀鷗外島認證雙向 WebSocket 連線插座（`/api/island/ws`）：
//! - 嚴格掛載於 Zone 2 `authed_router`，未登入請求一律 401 拒絕升級；
//! - 連線建立立即推送完整 `snapshot`（含玩家視角、門戶訊號與 56m+LOS 可見人物基準），斷線重連無縫自癒；
//! - 8 Hz（125ms）伺服器端推進玩家 A* 路徑或持續方向向量（`vel_5m`），自動處理抵達門前對接與 PG 提交；
//! - 伺服器端計算 `spawn / move / despawn` 視線差分，走出 56m、躲到牆後或進門立即下發 `despawn`，不可見對象絕不進封包；
//! - 內建 20s WebSocket Ping 保活（防代理／Cloudflare 閒置斷線）與 55s 無回應殭屍連線回收。

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::MissedTickBehavior;

use crate::grid::outer_island::clock_and_lang::current_solar_clock;
use crate::grid::outer_island::global_island;
use crate::grid::outer_island::live_tide::{boot_epoch_ms, touch_client_lease};
use crate::grid::outer_island::town_5m_visibility::{
    Player5mWsSample, VisibleActor5mPayload, sample_player_5m_ws_frame,
};
use crate::grid::outer_island::town_5m_world::compiled_town_5m_world;

use super::rim_auth::resolve_viewer_pid;

const DELTA_TICK_MS: u64 = 125;
const WS_PING_INTERVAL_SECS: u64 = 20;
const WS_DEAD_TIMEOUT_SECS: u64 = 55;
const HELD_VEL_STALE_MS: u64 = 700;
const AMBIENT_PUSH_MS: u64 = 3_200;
const LEASE_TOUCH_MS: u64 = 10_000;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientWsCmd {
    Intent5m {
        gx: f32,
        gy: f32,
        #[serde(default)]
        run: bool,
    },
    Vel5m {
        dx: f32,
        dy: f32,
        #[serde(default)]
        run: bool,
    },
    Stop5m {},
    DoorDock {
        to: String,
        #[serde(default)]
        run: bool,
    },
    Ping {
        #[serde(default)]
        ts: u64,
    },
    Resync {},
}

#[derive(Debug, Clone)]
struct TrackedActor5m {
    x: f32,
    y: f32,
    angle: f32,
    moving: bool,
    sight_alpha: f32,
    name: String,
    color: String,
    node_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MovedActor5mDelta {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
    pub sight_alpha: f32,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct VisibilityActorsDelta {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spawn: Vec<VisibleActor5mPayload>,
    #[serde(rename = "move", skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<MovedActor5mDelta>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub despawn: Vec<String>,
}

impl VisibilityActorsDelta {
    pub fn is_empty(&self) -> bool {
        self.spawn.is_empty() && self.moved.is_empty() && self.despawn.is_empty()
    }
}

/// 追蹤單一連線「上次已下發給前端的可見人物集合」，計算精準 `spawn / move / despawn` 差分。
#[derive(Debug, Default)]
pub struct VisibilityDeltaTracker {
    tracked: HashMap<String, TrackedActor5m>,
}

impl VisibilityDeltaTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset_from(&mut self, visible: &[VisibleActor5mPayload]) {
        self.tracked.clear();
        for a in visible {
            self.tracked.insert(a.id.clone(), TrackedActor5m::from_payload(a));
        }
    }

    pub fn diff(&mut self, visible: &[VisibleActor5mPayload]) -> VisibilityActorsDelta {
        let mut out = VisibilityActorsDelta::default();
        let mut seen: HashSet<&str> = HashSet::with_capacity(visible.len());

        for a in visible {
            seen.insert(a.id.as_str());
            match self.tracked.get(&a.id) {
                None => {
                    out.spawn.push(a.clone());
                    self.tracked
                        .insert(a.id.clone(), TrackedActor5m::from_payload(a));
                }
                Some(prev) => {
                    if prev.name != a.name || prev.color != a.color || prev.node_id != a.node_id {
                        out.spawn.push(a.clone());
                        self.tracked
                            .insert(a.id.clone(), TrackedActor5m::from_payload(a));
                    } else if (prev.x - a.x).abs() > 0.008
                        || (prev.y - a.y).abs() > 0.008
                        || (prev.angle - a.angle).abs() > 0.03
                        || prev.moving != a.moving
                        || (prev.sight_alpha - a.sight_alpha).abs() > 0.02
                    {
                        out.moved.push(MovedActor5mDelta {
                            id: a.id.clone(),
                            x: a.x,
                            y: a.y,
                            angle: a.angle,
                            moving: a.moving,
                            sight_alpha: a.sight_alpha,
                        });
                        self.tracked
                            .insert(a.id.clone(), TrackedActor5m::from_payload(a));
                    }
                }
            }
        }

        let gone: Vec<String> = self
            .tracked
            .keys()
            .filter(|id| !seen.contains(id.as_str()))
            .cloned()
            .collect();
        for id in gone {
            self.tracked.remove(&id);
            out.despawn.push(id);
        }
        out.despawn.sort();
        out
    }
}

impl TrackedActor5m {
    fn from_payload(a: &VisibleActor5mPayload) -> Self {
        Self {
            x: a.x,
            y: a.y,
            angle: a.angle,
            moving: a.moving,
            sight_alpha: a.sight_alpha,
            name: a.name.clone(),
            color: a.color.clone(),
            node_id: a.node_id.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct HeldVelocity {
    dx: f32,
    dy: f32,
    run: bool,
    updated_ms: u64,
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
    last_node_id: String,
    last_indoor: bool,
    last_in_transit: bool,
    last_player: Option<LastSentPlayerFrame>,
    held_vel: Option<HeldVelocity>,
    tracker: VisibilityDeltaTracker,
    last_ambient_ms: u64,
    last_lease_ms: u64,
}

impl IslandWsSession {
    fn new(pid: String) -> Self {
        Self {
            pid,
            seq: 0,
            last_persist_seq: 0,
            last_node_id: String::new(),
            last_indoor: false,
            last_in_transit: false,
            last_player: None,
            held_vel: None,
            tracker: VisibilityDeltaTracker::new(),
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

fn build_snapshot_frame(
    sess: &mut IslandWsSession,
    precomputed_view: Option<Value>,
    msg: Option<String>,
) -> Value {
    let clock = current_solar_clock();
    let now_ms = now_unix_ms();
    let view = precomputed_view.unwrap_or_else(|| {
        let eng = global_island();
        eng.build_player_view(&sess.pid, &sess.pid)
    });
    if let Some(sample) = sample_for_pid(&sess.pid) {
        sess.last_persist_seq = sample.persist_seq;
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
        || p.moving != sample.moving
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
    let actors_delta = sess.tracker.diff(&sample.visible_actors);
    let p_changed = player_frame_changed(sess.last_player.as_ref(), sample, blocked);
    let has_msg = msg.as_deref().is_some_and(|m| !m.is_empty());
    if !force_emit && !p_changed && actors_delta.is_empty() && !has_msg {
        return None;
    }
    sess.last_player = Some(LastSentPlayerFrame {
        x: sample.x,
        y: sample.y,
        angle: sample.angle,
        moving: sample.moving,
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
            "moving": sample.moving,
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

async fn send_json(ws: &mut WebSocket, val: &Value) -> bool {
    match serde_json::to_string(val) {
        Ok(text) => ws.send(Message::Text(text.into())).await.is_ok(),
        Err(_) => false,
    }
}

/// 認證 WebSocket 升級端點：`GET /api/island/ws`。
/// 已掛載於 Zone 2 `authed_router`，此處雙重驗證 session Cookie 以防誤掛。
pub async fn island_ws_get(headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    let Some(pid) = resolve_viewer_pid(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "msg": "請先向港務官核對通行身分。" })),
        )
            .into_response();
    };
    ws.on_upgrade(move |socket| handle_island_socket(socket, pid))
}

async fn handle_island_socket(mut socket: WebSocket, pid: String) {
    let mut sess = IslandWsSession::new(pid.clone());
    let init_snap = tokio::task::spawn_blocking({
        let p = pid.clone();
        move || global_island().build_player_view(&p, &p)
    })
    .await
    .ok();
    let snap_frame = build_snapshot_frame(&mut sess, init_snap, None);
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
                        let Ok(cmd) = serde_json::from_str::<ClientWsCmd>(txt.as_str()) else {
                            continue;
                        };
                        if !handle_client_cmd(&mut socket, &mut sess, cmd).await {
                            break;
                        }
                    }
                    Message::Ping(payload) => {
                        if socket.send(Message::Pong(payload)).await.is_err() {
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
                if last_client_activity.elapsed() > Duration::from_secs(WS_DEAD_TIMEOUT_SECS) {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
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
            let frame = build_snapshot_frame(sess, view, None);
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
                sess.held_vel = Some(HeldVelocity {
                    dx,
                    dy,
                    run,
                    updated_ms: now_ms,
                });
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
    }
}

async fn apply_intent_and_emit(
    socket: &mut WebSocket,
    sess: &mut IslandWsSession,
    args: WsIntentArgs,
) -> bool {
    let Some((res, view_opt)) = run_intent_on_engine(sess.pid.clone(), args).await else {
        return true;
    };
    match res {
        Ok(ps) => {
            if ps.entered_door || ps.waiting_cancelled || view_opt.is_some() {
                sess.held_vel = None;
                let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg));
                return send_json(socket, &frame).await;
            }
            if let Some(sample) = sample_for_pid(&sess.pid)
                && let Some(delta) =
                    build_delta_if_needed(sess, &sample, ps.blocked, true, Some(ps.msg))
            {
                return send_json(socket, &delta).await;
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

    // 若已過期未收到持續按住的 vel_5m 保活，自動歸零防卡鍵
    if let Some(hv) = sess.held_vel
        && now_ms.saturating_sub(hv.updated_ms) > HELD_VEL_STALE_MS
    {
        sess.held_vel = None;
    }

    // 伺服器主動推進玩家連續移動（完全取代前端 100ms HTTP `step_5m` 輪詢）
    let mut blocked_flag = false;
    if pre.setup_done && !pre.indoor && !pre.in_transit {
        if let Some(hv) = sess.held_vel {
            if let Some((Ok(ps), view_opt)) = run_intent_on_engine(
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
                blocked_flag = ps.blocked;
                if ps.entered_door || ps.waiting_cancelled || view_opt.is_some() {
                    sess.held_vel = None;
                    let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg));
                    return send_json(socket, &frame).await;
                }
            }
        } else if pre.moving
            && let Some((Ok(ps), view_opt)) = run_intent_on_engine(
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
            blocked_flag = ps.blocked;
            if ps.entered_door || ps.waiting_cancelled || view_opt.is_some() {
                let frame = build_snapshot_frame(sess, view_opt, Some(ps.msg));
                return send_json(socket, &frame).await;
            }
        }
    } else {
        sess.held_vel = None;
    }

    let Some(post) = sample_for_pid(&sess.pid) else {
        return true;
    };

    // 世界持久序號推進、節點切換、室內外切換或上下車 -> 主動推送完整 snapshot
    let needs_snapshot = post.persist_seq > sess.last_persist_seq
        || post.node_id != sess.last_node_id
        || post.indoor != sess.last_indoor
        || post.in_transit != sess.last_in_transit;
    if needs_snapshot {
        let view = tokio::task::spawn_blocking({
            let p = sess.pid.clone();
            move || global_island().build_player_view(&p, &p)
        })
        .await
        .ok();
        let frame = build_snapshot_frame(sess, view, None);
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
    use super::*;
    use crate::grid::outer_island::clock_and_lang::current_solar_clock;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::town_5m_visibility::build_visible_5m_actors;
    use crate::grid::outer_island::town_5m_world::BLD_NONE;
    use crate::grid::outer_island::types::{IslandWorldDelta, UnifiedMindBody};

    fn mk_actor(id: &str, x: f32, y: f32, alpha: f32, moving: bool) -> VisibleActor5mPayload {
        VisibleActor5mPayload {
            id: id.to_string(),
            actor_id: id.to_string(),
            name: format!("居民_{id}"),
            glyph: "居".to_string(),
            role: "船夫".to_string(),
            race: "人類".to_string(),
            color: "#2c5b82".to_string(),
            node_id: "oi:white_gull_harbor:plaza".to_string(),
            x,
            y,
            angle: 0.0,
            moving,
            is_player: false,
            dist_m: 10.0,
            sight_alpha: alpha,
        }
    }

    #[test]
    fn visibility_delta_tracker_emits_exact_spawn_move_despawn() {
        let mut tracker = VisibilityDeltaTracker::new();

        // 1. 首次出現兩位 NPC -> 全部進入 spawn
        let frame1 = vec![
            mk_actor("npc:a", 100.0, 200.0, 1.0, false),
            mk_actor("npc:b", 102.0, 200.0, 0.8, true),
        ];
        let d1 = tracker.diff(&frame1);
        assert_eq!(d1.spawn.len(), 2);
        assert!(d1.moved.is_empty());
        assert!(d1.despawn.is_empty());

        // 2. 無變動 -> 空差分（零封包浪費）
        let d2 = tracker.diff(&frame1);
        assert!(d2.is_empty());

        // 3. npc:a 移動、npc:b 走進牆後被伺服器剔除、npc:c 新踏入 56m 視線
        let frame3 = vec![
            mk_actor("npc:a", 100.5, 200.0, 1.0, true),
            mk_actor("npc:c", 104.0, 200.0, 0.6, false),
        ];
        let d3 = tracker.diff(&frame3);
        assert_eq!(d3.spawn.len(), 1);
        assert_eq!(d3.spawn[0].id, "npc:c");
        assert_eq!(d3.moved.len(), 1);
        assert_eq!(d3.moved[0].id, "npc:a");
        assert_eq!(d3.despawn, vec!["npc:b".to_string()]);
    }

    #[test]
    fn visibility_delta_despawns_npc_when_stepping_behind_building_or_entering_door() {
        let world = compiled_town_5m_world();
        let doc = load_static_world_doc();
        let clk = current_solar_clock();
        let wgh = world
            .blueprints
            .iter()
            .find(|b| b.slug == "white_gull_harbor")
            .expect("wgh blueprint");
        let cx = wgh.cx as f32 + 0.5;
        let cy = wgh.cy as f32 + 0.5;

        // 找一格真實建築背後的位置（透過標準 sample_5m_tile 查詢，不直觸內部欄位）
        let mut behind_xy = None;
        'outer: for dy in 1..10_i32 {
            for dx in -6..=6_i32 {
                let tx = wgh.cx + dx;
                let ty = wgh.cy + dy;
                if crate::grid::outer_island::town_5m_collision::sample_5m_tile(world, tx, ty).bld
                    != BLD_NONE
                {
                    let bx = wgh.cx + dx * 2;
                    let by = wgh.cy + dy * 2;
                    let btile =
                        crate::grid::outer_island::town_5m_collision::sample_5m_tile(world, bx, by);
                    if btile.bld == BLD_NONE {
                        behind_xy = Some([bx as f32 + 0.5, by as f32 + 0.5]);
                        break 'outer;
                    }
                }
            }
        }
        let behind_xy = behind_xy.expect("must find position behind a building");

        let mut delta = IslandWorldDelta::default();
        let mut player = UnifiedMindBody {
            actor_id: "pl:ws_test".to_string(),
            controller_id: Some("ws_test".to_string()),
            display_name: "連線旅人".to_string(),
            alive: true,
            setup_done: true,
            node_id: "oi:white_gull_harbor:plaza".to_string(),
            world_5m_xy: Some([cx, cy]),
            last_active_unix: clk.real_unix,
            ..Default::default()
        };
        player.mark_mutated();
        delta.actors.insert(player.actor_id.clone(), player);

        let mut npc = UnifiedMindBody {
            actor_id: "npc:ws_walker".to_string(),
            display_name: "廣場水手".to_string(),
            alive: true,
            setup_done: true,
            node_id: "oi:white_gull_harbor:plaza".to_string(),
            world_5m_xy: Some([cx + 1.0, cy]),
            ..Default::default()
        };
        npc.mark_mutated();
        delta.actors.insert(npc.actor_id.clone(), npc);

        let mut tracker = VisibilityDeltaTracker::new();
        let vis1 = build_visible_5m_actors(
            world,
            &doc,
            &delta,
            delta.actors.get("pl:ws_test").unwrap(),
        );
        tracker.reset_from(&vis1);
        assert!(vis1.iter().any(|a| a.id == "npc:ws_walker"));

        // 1. NPC 走到建築物背後 -> 伺服器立刻產生 despawn，封包中絕不殘留
        delta.actors.get_mut("npc:ws_walker").unwrap().world_5m_xy = Some(behind_xy);
        let vis2 = build_visible_5m_actors(
            world,
            &doc,
            &delta,
            delta.actors.get("pl:ws_test").unwrap(),
        );
        let d2 = tracker.diff(&vis2);
        assert_eq!(d2.despawn, vec!["npc:ws_walker".to_string()]);
        assert!(d2.spawn.is_empty());

        // 2. NPC 重新走回空地 -> spawn；接著推門走入室內酒館 -> 立即 despawn
        delta.actors.get_mut("npc:ws_walker").unwrap().world_5m_xy = Some([cx + 1.0, cy]);
        let vis3 = build_visible_5m_actors(
            world,
            &doc,
            &delta,
            delta.actors.get("pl:ws_test").unwrap(),
        );
        let d3 = tracker.diff(&vis3);
        assert_eq!(d3.spawn.len(), 1);
        assert_eq!(d3.spawn[0].id, "npc:ws_walker");

        delta.actors.get_mut("npc:ws_walker").unwrap().node_id =
            "oi:white_gull_harbor:rusty_anchor_tavern".to_string();
        let vis4 = build_visible_5m_actors(
            world,
            &doc,
            &delta,
            delta.actors.get("pl:ws_test").unwrap(),
        );
        let d4 = tracker.diff(&vis4);
        assert_eq!(d4.despawn, vec!["npc:ws_walker".to_string()]);
    }
}
