//! 銀鷗島 5m×5m 伺服器權威尋路、子步長移動積分與移動意圖裁決（`intent_5m` / `step_5m` / `vel_5m` / `stop_5m`）：
//! - 以 `town_5m_collision` 為唯一物理碰撞真理，提供有界 5m A*、牆面滑移積分與全島節點 5m 錨點解析；
//! - 所有玩家移動意圖均於 Rust 後端裁決與推進，杜絕前端自行決定座標與穿牆穿海。

use serde::Serialize;

use super::town_5m_collision::{
    TILE_M, can_stand_at_5m, find_nearest_walkable_5m, find_nearest_walkable_5m_within,
    terrain_slope_factor_5m,
};
use super::town_5m_visibility::{DoorSignalPayload, VisibleActor5mPayload};
use super::town_5m_world::CompiledTown5mWorld;
use super::types::{UnifiedMindBody, WorldStaticDoc};

pub const WALK_SPEED_MPS: f64 = 1.4;
pub const RUN_SPEED_MPS: f64 = 3.8;
const SUBSTEP_TILES: f64 = 0.12;
/// 人物實體最小中心間距（`0.24` 格 = `1.20m`，大於雙人肩寬 `1.0m` 並留出清晰碰撞間距，玩家與 NPC 共用同一實體碰撞半徑）。
pub const MIN_ACTOR_SEP_TILES: f64 = 0.24;

#[derive(Debug, Clone, Serialize)]
pub struct Walk5mStatePayload {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
    pub run: bool,
    pub blocked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<[f32; 2]>,
    pub path_len: usize,
    pub waiting_cancelled: bool,
    pub entered_door: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_door: Option<DoorSignalPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible_actors: Option<Vec<VisibleActor5mPayload>>,
    pub msg: String,
}

/// 伺服器端有界 5m A* 尋路（直線暢通免繞路，否則 42 格內繞過牆角與建築）。
pub fn plan_walk_5m_path(
    world: &CompiledTown5mWorld,
    from_x: f64,
    from_y: f64,
    raw_to_x: f64,
    raw_to_y: f64,
) -> Vec<[f64; 2]> {
    let mut to_x = raw_to_x;
    let mut to_y = raw_to_y;
    if !can_stand_at_5m(world, to_x, to_y) {
        if let Some([nx, ny]) = find_nearest_walkable_5m_within(world, to_x, to_y, 4) {
            to_x = nx;
            to_y = ny;
        }
    }
    let total_dist = (to_x - from_x).hypot(to_y - from_y);
    if total_dist <= 1.25 || total_dist > 42.0 {
        return vec![[to_x, to_y]];
    }
    let ray_steps = (total_dist / 0.32).ceil().max(2.0) as usize;
    let mut ray_clear = true;
    for rs in 1..ray_steps {
        let t = (rs as f64) / (ray_steps as f64);
        if !can_stand_at_5m(world, from_x + (to_x - from_x) * t, from_y + (to_y - from_y) * t) {
            ray_clear = false;
            break;
        }
    }
    if ray_clear {
        return vec![[to_x, to_y]];
    }

    let sx = from_x.floor() as i32;
    let sy = from_y.floor() as i32;
    let mut gx = to_x.floor() as i32;
    let mut gy = to_y.floor() as i32;
    if !can_stand_at_5m(world, f64::from(gx) + 0.5, f64::from(gy) + 0.5) {
        let near = find_nearest_walkable_5m(world, to_x, to_y);
        gx = near[0].floor() as i32;
        gy = near[1].floor() as i32;
        to_x = near[0];
        to_y = near[1];
    }
    if sx == gx && sy == gy {
        return vec![[to_x, to_y]];
    }

    let min_x = sx.min(gx) - 10;
    let max_x = sx.max(gx) + 10;
    let min_y = sy.min(gy) - 10;
    let max_y = sy.max(gy) + 10;
    let span_x = (max_x - min_x + 1) as usize;
    let span_y = (max_y - min_y + 1) as usize;
    let total_cells = span_x * span_y;

    let mut g_score = vec![1.0e9_f32; total_cells];
    let mut parent = vec![-1i32; total_cells];
    let mut closed = vec![false; total_cells];
    let mut walk_cache = vec![0i8; total_cells];

    let start_idx = ((sy - min_y) as usize) * span_x + ((sx - min_x) as usize);
    let goal_idx = ((gy - min_y) as usize) * span_x + ((gx - min_x) as usize);
    g_score[start_idx] = 0.0;
    let mut open: Vec<(usize, i32, i32, f32)> = vec![(
        start_idx,
        sx,
        sy,
        ((gx - sx) as f32).hypot((gy - sy) as f32),
    )];

    const DIRS: [(i32, i32, f32); 8] = [
        (1, 0, 1.0),
        (-1, 0, 1.0),
        (0, 1, 1.0),
        (0, -1, 1.0),
        (1, 1, 1.414),
        (1, -1, 1.414),
        (-1, 1, 1.414),
        (-1, -1, 1.414),
    ];

    let mut cell_walkable = |cx: i32, cy: i32| -> bool {
        if cx < min_x || cx > max_x || cy < min_y || cy > max_y {
            return false;
        }
        let ci = ((cy - min_y) as usize) * span_x + ((cx - min_x) as usize);
        let mut wv = walk_cache[ci];
        if wv == 0 {
            wv = if can_stand_at_5m(world, f64::from(cx) + 0.5, f64::from(cy) + 0.5) {
                1
            } else {
                -1
            };
            walk_cache[ci] = wv;
        }
        wv == 1
    };

    let mut expanded = 0usize;
    let mut found = false;
    while !open.is_empty() && expanded < 1400 {
        let mut best_o = 0usize;
        for oi in 1..open.len() {
            if open[oi].3 < open[best_o].3 {
                best_o = oi;
            }
        }
        let (cur_idx, cur_x, cur_y, _) = open.swap_remove(best_o);
        if closed[cur_idx] {
            continue;
        }
        closed[cur_idx] = true;
        expanded += 1;
        if cur_idx == goal_idx {
            found = true;
            break;
        }
        let cur_g = g_score[cur_idx];
        for (dx, dy, cost) in DIRS {
            let nx = cur_x + dx;
            let ny = cur_y + dy;
            if !cell_walkable(nx, ny) {
                continue;
            }
            if dx != 0 && dy != 0 && (!cell_walkable(cur_x + dx, cur_y) || !cell_walkable(cur_x, cur_y + dy)) {
                continue;
            }
            let n_idx = ((ny - min_y) as usize) * span_x + ((nx - min_x) as usize);
            if closed[n_idx] {
                continue;
            }
            let ng = cur_g + cost;
            if ng < g_score[n_idx] {
                g_score[n_idx] = ng;
                parent[n_idx] = cur_idx as i32;
                let h = ((gx - nx) as f32).hypot((gy - ny) as f32);
                open.push((n_idx, nx, ny, ng + h));
            }
        }
    }

    if !found {
        return vec![[to_x, to_y]];
    }
    let mut rev = Vec::new();
    let mut trace = goal_idx as i32;
    while trace >= 0 && (trace as usize) != start_idx {
        let u = trace as usize;
        let rx = min_x + (u % span_x) as i32;
        let ry = min_y + (u / span_x) as i32;
        rev.push([f64::from(rx) + 0.5, f64::from(ry) + 0.5]);
        trace = parent[u];
    }
    rev.reverse();
    if let Some(last) = rev.last_mut() {
        *last = [to_x, to_y];
    } else {
        rev.push([to_x, to_y]);
    }
    rev
}

