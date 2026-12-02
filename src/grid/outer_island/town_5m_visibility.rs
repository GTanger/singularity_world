//! 銀鷗島 5m×5m 伺服器權威視線裁剪（56m＋建築／石牆 LOS）與活躍玩家氣泡 NPC 統一物理推進：
//! - 56m 視距與建築／城牆 LOS 嚴格在後端封包序列化前執行，玩家看不見的對象絕不出現在網路封包內；
//! - 活躍玩家氣泡內之戶外 NPC 與玩家共用同一套 `UnifiedMindBody` 欄位、`plan_walk_5m_path`、`advance_along_walk_5m_path_with_bodies`（含人物實體碰撞）與 `complete_actor_door_entry` 進門對接原語。

use serde::Serialize;

use super::clock_and_lang::SolarClockSnapshot;
use super::movement::settlement_slug_for_node;
use super::town_5m_collision::{
    TILE_M, can_stand_at_5m, find_nearest_walkable_5m_within, sample_5m_tile,
};
pub use super::town_5m_doors::{
    DOOR_DOCK_RANGE_TILES, DoorSignalPayload, Town5mDoorRegistry, compiled_door_registry,
    complete_actor_door_entry, dock_actor_with_door, door_approach_xy,
    maybe_complete_pending_door_after_step,
};
use super::town_5m_walk::{
    MIN_ACTOR_SEP_TILES, advance_along_walk_5m_path_with_bodies, plan_walk_5m_path,
    resolve_node_anchor_5m,
};
use super::town_5m_world::{BLD_NONE, CompiledTown5mWorld, OV_WALL};
use super::types::{IslandWorldDelta, UnifiedMindBody, WorldStaticDoc};

/// 32.5m 內清晰可見；32.5m..56m 平滑淡入淡出；超過 56m（11.2 格）嚴格不進網路封包。
pub const NPC_SIGHT_INNER_TILES: f64 = 6.5;
pub const NPC_SIGHT_OUTER_TILES: f64 = 11.2;
/// 活躍線上玩家周圍 110m（22 格）內之戶外 NPC 啟用 5m 連續物理推進；遠方居民零 5m CPU 消耗。
pub const ACTIVE_BUBBLE_RADIUS_TILES: f64 = 22.0;
pub const PLAYER_ACTIVE_WINDOW_SECS: i64 = 120;
const MAX_ACTIVE_BUBBLE_NPCS_PER_PLAYER: usize = 48;
const MAX_VISIBLE_5M_ACTORS: usize = 24;

#[derive(Debug, Clone, Serialize)]
pub struct VisibleActor5mPayload {
    pub id: String,
    pub actor_id: String,
    pub name: String,
    pub glyph: String,
    pub role: String,
    pub race: String,
    pub color: String,
    pub node_id: String,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
    pub is_player: bool,
    pub dist_m: f32,
    pub sight_alpha: f32,
}

/// 伺服器端 56m 視距與建築／石牆遮蔽線（LOS）檢查：視線受建築或石牆阻斷即回傳 `false`。
pub fn has_5m_sight_line(world: &CompiledTown5mWorld, ax: f64, ay: f64, bx: f64, by: f64) -> bool {
    let dx = bx - ax;
    let dy = by - ay;
    let dist = dx.hypot(dy);
    if dist > NPC_SIGHT_OUTER_TILES {
        return false;
    }
    if dist <= 0.45 {
        return true;
    }
    let steps = ((dist / 0.35).ceil() as usize).clamp(2, 36);
    let a_tx = ax.floor() as i32;
    let a_ty = ay.floor() as i32;
    let b_tx = bx.floor() as i32;
    let b_ty = by.floor() as i32;
    let mut prev_tx = a_tx;
    let mut prev_ty = a_ty;

    for i in 1..steps {
        let f = (i as f64) / (steps as f64);
        let tx = (ax + dx * f).floor() as i32;
        let ty = (ay + dy * f).floor() as i32;
        if tx == prev_tx && ty == prev_ty {
            continue;
        }
        if (tx == a_tx && ty == a_ty) || (tx == b_tx && ty == b_ty) {
            continue;
        }
        prev_tx = tx;
        prev_ty = ty;
        let tile = sample_5m_tile(world, tx, ty);
        if tile.bld != BLD_NONE || (tile.ov & OV_WALL) != 0 {
            return false;
        }
    }
    true
}

/// 伺服器端計算 5m 視距透明度（`0.0` 代表嚴格不可見，應於封包層直接剔除）。
pub fn compute_5m_sight_alpha(
    world: &CompiledTown5mWorld,
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
) -> f32 {
    let dist = (bx - ax).hypot(by - ay);
    if dist > NPC_SIGHT_OUTER_TILES {
        return 0.0;
    }
    if !has_5m_sight_line(world, ax, ay, bx, by) {
        return 0.0;
    }
    if dist <= NPC_SIGHT_INNER_TILES {
        return 1.0;
    }
    let t = (dist - NPC_SIGHT_INNER_TILES) / (NPC_SIGHT_OUTER_TILES - NPC_SIGHT_INNER_TILES);
    let smooth = 1.0 - (t * t * (3.0 - 2.0 * t));
    smooth.clamp(0.0, 1.0) as f32
}

