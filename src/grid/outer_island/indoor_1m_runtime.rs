//! 銀鷗島 1m×1m 室內空間權威執行期（碰撞、A* 尋路、人物實體碰撞、隔牆 LOS 封包裁剪、前後門對齊與雙向推播）：
//! - 房間幾何與碰撞完全來自 `indoor_1m_layout.rs`，前端僅顯示與發送遙控指令；
//! - 隔牆視線（`has_indoor_sight_line`）嚴格於封包序列化前執行，隔著木牆／石牆／關閉隔間門看不見的人物絕不出現在 `scene.npcs` 或 `indoor_1m.visible_actors`；
//! - 進出門對齊（含白鷗港北燈塔／南烽火台東西雙門穿行與 711 戶民宅門口落腳點）100% 由 Rust 後端依據 `Town5mDoorRegistry` 計算並落盤，徹底消滅前端猜測與全域變數。

use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Value, json};

use super::clock_and_lang::{SolarClockSnapshot, current_solar_clock};
use super::engine::IslandEngine;
use super::indoor_1m_layout::{
    IndoorDoorSpec, IndoorObjectPlacement, IndoorPropSpec, IndoorRoomLayout, bind_indoor_objects,
    build_indoor_room_layout, door_approach_tile_1m, door_center, has_indoor_sight_line_to_door,
};
pub use super::indoor_1m_layout::{INDOOR_PERSON_DIAM_M, can_stand_at_1m, has_indoor_sight_line};
use super::movement::apply_move_step;
use super::town_5m_collision::{can_stand_at_5m, find_nearest_walkable_5m_within};
use super::town_5m_doors::compiled_door_registry;
use super::town_5m_visibility::VisibleActor5mPayload;
use super::town_5m_walk::resolve_node_anchor_5m;
use super::town_5m_world::{DOOR_E, DOOR_N, DOOR_S, DOOR_W, compiled_town_5m_world};
use super::types::{IslandWorldDelta, UnifiedMindBody, WorldStaticDoc};

pub const INDOOR_WALK_MPS: f32 = 1.4;
pub const INDOOR_RUN_MPS: f32 = 3.8;
pub const MIN_INDOOR_ACTOR_SEP_M: f32 = 0.82;
const INDOOR_SUBSTEP_M: f32 = 0.14;
pub const INDOOR_DOOR_DOCK_RANGE_M: f32 = 1.45;

