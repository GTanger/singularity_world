//! 野外動態踏痕系統（人、車踏出來的路徑）：
//! - 城內鋪設石板路屬人工建築，不計入野外泥土踏痕；
//! - 城外野外預設零畫線，僅隨真實居民／玩家步行（+2）與陸路篷車滾壓（+14）累積踏痕熱度；
//! - 無人車經過時，隨每日草木自然再生遞減（-max(1, heat/25)）直至歸零自動清除，還原純草地。

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use super::clock_and_lang::SolarClockSnapshot;
use super::movement::{push_breath, take_clean_carry_items};
use super::types::{
    IslandWorldDelta, SpatialNodeDef, TransitVehicleState, UnifiedMindBody, WorldStaticDoc,
};

pub const TREAD_FOOT_STEP: u16 = 2;
pub const TREAD_CART_ROLL: u16 = 14;
pub const TREAD_HEAT_CAP: u16 = 1000;
pub const TREAD_VISIBLE_MIN: u16 = 14;

/// 判斷該空間節點是否屬於五大主鎮內部人工鋪設石板區。
fn is_major_town_paved_interior(nd: &SpatialNodeDef) -> bool {
    if nd.dungeon || nd.indoor {
        return true;
    }
    let is_major_prefix = nd.id.starts_with("oi:white_gull_harbor:")
        || nd.id.starts_with("oi:gull_tail_port:")
        || nd.id.starts_with("oi:west_strait_ferry:")
        || nd.id.starts_with("oi:greypine_post:")
        || nd.id.starts_with("oi:north_cape_beacon:");
    if !is_major_prefix {
        return false;
    }
    // 城門本身可視作城外路徑接點，其餘城內街巷／廣場／碼頭屬人工石板鋪面
    !matches!(
        nd.kind.as_str(),
        "gate" | "road" | "wild" | "village_gate" | "quarantine_post"
    )
}

/// 判斷 `(from_id, to_id)` 是否為可留下野外踏痕的露天陸路區段。
pub fn is_wild_tread_segment(doc: &WorldStaticDoc, from_id: &str, to_id: &str) -> bool {
    if from_id == to_id {
        return false;
    }
    let (Some(a), Some(b)) = (doc.nodes.get(from_id), doc.nodes.get(to_id)) else {
        return false;
    };
    if a.dungeon || b.dungeon || a.indoor || b.indoor || a.kind == "dock" || b.kind == "dock" {
        return false;
    }
    // 兩端皆在主鎮石板城內則不留泥土踏痕
    if is_major_town_paved_interior(a) && is_major_town_paved_interior(b) {
        return false;
    }
    // 過近的同點座標（如虛擬同點）忽略
    let dx = a.pos[0] - b.pos[0];
    let dy = a.pos[1] - b.pos[1];
    (dx * dx + dy * dy) >= 0.0004
}

/// 正規化無向區段鍵（`min|max`）。
pub fn canonical_tread_edge_key(a: &str, b: &str) -> String {
    if a <= b {
        format!("{a}|{b}")
    } else {
        format!("{b}|{a}")
    }
}

/// 記錄一次真實步行或陸路篷車滾壓之踏痕熱度。
pub fn record_tread_pass(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    from_id: &str,
    to_id: &str,
    weight: u16,
) -> bool {
    if weight == 0 || !is_wild_tread_segment(doc, from_id, to_id) {
        return false;
    }
    let key = canonical_tread_edge_key(from_id, to_id);
    let entry = delta.tread_heat.entry(key).or_insert(0);
    let next = entry.saturating_add(weight).min(TREAD_HEAT_CAP);
    if next != *entry {
        *entry = next;
        delta.extras_dirty = true;
        return true;
    }
    false
}

/// 每日草木自然再生消退：未持續有人車經過之路徑逐日淡化，歸零即自台帳移除還原荒野。
pub fn decay_tread_heat_daily(delta: &mut IslandWorldDelta) -> usize {
    if delta.tread_heat.is_empty() {
        return 0;
    }
    let mut removed = 0usize;
    let mut changed = false;
    let mut next_map: BTreeMap<String, u16> = BTreeMap::new();
    for (k, &v) in &delta.tread_heat {
        let drop = (v / 25).max(1);
        let nv = v.saturating_sub(drop);
        if nv > 0 {
            next_map.insert(k.clone(), nv);
        } else {
            removed += 1;
        }
        if nv != v {
            changed = true;
        }
    }
    if changed {
        delta.tread_heat = next_map;
        delta.extras_dirty = true;
    }
    removed
}

