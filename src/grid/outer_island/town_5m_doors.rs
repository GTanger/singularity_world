//! 銀鷗島 5m×5m 伺服器權威門戶訊號索引與統一進門對接原語：
//! - 34 座聚落之建築與大門（含 711 棟民宅、酒館、店鋪、燈塔與烽火台）於 Rust 啟動時一次編譯為門戶訊號表；
//! - 玩家按門／點建築與 NPC 走進酒館／返家，皆呼叫同一套 `dock_actor_with_door` 與 `complete_actor_door_entry` 完成門戶對接。

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::Serialize;

use super::clock_and_lang::SolarClockSnapshot;
use super::movement::{apply_move_step, settlement_slug_for_node};
use super::town_5m_visibility::{
    build_visible_5m_actors, collect_nearby_outdoor_bodies, has_5m_sight_line,
};
use super::town_5m_walk::{
    Move5mIntentInput, Walk5mStatePayload, ensure_actor_outdoor_xy,
    handle_actor_move_5m_intent_with_bodies, resolve_node_anchor_5m,
};
use super::town_5m_world::{
    CompiledTown5mWorld, DOOR_E, DOOR_N, DOOR_S, DOOR_W, compiled_town_5m_world,
};
use super::types::{IslandWorldDelta, WorldStaticDoc};

pub const DOOR_DOCK_RANGE_TILES: f64 = 1.25;

#[derive(Debug, Clone, Serialize)]
pub struct DoorSignalPayload {
    pub door_id: String,
    pub node_id: String,
    pub label: String,
    pub kind: String,
    pub street_id: String,
    pub tx: i32,
    pub ty: i32,
    pub side: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side2: Option<u8>,
    pub bld: u8,
    pub stand_x: f32,
    pub stand_y: f32,
    pub can_enter: bool,
}

/// 伺服器端 34 聚落建築與門戶訊號索引（全城民宅、酒館、店鋪與燈塔 1:1 靜態綁定）。
pub struct Town5mDoorRegistry {
    by_node: HashMap<String, DoorSignalPayload>,
    by_town: HashMap<String, Vec<DoorSignalPayload>>,
}

static DOOR_REGISTRY: OnceLock<Town5mDoorRegistry> = OnceLock::new();

pub fn compiled_door_registry(doc: &WorldStaticDoc) -> &'static Town5mDoorRegistry {
    DOOR_REGISTRY.get_or_init(|| build_door_registry(compiled_town_5m_world(), doc))
}

impl Town5mDoorRegistry {
    pub fn door_for_node(&self, node_id: &str) -> Option<&DoorSignalPayload> {
        self.by_node.get(node_id)
    }

    pub fn doors_for_town(&self, slug: &str) -> &[DoorSignalPayload] {
        self.by_town.get(slug).map(Vec::as_slice).unwrap_or(&[])
    }

    /// 依角色真實 5m 座標檢測目前正立於哪一扇建築大門的門前對接區（絕不從側牆或背牆誤觸發）。
    pub fn detect_active_door(
        &self,
        world: &CompiledTown5mWorld,
        slug: &str,
        wx: f64,
        wy: f64,
    ) -> Option<DoorSignalPayload> {
        let doors = self.doors_for_town(slug);
        let mut best: Option<(f64, &DoorSignalPayload)> = None;
        for d in doors {
            if (f64::from(d.tx) + 0.5 - wx).abs() > 2.2
                || (f64::from(d.ty) + 0.5 - wy).abs() > 2.2
            {
                continue;
            }
            let mut sides = [d.side, 0u8];
            let side_count = if let Some(s2) = d.side2 {
                sides[1] = s2;
                2
            } else {
                1
            };
            for &side in &sides[..side_count] {
                let (dvx, dvy) = door_dir_vec(side);
                if dvx == 0.0 && dvy == 0.0 {
                    continue;
                }
                let door_x = f64::from(d.tx) + 0.5 + dvx * 0.5;
                let door_y = f64::from(d.ty) + 0.5 + dvy * 0.5;
                let outward = (wx - door_x) * dvx + (wy - door_y) * dvy;
                let lateral = ((wx - door_x) * (-dvy) + (wy - door_y) * dvx).abs();
                if (0.02..=0.68).contains(&outward) && lateral <= 0.48 {
                    let dist = outward.hypot(lateral);
                    if best.is_none_or(|(bd, _)| dist < bd)
                        && has_5m_sight_line(
                            world,
                            wx,
                            wy,
                            door_x + dvx * 0.15,
                            door_y + dvy * 0.15,
                        )
                    {
                        best = Some((dist, d));
                    }
                }
            }
        }
        best.map(|(_, d)| d.clone())
    }
}

