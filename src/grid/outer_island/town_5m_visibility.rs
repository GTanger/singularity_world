//! 銀鷗島 5m×5m 伺服器權威視線裁剪（56m＋建築／石牆 LOS）與活躍玩家氣泡 NPC 統一物理推進：
//! - 56m 視距與建築／城牆 LOS 嚴格在後端封包序列化前執行，玩家看不見的對象絕不出現在網路封包內；
//! - 活躍玩家氣泡內之戶外 NPC 與玩家共用同一套 `UnifiedMindBody` 欄位、`plan_walk_5m_path`、`advance_along_walk_5m_path_with_bodies`（含人物實體碰撞）與 `complete_actor_door_entry` 進門對接原語。

use std::collections::HashMap;

use serde::Serialize;

use super::clock_and_lang::SolarClockSnapshot;
use super::movement::settlement_slug_for_node;
use super::town_5m_collision::{TILE_M, can_stand_at_5m, sample_5m_tile};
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
    let mut ranked: Vec<(f64, String, [f64; 2])> = Vec::new();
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
            let anc = resolve_node_anchor_5m(world, doc, &a.node_id);
            let coarse_r = radius_tiles + 5.8;
            if (anc[0] - cx).powi(2) + (anc[1] - cy).powi(2) > coarse_r * coarse_r {
                continue;
            }
            deterministic_street_spot(world, doc, a, &[])
        };
        let d2 = (fx - cx).powi(2) + (fy - cy).powi(2);
        if d2 <= r2 && has_5m_sight_line(world, cx, cy, fx, fy) {
            ranked.push((d2, a.actor_id.clone(), [fx, fy]));
        }
    }
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ranked
        .into_iter()
        .take(MAX_VISIBLE_5M_ACTORS)
        .map(|(_, _, pt)| pt)
        .collect()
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
    let min_sep2 = (MIN_ACTOR_SEP_TILES * 1.25).powi(2);
    let max_attempts = if occupied.is_empty() { 8u64 } else { 20u64 };
    for attempt in 0..max_attempts {
        let ang = (((seed.wrapping_mul(37).wrapping_add(attempt * 53)) % 360) as f64).to_radians();
        let rad = if attempt < 6 {
            0.55 + ((seed.wrapping_add(attempt * 19) % 14) as f64) * 0.14
        } else {
            1.6 + ((seed.wrapping_add(attempt * 19) % 24) as f64) * 0.14
        };
        let cx = anchor[0] + ang.cos() * rad;
        let cy = anchor[1] + ang.sin() * rad;
        if !can_stand_at_5m(world, cx, cy) {
            continue;
        }
        if !occupied.is_empty()
            && occupied
                .iter()
                .any(|&[ox, oy]| (cx - ox).powi(2) + (cy - oy).powi(2) < min_sep2)
        {
            continue;
        }
        if !has_5m_sight_line(world, anchor[0], anchor[1], cx, cy) {
            continue;
        }
        return [cx, cy];
    }
    let fallback_ang = ((seed % 360) as f64).to_radians();
    let fallback_rad = 0.30 + (((seed >> 8) % 9) as f64) * 0.08;
    let fx = anchor[0] + fallback_ang.cos() * fallback_rad;
    let fy = anchor[1] + fallback_ang.sin() * fallback_rad;
    if can_stand_at_5m(world, fx, fy) {
        [fx, fy]
    } else {
        anchor
    }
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
    let v_prefix = v_slug.as_deref().map(|s| format!("oi:{s}:"));

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let coarse_vis_r2 = (NPC_SIGHT_OUTER_TILES + 4.5).powi(2);
    let mut pre_cands: Vec<(f64, &UnifiedMindBody, Option<[f64; 2]>)> = Vec::new();
    for other in delta.actors.values() {
        if other.actor_id == viewer.actor_id
            || !other.alive
            || !other.setup_done
            || other.active_transit.is_some()
        {
            continue;
        }
        if let Some(ref pfx) = v_prefix
            && !other.node_id.starts_with(pfx)
        {
            continue;
        }
        let Some(o_node) = doc.nodes.get(&other.node_id) else {
            continue;
        };
        if o_node.indoor || o_node.dungeon {
            continue;
        }
        if let Some([x, y]) = other.world_5m_xy {
            let ox = f64::from(x);
            let oy = f64::from(y);
            let d2 = (ox - vx).powi(2) + (oy - vy).powi(2);
            if d2 <= NPC_SIGHT_OUTER_TILES * NPC_SIGHT_OUTER_TILES {
                pre_cands.push((d2, other, Some([ox, oy])));
            }
        } else {
            let anc = resolve_node_anchor_5m(world, doc, &other.node_id);
            let d2 = (anc[0] - vx).powi(2) + (anc[1] - vy).powi(2);
            if d2 <= coarse_vis_r2 {
                pre_cands.push((d2, other, None));
            }
        }
    }
    pre_cands.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.actor_id.cmp(&b.1.actor_id)));

    let mut ranked: Vec<(f64, VisibleActor5mPayload)> = Vec::new();
    for (_, other, known_xy) in pre_cands {
        let [ox, oy] = known_xy.unwrap_or_else(|| deterministic_street_spot(world, doc, other, &[]));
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
        if ranked.len() >= MAX_VISIBLE_5M_ACTORS + 8 {
            break;
        }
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

/// 活躍線上玩家氣泡 5m NPC 物理推進（5 Hz / 每 200ms 執行，零 PG 停頓、無活躍戶外玩家時 0 CPU）：
/// - 徹底移除無目的假散步：僅對真正帶有 `route_plan` 或 `walk_5m_pending_door` 的 NPC 執行 5m 物理尋路與推門！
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
    let mut local_bodies: Vec<(String, [f64; 2])> = viewers
        .iter()
        .map(|(aid, _, xy)| (aid.clone(), *xy))
        .collect();
    let mut body_idx: HashMap<String, usize> = local_bodies
        .iter()
        .enumerate()
        .map(|(i, (aid, _))| (aid.clone(), i))
        .collect();
    let body_outer_r = ACTIVE_BUBBLE_RADIUS_TILES + 5.0;
    let viewer_prefixes: Vec<Option<String>> = viewers
        .iter()
        .map(|(_, s, _)| s.as_deref().map(|slug| format!("oi:{slug}:")))
        .collect();

    for a in delta.actors.values() {
        if !a.alive || !a.setup_done || a.active_transit.is_some() {
            continue;
        }
        let any_town_match = viewer_prefixes
            .iter()
            .any(|pfx| pfx.as_deref().is_none_or(|p| a.node_id.starts_with(p)));
        if !any_town_match {
            continue;
        }
        let Some(nd) = doc.nodes.get(&a.node_id) else {
            continue;
        };
        if nd.indoor || nd.dungeon {
            continue;
        }
        let approx = a
            .world_5m_xy
            .map(|[x, y]| [f64::from(x), f64::from(y)])
            .unwrap_or_else(|| resolve_node_anchor_5m(world, doc, &a.node_id));
        let mut min_d = f64::INFINITY;
        for (vi, (_, _, vxy)) in viewers.iter().enumerate() {
            if let Some(ref pfx) = viewer_prefixes[vi]
                && !a.node_id.starts_with(pfx)
            {
                continue;
            }
            let d = (approx[0] - vxy[0]).hypot(approx[1] - vxy[1]);
            if d < min_d {
                min_d = d;
            }
        }
        if min_d <= body_outer_r && !body_idx.contains_key(&a.actor_id) {
            // 僅對已落盤 5m 座標或處於近距（<= 14 格）之角色計算碰撞座標，遠處未落盤居民直接使用錨點，避免每 200ms 重算數百次街面試探。
            let bpt = if let Some([x, y]) = a.world_5m_xy {
                [f64::from(x), f64::from(y)]
            } else if min_d <= 14.0 && local_bodies.len() < 72 {
                deterministic_street_spot(world, doc, a, &[])
            } else {
                approx
            };
            body_idx.insert(a.actor_id.clone(), local_bodies.len());
            local_bodies.push((a.actor_id.clone(), bpt));
        }
        if !super::live_tide::is_actor_online_protected(a, clock.real_unix)
            && a.active_skirmish.is_none()
            && min_d <= ACTIVE_BUBBLE_RADIUS_TILES
        {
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
                if let Some(&bi) = body_idx.get(&aid) {
                    local_bodies[bi].1 = spot;
                }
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
                let entered = complete_actor_door_entry(doc, delta, clock, &aid, door_nid).is_ok()
                    && delta
                        .actors
                        .get(&aid)
                        .is_some_and(|a| a.node_id == *door_nid);
                if !entered && let Some(a) = delta.actors.get_mut(&aid) {
                    a.walk_5m_pending_door = None;
                    a.walk_5m_path.clear();
                    a.walk_5m_pause_until_ms = now_ms + 3_000 + (actor_seed(&aid) % 3_000);
                }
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

        // 若已抵達 route_plan.front() 對應之戶外節點錨點，平滑交接 node_id 並彈出該段路標，避免巨觀瞬移蒸發。
        let outdoor_hop_reached: Option<(String, u32)> = delta.actors.get(&aid).and_then(|a| {
            let next_nid = a.route_plan.front()?;
            let dst = doc.nodes.get(next_nid)?;
            if dst.indoor || dst.dungeon {
                return None;
            }
            let anchor = resolve_node_anchor_5m(world, doc, next_nid);
            let dist = (anchor[0] - cur[0]).hypot(anchor[1] - cur[1]);
            (dist <= 1.65).then(|| (next_nid.clone(), dst.cell_id))
        });
        if let Some((reached_nid, reached_cell)) = outdoor_hop_reached {
            let keep_xy = [cur[0] as f32, cur[1] as f32];
            delta.relocate_actor(&aid, &reached_nid, reached_cell, false);
            if let Some(a) = delta.actors.get_mut(&aid) {
                a.world_5m_xy = Some(keep_xy);
                a.route_plan.pop_front();
                a.walk_waypoints.clear();
                a.walk_goal_enter_node = None;
                a.walk_5m_path.clear();
                a.walk_5m_last_tick_ms = now_ms;
                a.walk_5m_pause_until_ms = 0;
                a.mark_mutated();
            }
            stepped_count += 1;
            continue;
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
                    let dist = (anchor[0] - cur[0]).hypot(anchor[1] - cur[1]);
                    if dist > 1.2 && dist <= 64.0 {
                        Some(anchor)
                    } else {
                        None
                    }
                } else {
                    None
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
                        a.walk_5m_last_tick_ms = now_ms;
                    } else {
                        a.walk_5m_pause_until_ms = now_ms + 2_600 + (actor_seed(&aid) % 3_200);
                    }
                } else {
                    a.walk_5m_pause_until_ms = now_ms + 3_000 + (actor_seed(&aid) % 3_400);
                }
            }
        }

        let bodies: Vec<[f64; 2]> = local_bodies
            .iter()
            .filter_map(|(oid, pt)| {
                (oid != &aid && (pt[0] - cur[0]).powi(2) + (pt[1] - cur[1]).powi(2) <= 16.0)
                    .then_some(*pt)
            })
            .collect();
        let (still_moving, blocked, dt_s, new_xy) = {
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
            let nxy = a.world_5m_xy.map(|[x, y]| [f64::from(x), f64::from(y)]);
            (m, b, dt, nxy)
        };
        if let (Some(&bi), Some(nxy)) = (body_idx.get(&aid), new_xy) {
            local_bodies[bi].1 = nxy;
        }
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
#[path = "town_5m_visibility_tests.rs"]
mod tests;