#[derive(Debug, Clone, Serialize)]
pub struct Walk1mStatePayload {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
    pub run: bool,
    pub blocked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<[f32; 2]>,
    pub path_len: usize,
    pub transitioned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_door: Option<IndoorDoorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible_actors: Option<Vec<VisibleActor5mPayload>>,
    pub msg: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Indoor1mViewPayload {
    pub node_id: String,
    pub archetype: &'static str,
    pub theme: &'static str,
    pub w: i32,
    pub h: i32,
    pub fl: Vec<u8>,
    pub st: Vec<u8>,
    pub props: Vec<IndoorPropSpec>,
    pub doors: Vec<IndoorDoorSpec>,
    pub objects: Vec<IndoorObjectPlacement>,
    pub player: Indoor1mPlayerPose,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_door: Option<IndoorDoorSpec>,
    pub visible_actors: Vec<VisibleActor5mPayload>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Indoor1mPlayerPose {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<[f32; 2]>,
}

#[derive(Debug, Clone)]
pub struct Player1mWsSample {
    pub persist_seq: u64,
    pub node_id: String,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
    pub run: bool,
    pub goal: Option<[f32; 2]>,
    pub active_door: Option<IndoorDoorSpec>,
    pub visible_actors: Vec<VisibleActor5mPayload>,
}

fn is_blocked_by_indoor_bodies(
    cur_x: f32,
    cur_y: f32,
    nx: f32,
    ny: f32,
    bodies: &[[f32; 2]],
) -> bool {
    let min_sq = MIN_INDOOR_ACTOR_SEP_M * MIN_INDOOR_ACTOR_SEP_M;
    for &[bx, by] in bodies {
        let next_sq = (nx - bx).powi(2) + (ny - by).powi(2);
        if next_sq < min_sq {
            let cur_sq = (cur_x - bx).powi(2) + (cur_y - by).powi(2);
            if next_sq < cur_sq - 1e-4 {
                return true;
            }
        }
    }
    false
}

fn now_unix_ms_1m() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// 1m×1m 室內 8 向 A* 尋路（對角防切牆角，零前端尋路依賴）。
pub fn find_indoor_path_astar(
    g: &IndoorRoomLayout,
    sx: f32,
    sy: f32,
    gx: f32,
    gy: f32,
) -> Vec<[f32; 2]> {
    let start = g.find_nearest_walkable(sx, sy);
    let goal = g.find_nearest_walkable(gx, gy);
    let stx = start[0].floor() as i32;
    let sty = start[1].floor() as i32;
    let gtx = goal[0].floor() as i32;
    let gty = goal[1].floor() as i32;
    if stx == gtx && sty == gty {
        return vec![goal];
    }

    let w = g.w;
    let h = g.h;
    let total = (w * h) as usize;
    let mut g_score = vec![1e9_f32; total];
    let mut f_score = vec![1e9_f32; total];
    let mut came = vec![-1_i32; total];
    let mut closed = vec![false; total];
    let mut in_open = vec![false; total];

    let s_idx = (sty * w + stx) as usize;
    let e_idx = (gty * w + gtx) as usize;
    g_score[s_idx] = 0.0;
    f_score[s_idx] = ((gtx - stx) as f32).hypot((gty - sty) as f32);
    let mut open = vec![s_idx];
    in_open[s_idx] = true;

    let dirs: &[(i32, i32, f32)] = &[
        (1, 0, 1.0),
        (-1, 0, 1.0),
        (0, 1, 1.0),
        (0, -1, 1.0),
        (1, 1, 1.414),
        (-1, 1, 1.414),
        (1, -1, 1.414),
        (-1, -1, 1.414),
    ];

    while !open.is_empty() {
        let mut best_pos = 0;
        let mut best_f = f_score[open[0]];
        for (oi, &idx) in open.iter().enumerate().skip(1) {
            if f_score[idx] < best_f {
                best_f = f_score[idx];
                best_pos = oi;
            }
        }
        let cur = open.swap_remove(best_pos);
        in_open[cur] = false;
        if cur == e_idx {
            break;
        }
        closed[cur] = true;
        let cx = (cur as i32) % w;
        let cy = (cur as i32) / w;
        for (di, &(dx, dy, cost)) in dirs.iter().enumerate() {
            let nx = cx + dx;
            let ny = cy + dy;
            if !g.is_tile_walkable(nx, ny) {
                continue;
            }
            if di >= 4 && (!g.is_tile_walkable(cx + dx, cy) || !g.is_tile_walkable(cx, cy + dy)) {
                continue;
            }
            let n_idx = (ny * w + nx) as usize;
            if closed[n_idx] {
                continue;
            }
            let ng = g_score[cur] + cost;
            if ng < g_score[n_idx] {
                came[n_idx] = cur as i32;
                g_score[n_idx] = ng;
                f_score[n_idx] = ng + ((gtx - nx) as f32).hypot((gty - ny) as f32);
                if !in_open[n_idx] {
                    open.push(n_idx);
                    in_open[n_idx] = true;
                }
            }
        }
    }

    if came[e_idx] < 0 {
        return Vec::new();
    }
    let mut rev = Vec::new();
    let mut node = e_idx as i32;
    while node != s_idx as i32 && node >= 0 {
        let x = (node % w) as f32 + 0.5;
        let y = (node / w) as f32 + 0.5;
        rev.push([x, y]);
        node = came[node as usize];
    }
    rev.reverse();
    rev
}

pub fn detect_active_indoor_door(g: &IndoorRoomLayout, x: f32, y: f32) -> Option<IndoorDoorSpec> {
    let mut best: Option<(f32, &IndoorDoorSpec)> = None;
    for d in &g.doors {
        let [dx, dy] = door_center(d);
        let dist = (x - dx).hypot(y - dy);
        if dist < INDOOR_DOOR_DOCK_RANGE_M && has_indoor_sight_line_to_door(g, x, y, d) {
            if best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, d));
            }
        }
    }
    best.map(|(_, d)| d.clone())
}

fn ensure_actor_indoor_xy_ro(g: &IndoorRoomLayout, a: &UnifiedMindBody) -> [f32; 2] {
    if a.indoor_1m.node_id.as_deref() == Some(g.node_id.as_str())
        && let Some([x, y]) = a.indoor_1m.xy
        && can_stand_at_1m(g, x, y)
    {
        return [x, y];
    }
    g.find_nearest_walkable(g.spawn[0], g.spawn[1])
}

fn ensure_actor_indoor_xy_mut(g: &IndoorRoomLayout, a: &mut UnifiedMindBody) -> [f32; 2] {
    let xy = ensure_actor_indoor_xy_ro(g, a);
    if a.indoor_1m.node_id.as_deref() != Some(g.node_id.as_str()) {
        a.indoor_1m.node_id = Some(g.node_id.clone());
        a.indoor_1m.path.clear();
        a.indoor_1m.pending_door = None;
    }
    a.indoor_1m.xy = Some(xy);
    xy
}

fn pick_indoor_tunic_color(role: &str, race: &str, seed: usize) -> String {
    if role.contains('船')
        || role.contains('漁')
        || role.contains('網')
        || role.contains("水手")
        || role.contains('鹽')
        || role.contains('帆')
    {
        return "#2c5b82".to_string();
    }
    if role.contains("苦力")
        || role.contains('鍛')
        || role.contains("鐵匠")
        || role.contains('煤')
        || role.contains('木')
    {
        return "#8a4c28".to_string();
    }
    if role.contains('商')
        || role.contains("記籌")
        || role.contains("攤販")
        || role.contains("掌櫃")
    {
        return "#9c6c22".to_string();
    }
    if role.contains('藥') || role.contains('草') || role.contains('林') || role.contains('獵') || race == "精靈" {
        return "#3b6d49".to_string();
    }
    const PAL: [&str; 5] = ["#2a4a6b", "#6d4b3c", "#3c5d63", "#7a5230", "#485a73"];
    PAL[seed % PAL.len()].to_string()
}