#[inline]
pub fn door_dir_vec(side: u8) -> (f64, f64) {
    match side {
        DOOR_N => (0.0, -1.0),
        DOOR_E => (1.0, 0.0),
        DOOR_S => (0.0, 1.0),
        DOOR_W => (-1.0, 0.0),
        _ => (0.0, 0.0),
    }
}

/// 取得建築門戶前之標準對接落腳點（雙門塔樓自動選離角色較近的門側）。
pub fn door_approach_xy(door: &DoorSignalPayload, from_x: f64, from_y: f64) -> ([f64; 2], u8) {
    let mut chosen = door.side;
    let off = if door.side2.is_some() { 0.85 } else { 0.72 };
    if let Some(s2) = door.side2 {
        let (v1x, v1y) = door_dir_vec(door.side);
        let (v2x, v2y) = door_dir_vec(s2);
        let p1x = f64::from(door.tx) + 0.5 + v1x * off;
        let p1y = f64::from(door.ty) + 0.5 + v1y * off;
        let p2x = f64::from(door.tx) + 0.5 + v2x * off;
        let p2y = f64::from(door.ty) + 0.5 + v2y * off;
        if (from_x - p2x).hypot(from_y - p2y) < (from_x - p1x).hypot(from_y - p1y) {
            chosen = s2;
        }
    }
    let (dvx, dvy) = door_dir_vec(chosen);
    let sx = f64::from(door.tx) + 0.5 + dvx * off;
    let sy = f64::from(door.ty) + 0.5 + dvy * off;
    ([sx, sy], chosen)
}

fn short_door_label(raw: &str) -> String {
    let s = raw.trim();
    if let Some((_, tail)) = s.rsplit_once('・') {
        tail.trim().to_string()
    } else if let Some((_, tail)) = s.rsplit_once('·') {
        tail.trim().to_string()
    } else {
        s.to_string()
    }
}

fn is_outer_expansion_street(street_id: &str) -> bool {
    matches!(
        street_id,
        "oi:white_gull_harbor:south_suburb_st"
            | "oi:white_gull_harbor:wagon_wright_ln"
            | "oi:white_gull_harbor:outer_shipyard_ln"
            | "oi:white_gull_harbor:salt_kiln_ln"
            | "oi:gull_tail_port:outer_fishmarket_ln"
            | "oi:gull_tail_port:hull_repair_ln"
            | "oi:gull_tail_port:salt_pan_ln"
            | "oi:gull_tail_port:south_cape_fishery_ln"
            | "oi:west_strait_ferry:north_barge_ln"
            | "oi:west_strait_ferry:shallow_ferry_ln"
            | "oi:west_strait_ferry:strait_warehouse_ln"
            | "oi:greypine_post:relay_stable_ln"
            | "oi:greypine_post:greypine_lumber_ln"
            | "oi:greypine_post:warm_slope_herb_ln"
            | "oi:north_cape_beacon:leeward_cliff_ln"
            | "oi:north_cape_beacon:whale_oil_store_ln"
    )
}