/// 檢查候選落點是否侵入任何其他人物實體半徑（若兩人原本不慎部分重疊，永遠允許向外遠離而不鎖死）。
#[inline]
pub fn is_blocked_by_actor_bodies(
    wx: f64,
    wy: f64,
    cur_x: f64,
    cur_y: f64,
    bodies: &[[f64; 2]],
) -> bool {
    let min_sep2 = MIN_ACTOR_SEP_TILES * MIN_ACTOR_SEP_TILES;
    for &[bx, by] in bodies {
        let nd2 = (wx - bx).powi(2) + (wy - by).powi(2);
        if nd2 < min_sep2 {
            let cd2 = (cur_x - bx).powi(2) + (cur_y - by).powi(2);
            if nd2 + 1e-6 < cd2 {
                return true;
            }
        }
    }
    false
}

#[inline]
/// 以子步長（`<= 0.12` 格）沿指定方向推進，附帶牆面滑移、人物實體碰撞與側避（玩家與 NPC 共用同一套步進物理）。
pub fn step_5m_dir_with_bodies(
    world: &CompiledTown5mWorld,
    start_x: f64,
    start_y: f64,
    dir_x: f64,
    dir_y: f64,
    total_step_tiles: f64,
    allow_sidestep: bool,
    bodies: &[[f64; 2]],
) -> ([f64; 2], f64, bool) {
    let len = dir_x.hypot(dir_y);
    if len <= 1e-6 || total_step_tiles <= 1e-6 {
        return ([start_x, start_y], dir_y.atan2(dir_x), false);
    }
    let mut mx = dir_x / len;
    let mut my = dir_y / len;
    let mut cur_x = start_x;
    let mut cur_y = start_y;
    let sub_steps = (total_step_tiles / SUBSTEP_TILES).ceil().max(1.0) as usize;
    let sub_d = total_step_tiles / (sub_steps as f64);
    let mut any_moved = false;
    let mut hit_blocked = false;

    for _ in 0..sub_steps {
        let nx = cur_x + mx * sub_d;
        let ny = cur_y + my * sub_d;
        let mut moved = false;
        if (nx - cur_x).abs() > 1e-6
            && can_stand_at_5m(world, nx, cur_y)
            && !is_blocked_by_actor_bodies(nx, cur_y, cur_x, cur_y, bodies)
        {
            cur_x = nx;
            moved = true;
        }
        if (ny - cur_y).abs() > 1e-6
            && can_stand_at_5m(world, cur_x, ny)
            && !is_blocked_by_actor_bodies(cur_x, ny, cur_x, cur_y, bodies)
        {
            cur_y = ny;
            moved = true;
        }
        if !moved {
            let blocked_by_person = !bodies.is_empty()
                && can_stand_at_5m(world, nx, ny)
                && is_blocked_by_actor_bodies(nx, ny, cur_x, cur_y, bodies);
            if allow_sidestep {
                let base_ang = my.atan2(mx);
                let offsets: &[f64] = &[0.55, -0.55, 1.05, -1.05, 1.50, -1.50];
                for &off in offsets {
                    let sa = base_ang + off;
                    let sx2 = cur_x + sa.cos() * sub_d;
                    let sy2 = cur_y + sa.sin() * sub_d;
                    if can_stand_at_5m(world, sx2, sy2)
                        && !is_blocked_by_actor_bodies(sx2, sy2, cur_x, cur_y, bodies)
                    {
                        cur_x = sx2;
                        cur_y = sy2;
                        mx = sa.cos();
                        my = sa.sin();
                        moved = true;
                        break;
                    }
                }
                // 僅在四面緊貼包圍（半徑 1.75m 內 >= 4 名近身人物完全鎖死去路）時允許 0.45x 脫困，絕不在 1~3 人正常相遇時穿身！
                if !moved && blocked_by_person {
                    let tight_r2 = (MIN_ACTOR_SEP_TILES * 1.45).powi(2);
                    let tight_blockers = bodies
                        .iter()
                        .filter(|&&[bx, by]| (bx - cur_x).powi(2) + (by - cur_y).powi(2) <= tight_r2)
                        .count();
                    if tight_blockers >= 4 {
                        let sq_x = cur_x + mx * (sub_d * 0.45);
                        let sq_y = cur_y + my * (sub_d * 0.45);
                        if can_stand_at_5m(world, sq_x, sq_y) {
                            cur_x = sq_x;
                            cur_y = sq_y;
                            moved = true;
                        }
                    }
                }
            }
        }
        if moved {
            any_moved = true;
        } else {
            hit_blocked = true;
            break;
        }
    }
    ([cur_x, cur_y], my.atan2(mx), hit_blocked && !any_moved)
}