/// 首次啟用動態踏痕時，嚴格依「現正運行的陸路篷車路線與在途居民」推演既有生活磨耗
/// （絕不預畫無人走過的荒野路線；未運行車馬或無人往來處維持 0）。
pub fn ensure_tread_heat_seeded_once(doc: &WorldStaticDoc, delta: &mut IslandWorldDelta) {
    if delta.tread_heat_seeded {
        return;
    }
    delta.tread_heat_seeded = true;
    delta.extras_dirty = true;

    // 1. 依現有陸路篷車實際行駛路線，給予長期通車壓實度（海駁 mode="barge" 不留陸痕）
    let land_routes: Vec<Vec<String>> = delta
        .transit_vehicles
        .iter()
        .filter(|v| v.mode == "carriage" && v.route_nodes.len() >= 2)
        .map(|v| v.route_nodes.clone())
        .collect();
    for route in land_routes {
        for pair in route.windows(2) {
            let _ = record_tread_pass(doc, delta, &pair[0], &pair[1], 180);
        }
    }

    // 2. 依當前活態居民實際規劃路線（route_plan）疊加真實步行踏痕
    let actor_routes: Vec<(String, Vec<String>)> = delta
        .actors
        .values()
        .filter(|a| a.alive && a.setup_done && !a.route_plan.is_empty())
        .map(|a| (a.node_id.clone(), a.route_plan.iter().cloned().collect()))
        .collect();
    for (start, plan) in actor_routes {
        let mut prev = start;
        for next in plan {
            let _ = record_tread_pass(doc, delta, &prev, &next, TREAD_FOOT_STEP * 6);
            prev = next;
        }
    }
}

/// 輸出輕量前端繪製用踏痕陣列：`[[ax0, ay0, ax1, ay1, heat], ...]`（僅含達可見門檻之真實區段）。
pub fn build_tread_traces_json(doc: &WorldStaticDoc, delta: &IslandWorldDelta) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for (key, &heat) in &delta.tread_heat {
        if heat < TREAD_VISIBLE_MIN {
            continue;
        }
        let Some((a_id, b_id)) = key.split_once('|') else {
            continue;
        };
        let (Some(na), Some(nb)) = (doc.nodes.get(a_id), doc.nodes.get(b_id)) else {
            continue;
        };
        if na.dungeon || nb.dungeon {
            continue;
        }
        out.push(json!([
            (na.pos[0] * 100.0).round() / 100.0,
            (na.pos[1] * 100.0).round() / 100.0,
            (nb.pos[0] * 100.0).round() / 100.0,
            (nb.pos[1] * 100.0).round() / 100.0,
            heat
        ]));
    }
    out
}

/// 輸出玩家已探索地塊內之可見踏痕陣列：`[[ax0, ay0, ax1, ay1, heat], ...]`（嚴禁洩漏迷霧外未探索區動態）。
pub fn build_viewer_tread_traces_json(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
) -> Vec<Value> {
    let cur_cell = doc.nodes.get(&viewer.node_id).map(|n| n.cell_id);
    let mut out: Vec<Value> = Vec::new();
    for (key, &heat) in &delta.tread_heat {
        if heat < TREAD_VISIBLE_MIN {
            continue;
        }
        let Some((a_id, b_id)) = key.split_once('|') else {
            continue;
        };
        let (Some(na), Some(nb)) = (doc.nodes.get(a_id), doc.nodes.get(b_id)) else {
            continue;
        };
        if na.dungeon || nb.dungeon {
            continue;
        }
        let seen_a =
            Some(na.cell_id) == cur_cell || viewer.known_state_cells.contains(&na.cell_id);
        let seen_b =
            Some(nb.cell_id) == cur_cell || viewer.known_state_cells.contains(&nb.cell_id);
        if !seen_a && !seen_b {
            continue;
        }
        out.push(json!([
            (na.pos[0] * 100.0).round() / 100.0,
            (na.pos[1] * 100.0).round() / 100.0,
            (nb.pos[0] * 100.0).round() / 100.0,
            (nb.pos[1] * 100.0).round() / 100.0,
            heat
        ]));
    }
    out
}