fn build_door_registry(world: &CompiledTown5mWorld, doc: &WorldStaticDoc) -> Town5mDoorRegistry {
    let mut by_node: HashMap<String, DoorSignalPayload> = HashMap::new();
    let mut by_town: HashMap<String, Vec<DoorSignalPayload>> = HashMap::new();

    for bp in &world.blueprints {
        let prefix = format!("oi:{}:", bp.slug);
        let mut town_nodes: Vec<(&str, &str, &str, &str)> = doc
            .nodes
            .values()
            .filter(|n| {
                n.id.starts_with(&prefix) && n.indoor && !n.dungeon && n.kind != "inn_room"
            })
            .filter_map(|n| {
                let street_id = n
                    .exits
                    .iter()
                    .find(|e| {
                        doc.nodes
                            .get(&e.to)
                            .is_some_and(|s| !s.indoor && !s.dungeon)
                    })
                    .map(|e| e.to.as_str())?;
                Some((n.id.as_str(), n.name.as_str(), n.kind.as_str(), street_id))
            })
            .collect();
        town_nodes.sort_by(|a, b| a.0.cmp(b.0));

        let mut perm_by_node: HashMap<&str, &super::town_5m_world::Town5mDoor> = HashMap::new();
        for (_, d) in &bp.permanent_doors.entries {
            if let Some(ref nid) = d.node_id {
                perm_by_node.insert(nid.as_str(), d);
            }
        }

        let mut used_coords: HashSet<(i32, i32)> = HashSet::new();
        let mut doors_out: Vec<DoorSignalPayload> = Vec::new();
        let mut res_nodes: Vec<(&str, &str, &str, &str)> = Vec::new();

        for &(nid, name, kind, street_id) in &town_nodes {
            if let Some(pd) = perm_by_node.get(nid) {
                let side2 = if matches!(
                    nid,
                    "oi:white_gull_harbor:north_lighthouse" | "oi:white_gull_harbor:south_beacon"
                ) {
                    Some(DOOR_E)
                } else {
                    None
                };
                let (dvx, dvy) = door_dir_vec(pd.side);
                let off = if side2.is_some() { 0.85 } else { 0.72 };
                let payload = DoorSignalPayload {
                    door_id: format!("door:{nid}"),
                    node_id: nid.to_string(),
                    label: short_door_label(if name.is_empty() { &pd.label } else { name }),
                    kind: kind.to_string(),
                    street_id: street_id.to_string(),
                    tx: pd.tx,
                    ty: pd.ty,
                    side: pd.side,
                    side2,
                    bld: pd.bld,
                    stand_x: (f64::from(pd.tx) + 0.5 + dvx * off) as f32,
                    stand_y: (f64::from(pd.ty) + 0.5 + dvy * off) as f32,
                    can_enter: true,
                };
                used_coords.insert((pd.tx, pd.ty));
                by_node.insert(nid.to_string(), payload.clone());
                doors_out.push(payload);
                continue;
            }
            let sub_key = nid.strip_prefix(&prefix).unwrap_or("");
            if !sub_key.is_empty()
                && let Some(rd) = bp.shop_doors_by_key.get(sub_key)
            {
                let (dvx, dvy) = door_dir_vec(rd.side);
                let payload = DoorSignalPayload {
                    door_id: format!("door:{nid}"),
                    node_id: nid.to_string(),
                    label: short_door_label(if name.is_empty() { &rd.label } else { name }),
                    kind: kind.to_string(),
                    street_id: street_id.to_string(),
                    tx: rd.tx,
                    ty: rd.ty,
                    side: rd.side,
                    side2: None,
                    bld: rd.bld,
                    stand_x: (f64::from(rd.tx) + 0.5 + dvx * 0.72) as f32,
                    stand_y: (f64::from(rd.ty) + 0.5 + dvy * 0.72) as f32,
                    can_enter: true,
                };
                used_coords.insert((rd.tx, rd.ty));
                by_node.insert(nid.to_string(), payload.clone());
                doors_out.push(payload);
                continue;
            }
            res_nodes.push((nid, name, kind, street_id));
        }

        if !res_nodes.is_empty() && !bp.houses.is_empty() {
            let mut used_h = vec![false; bp.houses.len()];
            for (idx, h) in bp.houses.iter().enumerate() {
                if used_coords.contains(&(h.tx, h.ty)) {
                    used_h[idx] = true;
                }
            }
            let mut lane_groups: HashMap<&str, Vec<(&str, &str, &str, &str)>> = HashMap::new();
            let mut lane_order: Vec<&str> = Vec::new();
            for item in res_nodes {
                let gk = if item.3.is_empty() { "_default" } else { item.3 };
                if !lane_groups.contains_key(gk) {
                    lane_order.push(gk);
                }
                lane_groups.entry(gk).or_default().push(item);
            }
            let mut rr_doors: Vec<(&str, &str, &str, &str)> = Vec::new();
            let mut round_idx = 0usize;
            loop {
                let mut more = false;
                for &lane in &lane_order {
                    if let Some(arr) = lane_groups.get(lane)
                        && round_idx < arr.len()
                    {
                        rr_doors.push(arr[round_idx]);
                        if round_idx + 1 < arr.len() {
                            more = true;
                        }
                    }
                }
                if !more {
                    break;
                }
                round_idx += 1;
            }

            let mut anchor_cache: HashMap<&str, [f64; 2]> = HashMap::new();
            for (nid, name, kind, street_id) in rr_doors {
                let st_anchor = *anchor_cache
                    .entry(street_id)
                    .or_insert_with(|| resolve_node_anchor_5m(world, doc, street_id));
                let want_outer = is_outer_expansion_street(street_id);
                let has_zone_match = bp
                    .houses
                    .iter()
                    .enumerate()
                    .any(|(i, h)| !used_h[i] && h.is_outer == want_outer);
                let mut best_idx: Option<usize> = None;
                let mut best_dist = f64::INFINITY;
                for (hi, bh) in bp.houses.iter().enumerate() {
                    if used_h[hi] {
                        continue;
                    }
                    if has_zone_match && bh.is_outer != want_outer {
                        continue;
                    }
                    let hd = (f64::from(bh.tx) + 0.5 - st_anchor[0])
                        .hypot(f64::from(bh.ty) + 0.5 - st_anchor[1]);
                    let better = match best_idx {
                        None => true,
                        Some(bi) => {
                            let prev = &bp.houses[bi];
                            hd < best_dist - 1e-6
                                || ((hd - best_dist).abs() <= 1e-6
                                    && (bh.tx < prev.tx
                                        || (bh.tx == prev.tx && bh.ty < prev.ty)))
                        }
                    };
                    if better {
                        best_dist = hd;
                        best_idx = Some(hi);
                    }
                }
                if let Some(bi) = best_idx {
                    used_h[bi] = true;
                    let bh = &bp.houses[bi];
                    let (dvx, dvy) = door_dir_vec(bh.door);
                    let payload = DoorSignalPayload {
                        door_id: format!("door:{nid}"),
                        node_id: nid.to_string(),
                        label: short_door_label(if name.is_empty() { "屋舍" } else { name }),
                        kind: kind.to_string(),
                        street_id: street_id.to_string(),
                        tx: bh.tx,
                        ty: bh.ty,
                        side: bh.door,
                        side2: None,
                        bld: bh.bld,
                        stand_x: (f64::from(bh.tx) + 0.5 + dvx * 0.72) as f32,
                        stand_y: (f64::from(bh.ty) + 0.5 + dvy * 0.72) as f32,
                        can_enter: true,
                    };
                    used_coords.insert((bh.tx, bh.ty));
                    by_node.insert(nid.to_string(), payload.clone());
                    doors_out.push(payload);
                }
            }
        }
        by_town.insert(bp.slug.clone(), doors_out);
    }

    Town5mDoorRegistry { by_node, by_town }
}