/// 計算同室內所有人物的穩定 1m 座標（真人優先保留、過濾未創角並以確定性近鄰環掃防重疊）。
pub fn resolve_indoor_room_positions(
    g: &IndoorRoomLayout,
    delta: &IslandWorldDelta,
    viewer_aid: &str,
) -> Vec<(String, [f32; 2])> {
    let mut room_actors: Vec<&UnifiedMindBody> =
        if let Some(occ) = delta.node_occupants.get(&g.node_id) {
            occ.iter()
                .filter_map(|aid| delta.actors.get(aid))
                .filter(|a| {
                    a.alive
                        && a.setup_done
                        && a.active_transit.is_none()
                        && a.node_id == g.node_id
                        && a.actor_id != viewer_aid
                })
                .collect()
        } else {
            delta
                .actors
                .values()
                .filter(|a| {
                    a.alive
                        && a.setup_done
                        && a.active_transit.is_none()
                        && a.node_id == g.node_id
                        && a.actor_id != viewer_aid
                })
                .collect()
        };
    room_actors.sort_by(|a, b| {
        b.controller_id
            .is_some()
            .cmp(&a.controller_id.is_some())
            .then_with(|| a.actor_id.cmp(&b.actor_id))
    });
    let mut used: HashSet<(i32, i32)> = HashSet::new();
    let mut out = Vec::new();
    let mut slot_idx = 0_usize;

    for a in room_actors {
        let pos = if a.indoor_1m.node_id.as_deref() == Some(g.node_id.as_str())
            && let Some([x, y]) = a.indoor_1m.xy
            && can_stand_at_1m(g, x, y)
        {
            [x, y]
        } else {
            let base = g
                .npc_spots
                .get(slot_idx % g.npc_spots.len().max(1))
                .copied()
                .unwrap_or([g.w as f32 * 0.5, g.h as f32 * 0.5]);
            let mut p = g.find_nearest_walkable(base[0], base[1]);
            let bx = p[0].floor() as i32;
            let by = p[1].floor() as i32;
            if used.contains(&(bx, by)) {
                'ring: for rad in 1..=4_i32 {
                    for dy in -rad..=rad {
                        for dx in -rad..=rad {
                            if dx.abs() != rad && dy.abs() != rad {
                                continue;
                            }
                            let nx = bx + dx;
                            let ny = by + dy;
                            if g.is_tile_walkable(nx, ny) && !used.contains(&(nx, ny)) {
                                p = [nx as f32 + 0.5, ny as f32 + 0.5];
                                break 'ring;
                            }
                        }
                    }
                }
            }
            slot_idx += 1;
            p
        };
        used.insert((pos[0].floor() as i32, pos[1].floor() as i32));
        out.push((a.actor_id.clone(), pos));
        if out.len() >= 20 {
            break;
        }
    }
    out
}

/// 一次建構室內圖並回傳同室內所有隔牆 LOS 可見對象 ID（戶外節點回傳 `None`）。
pub fn collect_visible_1m_actor_ids(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
) -> Option<HashSet<String>> {
    let node = doc.nodes.get(&viewer.node_id)?;
    if !node.indoor && !node.dungeon {
        return None;
    }
    let g = build_indoor_room_layout(doc, node, Some(viewer), viewer.indoor_1m.enter_side.as_deref());
    let [vx, vy] = ensure_actor_indoor_xy_ro(&g, viewer);
    let mut set = HashSet::new();
    set.insert(viewer.actor_id.clone());
    for (aid, [tx, ty]) in resolve_indoor_room_positions(&g, delta, &viewer.actor_id) {
        if has_indoor_sight_line(&g, vx, vy, tx, ty) {
            set.insert(aid);
        }
    }
    Some(set)
}

/// 判斷同室內目標是否落於觀察者隔牆視線（LOS）內；隔牆／關閉隔間門直接回傳 `false`。
pub fn is_actor_visible_to_viewer_1m(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
    target_aid: &str,
) -> bool {
    if target_aid == viewer.actor_id {
        return true;
    }
    let Some(node) = doc.nodes.get(&viewer.node_id) else {
        return true;
    };
    if !node.indoor && !node.dungeon {
        return true;
    }
    let Some(target) = delta.actors.get(target_aid) else {
        return false;
    };
    if target.node_id != viewer.node_id || !target.alive {
        return false;
    }
    let g = build_indoor_room_layout(doc, node, Some(viewer), viewer.indoor_1m.enter_side.as_deref());
    let [vx, vy] = ensure_actor_indoor_xy_ro(&g, viewer);
    let positions = resolve_indoor_room_positions(&g, delta, &viewer.actor_id);
    let Some((_, [tx, ty])) = positions.into_iter().find(|(id, _)| id == target_aid) else {
        return false;
    };
    has_indoor_sight_line(&g, vx, vy, tx, ty)
}