/// 收集指定 5m 座標周圍 `radius_tiles` 內其他所有存活戶外人物（含玩家與 NPC，無論是否已落盤 `world_5m_xy`）的真實實體位置，
/// 與 `build_visible_5m_actors` 100% 同步座標，徹底根治未進氣泡 NPC 可穿身之幽靈碰撞缺陷。
pub fn collect_nearby_outdoor_bodies(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    exclude_actor_id: &str,
    cx: f64,
    cy: f64,
    radius_tiles: f64,
) -> Vec<[f64; 2]> {
    let r2 = radius_tiles * radius_tiles;
    let exclude_slug = delta
        .actors
        .get(exclude_actor_id)
        .and_then(|a| doc.nodes.get(&a.node_id))
        .and_then(|n| settlement_slug_for_node(doc, n));
    let mut out = Vec::new();
    for a in delta.actors.values() {
        if a.actor_id == exclude_actor_id || !a.alive || !a.setup_done || a.active_transit.is_some()
        {
            continue;
        }
        let Some(o_node) = doc.nodes.get(&a.node_id) else {
            continue;
        };
        if o_node.indoor || o_node.dungeon {
            continue;
        }
        let [fx, fy] = if let Some([ax, ay]) = a.world_5m_xy {
            [f64::from(ax), f64::from(ay)]
        } else {
            if let (Some(es), Some(os)) = (
                exclude_slug.as_deref(),
                settlement_slug_for_node(doc, o_node).as_deref(),
            ) && os != es
            {
                continue;
            }
            deterministic_street_spot(world, doc, a, &[])
        };
        let d2 = (fx - cx).powi(2) + (fy - cy).powi(2);
        if d2 <= r2 {
            out.push([fx, fy]);
        }
    }
    out
}

/// 判斷發話者與目標人物是否處於合法當面交談距離（室內嚴守同室且無隔牆，室外支援同節點或連續 5m 街區 <= 22.5m 且視線無遮蔽）。
pub fn is_actor_in_talk_reach(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    speaker: &UnifiedMindBody,
    target: &UnifiedMindBody,
) -> bool {
    if !speaker.alive
        || !speaker.setup_done
        || !target.alive
        || !target.setup_done
        || target.active_transit.is_some()
    {
        return false;
    }
    let (Some(sp_node), Some(t_node)) =
        (doc.nodes.get(&speaker.node_id), doc.nodes.get(&target.node_id))
    else {
        return false;
    };
    let same_node = target.node_id == speaker.node_id
        && delta
            .node_occupants
            .get(&speaker.node_id)
            .is_some_and(|occ| occ.contains(&target.actor_id));
    if sp_node.indoor || sp_node.dungeon || t_node.indoor || t_node.dungeon {
        return same_node
            && super::indoor_1m_runtime::is_actor_visible_to_viewer_1m(
                doc,
                delta,
                speaker,
                &target.actor_id,
            );
    }
    if same_node {
        return true;
    }
    let [sx, sy] = speaker
        .world_5m_xy
        .map(|[x, y]| [f64::from(x), f64::from(y)])
        .unwrap_or_else(|| resolve_node_anchor_5m(world, doc, &speaker.node_id));
    let [tx, ty] = target
        .world_5m_xy
        .map(|[x, y]| [f64::from(x), f64::from(y)])
        .unwrap_or_else(|| deterministic_street_spot(world, doc, target, &[]));
    (tx - sx).hypot(ty - sy) <= 4.5 && has_5m_sight_line(world, sx, sy, tx, ty)
}

fn actor_seed(actor_id: &str) -> u64 {
    let mut h: u64 = 14_695_981_039_346_656_037;
    for b in actor_id.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(1_099_511_628_211);
    }
    h
}

fn pick_resident_tunic_color(role: &str, race: &str, seed: u64) -> &'static str {
    if role.contains('船')
        || role.contains('漁')
        || role.contains('網')
        || role.contains("水手")
        || role.contains('鹽')
        || role.contains('帆')
    {
        return "#2c5b82";
    }
    if role.contains("苦力")
        || role.contains('鍛')
        || role.contains('鐵')
        || role.contains('匠')
        || role.contains('煤')
        || role.contains('木')
    {
        return "#8a4c28";
    }
    if role.contains('商')
        || role.contains("記籌")
        || role.contains('攤')
        || role.contains('販')
        || role.contains("掌櫃")
    {
        return "#9c6c22";
    }
    if role.contains('衛') || role.contains('兵') || role.contains('哨') || role.contains('守') {
        return "#5a3d4e";
    }
    if role.contains('藥') || role.contains('草') || role.contains('醫') || role.contains('農') {
        return "#3d6b43";
    }
    if race == "精靈" {
        return "#366b62";
    }
    if race == "獸人" {
        return "#6b4738";
    }
    const PALETTE: &[&str] = &["#6a4a3a", "#3f5f6d", "#6d5b3e", "#4e6146", "#73464b"];
    PALETTE[(seed as usize) % PALETTE.len()]
}

fn actor_display_glyph(shown_name: &str) -> String {
    let trimmed = shown_name.trim();
    let src = trimmed.strip_prefix("陌生的").unwrap_or(trimmed);
    src.chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "人".to_string())
}

fn format_viewer_actor_name(
    viewer: &UnifiedMindBody,
    other: &UnifiedMindBody,
    viewer_node: &super::types::SpatialNodeDef,
) -> String {
    let known = viewer.is_acquainted_with(&other.actor_id)
        || other.is_acquainted_with(&viewer.actor_id);
    if other.controller_id.is_some() {
        return if known {
            other.display_name.clone()
        } else {
            "外來旅人".to_string()
        };
    }
    let at_public_post = (other.work_node == viewer_node.id
        || (viewer_node.kind == "shop" && other.home_node == viewer_node.id))
        && matches!(viewer_node.kind.as_str(), "shop" | "dock" | "gate");
    if known || at_public_post {
        other.display_name.clone()
    } else {
        format!("陌生的{}", other.role)
    }
}