/// 統一門戶對接完成器（玩家與 NPC 共用同一進門核心：驗證門鎖與規則後切入室內節點、紀錄進門方位並清空戶外步履）。
pub fn complete_actor_door_entry(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    target_door_node: &str,
) -> Result<String, String> {
    let enter_side_hint: Option<String> = compiled_door_registry(doc)
        .door_for_node(target_door_node)
        .and_then(|door| {
            let cur = delta.actors.get(aid)?.world_5m_xy?;
            let (_, side_code) = door_approach_xy(door, f64::from(cur[0]), f64::from(cur[1]));
            let ch = match side_code {
                DOOR_N => "N",
                DOOR_E => "E",
                DOOR_S => "S",
                DOOR_W => "W",
                _ => return None,
            };
            Some(ch.to_string())
        });
    let msg = apply_move_step(doc, delta, clock, aid, target_door_node, 0)?;
    if let Some(a) = delta.actors.get_mut(aid) {
        a.walk_5m_path.clear();
        a.walk_5m_pending_door = None;
        a.walk_5m_run = false;
        a.walk_waypoints.clear();
        a.walk_goal_enter_node = None;
        a.indoor_1m.node_id = None;
        a.indoor_1m.xy = None;
        a.indoor_1m.path.clear();
        a.indoor_1m.pending_door = None;
        a.indoor_1m.enter_side = enter_side_hint;
        if a.route_plan.front().map(String::as_str) == Some(target_door_node) {
            a.route_plan.pop_front();
        }
        a.mark_mutated();
    }
    Ok(msg)
}