/// 建構伺服器權威室內可見人物清單（嚴格套用隔牆 LOS，不可見對象絕不進網路封包）。
pub fn build_visible_1m_actors(
    g: &IndoorRoomLayout,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
) -> Vec<VisibleActor5mPayload> {
    let [vx, vy] = ensure_actor_indoor_xy_ro(g, viewer);
    let positions = resolve_indoor_room_positions(g, delta, &viewer.actor_id);
    let mut out = Vec::new();
    for (aid, [tx, ty]) in positions {
        if !has_indoor_sight_line(g, vx, vy, tx, ty) {
            continue;
        }
        let Some(a) = delta.actors.get(&aid) else {
            continue;
        };
        let is_player = a.controller_id.is_some();
        let known = viewer.is_acquainted_with(&aid) || a.is_acquainted_with(&viewer.actor_id);
        let display_name = if is_player {
            if known {
                a.display_name.clone()
            } else {
                "外來旅人".to_string()
            }
        } else if known || a.work_node == g.node_id || a.home_node == g.node_id {
            a.display_name.clone()
        } else {
            format!("陌生的{}", a.role)
        };
        let glyph_src = display_name
            .strip_prefix("陌生的")
            .unwrap_or(&display_name);
        let glyph = glyph_src
            .chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "人".to_string());
        let dist_m = (tx - vx).hypot(ty - vy);
        let pub_token = a.public_actor_token();
        let now_ms = now_unix_ms_1m();
        let is_moving = !a.indoor_1m.path.is_empty()
            || (a.indoor_1m.last_tick_ms > 0
                && now_ms.saturating_sub(a.indoor_1m.last_tick_ms) <= 350);
        out.push(VisibleActor5mPayload {
            id: pub_token.clone(),
            actor_id: if is_player { pub_token } else { aid.clone() },
            name: display_name,
            glyph,
            role: a.role.clone(),
            race: a.race.clone(),
            color: pick_indoor_tunic_color(&a.role, &a.race, aid.len()),
            node_id: a.node_id.clone(),
            x: tx,
            y: ty,
            angle: a.indoor_1m.angle,
            moving: is_moving,
            is_player,
            dist_m: (dist_m * 10.0).round() / 10.0,
            sight_alpha: 1.0,
        });
    }
    out
}

/// 建構完整 `scene.indoor_1m` 視角快照（含 1m 地板、牆門、家具、物件綁定、玩家站姿與隔牆 LOS 可見人物）。
pub fn build_indoor_1m_view_payload(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
    raw_objects: &[(String, String)],
) -> Option<Indoor1mViewPayload> {
    let node = doc.nodes.get(&viewer.node_id)?;
    if !node.indoor && !node.dungeon {
        return None;
    }
    let mut g = build_indoor_room_layout(
        doc,
        node,
        Some(viewer),
        viewer.indoor_1m.enter_side.as_deref(),
    );
    let objects = bind_indoor_objects(&mut g, raw_objects);
    let [vx, vy] = ensure_actor_indoor_xy_ro(&g, viewer);
    let active_door = detect_active_indoor_door(&g, vx, vy);
    let visible_actors = build_visible_1m_actors(&g, delta, viewer);
    let goal = if viewer.indoor_1m.node_id.as_deref() == Some(g.node_id.as_str()) {
        viewer.indoor_1m.path.back().copied()
    } else {
        None
    };
    Some(Indoor1mViewPayload {
        node_id: g.node_id,
        archetype: g.archetype,
        theme: g.theme,
        w: g.w,
        h: g.h,
        fl: g.fl,
        st: g.st,
        props: g.props,
        doors: g.doors,
        objects,
        player: Indoor1mPlayerPose {
            x: vx,
            y: vy,
            angle: viewer.indoor_1m.angle,
            moving: goal.is_some(),
            goal,
        },
        active_door,
        visible_actors,
    })
}

/// 單次讀鎖採樣玩家室內 1m 狀態，供 `/api/island/ws` 8 Hz 增量推播使用。
pub fn sample_player_1m_ws_frame(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    pid: &str,
) -> Option<Player1mWsSample> {
    let viewer = delta.actor_by_controller(pid)?;
    let node = doc.nodes.get(&viewer.node_id)?;
    if !node.indoor && !node.dungeon {
        return None;
    }
    let g = build_indoor_room_layout(
        doc,
        node,
        Some(viewer),
        viewer.indoor_1m.enter_side.as_deref(),
    );
    let [x, y] = ensure_actor_indoor_xy_ro(&g, viewer);
    let goal = if viewer.indoor_1m.node_id.as_deref() == Some(g.node_id.as_str()) {
        viewer.indoor_1m.path.back().copied()
    } else {
        None
    };
    let active_door = detect_active_indoor_door(&g, x, y);
    let visible_actors = build_visible_1m_actors(&g, delta, viewer);
    Some(Player1mWsSample {
        persist_seq: delta.persist_seq,
        node_id: viewer.node_id.clone(),
        x,
        y,
        angle: viewer.indoor_1m.angle,
        moving: goal.is_some(),
        run: viewer.indoor_1m.run,
        goal,
        active_door,
        visible_actors,
    })
}