/// 推算戶外角色（未曾初始化 `world_5m_xy` 時）在街面上的確定性不重疊初始座標。
fn deterministic_street_spot(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    a: &UnifiedMindBody,
    occupied: &[[f64; 2]],
) -> [f64; 2] {
    if let Some([x, y]) = a.world_5m_xy {
        let fx = f64::from(x);
        let fy = f64::from(y);
        if can_stand_at_5m(world, fx, fy) {
            return [fx, fy];
        }
    }
    let anchor = resolve_node_anchor_5m(world, doc, &a.node_id);
    let seed = actor_seed(&a.actor_id);
    let min_sep2 = (MIN_ACTOR_SEP_TILES * 1.15).powi(2);
    for attempt in 0..16u64 {
        let ang = (((seed.wrapping_mul(37).wrapping_add(attempt * 53)) % 360) as f64).to_radians();
        let rad = 0.45 + ((seed.wrapping_add(attempt * 19) % 24) as f64) * 0.14;
        let cx = anchor[0] + ang.cos() * rad;
        let cy = anchor[1] + ang.sin() * rad;
        if !can_stand_at_5m(world, cx, cy) || !has_5m_sight_line(world, anchor[0], anchor[1], cx, cy) {
            continue;
        }
        let overlaps = occupied
            .iter()
            .any(|&[ox, oy]| (cx - ox).powi(2) + (cy - oy).powi(2) < min_sep2);
        if !overlaps {
            return [cx, cy];
        }
    }
    anchor
}

/// 取得某戶外觀察者在 56m 視距與建築／城牆 LOS 內**真正看得見**的所有戶外人物清單。
/// 嚴格不變量：
/// - 室內／地城觀察者永遠回傳空陣列 `[]`；
/// - 距離 > 56m 或視線被建築／石牆遮擋者，絕對不出現在回傳清單與網路封包中！
pub fn build_visible_5m_actors(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
) -> Vec<VisibleActor5mPayload> {
    let Some(v_node) = doc.nodes.get(&viewer.node_id) else {
        return Vec::new();
    };
    if v_node.indoor || v_node.dungeon {
        return Vec::new();
    }
    let [vx, vy] = viewer
        .world_5m_xy
        .map(|[x, y]| [f64::from(x), f64::from(y)])
        .unwrap_or_else(|| resolve_node_anchor_5m(world, doc, &viewer.node_id));
    let v_slug = settlement_slug_for_node(doc, v_node);

    let mut ranked: Vec<(f64, VisibleActor5mPayload)> = Vec::new();
    for other in delta.actors.values() {
        if other.actor_id == viewer.actor_id
            || !other.alive
            || !other.setup_done
            || other.active_transit.is_some()
        {
            continue;
        }
        let Some(o_node) = doc.nodes.get(&other.node_id) else {
            continue;
        };
        if o_node.indoor || o_node.dungeon {
            continue;
        }
        if let (Some(vs), Some(os)) = (
            v_slug.as_deref(),
            settlement_slug_for_node(doc, o_node).as_deref(),
        ) && os != vs
        {
            continue;
        }
        let [ox, oy] = other
            .world_5m_xy
            .map(|[x, y]| [f64::from(x), f64::from(y)])
            .unwrap_or_else(|| deterministic_street_spot(world, doc, other, &[]));
        let dist_tiles = (ox - vx).hypot(oy - vy);
        if dist_tiles > NPC_SIGHT_OUTER_TILES {
            continue;
        }
        let sight_alpha = compute_5m_sight_alpha(world, vx, vy, ox, oy);
        if sight_alpha <= 0.001 {
            continue;
        }
        let shown_name = format_viewer_actor_name(viewer, other, v_node);
        let pub_token = other.public_actor_token();
        let seed = actor_seed(&other.actor_id);
        let color = pick_resident_tunic_color(&other.role, &other.race, seed).to_string();
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let moving = !other.walk_5m_path.is_empty()
            || (other.walk_5m_last_tick_ms > 0
                && now_ms.saturating_sub(other.walk_5m_last_tick_ms) <= 350);
        ranked.push((
            dist_tiles,
            VisibleActor5mPayload {
                id: pub_token.clone(),
                actor_id: if other.controller_id.is_some() {
                    pub_token
                } else {
                    other.actor_id.clone()
                },
                name: shown_name.clone(),
                glyph: actor_display_glyph(&shown_name),
                role: other.role.clone(),
                race: other.race.clone(),
                color,
                node_id: other.node_id.clone(),
                x: ox as f32,
                y: oy as f32,
                angle: other.walk_5m_angle,
                moving,
                is_player: other.controller_id.is_some(),
                dist_m: (dist_tiles * TILE_M) as f32,
                sight_alpha,
            },
        ));
    }

    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
    ranked
        .into_iter()
        .take(MAX_VISIBLE_5M_ACTORS)
        .map(|(_, v)| v)
        .collect()
}