/// 統一門戶訊號對接入口（玩家按門／點酒館與 NPC 走進酒館皆走此函式）：
/// - 若已身處門前對接距離且視線無阻，立即對接門戶訊號踏入室內；
/// - 若尚在街尾，伺服器自動規劃 5m A* 走至該扇大門前並掛上 `walk_5m_pending_door`，抵達門口瞬間自動完成對接！
pub fn dock_actor_with_door(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    target_door_node: &str,
    run: bool,
    now_ms: u64,
) -> Result<Walk5mStatePayload, String> {
    let Some(dst_node) = doc.nodes.get(target_door_node) else {
        return Err("找不到對應的門戶訊號。".to_string());
    };
    if !dst_node.indoor || dst_node.dungeon || dst_node.kind == "inn_room" {
        return Err("目標節點不是可對接的戶外建築大門。".to_string());
    }
    let registry = compiled_door_registry(doc);
    let door = registry
        .door_for_node(target_door_node)
        .cloned()
        .ok_or_else(|| "這棟建築目前沒有對外開啟的門戶訊號。".to_string())?;

    let cur = {
        let a = delta
            .actors
            .get_mut(aid)
            .ok_or_else(|| "請先向港務官核對通行身分。".to_string())?;
        if !a.setup_done {
            return Err("請先在港務登岸木冊留下你的名號與來歷。".to_string());
        }
        if a.active_skirmish.is_some() {
            return Err("眼前正與敵手短兵對峙，無法推門入內！".to_string());
        }
        if a.active_transit.is_some() {
            return Err("你正坐在車船座艙內趕路，請先下車再推門。".to_string());
        }
        if doc
            .nodes
            .get(&a.node_id)
            .is_some_and(|n| n.indoor || n.dungeon)
        {
            return Err("你已經身處室內，請先出門再對接其他門戶。".to_string());
        }
        let xy = ensure_actor_outdoor_xy(world, doc, a);
        a.last_active_unix = clock.real_unix;
        xy
    };

    let ([stand_x, stand_y], _) = door_approach_xy(&door, cur[0], cur[1]);
    let dist_stand = (cur[0] - stand_x).hypot(cur[1] - stand_y);
    let dist_tile =
        (cur[0] - (f64::from(door.tx) + 0.5)).hypot(cur[1] - (f64::from(door.ty) + 0.5));
    let at_doorway = (dist_stand <= DOOR_DOCK_RANGE_TILES || dist_tile <= 1.55)
        && has_5m_sight_line(world, cur[0], cur[1], stand_x, stand_y);

    if at_doorway {
        let enter_msg = complete_actor_door_entry(doc, delta, clock, aid, target_door_node)?;
        let (fx, fy, ang) =
            delta
                .actors
                .get(aid)
                .map_or((stand_x as f32, stand_y as f32, 0.0), |a| {
                    let [x, y] = a.world_5m_xy.unwrap_or([stand_x as f32, stand_y as f32]);
                    (x, y, a.walk_5m_angle)
                });
        return Ok(Walk5mStatePayload {
            x: fx,
            y: fy,
            angle: ang,
            moving: false,
            run: false,
            blocked: false,
            goal: None,
            path_len: 0,
            waiting_cancelled: false,
            entered_door: true,
            active_door: None,
            visible_actors: Some(Vec::new()),
            msg: enter_msg,
        });
    }

    let bodies = collect_nearby_outdoor_bodies(world, doc, delta, aid, cur[0], cur[1], 4.5);
    let mut state = {
        let a = delta
            .actors
            .get_mut(aid)
            .ok_or_else(|| "找不到角色資料。".to_string())?;
        let mut res = handle_actor_move_5m_intent_with_bodies(
            world,
            doc,
            a,
            Move5mIntentInput {
                mode: "intent_5m",
                gx: Some(stand_x as f32),
                gy: Some(stand_y as f32),
                run,
                now_ms,
                real_unix: clock.real_unix,
            },
            &bodies,
        )?;
        a.walk_5m_pending_door = Some(target_door_node.to_string());
        res.msg = format!("邁步走向【{}】門前。", door.label);
        res
    };

    let post_dist = (f64::from(state.x) - stand_x).hypot(f64::from(state.y) - stand_y);
    if !state.moving && !state.blocked && post_dist <= DOOR_DOCK_RANGE_TILES {
        let enter_msg = complete_actor_door_entry(doc, delta, clock, aid, target_door_node)?;
        state.entered_door = true;
        state.active_door = None;
        state.visible_actors = Some(Vec::new());
        state.msg = enter_msg;
        return Ok(state);
    }

    if let Some(viewer) = delta.actors.get(aid) {
        let slug = doc
            .nodes
            .get(&viewer.node_id)
            .and_then(|n| settlement_slug_for_node(doc, n));
        state.active_door = slug.as_deref().and_then(|s| {
            registry.detect_active_door(world, s, f64::from(state.x), f64::from(state.y))
        });
        state.visible_actors = Some(build_visible_5m_actors(world, doc, delta, viewer));
    }
    Ok(state)
}