fn dir_code_from_str(dir: &str) -> Option<u8> {
    match dir.trim().to_ascii_uppercase().as_str() {
        "N" => Some(DOOR_N),
        "E" => Some(DOOR_E),
        "S" => Some(DOOR_S),
        "W" => Some(DOOR_W),
        _ => None,
    }
}

fn dir_vec_5m(side: u8) -> (f64, f64) {
    match side {
        DOOR_N => (0.0, -1.0),
        DOOR_E => (1.0, 0.0),
        DOOR_S => (0.0, 1.0),
        DOOR_W => (-1.0, 0.0),
        _ => (0.0, 1.0),
    }
}

/// 伺服器權威計算室內推門出街後的精準 5m 門外落腳點（支援 34 鎮商鋪、711 民宅與北燈塔／南烽火台東西雙門）。
pub fn compute_outdoor_doorstep_xy(
    doc: &WorldStaticDoc,
    from_indoor_node: &str,
    to_outdoor_node: &str,
    exit_door_dir: Option<&str>,
    prev_outdoor_xy: Option<[f32; 2]>,
) -> [f32; 2] {
    let world = compiled_town_5m_world();
    let registry = compiled_door_registry(doc);
    if let Some(door) = registry.door_for_node(from_indoor_node) {
        let chosen_side = exit_door_dir
            .and_then(dir_code_from_str)
            .filter(|&d| Some(d) == door.side2 || d == door.side)
            .unwrap_or(door.side);
        let (dvx, dvy) = dir_vec_5m(chosen_side);
        let offset = if door.side2.is_some() { 0.85 } else { 0.72 };
        let raw_x = f64::from(door.tx) + 0.5 + dvx * offset;
        let raw_y = f64::from(door.ty) + 0.5 + dvy * offset;
        let safe = if can_stand_at_5m(world, raw_x, raw_y) {
            [raw_x, raw_y]
        } else {
            find_nearest_walkable_5m_within(world, raw_x, raw_y, 3).unwrap_or([raw_x, raw_y])
        };
        return [safe[0] as f32, safe[1] as f32];
    }

    let anchor = resolve_node_anchor_5m(world, doc, to_outdoor_node);
    if let Some([px, py]) = prev_outdoor_xy
        && (f64::from(px) - anchor[0]).hypot(f64::from(py) - anchor[1]) <= 36.0
        && can_stand_at_5m(world, f64::from(px), f64::from(py))
    {
        return [px, py];
    }
    [anchor[0] as f32, anchor[1] as f32]
}

fn complete_indoor_door_transition(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    from_node_id: &str,
    target_node_id: &str,
    exit_door_dir: Option<&str>,
) -> Result<(String, bool), String> {
    let prev_5m = delta.actors.get(aid).and_then(|a| a.world_5m_xy);
    let msg = apply_move_step(doc, delta, clock, aid, target_node_id, 0)?;
    let moved_node = delta
        .actors
        .get(aid)
        .is_some_and(|a| a.node_id != from_node_id);
    if !moved_node {
        if let Some(a) = delta.actors.get_mut(aid) {
            a.indoor_1m.path.clear();
            a.indoor_1m.pending_door = None;
        }
        return Ok((msg, false));
    }
    let dst_is_indoor = doc
        .nodes
        .get(target_node_id)
        .is_some_and(|n| n.indoor || n.dungeon);

    if let Some(a) = delta.actors.get_mut(aid) {
        a.indoor_1m.node_id = None;
        a.indoor_1m.xy = None;
        a.indoor_1m.path.clear();
        a.indoor_1m.pending_door = None;
        a.indoor_1m.run = false;
        a.indoor_1m.enter_side = None;
        if !dst_is_indoor {
            let doorstep = compute_outdoor_doorstep_xy(
                doc,
                from_node_id,
                target_node_id,
                exit_door_dir,
                prev_5m,
            );
            a.world_5m_xy = Some(doorstep);
            a.walk_5m_path.clear();
            a.walk_5m_pending_door = None;
            a.walk_5m_run = false;
        }
        a.mark_mutated();
    }
    Ok((msg, true))
}

fn select_indoor_door<'a>(
    g: &'a IndoorRoomLayout,
    target_node: &str,
    door_dir: &str,
) -> Option<&'a IndoorDoorSpec> {
    let dir_trim = door_dir.trim();
    if !dir_trim.is_empty()
        && let Some(d) = g
            .doors
            .iter()
            .find(|d| d.to == target_node && d.dir.eq_ignore_ascii_case(dir_trim))
    {
        return Some(d);
    }
    g.doors.iter().find(|d| d.to == target_node)
}

#[derive(Debug, Clone, Copy)]
pub struct Move1mIntentInput<'a> {
    pub mode: &'a str,
    pub target_node: &'a str,
    pub door_dir: &'a str,
    pub gx: Option<f32>,
    pub gy: Option<f32>,
    pub run: bool,
    pub now_ms: u64,
}