fn serialize_live_vehicle_json(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    v: &TransitVehicleState,
) -> Option<Value> {
    let rlen = v.route_nodes.len();
    if rlen == 0 {
        return None;
    }
    let cur_idx = v.route_idx.min(rlen - 1);
    let cur_nid = &v.route_nodes[cur_idx];
    let cur_nd = doc.nodes.get(cur_nid)?;
    let next_idx = if rlen <= 1 {
        cur_idx
    } else if v.forward {
        if cur_idx + 1 < rlen {
            cur_idx + 1
        } else {
            cur_idx.saturating_sub(1)
        }
    } else if cur_idx > 0 {
        cur_idx - 1
    } else {
        (cur_idx + 1).min(rlen - 1)
    };
    let next_nid = &v.route_nodes[next_idx];
    let next_nd = doc.nodes.get(next_nid).unwrap_or(cur_nd);
    let dest_nid = if v.forward {
        v.route_nodes.last().map_or(cur_nid.as_str(), String::as_str)
    } else {
        v.route_nodes.first().map_or(cur_nid.as_str(), String::as_str)
    };
    let dest_name = doc
        .nodes
        .get(dest_nid)
        .map_or("終點", |n| n.name.split('・').next().unwrap_or(&n.name));

    let mut cargo_counts: BTreeMap<&str, u32> = BTreeMap::new();
    for c in &v.cargo_hold {
        if c.count > 0 {
            *cargo_counts.entry(c.name_zh.as_str()).or_insert(0) += c.count;
        }
    }
    let cargo_summary: String = cargo_counts
        .into_iter()
        .take(2)
        .map(|(nm, cnt)| format!("{nm}×{cnt}"))
        .collect::<Vec<_>>()
        .join("、");

    let route_blocked = v.mode == "carriage"
        && super::live_land::is_bridge_washed_out(delta, next_nd.cell_id);

    Some(json!({
        "vehicle_id": v.vehicle_id,
        "line_id": v.line_id,
        "name_zh": v.name_zh,
        "mode": v.mode,
        "fare_copper": v.fare_copper,
        "node_id": cur_nd.id,
        "node_name": cur_nd.name,
        "pos": [
            (cur_nd.pos[0] * 100.0).round() / 100.0,
            (cur_nd.pos[1] * 100.0).round() / 100.0
        ],
        "next_node_id": next_nd.id,
        "next_node_name": next_nd.name,
        "next_pos": [
            (next_nd.pos[0] * 100.0).round() / 100.0,
            (next_nd.pos[1] * 100.0).round() / 100.0
        ],
        "dest_name": dest_name,
        "cargo_crates": v.cargo_hold.len(),
        "cargo_summary": cargo_summary,
        "passenger_count": v.passengers.len(),
        "route_blocked": route_blocked,
    }))
}

/// 輸出全島即時實體車船（供上帝觀測台與測試用，絕不直接暴露於主遊戲玩家端點）。
pub fn build_live_transit_vehicles_json(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
) -> Vec<Value> {
    delta
        .transit_vehicles
        .iter()
        .filter_map(|v| serialize_live_vehicle_json(doc, delta, v))
        .collect()
}

/// 輸出主遊戲玩家「真實目視邊界內」之即時車船（伺服器端 AOI 裁切，視野外車船絕不離開伺服器）：
/// - 玩家位於室內／地牢且未乘車時回傳空清單；
/// - 玩家搭乘中之載具必保留；
/// - 戶外僅下發位於當前節點或直接相連（1-hop）戶外節點之實體車船。
pub fn build_viewer_live_transit_vehicles_json(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
) -> Vec<Value> {
    let riding_vid = viewer
        .active_transit
        .as_ref()
        .map(|t| t.vehicle_id.as_str());
    let cur_node = doc.nodes.get(&viewer.node_id);
    let in_enclosed = cur_node.is_none_or(|n| n.indoor || n.dungeon);
    if in_enclosed && riding_vid.is_none() {
        return Vec::new();
    }

    let mut visible_nodes: HashSet<&str> = HashSet::new();
    if let Some(nd) = cur_node
        && !nd.indoor
        && !nd.dungeon
    {
        visible_nodes.insert(nd.id.as_str());
        for ex in &nd.exits {
            if let Some(adj) = doc.nodes.get(&ex.to)
                && !adj.indoor
                && !adj.dungeon
            {
                visible_nodes.insert(adj.id.as_str());
            }
        }
    }

    let mut out = Vec::new();
    for v in &delta.transit_vehicles {
        let is_riding = riding_vid == Some(v.vehicle_id.as_str());
        let in_sight = if is_riding {
            true
        } else {
            v.route_nodes
                .get(v.route_idx.min(v.route_nodes.len().saturating_sub(1)))
                .is_some_and(|nid| visible_nodes.contains(nid.as_str()))
        };
        if !in_sight {
            continue;
        }
        if let Some(val) = serialize_live_vehicle_json(doc, delta, v) {
            out.push(val);
        }
    }
    out
}

/// 依真實 `tread_heat` 與即時車馬動向，回傳單一野外出口之 `(熱度, 體感踏痕提示)`。
pub fn build_exit_tread_cue(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    from_id: &str,
    to_id: &str,
) -> (u16, Option<String>) {
    if !is_wild_tread_segment(doc, from_id, to_id) {
        return (0, None);
    }
    let key = canonical_tread_edge_key(from_id, to_id);
    let heat = delta.tread_heat.get(&key).copied().unwrap_or(0);
    let carriage_nearby = delta.transit_vehicles.iter().any(|v| {
        if v.mode != "carriage" {
            return false;
        }
        v.route_nodes
            .get(v.route_idx)
            .is_some_and(|nid| nid == to_id || nid == from_id)
            && v.route_nodes.iter().any(|nid| nid == to_id)
    });
    let cue = if carriage_nearby && heat >= 60 {
        Some("草地壓出新鮮雙輪車轍・隱約聽見前方車軸轆轆".to_string())
    } else if heat >= 160 {
        Some("重篷車反覆壓出清晰雙轍・地面微露泥痕".to_string())
    } else if heat >= 60 {
        Some("草葉倒伏踏出熟徑・往來腳印仍新".to_string())
    } else if heat >= TREAD_VISIBLE_MIN {
        Some("露草微折・留有一串淺淺行跡".to_string())
    } else {
        doc.nodes.get(to_id).and_then(|dst| {
            matches!(dst.kind.as_str(), "wild" | "road")
                .then(|| "荒草齊膝・未見近期人車踏痕".to_string())
        })
    };
    (heat, cue)
}