/// 玩家在 `step_5m` 抵達 `walk_5m_pending_door` 時自動完成門戶對接（與 NPC 走進酒館共用同一邏輯）。
pub fn maybe_complete_pending_door_after_step(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    state: &mut Walk5mStatePayload,
) {
    let pending_opt = delta
        .actors
        .get(aid)
        .and_then(|a| a.walk_5m_pending_door.clone());
    let Some(target_door) = pending_opt else {
        return;
    };
    if state.blocked {
        if let Some(a) = delta.actors.get_mut(aid) {
            a.walk_5m_pending_door = None;
        }
        return;
    }
    let registry = compiled_door_registry(doc);
    let Some(door) = registry.door_for_node(&target_door) else {
        if let Some(a) = delta.actors.get_mut(aid) {
            a.walk_5m_pending_door = None;
        }
        return;
    };
    let fx = f64::from(state.x);
    let fy = f64::from(state.y);
    let ([stand_x, stand_y], _) = door_approach_xy(door, fx, fy);
    let dist_stand = (fx - stand_x).hypot(fy - stand_y);
    let dist_tile =
        (fx - (f64::from(door.tx) + 0.5)).hypot(fy - (f64::from(door.ty) + 0.5));
    if (dist_stand <= DOOR_DOCK_RANGE_TILES || (!state.moving && dist_tile <= 1.65))
        && has_5m_sight_line(world, fx, fy, stand_x, stand_y)
    {
        match complete_actor_door_entry(doc, delta, clock, aid, &target_door) {
            Ok(enter_msg) => {
                state.moving = false;
                state.path_len = 0;
                state.goal = None;
                state.entered_door = true;
                state.active_door = None;
                state.visible_actors = Some(Vec::new());
                state.msg = enter_msg;
            }
            Err(err_msg) => {
                if let Some(a) = delta.actors.get_mut(aid) {
                    a.walk_5m_pending_door = None;
                }
                state.moving = false;
                state.path_len = 0;
                state.goal = None;
                state.blocked = true;
                state.msg = err_msg;
            }
        }
    } else if !state.moving
        && let Some(a) = delta.actors.get_mut(aid)
    {
        a.walk_5m_pending_door = None;
    }
}

/// 單一權威入口：處理玩家 5m 移動與門戶對接意圖（`intent_5m` / `step_5m` / `vel_5m` / `stop_5m` / `door_dock`），
/// 含人物實體碰撞裁決、抵達門前自動進門、以及最新 56m+LOS 可見人物與門戶訊號回傳。
pub fn dispatch_actor_5m_intent(
    world: &CompiledTown5mWorld,
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    mode: &str,
    target_node: &str,
    gx: Option<f32>,
    gy: Option<f32>,
    run: bool,
    now_ms: u64,
) -> Result<Walk5mStatePayload, String> {
    if mode == "door_dock" {
        return dock_actor_with_door(world, doc, delta, clock, aid, target_node, run, now_ms);
    }

    let cur_xy = delta.actors.get(aid).map(|a| {
        a.world_5m_xy
            .map(|[x, y]| [f64::from(x), f64::from(y)])
            .unwrap_or_else(|| resolve_node_anchor_5m(world, doc, &a.node_id))
    });
    let bodies = if let Some([cx, cy]) = cur_xy {
        collect_nearby_outdoor_bodies(world, doc, delta, aid, cx, cy, 4.5)
    } else {
        Vec::new()
    };

    let mut state = {
        let a = delta
            .actors
            .get_mut(aid)
            .ok_or_else(|| "請先向港務官核對通行身分。".to_string())?;
        let out = handle_actor_move_5m_intent_with_bodies(
            world,
            doc,
            a,
            Move5mIntentInput {
                mode,
                gx,
                gy,
                run,
                now_ms,
                real_unix: clock.real_unix,
            },
            &bodies,
        )?;
        if out.waiting_cancelled {
            super::movement::push_breath(a, out.msg.clone());
        }
        out
    };

    if mode == "step_5m" {
        maybe_complete_pending_door_after_step(world, doc, delta, clock, aid, &mut state);
    }

    if !state.entered_door
        && let Some(viewer) = delta.actors.get(aid)
    {
        let registry = compiled_door_registry(doc);
        let slug = doc
            .nodes
            .get(&viewer.node_id)
            .and_then(|n| settlement_slug_for_node(doc, n));
        state.active_door = slug.as_deref().and_then(|s| {
            registry.detect_active_door(world, s, f64::from(state.x), f64::from(state.y))
        });
        state.visible_actors = Some(build_visible_5m_actors(world, doc, delta, viewer));
    }

    Ok(state)
}