/// 統一 1m 室內遙控入口（`intent_1m` / `vel_1m` / `step_1m` / `stop_1m` / `door_1m`）。
pub fn dispatch_actor_1m_intent(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    input: Move1mIntentInput<'_>,
) -> Result<Walk1mStatePayload, String> {
    let Move1mIntentInput {
        mode,
        target_node,
        door_dir,
        gx,
        gy,
        run,
        now_ms,
    } = input;
    let (node_id, enter_side) = {
        let a = delta
            .actors
            .get(aid)
            .ok_or_else(|| "請先向港務官核對通行身分。".to_string())?;
        if !a.setup_done {
            return Err("請先在港務登岸木冊留下你的名號與來歷。".to_string());
        }
        if a.active_skirmish.is_some() {
            return Err("眼前正與敵手短兵對峙，無法隨意移動！".to_string());
        }
        (a.node_id.clone(), a.indoor_1m.enter_side.clone())
    };

    let node = doc
        .nodes
        .get(&node_id)
        .ok_or_else(|| "找不到目前室內場景。".to_string())?;
    if !node.indoor && !node.dungeon {
        return Err("你目前位於戶外，請使用戶外步履。".to_string());
    }

    let layout = build_indoor_room_layout(
        doc,
        node,
        delta.actors.get(aid),
        enter_side.as_deref(),
    );
    let bodies: Vec<[f32; 2]> = resolve_indoor_room_positions(&layout, delta, aid)
        .into_iter()
        .map(|(_, pos)| pos)
        .collect();

    if mode == "door_1m" {
        let door = select_indoor_door(&layout, target_node, door_dir)
            .cloned()
            .ok_or_else(|| "屋內找不到對應的門戶或樓梯。".to_string())?;
        let [cur_x, cur_y] = {
            let a = delta
                .actors
                .get_mut(aid)
                .ok_or_else(|| "找不到角色資料。".to_string())?;
            a.last_active_unix = clock.real_unix;
            ensure_actor_indoor_xy_mut(&layout, a)
        };
        let [dcx, dcy] = door_center(&door);
        let dist = (cur_x - dcx).hypot(cur_y - dcy);
        if dist <= INDOOR_DOOR_DOCK_RANGE_M && has_indoor_sight_line_to_door(&layout, cur_x, cur_y, &door)
        {
            let (msg, transitioned) = complete_indoor_door_transition(
                doc,
                delta,
                clock,
                aid,
                &node_id,
                &door.to,
                Some(door.dir.as_str()),
            )?;
            return Ok(Walk1mStatePayload {
                x: cur_x,
                y: cur_y,
                angle: 0.0,
                moving: false,
                run: false,
                blocked: !transitioned,
                goal: None,
                path_len: 0,
                transitioned,
                active_door: if transitioned { None } else { detect_active_indoor_door(&layout, cur_x, cur_y) },
                visible_actors: None,
                msg,
            });
        }
        let [apx, apy] = door_approach_tile_1m(&layout, &door, cur_x, cur_y);
        let path = find_indoor_path_astar(&layout, cur_x, cur_y, apx, apy);
        let a = delta
            .actors
            .get_mut(aid)
            .ok_or_else(|| "找不到角色資料。".to_string())?;
        a.indoor_1m.path = path.into_iter().collect();
        a.indoor_1m.run = run;
        a.indoor_1m.last_tick_ms = now_ms;
        a.indoor_1m.pending_door = Some((door.to.clone(), Some(door.dir.clone())));
        let goal = a.indoor_1m.path.back().copied();
        let path_len = a.indoor_1m.path.len();
        let angle = a.indoor_1m.angle;
        let viewer_snap = delta.actors.get(aid).cloned();
        let visible = viewer_snap
            .as_ref()
            .map(|v| build_visible_1m_actors(&layout, delta, v));
        return Ok(Walk1mStatePayload {
            x: cur_x,
            y: cur_y,
            angle,
            moving: path_len > 0,
            run,
            blocked: path_len == 0,
            goal,
            path_len,
            transitioned: false,
            active_door: detect_active_indoor_door(&layout, cur_x, cur_y),
            visible_actors: visible,
            msg: if path_len > 0 {
                format!("邁步走向【{}】。", door.label)
            } else {
                "前方受家具或隔牆阻擋，無法靠近該扇門戶。".to_string()
            },
        });
    }

    let mut blocked = false;
    let mut msg = String::new();
    let (cur_x, cur_y, angle, moving, goal, path_len, reached_pending) = {
        let a = delta
            .actors
            .get_mut(aid)
            .ok_or_else(|| "找不到角色資料。".to_string())?;
        a.last_active_unix = clock.real_unix;
        if now_ms > a.last_step_unix_ms {
            a.last_step_unix_ms = now_ms;
        }
        let [mut x, mut y] = ensure_actor_indoor_xy_mut(&layout, a);
        let dt = if a.indoor_1m.last_tick_ms > 0 {
            if now_ms > a.indoor_1m.last_tick_ms {
                ((now_ms - a.indoor_1m.last_tick_ms) as f32 / 1000.0).min(0.25)
            } else {
                0.0
            }
        } else {
            0.125
        };

        match mode {
            "stop_1m" => {
                a.indoor_1m.path.clear();
                a.indoor_1m.pending_door = None;
                a.indoor_1m.run = false;
                a.indoor_1m.last_tick_ms = now_ms;
            }
            "intent_1m" => {
                let tx = gx.ok_or_else(|| "缺少室內目標 X 座標。".to_string())?;
                let ty = gy.ok_or_else(|| "缺少室內目標 Y 座標。".to_string())?;
                if !tx.is_finite() || !ty.is_finite() {
                    return Err("無效的室內目標座標。".to_string());
                }
                let path = find_indoor_path_astar(&layout, x, y, tx, ty);
                a.indoor_1m.pending_door = None;
                a.indoor_1m.path = path.into_iter().collect();
                a.indoor_1m.run = run;
                a.indoor_1m.last_tick_ms = now_ms;
                if a.indoor_1m.path.is_empty() {
                    blocked = true;
                }
            }
            "vel_1m" => {
                let dx = gx.unwrap_or(0.0);
                let dy = gy.unwrap_or(0.0);
                let len = dx.hypot(dy);
                a.indoor_1m.path.clear();
                a.indoor_1m.pending_door = None;
                a.indoor_1m.run = run;
                a.indoor_1m.last_tick_ms = now_ms;
                if len > 1e-4 && dx.is_finite() && dy.is_finite() {
                    let ux = dx / len;
                    let uy = dy / len;
                    a.indoor_1m.angle = uy.atan2(ux);
                    let spd = if run { INDOOR_RUN_MPS } else { INDOOR_WALK_MPS };
                    let total_d = spd * dt;
                    let sub_n = (total_d / INDOOR_SUBSTEP_M).ceil().max(1.0) as usize;
                    let sub_d = total_d / (sub_n as f32);
                    let mut any_moved = false;
                    for _ in 0..sub_n {
                        let nx = x + ux * sub_d;
                        let ny = y + uy * sub_d;
                        let mut sub_moved = false;
                        if (nx - x).abs() > 1e-5
                            && can_stand_at_1m(&layout, nx, y)
                            && !is_blocked_by_indoor_bodies(x, y, nx, y, &bodies)
                        {
                            x = nx;
                            sub_moved = true;
                        }
                        if (ny - y).abs() > 1e-5
                            && can_stand_at_1m(&layout, x, ny)
                            && !is_blocked_by_indoor_bodies(x, y, x, ny, &bodies)
                        {
                            y = ny;
                            sub_moved = true;
                        }
                        if sub_moved {
                            any_moved = true;
                        } else {
                            break;
                        }
                    }
                    blocked = !any_moved;
                }
                a.indoor_1m.xy = Some([x, y]);
            }
            "step_1m" => {
                a.indoor_1m.last_tick_ms = now_ms;
                let spd = if a.indoor_1m.run || run {
                    INDOOR_RUN_MPS
                } else {
                    INDOOR_WALK_MPS
                };
                let mut remain = spd * dt;
                while remain > 0.0
                    && let Some(&wp) = a.indoor_1m.path.front()
                {
                    let dx = wp[0] - x;
                    let dy = wp[1] - y;
                    let dist = dx.hypot(dy);
                    if dist > 1e-4 {
                        a.indoor_1m.angle = dy.atan2(dx);
                    }
                    if dist <= 0.06 {
                        a.indoor_1m.path.pop_front();
                        continue;
                    }
                    let step_d = remain.min(dist).min(INDOOR_SUBSTEP_M);
                    let nx = x + (dx / dist) * step_d;
                    let ny = y + (dy / dist) * step_d;
                    let mut moved_sub = false;
                    if can_stand_at_1m(&layout, nx, ny)
                        && !is_blocked_by_indoor_bodies(x, y, nx, ny, &bodies)
                    {
                        x = nx;
                        y = ny;
                        moved_sub = true;
                    } else if (nx - x).abs() > 1e-5
                        && can_stand_at_1m(&layout, nx, y)
                        && !is_blocked_by_indoor_bodies(x, y, nx, y, &bodies)
                    {
                        x = nx;
                        moved_sub = true;
                    } else if (ny - y).abs() > 1e-5
                        && can_stand_at_1m(&layout, x, ny)
                        && !is_blocked_by_indoor_bodies(x, y, x, ny, &bodies)
                    {
                        y = ny;
                        moved_sub = true;
                    }
                    if !moved_sub {
                        blocked = true;
                        a.indoor_1m.path.clear();
                        break;
                    }
                    remain = (remain - step_d).max(0.0);
                    if (wp[0] - x).hypot(wp[1] - y) <= 0.08 {
                        a.indoor_1m.path.pop_front();
                    }
                }
                a.indoor_1m.xy = Some([x, y]);
            }
            _ => return Err("不支援的室內移動模式。".to_string()),
        }

        let mut reached = None;
        if let Some((ref dst, ref ddir)) = a.indoor_1m.pending_door {
            if let Some(door) = select_indoor_door(&layout, dst, ddir.as_deref().unwrap_or("")) {
                let [dcx, dcy] = door_center(door);
                let dist = (x - dcx).hypot(y - dcy);
                if (dist <= INDOOR_DOOR_DOCK_RANGE_M || a.indoor_1m.path.is_empty())
                    && dist <= 1.65
                    && has_indoor_sight_line_to_door(&layout, x, y, door)
                {
                    reached = Some((door.to.clone(), Some(door.dir.clone())));
                } else if a.indoor_1m.path.is_empty() {
                    a.indoor_1m.pending_door = None;
                }
            } else {
                a.indoor_1m.pending_door = None;
            }
        }
        let goal = a.indoor_1m.path.back().copied();
        let path_len = a.indoor_1m.path.len();
        (
            x,
            y,
            a.indoor_1m.angle,
            path_len > 0 || (mode == "vel_1m" && !blocked),
            goal,
            path_len,
            reached,
        )
    };

    if let Some((dst, ddir)) = reached_pending {
        match complete_indoor_door_transition(
            doc,
            delta,
            clock,
            aid,
            &node_id,
            &dst,
            ddir.as_deref(),
        ) {
            Ok((enter_msg, transitioned)) => {
                return Ok(Walk1mStatePayload {
                    x: cur_x,
                    y: cur_y,
                    angle,
                    moving: false,
                    run: false,
                    blocked: !transitioned,
                    goal: None,
                    path_len: 0,
                    transitioned,
                    active_door: if transitioned { None } else { detect_active_indoor_door(&layout, cur_x, cur_y) },
                    visible_actors: None,
                    msg: enter_msg,
                });
            }
            Err(deny_msg) => {
                if let Some(a) = delta.actors.get_mut(aid) {
                    a.indoor_1m.pending_door = None;
                    a.indoor_1m.path.clear();
                }
                msg = deny_msg;
                blocked = true;
            }
        }
    }

    let active_door = detect_active_indoor_door(&layout, cur_x, cur_y);
    let visible_actors = delta
        .actors
        .get(aid)
        .map(|v| build_visible_1m_actors(&layout, delta, v));

    Ok(Walk1mStatePayload {
        x: cur_x,
        y: cur_y,
        angle,
        moving,
        run,
        blocked,
        goal,
        path_len,
        transitioned: false,
        active_door,
        visible_actors,
        msg,
    })
}