/// 檢查指定戶外角色是否對觀察者可見（供 `views.rs` 的 `scene.npcs` 與 `town_outdoor_npcs` 共用同一把視線鎖）。
pub fn is_actor_visible_to_viewer_5m(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    viewer: &UnifiedMindBody,
    other: &UnifiedMindBody,
) -> bool {
    let Some(v_node) = doc.nodes.get(&viewer.node_id) else {
        return false;
    };
    let Some(o_node) = doc.nodes.get(&other.node_id) else {
        return false;
    };
    if v_node.indoor || v_node.dungeon {
        return other.node_id == viewer.node_id;
    }
    if o_node.indoor || o_node.dungeon {
        return false;
    }
    let [vx, vy] = viewer
        .world_5m_xy
        .map(|[x, y]| [f64::from(x), f64::from(y)])
        .unwrap_or_else(|| resolve_node_anchor_5m(world, doc, &viewer.node_id));
    let [ox, oy] = other
        .world_5m_xy
        .map(|[x, y]| [f64::from(x), f64::from(y)])
        .unwrap_or_else(|| deterministic_street_spot(world, doc, other, &[]));
    has_5m_sight_line(world, vx, vy, ox, oy)
}

fn pick_npc_stroll_target(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    a: &UnifiedMindBody,
    cur_x: f64,
    cur_y: f64,
    now_ms: u64,
) -> Option<[f64; 2]> {
    let seed = actor_seed(&a.actor_id).wrapping_add(now_ms / 2_900);
    let anchor = resolve_node_anchor_5m(world, doc, &a.node_id);

    let pref_nodes = [a.work_node.as_str(), a.home_node.as_str()];
    if seed % 3 == 0 {
        let candidate_nid = pref_nodes[((seed / 3) as usize) % pref_nodes.len()];
        if let Some(nd) = doc.nodes.get(candidate_nid) {
            let street_nid = if nd.indoor {
                nd.exits
                    .iter()
                    .find(|e| doc.nodes.get(&e.to).is_some_and(|s| !s.indoor && !s.dungeon))
                    .map(|e| e.to.as_str())
            } else if !nd.dungeon {
                Some(nd.id.as_str())
            } else {
                None
            };
            if let Some(sid) = street_nid {
                let target = resolve_node_anchor_5m(world, doc, sid);
                let d = (target[0] - cur_x).hypot(target[1] - cur_y);
                if (1.5..=14.0).contains(&d) && can_stand_at_5m(world, target[0], target[1]) {
                    return Some(target);
                }
            }
        }
    }

    for attempt in 0..8u64 {
        let ang = (((seed.wrapping_mul(41).wrapping_add(attempt * 67)) % 360) as f64).to_radians();
        let rad = 2.0 + ((seed.wrapping_add(attempt * 29) % 50) as f64) * 0.1;
        let gx = anchor[0] + ang.cos() * rad;
        let gy = anchor[1] + ang.sin() * rad;
        if let Some([wx, wy]) = find_nearest_walkable_5m_within(world, gx, gy, 2)
            && (wx - cur_x).hypot(wy - cur_y) >= 1.2
        {
            return Some([wx, wy]);
        }
    }
    None
}