fn is_trackable_outdoor_node(doc: &WorldStaticDoc, node: &SpatialNodeDef) -> bool {
    if node.indoor || node.dungeon || is_major_town_paved_interior(node) {
        return false;
    }
    matches!(
        node.kind.as_str(),
        "wild"
            | "road"
            | "gate"
            | "village_gate"
            | "campfire_nook"
            | "summit_outlook"
            | "quarantine_post"
            | "tea_shed"
    ) && node
        .exits
        .iter()
        .any(|ex| is_wild_tread_segment(doc, &node.id, &ex.to))
}

/// 於野外／城門／村口附加真實地面踏痕檢視物件（`obj:ground_tracks`），提供「蹲身辨跡」實地追蹤行動。
pub fn append_tread_track_scene_objects<F>(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    node: &SpatialNodeDef,
    objects: &mut Vec<Value>,
    push_audit: &mut F,
) where
    F: FnMut(&str, &str, &str, &str, &str, &str),
{
    if !is_trackable_outdoor_node(doc, node) {
        return;
    }
    let mut max_heat: u16 = 0;
    let mut trodden_exits = 0usize;
    for ex in &node.exits {
        if is_wild_tread_segment(doc, &node.id, &ex.to) {
            let h = delta
                .tread_heat
                .get(&canonical_tread_edge_key(&node.id, &ex.to))
                .copied()
                .unwrap_or(0);
            if h >= TREAD_VISIBLE_MIN {
                trodden_exits += 1;
            }
            if h > max_heat {
                max_heat = h;
            }
        }
    }
    let (name, cue, desc) = if max_heat >= 160 {
        (
            "地面深雙轍與草徑足跡",
            format!("有 {trodden_exits} 處方向留有明顯車馬與行人踏痕"),
            "泥地與草坡間留著重篷車輪輾過的雙道壓痕與雜沓腳印，俯身細看可辨車隊與行人去向。",
        )
    } else if max_heat >= TREAD_VISIBLE_MIN {
        (
            "草間新舊行跡",
            format!("有 {trodden_exits} 處方向草葉倒伏、留有近期足跡"),
            "野草順著行進方向微微伏倒，泥面上散落著深淺不一的鞋印與蹄印，可蹲身判讀動靜。",
        )
    } else {
        (
            "齊膝荒草與露土坡面",
            "四周近期罕見人車踏痕・可細察周邊動靜".to_string(),
            "眼前是未經踩踏的原始草坡與林緣，蹲身查驗泥面與風向，仍能辨出近鄰一帶有無人馬或營寨異動。",
        )
    };
    let mut opts = vec![json!({
        "id": "inspect_tracks",
        "param": "",
        "label": "蹲身辨跡（察看足跡、車馬與鄰近動靜）",
        "sub": "依真實踏痕與在途車馬判讀去向",
    })];
    if matches!(node.kind.as_str(), "wild" | "road" | "summit_outlook") {
        opts.push(json!({
            "id": "wild_field_camp",
            "param": "",
            "label": "尋背風處紮營歇腳（有柴生火／無柴短歇）",
            "sub": "耗 1 份漂流木或木炭生暖火大回氣，無柴亦可背風喘氣",
        }));
    }
    objects.push(json!({
        "object_id": "obj:ground_tracks",
        "name": name,
        "cue": cue,
        "desc": desc,
        "direct_action": Value::Null,
        "options": opts,
    }));
    push_audit(
        "inspect_tracks",
        "",
        "蹲身辨跡",
        "判讀足跡車轍與周邊動靜",
        "object",
        "obj:ground_tracks",
    );
    if matches!(node.kind.as_str(), "wild" | "road" | "summit_outlook") {
        push_audit(
            "wild_field_camp",
            "",
            "尋背風處紮營歇腳",
            "荒野生火回氣或背風短歇",
            "object",
            "obj:ground_tracks",
        );
    }
}