impl IslandEngine {
    /// 處理玩家 1m 室內遙控指令（`intent_1m` / `vel_1m` / `step_1m` / `stop_1m` / `door_1m`）：
    /// - 室內步行維持 `< 0.1ms` 記憶體快路徑（零 PG 鎖競爭）；
    /// - 一旦過門（出街或上下樓切房），立即透過 `mutate_commit_before_publish` 落盤 PG 並回傳完整新視角！
    pub fn move_player_1m_intent(
        &self,
        pid: &str,
        input: Move1mIntentInput<'_>,
    ) -> (Result<Walk1mStatePayload, String>, Option<Value>) {
        self.ensure_player(pid, pid);
        let clock = current_solar_clock();
        let _ = super::live_tide::touch_client_lease(pid, clock.real_unix, false);

        let needs_commit = input.mode == "door_1m"
            || self
                .delta
                .read()
                .ok()
                .and_then(|g| g.actor_by_controller(pid).map(|a| a.indoor_1m.pending_door.is_some()))
                .unwrap_or(false);
        let res = if needs_commit {
            self.mutate_commit_before_publish(|doc, working| {
                let aid = working
                    .resolve_controller(pid)
                    .ok_or_else(|| "請先向港務官核對通行身分。".to_string())?;
                dispatch_actor_1m_intent(doc, working, &clock, &aid, input)
            })
        } else {
            let Ok(mut guard) = self.delta.write() else {
                return (Err("屋內腳步暫時受阻，請稍候再試。".to_string()), None);
            };
            let Some(aid) = guard.resolve_controller(pid) else {
                return (Err("請先向港務官核對通行身分。".to_string()), None);
            };
            dispatch_actor_1m_intent(&self.doc, &mut guard, &clock, &aid, input)
        };
        match res {
            Ok(st) if st.transitioned => {
                let view = self.build_player_view(pid, pid);
                (Ok(st), Some(view))
            }
            Ok(st) => (Ok(st), None),
            Err(e) => (Err(e), None),
        }
    }
}

/// 產生室內可見人物與物體列表的輔助查詢（保留供外部除錯或整合測試檢查）。
pub fn debug_indoor_summary(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
) -> Value {
    let Some(pl) = build_indoor_1m_view_payload(doc, delta, viewer, &[]) else {
        return json!({ "indoor": false });
    };
    json!({
        "indoor": true,
        "archetype": pl.archetype,
        "w": pl.w,
        "h": pl.h,
        "doors": pl.doors.len(),
        "props": pl.props.len(),
        "visible_actors": pl.visible_actors.len(),
    })
}