/// 活躍線上玩家氣泡 5m NPC 物理推進（5 Hz / 每 200ms 執行，零 PG 停頓、無活躍戶外玩家時 0 CPU）：
/// - NPC 與玩家共用同一套 `plan_walk_5m_path`、`advance_along_walk_5m_path_with_bodies`（含人物實體碰撞）與 `complete_actor_door_entry`！
pub fn tick_active_5m_bubble(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    now_ms: u64,
) -> usize {
    let mut viewers: Vec<(String, Option<String>, [f64; 2])> = Vec::new();
    for a in delta.actors.values() {
        if a.controller_id.is_none()
            || !a.alive
            || !a.setup_done
            || a.active_transit.is_some()
            || clock.real_unix.saturating_sub(a.last_active_unix) > PLAYER_ACTIVE_WINDOW_SECS
        {
            continue;
        }
        let Some(nd) = doc.nodes.get(&a.node_id) else {
            continue;
        };
        if nd.indoor || nd.dungeon {
            continue;
        }
        let xy = a
            .world_5m_xy
            .map(|[x, y]| [f64::from(x), f64::from(y)])
            .unwrap_or_else(|| resolve_node_anchor_5m(world, doc, &a.node_id));
        viewers.push((a.actor_id.clone(), settlement_slug_for_node(doc, nd), xy));
    }
    if viewers.is_empty() {
        return 0;
    }

    let mut bubble_candidates: Vec<(f64, String)> = Vec::new();
    let mut occupied_pts: Vec<[f64; 2]> = viewers.iter().map(|v| v.2).collect();

    for a in delta.actors.values() {
        if a.controller_id.is_some()
            || !a.alive
            || !a.setup_done
            || a.active_transit.is_some()
            || a.active_skirmish.is_some()
        {
            continue;
        }
        let Some(nd) = doc.nodes.get(&a.node_id) else {
            continue;
        };
        if nd.indoor || nd.dungeon {
            continue;
        }
        let o_slug = settlement_slug_for_node(doc, nd);
        let approx = a
            .world_5m_xy
            .map(|[x, y]| [f64::from(x), f64::from(y)])
            .unwrap_or_else(|| resolve_node_anchor_5m(world, doc, &a.node_id));
        let mut min_d = f64::INFINITY;
        for (_, v_slug, vxy) in &viewers {
            if v_slug.is_some() && *v_slug != o_slug {
                continue;
            }
            let d = (approx[0] - vxy[0]).hypot(approx[1] - vxy[1]);
            if d < min_d {
                min_d = d;
            }
        }
        if min_d <= ACTIVE_BUBBLE_RADIUS_TILES {
            bubble_candidates.push((min_d, a.actor_id.clone()));
            if let Some([x, y]) = a.world_5m_xy {
                occupied_pts.push([f64::from(x), f64::from(y)]);
            }
        }
    }
    bubble_candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let max_budget = (viewers.len() * MAX_ACTIVE_BUBBLE_NPCS_PER_PLAYER).min(96);
    bubble_candidates.truncate(max_budget);

    let registry = compiled_door_registry(doc);
    let mut stepped_count = 0usize;

    for (_, aid) in bubble_candidates {
        let cur = {
            let Some(a) = delta.actors.get_mut(&aid) else {
                continue;
            };
            if let Some([x, y]) = a.world_5m_xy
                && can_stand_at_5m(world, f64::from(x), f64::from(y))
            {
                [f64::from(x), f64::from(y)]
            } else {
                let spot = deterministic_street_spot(world, doc, a, &occupied_pts);
                a.world_5m_xy = Some([spot[0] as f32, spot[1] as f32]);
                occupied_pts.push(spot);
                spot
            }
        };

        let conversing = delta
            .actors
            .get(&aid)
            .is_some_and(|a| a.conversing_until_ms > now_ms);
        if conversing {
            if let Some(a) = delta.actors.get_mut(&aid) {
                a.walk_5m_path.clear();
                a.walk_5m_last_tick_ms = now_ms;
            }
            continue;
        }

        let pending_door_opt = delta
            .actors
            .get(&aid)
            .and_then(|a| a.walk_5m_pending_door.clone())
            .or_else(|| {
                let a = delta.actors.get(&aid)?;
                let next_nid = a.route_plan.front()?;
                let dst = doc.nodes.get(next_nid)?;
                if dst.indoor && !dst.dungeon && dst.kind != "inn_room" {
                    Some(next_nid.clone())
                } else {
                    None
                }
            });

        if let Some(ref door_nid) = pending_door_opt
            && let Some(door) = registry.door_for_node(door_nid)
        {
            let ([stand_x, stand_y], _) = door_approach_xy(door, cur[0], cur[1]);
            let dist_stand = (cur[0] - stand_x).hypot(cur[1] - stand_y);
            if dist_stand <= DOOR_DOCK_RANGE_TILES
                && has_5m_sight_line(world, cur[0], cur[1], stand_x, stand_y)
            {
                let _ = complete_actor_door_entry(doc, delta, clock, &aid, door_nid);
                stepped_count += 1;
                continue;
            }
            if let Some(a) = delta.actors.get_mut(&aid)
                && a.walk_5m_path.is_empty()
            {
                let path = plan_walk_5m_path(world, cur[0], cur[1], stand_x, stand_y);
                a.walk_5m_path = path
                    .into_iter()
                    .map(|[px, py]| [px as f32, py as f32])
                    .collect();
                a.walk_5m_pending_door = Some(door_nid.clone());
            }
        }

        let need_plan = delta.actors.get(&aid).is_some_and(|a| {
            a.walk_5m_path.is_empty() && now_ms >= a.walk_5m_pause_until_ms
        });
        if need_plan {
            let next_target = {
                let Some(a) = delta.actors.get(&aid) else {
                    continue;
                };
                if let Some(next_nid) = a.route_plan.front()
                    && let Some(dst) = doc.nodes.get(next_nid)
                    && !dst.indoor
                    && !dst.dungeon
                {
                    let anchor = resolve_node_anchor_5m(world, doc, next_nid);
                    if (anchor[0] - cur[0]).hypot(anchor[1] - cur[1]) <= 36.0 {
                        Some(anchor)
                    } else {
                        pick_npc_stroll_target(world, doc, a, cur[0], cur[1], now_ms)
                    }
                } else {
                    pick_npc_stroll_target(world, doc, a, cur[0], cur[1], now_ms)
                }
            };
            if let Some(a) = delta.actors.get_mut(&aid) {
                if let Some([gx, gy]) = next_target {
                    let path = plan_walk_5m_path(world, cur[0], cur[1], gx, gy);
                    if !path.is_empty() {
                        a.walk_5m_path = path
                            .into_iter()
                            .map(|[px, py]| [px as f32, py as f32])
                            .collect();
                    } else {
                        a.walk_5m_pause_until_ms = now_ms + 2_600 + (actor_seed(&aid) % 3_200);
                    }
                } else {
                    a.walk_5m_pause_until_ms = now_ms + 3_000 + (actor_seed(&aid) % 3_400);
                }
            }
        }

        let bodies = collect_nearby_outdoor_bodies(world, doc, delta, &aid, cur[0], cur[1], 4.0);
        let (still_moving, blocked, dt_s) = {
            let Some(a) = delta.actors.get_mut(&aid) else {
                continue;
            };
            if a.walk_5m_path.is_empty() {
                a.walk_5m_last_tick_ms = now_ms;
                continue;
            }
            let dt = if a.walk_5m_last_tick_ms > 0 && now_ms > a.walk_5m_last_tick_ms {
                ((now_ms - a.walk_5m_last_tick_ms) as f64 / 1000.0).clamp(0.05, 0.45)
            } else {
                0.20
            };
            let npc_speed = 0.96 + ((actor_seed(&aid) % 5) as f64) * 0.10;
            let (m, b) = advance_along_walk_5m_path_with_bodies(
                world,
                a,
                dt,
                now_ms,
                Some(npc_speed),
                &bodies,
            );
            (m, b, dt)
        };
        if dt_s > 0.0 {
            stepped_count += 1;
        }
        if !still_moving || blocked {
            if let Some(a) = delta.actors.get_mut(&aid) {
                a.walk_5m_pause_until_ms = now_ms + 2_400 + (actor_seed(&aid) % 4_200);
                if blocked {
                    a.walk_5m_pending_door = None;
                }
            }
        }
    }

    stepped_count
}