/// 荒野實地紮營歇腳（嚴守物資守恆與零讀秒等待）：
/// - 若背囊攜有真實 `driftwood` 或 `charcoal_sack`，消耗 1 份生起防風小火堆回氣 `38` 點；
/// - 無柴火時亦可倚靠背風岩坡／老樹幹短歇回氣 `14` 點（不低於 `18` 點疲乏下限，不取代城內宿房安睡）。
pub fn apply_wild_field_camp(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    node: &SpatialNodeDef,
) -> Result<String, String> {
    if node.indoor || node.dungeon || !matches!(node.kind.as_str(), "wild" | "road" | "summit_outlook") {
        return Err("城鎮石板街巷與室內無須就地紮營，請於荒野坡地、林徑或山頭背風處歇腳。".to_string());
    }
    let _ = (doc, clock);
    let actor = delta.actors.get_mut(aid).ok_or("找不到旅人行蹤")?;
    let eff_fat = actor.fatigue.max(actor.mind.stm.affect.fatigue);
    if eff_fat <= 12 {
        return Err("你此刻腳步輕健、並無倦意，不必多耗柴火原地紮營。".to_string());
    }

    let fuel_used = if take_clean_carry_items(&mut actor.backpack, "driftwood", 1).is_some() {
        Some("漂流硬木")
    } else if take_clean_carry_items(&mut actor.backpack, "charcoal_sack", 1).is_some() {
        Some("碎木炭")
    } else {
        None
    };

    let msg = if let Some(fuel_zh) = fuel_used {
        actor.fatigue = actor.fatigue.saturating_sub(38);
        actor.mind.stm.affect.fatigue = actor.mind.stm.affect.fatigue.saturating_sub(38);
        actor.mind.stm.affect.fear = actor.mind.stm.affect.fear.saturating_sub(12);
        format!(
            "你在【{}】尋了處背風土坎，燃起 1 份{}搭出暖融融的小火堆烘乾鞋襪、舒展腿腳，渾身倦意大幅消散（離開前已仔細覆土熄炭）。",
            node.name, fuel_zh
        )
    } else {
        if eff_fat <= 18 {
            return Err("手邊沒有柴木可起火，靠石歇腳只能緩去重勞；想徹底解乏得生火或回城投宿。".to_string());
        }
        actor.fatigue = actor.fatigue.saturating_sub(14).max(18);
        actor.mind.stm.affect.fatigue = actor.mind.stm.affect.fatigue.saturating_sub(14).max(18);
        format!(
            "你解下背囊靠在【{}】背風處的草坡岩塊旁閉目喘息片刻，雙腿微痠緩去幾分（若有漂流木或炭袋起火會更暖和解乏）。",
            node.name
        )
    };
    push_breath(actor, msg.clone());
    actor.mark_mutated();
    Ok(msg)
}

