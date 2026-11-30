//! 野外動態踏痕系統（人、車踏出來的路徑）：
//! - 城內鋪設石板路屬人工建築，不計入野外泥土踏痕；
//! - 城外野外預設零畫線，僅隨真實居民／玩家步行（+2）與陸路篷車滾壓（+14）累積踏痕熱度；
//! - 無人車經過時，隨每日草木自然再生遞減（-max(1, heat/25)）直至歸零自動清除，還原純草地。

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::types::{IslandWorldDelta, SpatialNodeDef, WorldStaticDoc};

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
    if a.dungeon || b.dungeon || a.indoor || b.indoor {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::outer_island::engine::load_static_world_doc;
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
}