/// 供認證 WebSocket 插座（`/api/island/ws`）於單次讀鎖內採樣玩家 5m 狀態、門戶訊號與 56m+LOS 可見人物清單。
#[derive(Debug, Clone)]
pub struct Player5mWsSample {
    pub persist_seq: u64,
    pub actor_rev: u64,
    pub last_settled_bell: i64,
    pub node_id: String,
    pub setup_done: bool,
    pub indoor: bool,
    pub in_transit: bool,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
    pub walk_5m_run: bool,
    pub goal: Option<[f32; 2]>,
    pub active_door: Option<DoorSignalPayload>,
    pub visible_actors: Vec<VisibleActor5mPayload>,
}

pub fn sample_player_5m_ws_frame(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    pid: &str,
) -> Option<Player5mWsSample> {
    let viewer = delta.actor_by_controller(pid)?;
    let node = doc.nodes.get(&viewer.node_id);
    let indoor = node.is_some_and(|n| n.indoor || n.dungeon);
    let in_transit = viewer.active_transit.is_some();
    let [x, y] = viewer.world_5m_xy.unwrap_or_else(|| {
        let [ax, ay] = resolve_node_anchor_5m(world, doc, &viewer.node_id);
        [ax as f32, ay as f32]
    });
    let goal = viewer.walk_5m_path.back().copied();
    let moving = !indoor && !in_transit && !viewer.walk_5m_path.is_empty();
    let active_door = if indoor || in_transit || !viewer.setup_done {
        None
    } else {
        let registry = compiled_door_registry(doc);
        let slug = node.and_then(|n| settlement_slug_for_node(doc, n));
        slug.as_deref()
            .and_then(|s| registry.detect_active_door(world, s, f64::from(x), f64::from(y)))
    };
    let visible_actors = if indoor || in_transit || !viewer.setup_done {
        Vec::new()
    } else {
        build_visible_5m_actors(world, doc, delta, viewer)
    };
    Some(Player5mWsSample {
        persist_seq: delta.persist_seq,
        actor_rev: viewer.rev,
        last_settled_bell: delta.last_settled_bell,
        node_id: viewer.node_id.clone(),
        setup_done: viewer.setup_done,
        indoor,
        in_transit,
        x,
        y,
        angle: viewer.walk_5m_angle,
        moving,
        walk_5m_run: viewer.walk_5m_run,
        goal,
        active_door,
        visible_actors,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::grid::outer_island::clock_and_lang::current_solar_clock;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::town_5m_walk::{
        Move5mIntentInput, handle_actor_move_5m_intent_with_bodies, step_5m_dir_with_bodies,
    };
    use crate::grid::outer_island::town_5m_world::compiled_town_5m_world;
    use crate::grid::outer_island::views::build_view_json;

    #[test]
    fn actor_body_collision_blocks_overlap_and_allows_shoulder_slide() {
        let world = compiled_town_5m_world();
        let wgh = world
            .blueprints
            .iter()
            .find(|b| b.slug == "white_gull_harbor")
            .expect("wgh blueprint");
        let start_x = f64::from(wgh.cx) + 2.5;
        let start_y = f64::from(wgh.cy) + 0.5;
        let blocker = [start_x + 0.25, start_y];

        let ([nx, ny], _ang, _blk) = step_5m_dir_with_bodies(
            world,
            start_x,
            start_y,
            1.0,
            0.0,
            0.35,
            false,
            &[blocker],
        );
        let sep = (nx - blocker[0]).hypot(ny - blocker[1]);
        assert!(
            sep >= MIN_ACTOR_SEP_TILES - 1e-4,
            "mover must not overlap solid body: sep={sep:.4} < {MIN_ACTOR_SEP_TILES}"
        );
        assert!(can_stand_at_5m(world, nx, ny));

        // 被多人密集環繞時仍可借過脫困（不原地鎖死且嚴守地形可站立）
        let ring: Vec<[f64; 2]> = (0..8)
            .map(|i| {
                let a = (i as f64) * std::f64::consts::FRAC_PI_4;
                [start_x + a.cos() * 0.19, start_y + a.sin() * 0.19]
            })
            .collect();
        let ([sx, sy], _ang2, blocked2) = step_5m_dir_with_bodies(
            world, start_x, start_y, 1.0, 0.0, 0.35, true, &ring,
        );
        assert!(
            !blocked2 && (sx - start_x).hypot(sy - start_y) > 0.05,
            "surrounded mover must squeeze past dense crowd rather than deadlock"
        );
        assert!(can_stand_at_5m(world, sx, sy));
    }

    #[test]
    fn server_los_and_56m_cull_hidden_npcs_from_packets_and_indoors() {
        let doc = load_static_world_doc();
        let world = compiled_town_5m_world();
        let wgh = world
            .blueprints
            .iter()
            .find(|b| b.slug == "white_gull_harbor")
            .expect("wgh blueprint");
        let cx = f64::from(wgh.cx);
        let cy = f64::from(wgh.cy);
        let clk = current_solar_clock();

        let mut delta = IslandWorldDelta::default();
        let mut mk_actor = |id: &str, ctrl: Option<&str>, nid: &str, xy: [f32; 2]| {
            let mut a = UnifiedMindBody {
                actor_id: id.to_string(),
                controller_id: ctrl.map(str::to_string),
                display_name: id.to_string(),
                role: "港工".to_string(),
                race: "人類".to_string(),
                alive: true,
                setup_done: true,
                node_id: nid.to_string(),
                world_5m_xy: Some(xy),
                last_active_unix: clk.real_unix,
                ..Default::default()
            };
            a.mark_mutated();
            delta.actors.insert(id.to_string(), a);
            delta
                .node_occupants
                .entry(nid.to_string())
                .or_default()
                .insert(id.to_string());
        };

        let bld_tx = wgh.cx - 4;
        let bld_ty = wgh.cy - 1;
        assert_ne!(sample_5m_tile(world, bld_tx, bld_ty).bld, BLD_NONE);

        mk_actor(
            "pl:los_viewer",
            Some("u_los"),
            "oi:white_gull_harbor:plaza",
            [(bld_tx as f32) + 0.5, (bld_ty as f32) + 1.5],
        );
        mk_actor(
            "npc:visible_near",
            None,
            "oi:white_gull_harbor:market_avenue",
            [(cx + 0.5) as f32, (cy + 0.5) as f32],
        );
        mk_actor(
            "npc:behind_building",
            None,
            "oi:white_gull_harbor:plaza",
            [(bld_tx as f32) + 0.5, (bld_ty as f32) - 1.5],
        );
        mk_actor(
            "npc:too_far",
            None,
            "oi:white_gull_harbor:dock",
            [(bld_tx as f32) + 14.5, (bld_ty as f32) + 1.5],
        );

        let viewer = delta.actors.get("pl:los_viewer").unwrap();
        let vis = build_visible_5m_actors(world, &doc, &delta, viewer);
        let vis_ids: HashSet<&str> = vis.iter().map(|v| v.actor_id.as_str()).collect();
        assert!(vis_ids.contains("npc:visible_near"));
        assert!(!vis_ids.contains("npc:behind_building"));
        assert!(!vis_ids.contains("npc:too_far"));

        let view = build_view_json(&doc, &delta, viewer, &clk);
        let view_str = view.to_string();
        assert!(view_str.contains("npc:visible_near"));
        assert!(!view_str.contains("npc:behind_building"));
        assert!(!view_str.contains("npc:too_far"));

        delta.actors.get_mut("pl:los_viewer").unwrap().node_id =
            "oi:white_gull_harbor:rusty_anchor_tavern".to_string();
        let indoor_viewer = delta.actors.get("pl:los_viewer").unwrap();
        let indoor_vis = build_visible_5m_actors(world, &doc, &delta, indoor_viewer);
        assert!(indoor_vis.is_empty());
    }

    #[test]
    fn unified_door_dock_works_identically_for_player_and_npc() {
        let doc = load_static_world_doc();
        let world = compiled_town_5m_world();
        let registry = compiled_door_registry(&doc);
        let tavern_id = "oi:white_gull_harbor:rusty_anchor_tavern";
        let door = registry
            .door_for_node(tavern_id)
            .expect("rusty anchor tavern must have door signal");
        let clk = current_solar_clock();

        let mut delta = IslandWorldDelta::default();
        for (id, ctrl) in [("pl:dock_hero", Some("u_dock")), ("npc:dock_patron", None)] {
            let mut a = UnifiedMindBody {
                actor_id: id.to_string(),
                controller_id: ctrl.map(str::to_string),
                display_name: id.to_string(),
                role: "旅人".to_string(),
                race: "人類".to_string(),
                alive: true,
                setup_done: true,
                node_id: "oi:white_gull_harbor:river_tavern_st".to_string(),
                world_5m_xy: Some([door.stand_x, door.stand_y + 1.8]),
                last_active_unix: clk.real_unix,
                ..Default::default()
            };
            a.mark_mutated();
            delta.actors.insert(id.to_string(), a);
            delta
                .node_occupants
                .entry("oi:white_gull_harbor:river_tavern_st".to_string())
                .or_default()
                .insert(id.to_string());
        }

        let mut t_ms = 1_760_000_100_000u64;
        let mut st = dock_actor_with_door(
            world,
            &doc,
            &mut delta,
            &clk,
            "pl:dock_hero",
            tavern_id,
            true,
            t_ms,
        )
        .expect("player door_dock");
        for _ in 0..25 {
            if st.entered_door {
                break;
            }
            t_ms += 180;
            let cur = delta
                .actors
                .get("pl:dock_hero")
                .unwrap()
                .world_5m_xy
                .unwrap();
            let bodies = collect_nearby_outdoor_bodies(
                world,
                &doc,
                &delta,
                "pl:dock_hero",
                f64::from(cur[0]),
                f64::from(cur[1]),
                4.0,
            );
            st = {
                let a = delta.actors.get_mut("pl:dock_hero").unwrap();
                handle_actor_move_5m_intent_with_bodies(
                    world,
                    &doc,
                    a,
                    Move5mIntentInput {
                        mode: "step_5m",
                        gx: None,
                        gy: None,
                        run: true,
                        now_ms: t_ms,
                        real_unix: clk.real_unix,
                    },
                    &bodies,
                )
                .expect("step_5m")
            };
            maybe_complete_pending_door_after_step(
                world,
                &doc,
                &mut delta,
                &clk,
                "pl:dock_hero",
                &mut st,
            );
        }
        assert!(st.entered_door);
        assert_eq!(delta.actors.get("pl:dock_hero").unwrap().node_id, tavern_id);

        let mut watcher = UnifiedMindBody {
            actor_id: "pl:watcher".to_string(),
            controller_id: Some("u_watch".to_string()),
            display_name: "觀察者".to_string(),
            alive: true,
            setup_done: true,
            node_id: "oi:white_gull_harbor:river_tavern_st".to_string(),
            world_5m_xy: Some([door.stand_x + 2.0, door.stand_y]),
            last_active_unix: clk.real_unix,
            ..Default::default()
        };
        watcher.mark_mutated();
        delta.actors.insert("pl:watcher".to_string(), watcher);
        delta
            .actors
            .get_mut("npc:dock_patron")
            .unwrap()
            .route_plan
            .push_back(tavern_id.to_string());

        for _ in 0..40 {
            if delta.actors.get("npc:dock_patron").unwrap().node_id == tavern_id {
                break;
            }
            t_ms += 200;
            tick_active_5m_bubble(world, &doc, &mut delta, &clk, t_ms);
            let npc = delta.actors.get("npc:dock_patron").unwrap();
            if npc.node_id != tavern_id {
                let [nx, ny] = npc.world_5m_xy.unwrap();
                assert!(can_stand_at_5m(world, f64::from(nx), f64::from(ny)));
            }
        }
        assert_eq!(
            delta.actors.get("npc:dock_patron").unwrap().node_id,
            tavern_id
        );
    }

    #[test]
    fn r104_unseeded_outdoor_bodies_two_person_solid_collision_and_continuous_talk_reach() {
        let doc = load_static_world_doc();
        let world = compiled_town_5m_world();
        let mut delta = IslandWorldDelta::default();
        let plaza = "oi:white_gull_harbor:plaza";
        let mkt = "oi:white_gull_harbor:market_avenue";
        let [px, py] = resolve_node_anchor_5m(world, &doc, plaza);

        // 1. Unseeded outdoor NPC (world_5m_xy == None) MUST be collected as a solid body matching its visible spot.
        let unseeded = UnifiedMindBody {
            actor_id: "npc:unseeded_sailor".to_string(),
            display_name: "老水手".to_string(),
            alive: true,
            setup_done: true,
            node_id: plaza.to_string(),
            world_5m_xy: None,
            ..Default::default()
        };
        let expected_spot = deterministic_street_spot(world, &doc, &unseeded, &[]);
        delta.actors.insert(unseeded.actor_id.clone(), unseeded);
        delta.rebuild_indexes();

        let bodies = collect_nearby_outdoor_bodies(world, &doc, &delta, "pl:hero", px, py, 6.0);
        assert!(
            bodies
                .iter()
                .any(|&[bx, by]| (bx - expected_spot[0]).hypot(by - expected_spot[1]) < 1e-4),
            "unseeded outdoor NPC must appear in solid collision bodies at exact visible coordinate"
        );

        // 2. Two people within 22.5m (not surrounding on 4 sides) must NEVER trigger ghost phase-through!
        let two_bodies = [[px + 0.25, py], [px + 2.0, py]];
        let ([nx, ny], _, blk) =
            step_5m_dir_with_bodies(world, px, py, 1.0, 0.0, 0.40, false, &two_bodies);
        assert!(blk, "head-on WASD push into solid person must stop cleanly");
        assert!(
            (nx - two_bodies[0][0]).hypot(ny - two_bodies[0][1]) >= MIN_ACTOR_SEP_TILES - 1e-4,
            "must never phase through person when >= 2 bodies exist nearby"
        );

        // 3. Continuous 5m outdoor talk reach allows talking across adjacent street nodes within 22.5m & clear LOS,
        //    and rejects distant (> 22.5m) outdoor actors.
        let hero = UnifiedMindBody {
            actor_id: "pl:hero".to_string(),
            controller_id: Some("hero".to_string()),
            display_name: "旅人".to_string(),
            alive: true,
            setup_done: true,
            node_id: plaza.to_string(),
            world_5m_xy: Some([px as f32, py as f32]),
            ..Default::default()
        };
        let near_other_node = UnifiedMindBody {
            actor_id: "npc:mkt_peddler".to_string(),
            display_name: "商販".to_string(),
            alive: true,
            setup_done: true,
            node_id: mkt.to_string(),
            world_5m_xy: Some([(px + 1.8) as f32, py as f32]),
            ..Default::default()
        };
        let far_other_node = UnifiedMindBody {
            actor_id: "npc:far_dock".to_string(),
            display_name: "遠方水手".to_string(),
            alive: true,
            setup_done: true,
            node_id: "oi:white_gull_harbor:dock".to_string(),
            world_5m_xy: Some([(px + 10.5) as f32, py as f32]),
            ..Default::default()
        };
        delta.actors.insert(hero.actor_id.clone(), hero);
        delta
            .actors
            .insert(near_other_node.actor_id.clone(), near_other_node);
        delta
            .actors
            .insert(far_other_node.actor_id.clone(), far_other_node);
        delta.rebuild_indexes();

        let sp = delta.actors.get("pl:hero").unwrap();
        let near = delta.actors.get("npc:mkt_peddler").unwrap();
        let far = delta.actors.get("npc:far_dock").unwrap();
        assert!(
            is_actor_in_talk_reach(world, &doc, &delta, sp, near),
            "adjacent outdoor street NPC within 9m + LOS must be talkable"
        );
        assert!(
            !is_actor_in_talk_reach(world, &doc, &delta, sp, far),
            "distant outdoor NPC > 22.5m away must not be talkable"
        );
    }
}