#[inline]
/// 不含人物實體清單之純地形子步長推進（`step_5m_dir_with_bodies(..., &[])`）。
pub fn step_5m_dir(
    world: &CompiledTown5mWorld,
    start_x: f64,
    start_y: f64,
    dir_x: f64,
    dir_y: f64,
    total_step_tiles: f64,
    allow_sidestep: bool,
) -> ([f64; 2], f64, bool) {
    step_5m_dir_with_bodies(
        world,
        start_x,
        start_y,
        dir_x,
        dir_y,
        total_step_tiles,
        allow_sidestep,
        &[],
    )
}

fn wgh_node_offset(node_id: &str) -> Option<[i32; 2]> {
    match node_id {
        "oi:white_gull_harbor:plaza" => Some([0, 0]),
        "oi:white_gull_harbor:market_avenue" => Some([5, 0]),
        "oi:white_gull_harbor:dock" => Some([11, 0]),
        "oi:white_gull_harbor:north_lighthouse" => Some([14, 0]),
        "oi:white_gull_harbor:linjin_bridge" => Some([10, 5]),
        "oi:white_gull_harbor:south_dock" => Some([11, 10]),
        "oi:white_gull_harbor:south_beacon" => Some([14, 10]),
        "oi:white_gull_harbor:craft_south_st" => Some([0, -5]),
        "oi:white_gull_harbor:smithy_st" => Some([0, -10]),
        "oi:white_gull_harbor:north_gate" => Some([0, -15]),
        "oi:white_gull_harbor:white_gull_bridge" => Some([0, 5]),
        "oi:white_gull_harbor:river_tavern_st" => Some([0, 9]),
        "oi:white_gull_harbor:tavern_st" => Some([0, 13]),
        "oi:white_gull_harbor:south_gate" => Some([0, 16]),
        "oi:white_gull_harbor:citadel_gate" => Some([-5, 0]),
        "oi:white_gull_harbor:west_watergate_bridge" => Some([-9, 5]),
        "oi:white_gull_harbor:cooper_ln" => Some([5, -5]),
        "oi:white_gull_harbor:copper_ln" => Some([5, -8]),
        "oi:white_gull_harbor:iron_anvil_ln" => Some([5, -10]),
        "oi:white_gull_harbor:lantern_ln" => Some([5, 9]),
        "oi:white_gull_harbor:old_well_ln" => Some([5, 13]),
        "oi:white_gull_harbor:sail_ln" => Some([-5, -10]),
        "oi:white_gull_harbor:salted_fish_ln" => Some([-5, -5]),
        "oi:white_gull_harbor:rope_ln" => Some([-9, 0]),
        "oi:white_gull_harbor:seabreeze_ln" => Some([-5, 9]),
        "oi:white_gull_harbor:south_wall_ln" => Some([-5, 13]),
        "oi:white_gull_harbor:saltwave_shack" => Some([11, 2]),
        "oi:white_gull_harbor:grain_market_hall" => Some([7, -1]),
        "oi:white_gull_harbor:tidewatch_teahouse" => Some([-1, -4]),
        "oi:white_gull_harbor:south_suburb_st" => Some([0, 21]),
        "oi:white_gull_harbor:wagon_wright_ln" => Some([-8, 23]),
        "oi:white_gull_harbor:south_gate_inn" => Some([1, 20]),
        "oi:white_gull_harbor:outer_shipyard_ln" => Some([11, 21]),
        "oi:white_gull_harbor:salt_kiln_ln" => Some([11, 25]),
        "oi:white_gull_harbor:shipyard_canteen" => Some([9, 19]),
        _ => None,
    }
}

fn outer_town_expansion_offset(node_id: &str) -> Option<[i32; 2]> {
    match node_id {
        "oi:gull_tail_port:outer_fishmarket_ln" => Some([0, -15]),
        "oi:gull_tail_port:hull_repair_ln" => Some([-8, -19]),
        "oi:gull_tail_port:salt_pan_ln" => Some([8, -19]),
        "oi:gull_tail_port:south_cape_fishery_ln" => Some([11, -15]),
        "oi:west_strait_ferry:north_barge_ln" => Some([1, -15]),
        "oi:west_strait_ferry:shallow_ferry_ln" => Some([1, 15]),
        "oi:west_strait_ferry:strait_warehouse_ln" => Some([13, 0]),
        "oi:greypine_post:relay_stable_ln" => Some([0, 16]),
        "oi:greypine_post:greypine_lumber_ln" => Some([0, -16]),
        "oi:greypine_post:warm_slope_herb_ln" => Some([-16, 4]),
        "oi:north_cape_beacon:leeward_cliff_ln" => Some([-5, 12]),
        "oi:north_cape_beacon:whale_oil_store_ln" => Some([5, 12]),
        _ => None,
    }
}