/// 實地「蹲身辨跡」行動：嚴格依據真實 `tread_heat`、即時陸路篷車、鄰格 NPC、遺落物與營寨實況回報情報。
pub fn apply_inspect_tracks(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    node: &SpatialNodeDef,
) -> Result<String, String> {
    if !is_trackable_outdoor_node(doc, node) {
        return Err("此處是鋪設石板或室內空間，地面看不出野外泥土足跡與車轍。".to_string());
    }
    let cur_fatigue = delta.actors.get(aid).map_or(0, |a| a.fatigue);
    if cur_fatigue >= 96 {
        return Err("你已精疲力竭、眼前發花，無力蹲身細辨地面痕跡，請先歇口氣。".to_string());
    }

    let mut lines: Vec<String> = Vec::new();

    // 1. 逐一檢視各相連野外出口的真實踏痕熱度
    let mut exit_tracks: Vec<(u16, String, String)> = Vec::new();
    for ex in &node.exits {
        if !is_wild_tread_segment(doc, &node.id, &ex.to) {
            continue;
        }
        let h = delta
            .tread_heat
            .get(&canonical_tread_edge_key(&node.id, &ex.to))
            .copied()
            .unwrap_or(0);
        exit_tracks.push((h, ex.dir.clone(), ex.to_name.clone()));
    }
    exit_tracks.sort_by_key(|a| std::cmp::Reverse(a.0));

    let active_tracks: Vec<String> = exit_tracks
        .iter()
        .filter(|(h, _, _)| *h >= TREAD_VISIBLE_MIN)
        .take(3)
        .map(|(h, dir, name)| {
            let grade = if *h >= 160 {
                "重車雙轍清晰"
            } else if *h >= 60 {
                "踩成明顯熟徑"
            } else {
                "留有淺淺新腳印"
            };
            format!("往【{name}】（{dir}）：{grade}")
        })
        .collect();
    if active_tracks.is_empty() {
        lines.push("四周野草齊膝、土面完整，近來幾乎沒有人車從這裡踩過去。".to_string());
    } else {
        lines.push(format!("你蹲身拂開草葉辨認地痕：{}。", active_tracks.join("；")));
    }

    // 2. 檢視 3 步內經過此處路線之真實陸路篷車
    let mut near_carts: Vec<String> = Vec::new();
    for v in &delta.transit_vehicles {
        if v.mode != "carriage" {
            continue;
        }
        let Some(my_idx) = v
            .route_nodes
            .iter()
            .enumerate()
            .filter(|(_, rn)| rn.as_str() == node.id)
            .min_by_key(|(i, _)| v.route_idx.abs_diff(*i))
            .map(|(i, _)| i)
        else {
            continue;
        };
        let dist = v.route_idx.abs_diff(my_idx);
        if dist <= 3 {
            let dest_nid = if v.forward {
                v.route_nodes.last().map_or("", String::as_str)
            } else {
                v.route_nodes.first().map_or("", String::as_str)
            };
            let dest_nm = doc
                .nodes
                .get(dest_nid)
                .map_or("終點", |n| n.name.split('・').next().unwrap_or(&n.name));
            let cargo_note = if v.cargo_hold.is_empty() {
                "車斗較輕"
            } else {
                "輪轍吃土極深、似滿載貨箱"
            };
            if dist == 0 {
                near_carts.push(format!(
                    "【{}】此刻正好停在眼前，正準備開往{}（{}）",
                    v.name_zh, dest_nm, cargo_note
                ));
            } else {
                near_carts.push(format!(
                    "【{}】距此僅 {} 步，正朝{}方向駛動（{}）",
                    v.name_zh, dist, dest_nm, cargo_note
                ));
            }
        }
    }
    if !near_carts.is_empty() {
        lines.push(format!("貼耳細聽地脈震動：{}。", near_carts.join("；")));
    }

    // 3. 鄰格真實居民行蹤（僅限非玩家 NPC，嚴守不洩漏真人位置）＋ 遺落物資 ＋ 營寨異動
    let mut adjacent_clues: Vec<String> = Vec::new();
    for ex in &node.exits {
        let Some(dst) = doc.nodes.get(&ex.to) else {
            continue;
        };
        if dst.indoor || dst.dungeon {
            continue;
        }
        let npc_cnt = delta
            .node_occupants
            .get(&dst.id)
            .map(|occ| {
                occ.iter()
                    .filter(|oid| {
                        delta.actors.get(oid).is_some_and(|a| {
                            a.alive && a.setup_done && a.controller_id.is_none() && a.node_id == dst.id
                        })
                    })
                    .count()
            })
            .unwrap_or(0);
        if npc_cnt > 0 && adjacent_clues.len() < 2 {
            adjacent_clues.push(format!(
                "往【{}】方向似有 {} 名行旅剛走過，草梢猶在輕晃",
                dst.name, npc_cnt
            ));
        }
        if delta
            .dropped_loot_by_node
            .get(&dst.id)
            .is_some_and(|bags| !bags.is_empty())
            && adjacent_clues.len() < 3
        {
            adjacent_clues.push(format!("【{}】路畔似有翻落或遺留物資的拖痕", dst.name));
        }
        if let Some(band) = delta.live_wilds.bands.get(&dst.cell_id)
            && band.headcount > 0
            && clock.game_days >= band.suppressed_until_day
            && adjacent_clues.len() < 3
        {
            adjacent_clues.push(format!(
                "朝【{}】地界延伸著凌亂獸皮靴印，似是{}斥候出沒之跡",
                dst.name, band.band_name_zh
            ));
        }
        if let Some(sq) = delta.live_wilds.squatters_by_node.get(&dst.id)
            && adjacent_clues.len() < 3
        {
            adjacent_clues.push(format!(
                "【{}】破屋一帶留有柴煙餘味與生人踩痕（似有{}盤踞）",
                dst.name, sq.foe_name_zh
            ));
        }
    }
    if !adjacent_clues.is_empty() {
        lines.push(format!("周邊餘跡：{}。", adjacent_clues.join("；")));
    }

    let report = lines.join(" ");
    if let Some(actor) = delta.actors.get_mut(aid) {
        actor.fatigue = actor.fatigue.saturating_add(2).min(100);
        push_breath(actor, report.clone());
        actor.mark_mutated();
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::outer_island::clock_and_lang::current_solar_clock;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::transit_and_cargo::ensure_transit_vehicles_initialized;
    use crate::grid::outer_island::types::IslandWorldDelta;

    #[test]
    fn tread_accumulates_on_wild_segments_skips_town_cobble_and_decays_to_zero() {
        let doc = load_static_world_doc();
        let mut delta = IslandWorldDelta::default();

        // 城內石板街（plaza <-> dock）不應計入野外泥土踏痕
        let town_ok = record_tread_pass(
            &doc,
            &mut delta,
            "oi:white_gull_harbor:plaza",
            "oi:white_gull_harbor:dock",
            TREAD_CART_ROLL,
        );
        assert!(!town_ok, "major town cobble interior must not accumulate dirt tread");
        assert!(delta.tread_heat.is_empty());

        // 尋找一條真實野外相鄰陸路邊
        let wild_edge = doc
            .nodes
            .values()
            .filter(|n| !n.dungeon && !n.indoor && n.kind == "road")
            .find_map(|n| {
                n.exits
                    .iter()
                    .find(|e| is_wild_tread_segment(&doc, &n.id, &e.to))
                    .map(|e| (n.id.clone(), e.to.clone()))
            })
            .expect("at least one wild overland road edge");

        // 單次步行 (+2) 低於顯現門檻，不應直接繪出道路
        assert!(record_tread_pass(
            &doc,
            &mut delta,
            &wild_edge.0,
            &wild_edge.1,
            TREAD_FOOT_STEP
        ));
        assert!(build_tread_traces_json(&doc, &delta).is_empty());

        // 陸路篷車滾壓 (+14) 後達顯現門檻，應出現在踏痕陣列
        assert!(record_tread_pass(
            &doc,
            &mut delta,
            &wild_edge.0,
            &wild_edge.1,
            TREAD_CART_ROLL
        ));
        let traces = build_tread_traces_json(&doc, &delta);
        assert_eq!(traces.len(), 1);
        assert_eq!(traces[0][4].as_u64(), Some(16));

        // 連續 20 天無人經過 -> 草木自然長回、踏痕完全消退並從台帳移除
        for _ in 0..20 {
            decay_tread_heat_daily(&mut delta);
        }
        assert!(delta.tread_heat.is_empty(), "abandoned wild trail must regrow and vanish");
        assert!(build_tread_traces_json(&doc, &delta).is_empty());
    }

    #[test]
    fn live_vehicles_and_track_inspection_reflect_real_world_state() {
        let doc = load_static_world_doc();
        let mut delta = IslandWorldDelta::default();
        ensure_transit_vehicles_initialized(&doc, &mut delta);

        // 1. 應完整輸出所有實體車船且附有座標與下一站方向（零玩家個資）
        let vehicles = build_live_transit_vehicles_json(&doc, &delta);
        assert!(!vehicles.is_empty(), "should serialize initialized live vehicles");
        assert_eq!(vehicles.len(), delta.transit_vehicles.len());
        assert!(vehicles.iter().any(|v| v["mode"] == "carriage"));
        assert!(vehicles.iter().any(|v| v["mode"] == "barge"));
        for v in &vehicles {
            assert!(v["pos"].as_array().is_some_and(|a| a.len() == 2));
            assert!(v["next_pos"].as_array().is_some_and(|a| a.len() == 2));
            assert!(v.get("passengers").is_none(), "must not expose passenger IDs");
        }

        // 2. 野外出口踏痕體感隨熱度真實演化（未踩 -> 淺跡 -> 熟徑 -> 重轍）
        let road_node = doc
            .nodes
            .values()
            .find(|n| {
                is_trackable_outdoor_node(&doc, n)
                    && n.exits.iter().any(|e| is_wild_tread_segment(&doc, &n.id, &e.to))
            })
            .expect("trackable outdoor node");
        let wild_exit = road_node
            .exits
            .iter()
            .find(|e| is_wild_tread_segment(&doc, &road_node.id, &e.to))
            .expect("wild exit");

        let (h0, cue0) = build_exit_tread_cue(&doc, &delta, &road_node.id, &wild_exit.to);
        assert_eq!(h0, 0);
        assert!(cue0.as_deref().is_none_or(|s| s.contains("未見近期人車踏痕")));

        record_tread_pass(&doc, &mut delta, &road_node.id, &wild_exit.to, 200);
        let (h1, cue1) = build_exit_tread_cue(&doc, &delta, &road_node.id, &wild_exit.to);
        assert_eq!(h1, 200);
        assert!(
            cue1.as_deref().is_some_and(|s| s.contains("雙轍") || s.contains("車轍")),
            "heavy tread must report cart ruts, got: {:?}",
            cue1
        );

        // 3. 實地「蹲身辨跡」回報剛壓出的真實方向與熱度
        let clock = current_solar_clock();
        let report = apply_inspect_tracks(&doc, &mut delta, &clock, "nonexistent_probe", road_node)
            .expect("inspect_tracks should succeed on outdoor trackable node");
        assert!(
            report.contains(&wild_exit.to_name) && report.contains("重車雙轍"),
            "inspect_tracks must truthfully describe the trodden exit, got: {report}"
        );

        // 4. 荒野紮營歇腳：嚴格消耗真實漂流木生火大回氣；無柴則背風短歇且受 18 下限約束；城內拒絕紮營
        let wild_node = doc
            .nodes
            .values()
            .find(|n| !n.indoor && !n.dungeon && matches!(n.kind.as_str(), "wild" | "road"))
            .expect("outdoor wild/road node");
        let wgh_plaza = doc
            .nodes
            .get("oi:white_gull_harbor:plaza")
            .expect("wgh plaza");
        let mut camper = crate::grid::outer_island::types::UnifiedMindBody::default();
        camper.actor_id = "pl:camper_test".to_string();
        camper.fatigue = 72;
        camper.backpack.push(crate::grid::outer_island::types::CarryItem {
            slug: "driftwood".to_string(),
            name: "漂流硬木".to_string(),
            count: 2,
            weight_units: 2,
            ..Default::default()
        });
        delta.actors.insert(camper.actor_id.clone(), camper);

        assert!(
            apply_wild_field_camp(&doc, &mut delta, &clock, "pl:camper_test", wgh_plaza).is_err(),
            "paved town plaza must reject wild camping"
        );
        let fire_msg = apply_wild_field_camp(&doc, &mut delta, &clock, "pl:camper_test", wild_node)
            .expect("wild camp with driftwood should succeed");
        assert!(fire_msg.contains("漂流硬木"));
        let after_fire = delta.actors.get("pl:camper_test").unwrap();
        assert_eq!(after_fire.fatigue, 34);
        assert_eq!(after_fire.backpack[0].count, 1, "must strictly consume 1 driftwood");

        // 清空柴木後再歇腳：只降 14 且不低於 18
        delta.actors.get_mut("pl:camper_test").unwrap().backpack.clear();
        let dry_msg = apply_wild_field_camp(&doc, &mut delta, &clock, "pl:camper_test", wild_node)
            .expect("leeward rest without fuel should succeed");
        assert!(dry_msg.contains("背風"));
        assert_eq!(delta.actors.get("pl:camper_test").unwrap().fatigue, 20);
    }

    #[test]
    fn viewer_packet_aoi_blocks_distant_vehicles_indoor_xray_and_unexplored_treads() {
        let doc = load_static_world_doc();
        let mut delta = IslandWorldDelta::default();
        crate::grid::outer_island::transit_and_cargo::ensure_transit_vehicles_initialized(
            &doc, &mut delta,
        );
        assert!(
            delta.transit_vehicles.len() >= 4,
            "expected multiple initialized island vehicles"
        );

        let all_vehicles = build_live_transit_vehicles_json(&doc, &delta);
        assert_eq!(all_vehicles.len(), delta.transit_vehicles.len());

        // 1. 室內無乘車：車船清單必須為空（嚴禁屋內透視屋外車船）
        let indoor_node = doc
            .nodes
            .values()
            .find(|n| n.indoor && !n.dungeon)
            .expect("indoor node");
        let mut viewer = UnifiedMindBody::default();
        viewer.actor_id = "pl:aoi_probe".to_string();
        viewer.node_id = indoor_node.id.clone();
        assert!(
            build_viewer_live_transit_vehicles_json(&doc, &delta, &viewer).is_empty(),
            "indoor player must receive ZERO outdoor vehicles"
        );

        // 2. 戶外僅下發當前節點或直接 1-hop 鄰接節點之車船，絕不下發全島車船
        let first_v = &delta.transit_vehicles[0];
        let first_v_nid = first_v.route_nodes[first_v.route_idx].clone();
        let first_vid = first_v.vehicle_id.clone();
        viewer.node_id = first_v_nid;
        let near_vehicles = build_viewer_live_transit_vehicles_json(&doc, &delta, &viewer);
        assert!(
            near_vehicles
                .iter()
                .any(|v| v["vehicle_id"].as_str() == Some(first_vid.as_str())),
            "vehicle at player's own outdoor node must be visible"
        );
        assert!(
            near_vehicles.len() < all_vehicles.len(),
            "server AOI must strip distant island vehicles (got {} of {})",
            near_vehicles.len(),
            all_vehicles.len()
        );

        // 3. 乘車中必保留所乘載具
        let far_v = delta
            .transit_vehicles
            .iter()
            .find(|v| v.vehicle_id != first_vid)
            .expect("second vehicle");
        let far_vid = far_v.vehicle_id.clone();
        viewer.node_id = indoor_node.id.clone();
        viewer.active_transit = Some(crate::grid::outer_island::types::TransitState {
            line_name: "test".to_string(),
            route_nodes: far_v.route_nodes.clone(),
            step_idx: far_v.route_idx,
            started_unix: 1,
            vehicle_id: far_vid.clone(),
            alight_next_stop: false,
            target_stop_node: None,
        });
        let riding_list = build_viewer_live_transit_vehicles_json(&doc, &delta, &viewer);
        assert_eq!(riding_list.len(), 1);
        assert_eq!(riding_list[0]["vehicle_id"].as_str(), Some(far_vid.as_str()));

        // 4. 野外踏痕嚴格依玩家已探索地塊過濾（迷霧外絕不洩漏）
        let (a_id, b_id, a_cell) = doc
            .nodes
            .values()
            .find_map(|n| {
                n.exits.iter().find_map(|e| {
                    if is_wild_tread_segment(&doc, &n.id, &e.to) && n.cell_id != indoor_node.cell_id
                    {
                        let nb = doc.nodes.get(&e.to)?;
                        (nb.cell_id != indoor_node.cell_id).then(|| {
                            (n.id.clone(), e.to.clone(), n.cell_id)
                        })
                    } else {
                        None
                    }
                })
            })
            .expect("distant wild tread segment");
        record_tread_pass(&doc, &mut delta, &a_id, &b_id, 180);
        viewer.node_id = indoor_node.id.clone();
        viewer.known_state_cells.clear();
        assert!(
            build_viewer_tread_traces_json(&doc, &delta, &viewer).is_empty(),
            "unexplored wild tread must NOT leak to player"
        );
        viewer.known_state_cells.insert(a_cell);
        assert_eq!(
            build_viewer_tread_traces_json(&doc, &delta, &viewer).len(),
            1,
            "explored cell tread must be returned once witnessed"
        );
    }
}