/// 由伺服器唯一解析任何節點對應之可站立 5m 世界座標（供初始落腳、門位驗證與後續 NPC 活化共用）。
pub fn resolve_node_anchor_5m(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    node_id: &str,
) -> [f64; 2] {
    if let Some(&wgh_idx) = world.town_by_slug.get("white_gull_harbor") {
        let wgh = &world.towns[wgh_idx];
        if let Some([dx, dy]) = wgh_node_offset(node_id) {
            return find_nearest_walkable_5m(
                world,
                f64::from(wgh.tile[0] + dx) + 0.5,
                f64::from(wgh.tile[1] + dy) + 0.5,
            );
        }
    }

    let mut parts = node_id.split(':');
    if parts.next() == Some("oi") {
        if let (Some(seg1), Some(seg2)) = (parts.next(), parts.next()) {
            if matches!(
                seg1,
                "gull_tail_port" | "west_strait_ferry" | "greypine_post" | "north_cape_beacon"
            ) {
                if let Some(&t_idx) = world.town_by_slug.get(seg1) {
                    let t_obj = &world.towns[t_idx];
                    if let Some([dx, dy]) = outer_town_expansion_offset(node_id) {
                        return find_nearest_walkable_5m(
                            world,
                            f64::from(t_obj.tile[0] + dx) + 0.5,
                            f64::from(t_obj.tile[1] + dy) + 0.5,
                        );
                    }
                    let bp = &world.blueprints[t_idx];
                    if let Some(&pt) = bp.shop_coords.get(seg2) {
                        return find_nearest_walkable_5m(world, pt[0], pt[1]);
                    }
                }
            } else if let Some(cid_str) = seg1.strip_prefix("burg_") {
                if let Ok(cid) = cid_str.parse::<i32>() {
                    if let Some(&t_idx) = world.town_by_cell_id.get(&cid) {
                        let t_obj = &world.towns[t_idx];
                        return find_nearest_walkable_5m(
                            world,
                            f64::from(t_obj.tile[0]) + 0.5,
                            f64::from(t_obj.tile[1]) + 0.5,
                        );
                    }
                }
            } else if let Some(cid_str) = seg1.strip_prefix("cell") {
                if let Ok(cid) = cid_str.parse::<i32>() {
                    if let Some(&t_idx) = world.town_by_cell_id.get(&cid) {
                        let r_town = &world.towns[t_idx];
                        if !r_town.major {
                            let rcx = f64::from(r_town.tile[0]) + 0.5;
                            let rcy = f64::from(r_town.tile[1]) + 0.5;
                            let flip_x = if r_town.cell_id % 2 == 0 { 1.0 } else { -1.0 };
                            let flip_y = if r_town.cell_id % 3 == 0 { 1.0 } else { -1.0 };
                            let cdir = r_town.coast_dir.as_deref().unwrap_or("");
                            if seg2 == "0" {
                                let is_keep = r_town.walled
                                    || r_town.name.chars().any(|c| matches!(c, '堡' | '寨' | '哨' | '崖' | '石'));
                                let gdx = if is_keep {
                                    0.0
                                } else if cdir == "east" {
                                    -5.5
                                } else if cdir == "west" {
                                    5.5
                                } else {
                                    -5.5 * flip_x
                                };
                                let gdy = if is_keep {
                                    6.5
                                } else if cdir == "south" {
                                    -5.5
                                } else if cdir == "north" {
                                    5.5
                                } else {
                                    1.5 * flip_y
                                };
                                return find_nearest_walkable_5m(world, rcx + gdx, rcy + gdy);
                            } else if seg2 == "skirt_a" || seg2 == "skirt_b" {
                                let s_sign = if seg2 == "skirt_a" { 1.0 } else { -1.0 };
                                let mut sdx = if cdir == "east" {
                                    -9.5
                                } else if cdir == "west" {
                                    9.5
                                } else {
                                    10.5 * s_sign * flip_x
                                };
                                let mut sdy = if cdir == "south" {
                                    -9.5
                                } else if cdir == "north" {
                                    9.5
                                } else {
                                    6.5 * s_sign * flip_y
                                };
                                if cdir == "east" || cdir == "west" {
                                    sdy = 7.5 * s_sign;
                                }
                                if cdir == "north" || cdir == "south" {
                                    sdx = 7.5 * s_sign;
                                }
                                return find_nearest_walkable_5m(world, rcx + sdx, rcy + sdy);
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(nd) = doc.nodes.get(node_id) {
        let pt = world.az_to_tile(nd.pos);
        return find_nearest_walkable_5m(world, pt[0], pt[1]);
    }
    if let Some(&wgh_idx) = world.town_by_slug.get("white_gull_harbor") {
        let wgh = &world.towns[wgh_idx];
        return find_nearest_walkable_5m(
            world,
            f64::from(wgh.tile[0]) + 0.5,
            f64::from(wgh.tile[1]) + 0.5,
        );
    }
    [28558.5, 18199.5]
}

pub fn ensure_actor_outdoor_xy(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    a: &mut UnifiedMindBody,
) -> [f64; 2] {
    if let Some([x, y]) = a.world_5m_xy {
        let fx = f64::from(x);
        let fy = f64::from(y);
        if can_stand_at_5m(world, fx, fy) {
            return [fx, fy];
        }
        let safe = find_nearest_walkable_5m(world, fx, fy);
        a.world_5m_xy = Some([safe[0] as f32, safe[1] as f32]);
        return safe;
    }
    let anchor = resolve_node_anchor_5m(world, doc, &a.node_id);
    a.world_5m_xy = Some([anchor[0] as f32, anchor[1] as f32]);
    anchor
}

fn check_waiting_transit_leave(a: &mut UnifiedMindBody, tx: f32, ty: f32) -> (bool, Option<String>) {
    if let Some(ref mut w) = a.waiting_transit {
        match w.wait_xy {
            None => {
                w.wait_xy = Some([tx, ty]);
                (false, None)
            }
            Some([wx, wy]) if (tx - wx).hypot(ty - wy) > 8.0 => {
                let lname = w.line_name.clone();
                a.waiting_transit = None;
                let msg = format!("你邁步離開站牌，已取消候車待乘【{lname}】改回步行。");
                (true, Some(msg))
            }
            Some(_) => (false, None),
        }
    } else {
        (false, None)
    }
}

/// 玩家與 NPC 共用之 5m 路徑推進器（含地形碰撞、人物實體碰撞與坡度速度衰減）。
pub fn advance_along_walk_5m_path_with_bodies(
    world: &CompiledTown5mWorld,
    a: &mut UnifiedMindBody,
    dt_s: f64,
    now_ms: u64,
    speed_override_mps: Option<f64>,
    bodies: &[[f64; 2]],
) -> (bool, bool) {
    let Some([sx, sy]) = a.world_5m_xy else {
        a.walk_5m_path.clear();
        return (false, false);
    };
    let mut cur_x = f64::from(sx);
    let mut cur_y = f64::from(sy);
    let base_speed = speed_override_mps.unwrap_or(if a.walk_5m_run {
        RUN_SPEED_MPS
    } else {
        WALK_SPEED_MPS
    });
    let slope = terrain_slope_factor_5m(world, cur_x, cur_y);
    let mut rem_tiles = ((base_speed * slope) / TILE_M) * dt_s;
    let mut blocked = false;

    while rem_tiles > 1e-4 {
        let Some(&[gx, gy]) = a.walk_5m_path.front() else {
            break;
        };
        let dtx = f64::from(gx) - cur_x;
        let dty = f64::from(gy) - cur_y;
        let dist = dtx.hypot(dty);
        if dist < 0.10 {
            a.walk_5m_path.pop_front();
            continue;
        }
        let step = rem_tiles.min(dist);
        let ([nx, ny], ang, hit_block) =
            step_5m_dir_with_bodies(world, cur_x, cur_y, dtx, dty, step, true, bodies);
        let moved_d = (nx - cur_x).hypot(ny - cur_y);
        cur_x = nx;
        cur_y = ny;
        a.walk_5m_angle = ang as f32;
        if hit_block || moved_d < 1e-4 {
            a.walk_5m_path.clear();
            blocked = true;
            break;
        }
        rem_tiles -= moved_d;
        if (f64::from(gx) - cur_x).hypot(f64::from(gy) - cur_y) < 0.14 {
            a.walk_5m_path.pop_front();
        }
    }

    a.world_5m_xy = Some([cur_x as f32, cur_y as f32]);
    if now_ms > 0 {
        a.last_step_unix_ms = now_ms;
        a.walk_5m_last_tick_ms = now_ms;
    }
    (!a.walk_5m_path.is_empty(), blocked)
}

/// 5m 移動意圖輸入（避免長參數列與任何 lint 例外）。
#[derive(Debug, Clone, Copy)]
pub struct Move5mIntentInput<'a> {
    pub mode: &'a str,
    pub gx: Option<f32>,
    pub gy: Option<f32>,
    pub run: bool,
    pub now_ms: u64,
    pub real_unix: i64,
}

/// 統一處理伺服器端 5m 移動意圖（含人物實體碰撞；玩家與 NPC 共用底層 `step_5m_dir_with_bodies`）。
fn compute_step_dt_s(last_tick_ms: u64, now_ms: u64, max_s: f64, first_s: f64) -> f64 {
    if last_tick_ms == 0 {
        first_s
    } else if now_ms > last_tick_ms {
        ((now_ms - last_tick_ms) as f64 / 1000.0).min(max_s)
    } else {
        0.0
    }
}

pub fn handle_actor_move_5m_intent_with_bodies(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    a: &mut UnifiedMindBody,
    input: Move5mIntentInput<'_>,
    bodies: &[[f64; 2]],
) -> Result<Walk5mStatePayload, String> {
    let mode = input.mode;
    let gx_opt = input.gx;
    let gy_opt = input.gy;
    let run = input.run;
    let now_ms = input.now_ms;
    let real_unix = input.real_unix;
    if !a.setup_done {
        return Err("請先在港務登岸木冊留下你的名號與來歷。".to_string());
    }
    if a.active_skirmish.is_some() {
        return Err("眼前正與敵手短兵對峙，請先出招應對或虛晃退開！".to_string());
    }
    if a.active_transit.is_some() {
        return Err("你正坐在車船座艙內趕路，若要改走山徑請先拍板中途下車。".to_string());
    }
    if doc
        .nodes
        .get(&a.node_id)
        .is_some_and(|n| n.indoor || n.dungeon)
    {
        return Err("你正身處室內，請先出門再沿街步行。".to_string());
    }

    let cur = ensure_actor_outdoor_xy(world, doc, a);
    a.last_active_unix = real_unix;

    if mode == "stop_5m" {
        a.walk_5m_path.clear();
        a.walk_5m_pending_door = None;
        a.walk_5m_run = false;
        a.walk_5m_last_tick_ms = now_ms;
        a.mark_mutated();
        return Ok(Walk5mStatePayload {
            x: cur[0] as f32,
            y: cur[1] as f32,
            angle: a.walk_5m_angle,
            moving: false,
            run: false,
            blocked: false,
            goal: None,
            path_len: 0,
            waiting_cancelled: false,
            entered_door: false,
            active_door: None,
            visible_actors: None,
            msg: "你收住腳步，停在路旁。".to_string(),
        });
    }

    if mode == "intent_5m" {
        let (Some(tx), Some(ty)) = (gx_opt, gy_opt) else {
            return Err("缺少有效的 5m 目的地座標。".to_string());
        };
        let ftx = f64::from(tx);
        let fty = f64::from(ty);
        if !ftx.is_finite()
            || !fty.is_finite()
            || ftx < 1.0
            || fty < 1.0
            || ftx >= f64::from(world.world_tiles - 1)
            || fty >= f64::from(world.world_tiles - 1)
        {
            return Err("目的地超出銀鷗島邊界。".to_string());
        }
        a.walk_5m_pending_door = None;
        let path = plan_walk_5m_path(world, cur[0], cur[1], ftx, fty);
        a.walk_5m_path = path
            .into_iter()
            .map(|[px, py]| [px as f32, py as f32])
            .collect();
        a.walk_5m_run = run;
        let init_dt = compute_step_dt_s(a.walk_5m_last_tick_ms, now_ms, 0.09, 0.09);
        let (moving, blocked) = if init_dt > 1e-4 {
            advance_along_walk_5m_path_with_bodies(world, a, init_dt, now_ms, None, bodies)
        } else {
            (!a.walk_5m_path.is_empty(), a.walk_5m_path.is_empty())
        };
        let [fx, fy] = a.world_5m_xy.unwrap_or([cur[0] as f32, cur[1] as f32]);
        let (wait_cancel, wait_msg) = check_waiting_transit_leave(a, fx, fy);
        a.mark_mutated();
        let goal = a.walk_5m_path.back().copied();
        return Ok(Walk5mStatePayload {
            x: fx,
            y: fy,
            angle: a.walk_5m_angle,
            moving,
            run: a.walk_5m_run,
            blocked,
            goal,
            path_len: a.walk_5m_path.len(),
            waiting_cancelled: wait_cancel,
            entered_door: false,
            active_door: None,
            visible_actors: None,
            msg: wait_msg.unwrap_or_else(|| {
                if blocked {
                    "前方有障礙或行人阻隔，腳步受阻停下。".to_string()
                } else {
                    "步履啟行。".to_string()
                }
            }),
        });
    }

    if mode == "step_5m" {
        if a.walk_5m_path.is_empty() {
            let [fx, fy] = a.world_5m_xy.unwrap_or([cur[0] as f32, cur[1] as f32]);
            return Ok(Walk5mStatePayload {
                x: fx,
                y: fy,
                angle: a.walk_5m_angle,
                moving: false,
                run: false,
                blocked: false,
                goal: None,
                path_len: 0,
                waiting_cancelled: false,
                entered_door: false,
                active_door: None,
                visible_actors: None,
                msg: "已停步。".to_string(),
            });
        }
        let dt_s = compute_step_dt_s(a.walk_5m_last_tick_ms, now_ms, 0.45, 0.12);
        let (moving, blocked) = if dt_s > 1e-4 {
            advance_along_walk_5m_path_with_bodies(world, a, dt_s, now_ms, None, bodies)
        } else {
            (!a.walk_5m_path.is_empty(), false)
        };
        let [fx, fy] = a.world_5m_xy.unwrap_or([cur[0] as f32, cur[1] as f32]);
        let (wait_cancel, wait_msg) = check_waiting_transit_leave(a, fx, fy);
        a.mark_mutated();
        let goal = a.walk_5m_path.back().copied();
        return Ok(Walk5mStatePayload {
            x: fx,
            y: fy,
            angle: a.walk_5m_angle,
            moving,
            run: a.walk_5m_run && moving,
            blocked,
            goal,
            path_len: a.walk_5m_path.len(),
            waiting_cancelled: wait_cancel,
            entered_door: false,
            active_door: None,
            visible_actors: None,
            msg: wait_msg.unwrap_or_else(|| {
                if blocked {
                    "前方受阻停步。".to_string()
                } else if moving {
                    "沿路前行。".to_string()
                } else {
                    "已抵達目標點。".to_string()
                }
            }),
        });
    }

    if mode == "vel_5m" {
        let (Some(dx), Some(dy)) = (gx_opt, gy_opt) else {
            return Err("缺少方向向量。".to_string());
        };
        let fdx = f64::from(dx);
        let fdy = f64::from(dy);
        if !fdx.is_finite() || !fdy.is_finite() || fdx.hypot(fdy) <= 1e-4 {
            return Err("無效的移動方向。".to_string());
        }
        a.walk_5m_path.clear();
        a.walk_5m_pending_door = None;
        a.walk_5m_run = run;
        let dt_s = compute_step_dt_s(a.walk_5m_last_tick_ms, now_ms, 0.35, 0.10);
        let base_speed = if run { RUN_SPEED_MPS } else { WALK_SPEED_MPS };
        let slope = terrain_slope_factor_5m(world, cur[0], cur[1]);
        let step_tiles = ((base_speed * slope) / TILE_M) * dt_s;
        let ([nx, ny], ang, blocked) = if step_tiles > 1e-5 {
            step_5m_dir_with_bodies(world, cur[0], cur[1], fdx, fdy, step_tiles, false, bodies)
        } else {
            (cur, fdy.atan2(fdx), false)
        };
        let moved = (nx - cur[0]).hypot(ny - cur[1]) > 1e-4;
        a.world_5m_xy = Some([nx as f32, ny as f32]);
        a.walk_5m_angle = ang as f32;
        if now_ms > 0 && now_ms > a.walk_5m_last_tick_ms {
            a.last_step_unix_ms = now_ms;
            a.walk_5m_last_tick_ms = now_ms;
        }
        let (wait_cancel, wait_msg) = check_waiting_transit_leave(a, nx as f32, ny as f32);
        a.mark_mutated();
        return Ok(Walk5mStatePayload {
            x: nx as f32,
            y: ny as f32,
            angle: a.walk_5m_angle,
            moving: moved,
            run,
            blocked,
            goal: None,
            path_len: 0,
            waiting_cancelled: wait_cancel,
            entered_door: false,
            active_door: None,
            visible_actors: None,
            msg: wait_msg.unwrap_or_else(|| {
                if blocked {
                    "前方有牆垣、建物、水域或行人阻隔。".to_string()
                } else {
                    "邁步前行。".to_string()
                }
            }),
        });
    }

    Err(format!("未知的 5m 移動模式：{mode}"))
}

/// 不附帶周遭人物清單之相容包裝（供單元測試直接呼叫）。
pub fn handle_actor_move_5m_intent(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    a: &mut UnifiedMindBody,
    input: Move5mIntentInput<'_>,
) -> Result<Walk5mStatePayload, String> {
    handle_actor_move_5m_intent_with_bodies(world, doc, a, input, &[])
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::outer_island::town_5m_collision::{is_segment_walkable_5m, sample_5m_tile};
    use crate::grid::outer_island::town_5m_world::{OV_WALL, compiled_town_5m_world};

    #[test]
    fn wgh_streets_bridges_and_piers_walkable_while_buildings_walls_sea_and_stele_blocked() {
        let world = compiled_town_5m_world();
        let wgh_idx = world.town_by_slug["white_gull_harbor"];
        let [cx, cy] = world.towns[wgh_idx].tile;

        // Open street / plaza / White Gull Bridge / east wooden dock pier must be walkable.
        assert!(
            can_stand_at_5m(world, f64::from(cx) + 0.5, f64::from(cy) + 0.5),
            "WGH plaza center must be walkable"
        );
        assert!(
            can_stand_at_5m(world, f64::from(cx) + 0.5, f64::from(cy + 5) + 0.5),
            "White Gull Bridge over Zeon River must be walkable"
        );
        assert!(
            can_stand_at_5m(world, f64::from(cx + 11) + 0.5, f64::from(cy) + 0.5),
            "WGH eastern wooden dock pier must be walkable"
        );

        // Buildings, city walls, Zeon River off-bridge, open harbor sea, and plaza stele prop must be solid.
        assert!(
            !can_stand_at_5m(world, f64::from(cx - 1) + 0.5, f64::from(cy - 9) + 0.5),
            "Bal Forge building tile must be solid"
        );
        assert!(
            !can_stand_at_5m(world, f64::from(cx + 3) + 0.5, f64::from(cy - 15) + 0.5),
            "WGH north stone city wall must be solid"
        );
        assert!(
            !can_stand_at_5m(world, f64::from(cx + 3) + 0.5, f64::from(cy + 5) + 0.5),
            "Zeon River channel off-bridge must be solid"
        );
        assert!(
            !can_stand_at_5m(world, f64::from(cx + 30) + 0.5, f64::from(cy + 4) + 0.5),
            "East harbor sea must be solid"
        );
        assert!(
            !can_stand_at_5m(world, 28559.32, 18198.28),
            "WGH plaza stele prop must enforce circular collision"
        );
    }

    #[test]
    fn segment_validation_rejects_wall_clipping_and_astar_routes_around_building() {
        let world = compiled_town_5m_world();
        let wgh_idx = world.town_by_slug["white_gull_harbor"];
        let [cx, cy] = world.towns[wgh_idx].tile;

        // Find a real stone north-wall tile (dy = -15) whose inside (dy = -14) & outside (dy = -16) are both open ground.
        let wall_dx = (-9i32..=9)
            .find(|&dx| {
                let wt = sample_5m_tile(world, cx + dx, cy - 15);
                (wt.ov & OV_WALL) != 0
                    && can_stand_at_5m(world, f64::from(cx + dx) + 0.5, f64::from(cy - 14) + 0.5)
                    && can_stand_at_5m(world, f64::from(cx + dx) + 0.5, f64::from(cy - 16) + 0.5)
            })
            .expect("must find a north wall segment with walkable interior & exterior");
        let inside_wall = [f64::from(cx + wall_dx) + 0.5, f64::from(cy - 14) + 0.5];
        let outside_wall = [f64::from(cx + wall_dx) + 0.5, f64::from(cy - 16) + 0.5];
        assert!(
            !is_segment_walkable_5m(
                world,
                inside_wall[0],
                inside_wall[1],
                outside_wall[0],
                outside_wall[1],
            ),
            "straight segment clipping through north city wall must fail"
        );

        // Walking from plaza around Bal Forge (-1, -9) to smithy street (0, -10) must yield valid walkable waypoints.
        let path = plan_walk_5m_path(
            world,
            f64::from(cx - 2) + 0.5,
            f64::from(cy - 9) + 0.5,
            f64::from(cx + 1) + 0.5,
            f64::from(cy - 9) + 0.5,
        );
        assert!(path.len() >= 2, "A* should route around Bal Forge instead of straight through");
        for [px, py] in &path {
            assert!(
                can_stand_at_5m(world, *px, *py),
                "every A* waypoint ({px}, {py}) must be walkable"
            );
        }

        // Pushing straight north into the city wall via step_5m_dir must stop before the wall.
        let ([nx, ny], _, blocked) = step_5m_dir(
            world,
            f64::from(cx + wall_dx) + 0.5,
            f64::from(cy - 14) + 0.15,
            0.0,
            -1.0,
            1.2,
            false,
        );
        assert!(can_stand_at_5m(world, nx, ny));
        assert!(ny > f64::from(cy - 15) + 0.70, "must not penetrate north stone wall: ny={ny}");
        let _ = blocked;
    }

    #[test]
    fn move_5m_intent_and_hardened_pos_5m_enforce_server_collision_authority() {
        use crate::grid::outer_island::clock_and_lang::solar_clock_at;
        use crate::grid::outer_island::engine::load_static_world_doc;
        use crate::grid::outer_island::map_walk::handle_player_move_request;
        use crate::grid::outer_island::types::{IslandWorldDelta, UnifiedMindBody};

        let doc = load_static_world_doc();
        let world = compiled_town_5m_world();
        let wgh_idx = world.town_by_slug["white_gull_harbor"];
        let [cx, cy] = world.towns[wgh_idx].tile;
        let clk = solar_clock_at(1_760_000_000);

        let mut delta = IslandWorldDelta::default();
        let p = UnifiedMindBody {
            actor_id: "pl:col_test".to_string(),
            controller_id: Some("col_test".to_string()),
            display_name: "測試旅人".to_string(),
            node_id: "oi:white_gull_harbor:plaza".to_string(),
            setup_done: true,
            world_5m_xy: Some([cx as f32 + 0.5, cy as f32 + 0.5]),
            last_step_unix_ms: 1_760_000_000_000,
            ..UnifiedMindBody::default()
        };
        delta.actors.insert(p.actor_id.clone(), p);

        // 1. Hardened pos_5m must REJECT stepping into a building, sea, or jumping across a stone wall.
        assert!(
            handle_player_move_request(
                &doc,
                &mut delta,
                &clk,
                "pl:col_test",
                "",
                Some((cx - 1) as f32 + 0.5),
                Some((cy - 9) as f32 + 0.5),
                "pos_5m",
                None,
                1_760_000_001_000,
            )
            .is_err(),
            "pos_5m into Bal Forge building must be rejected"
        );
        assert!(
            handle_player_move_request(
                &doc,
                &mut delta,
                &clk,
                "pl:col_test",
                "",
                Some((cx + 30) as f32 + 0.5),
                Some((cy + 4) as f32 + 0.5),
                "pos_5m",
                None,
                1_760_000_001_000,
            )
            .is_err(),
            "pos_5m into open sea must be rejected"
        );

        let wall_dx = (-9i32..=9)
            .find(|&dx| {
                let wt = sample_5m_tile(world, cx + dx, cy - 15);
                (wt.ov & OV_WALL) != 0
                    && can_stand_at_5m(world, f64::from(cx + dx) + 0.5, f64::from(cy - 14) + 0.5)
                    && can_stand_at_5m(world, f64::from(cx + dx) + 0.5, f64::from(cy - 16) + 0.5)
            })
            .expect("open wall pair");
        delta.actors.get_mut("pl:col_test").unwrap().world_5m_xy =
            Some([(cx + wall_dx) as f32 + 0.5, (cy - 14) as f32 + 0.5]);
        assert!(
            handle_player_move_request(
                &doc,
                &mut delta,
                &clk,
                "pl:col_test",
                "",
                Some((cx + wall_dx) as f32 + 0.5),
                Some((cy - 16) as f32 + 0.5),
                "pos_5m",
                None,
                1_760_000_003_000,
            )
            .is_err(),
            "pos_5m jumping across north stone wall must be rejected"
        );

        // 2. Legal short step on open street succeeds.
        delta.actors.get_mut("pl:col_test").unwrap().world_5m_xy =
            Some([cx as f32 + 0.5, cy as f32 + 0.5]);
        assert!(
            handle_player_move_request(
                &doc,
                &mut delta,
                &clk,
                "pl:col_test",
                "",
                Some(cx as f32 + 1.2),
                Some(cy as f32 + 0.5),
                "pos_5m",
                None,
                1_760_000_004_000,
            )
            .is_ok(),
            "legal street step must succeed"
        );

        // 3. Server-authoritative intent_5m + step_5m moves along street and reaches goal without wall penetration.
        let a = delta.actors.get_mut("pl:col_test").unwrap();
        let start = handle_actor_move_5m_intent(
            world,
            &doc,
            a,
            Move5mIntentInput {
                mode: "intent_5m",
                gx: Some(cx as f32 + 4.5),
                gy: Some(cy as f32 + 0.5),
                run: true,
                now_ms: 1_760_000_005_000,
                real_unix: clk.real_unix,
            },
        )
        .expect("intent_5m on market avenue");
        assert!(start.moving);
        let mut t_ms = 1_760_000_005_000u64;
        let mut last = start;
        for _ in 0..40 {
            if !last.moving {
                break;
            }
            t_ms += 200;
            last = handle_actor_move_5m_intent(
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
            )
            .expect("step_5m");
            assert!(can_stand_at_5m(world, f64::from(last.x), f64::from(last.y)));
        }
        assert!(!last.moving, "should reach destination within 40 steps");
        assert!(
            (f64::from(last.x) - (f64::from(cx) + 4.5)).hypot(f64::from(last.y) - (f64::from(cy) + 0.5))
                < 0.25,
            "player must arrive near requested market avenue target: ({}, {})",
            last.x,
            last.y
        );

        // 4. vel_5m pushing north into stone wall must stay strictly inside walkable bounds.
        a.world_5m_xy = Some([(cx + wall_dx) as f32 + 0.5, (cy - 14) as f32 + 0.2]);
        a.walk_5m_last_tick_ms = t_ms;
        for _ in 0..8 {
            t_ms += 150;
            let st = handle_actor_move_5m_intent(
                world,
                &doc,
                a,
                Move5mIntentInput {
                    mode: "vel_5m",
                    gx: Some(0.0),
                    gy: Some(-1.0),
                    run: true,
                    now_ms: t_ms,
                    real_unix: clk.real_unix,
                },
            )
            .expect("vel_5m");
            assert!(can_stand_at_5m(world, f64::from(st.x), f64::from(st.y)));
            assert!(
                f64::from(st.y) > f64::from(cy - 15) + 0.70,
                "vel_5m must never penetrate north stone wall: y={}",
                st.y
            );
        }

        let stopped = handle_actor_move_5m_intent(
            world,
            &doc,
            a,
            Move5mIntentInput {
                mode: "stop_5m",
                gx: None,
                gy: None,
                run: false,
                now_ms: t_ms + 100,
                real_unix: clk.real_unix,
            },
        )
        .expect("stop_5m");
        assert!(!stopped.moving);
    }
}
