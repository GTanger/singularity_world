//! 五鎮跨區域餘缺調撥（EVE 價差物流閉環）與城鎮人口感知安全存糧線。
//!
//! 嚴守兩條紅線：
//! 1. 物品絕對守恆：每一箱跨鎮調撥口糧皆從滿倉來源鎮酒館實扣，未卸完絕不憑空蒸發；
//! 2. 銅幣絕對守恆：貨款由目標鎮酒館掌櫃（或市政平準公庫）透過 `delta.transfer_copper` 原子付予來源鎮掌櫃，`conservation_diff == 0`。

use super::clock_and_lang::SolarClockSnapshot;
use super::economy_valves::{EconomicScale, core_town_resident_count, town_tavern_larder_cap};
use super::household_economy::{
    HOME_RATION_SLUG, count_box_home_rations_only, deduct_box_home_rations,
    find_town_tavern_and_keeper, make_home_ration,
};
use super::live_commodities::{
    count_tavern_ration_stock, is_bulk_food_slug, quote_tavern_ration_copper,
};
use super::movement::add_carry_item;
use super::rural_migrate::nearest_core_town_cell_id;
use super::types::{IslandWorldDelta, VehicleCargoCrate, WorldStaticDoc};

/// 依城鎮存活人口計算酒館安全存糧底線（約 1.2 日消耗，1,000 人期 80..360，3,000 人大鎮隨人口擴至最多 1,200 份）。
pub fn town_safe_ration_reserve(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    town_cid: u32,
) -> u32 {
    let pop = core_town_resident_count(doc, delta, town_cid);
    (pop.saturating_mul(6) / 5).clamp(80, 1_200)
}

/// 檢查全島五大核心鎮中，是否仍有任一城鎮酒館存糧低於自身安全線 75%。
pub fn any_other_town_needs_food(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    exclude_cid: u32,
) -> bool {
    for c in doc.cells.values() {
        if c.kind != "settlement" || c.cell_id == exclude_cid {
            continue;
        }
        if let (Some(tn), Some(_)) = find_town_tavern_and_keeper(doc, delta, c.cell_id) {
            let stk = count_tavern_ration_stock(doc, delta, c.cell_id, &tn);
            let safe = town_safe_ration_reserve(doc, delta, c.cell_id);
            if stk < (safe * 3 / 4) {
                return true;
            }
        }
    }
    false
}

/// 卸下城鎮貨箱並回傳「因本鎮已滿倉或溢倉而留車轉運他鎮」的食糧剩餘貨箱（徹底消除第一站截胡蒸發黑洞）。
pub fn route_unloaded_freight_preserving_overflow(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    town_cell_id: u32,
    unloaded: Vec<(String, String, u32)>,
) -> Vec<(String, String, u32)> {
    let town_cid = nearest_core_town_cell_id(doc, town_cell_id);
    let mut to_route_now = Vec::with_capacity(unloaded.len());
    let mut overflow = Vec::new();
    let other_needs = any_other_town_needs_food(doc, delta, town_cid);

    let (tav_opt, keeper_opt) = find_town_tavern_and_keeper(doc, delta, town_cid);
    let mut projected_stock = match (tav_opt.as_ref(), keeper_opt.as_ref()) {
        (Some(tn), Some(kid)) => delta
            .actors
            .get(kid)
            .map_or(0, |k| count_box_home_rations_only(k, tn)),
        _ => 0,
    };
    let safe_res = town_safe_ration_reserve(doc, delta, town_cid);
    let town_cap = town_tavern_larder_cap(doc, delta, town_cid);
    let soft_cap = if other_needs {
        (safe_res + 90).min(town_cap)
    } else {
        town_cap
    };

    for (slug, name_zh, cnt) in unloaded {
        if cnt == 0 {
            continue;
        }
        if is_bulk_food_slug(&slug) || slug == HOME_RATION_SLUG {
            let mult = if slug == HOME_RATION_SLUG { 1 } else { 3 };
            let room_rations = soft_cap.saturating_sub(projected_stock);
            let accept_units = (room_rations / mult).min(cnt);
            if accept_units > 0 {
                projected_stock = projected_stock.saturating_add(accept_units * mult);
                to_route_now.push((slug.clone(), name_zh.clone(), accept_units));
            }
            let leftover = cnt.saturating_sub(accept_units);
            if leftover > 0 {
                overflow.push((slug, name_zh, leftover));
            }
        } else {
            to_route_now.push((slug, name_zh, cnt));
        }
    }

    if !to_route_now.is_empty() {
        super::live_commodities::route_unloaded_freight_to_town_shops(
            doc,
            delta,
            town_cid,
            to_route_now,
        );
    }
    overflow
}

/// 停靠滿倉城鎮時，若此車／船路線上有其他缺糧核心鎮，從滿倉酒館實扣餘糧裝箱發往最缺糧之站點（最多 12 份）。
pub fn try_load_intertown_surplus_crate(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    cur_cell: u32,
    route_nodes: &[String],
) -> Option<VehicleCargoCrate> {
    let src_cid = nearest_core_town_cell_id(doc, cur_cell);
    let (Some(src_tn), Some(src_kid)) = find_town_tavern_and_keeper(doc, delta, src_cid) else {
        return None;
    };
    let src_stk = delta
        .actors
        .get(&src_kid)
        .map_or(0, |k| count_box_home_rations_only(k, &src_tn));
    let src_safe = town_safe_ration_reserve(doc, delta, src_cid);
    if src_stk < src_safe.saturating_add(60) {
        return None;
    }

    // 找出本車船路線上最缺糧的另一座核心城鎮站點
    let mut best_target: Option<(u32, String)> = None;
    for rnode in route_nodes {
        let Some(nd) = doc.nodes.get(rnode) else {
            continue;
        };
        let Some(c) = doc.cells.get(&nd.cell_id.to_string()) else {
            continue;
        };
        if c.kind != "settlement" || c.cell_id == src_cid {
            continue;
        }
        if let (Some(dst_tn), Some(_)) = find_town_tavern_and_keeper(doc, delta, c.cell_id) {
            let dst_stk = count_tavern_ration_stock(doc, delta, c.cell_id, &dst_tn);
            let dst_safe = town_safe_ration_reserve(doc, delta, c.cell_id);
            if dst_stk < (dst_safe * 3 / 4) {
                let deficit = dst_safe.saturating_sub(dst_stk);
                if best_target
                    .as_ref()
                    .is_none_or(|(prev_def, _)| deficit > *prev_def)
                {
                    best_target = Some((deficit, rnode.clone()));
                }
            }
        }
    }
    let (_, dest_stop) = best_target?;

    let spare = src_stk.saturating_sub(src_safe.saturating_add(36));
    let take = spare.min(12);
    if take < 3 {
        return None;
    }
    let deducted = delta
        .actors
        .get_mut(&src_kid)
        .is_some_and(|k| deduct_box_home_rations(k, &src_tn, take));
    if !deducted {
        return None;
    }
    if let Some(k) = delta.actors.get_mut(&src_kid) {
        k.mark_mutated();
    }
    Some(VehicleCargoCrate {
        slug: HOME_RATION_SLUG.to_string(),
        name_zh: "跨鎮餘糧調撥箱".to_string(),
        count: take,
        dest_node: dest_stop,
        owner_id: format!("transfer:{src_kid}"),
    })
}

/// 跨鎮餘糧調撥箱運抵目標城鎮時實卸入庫，並以目標鎮報價向來源鎮掌櫃原子結算貨款（回傳未裝下之餘數）。
pub fn settle_intertown_transfer_crate(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    dst_cell: u32,
    crate_item: &VehicleCargoCrate,
) -> u32 {
    let dst_cid = nearest_core_town_cell_id(doc, dst_cell);
    let (Some(dst_tn), Some(dst_kid)) = find_town_tavern_and_keeper(doc, delta, dst_cid) else {
        return crate_item.count;
    };
    let cur = delta
        .actors
        .get(&dst_kid)
        .map_or(0, |k| count_box_home_rations_only(k, &dst_tn));
    let town_cap = town_tavern_larder_cap(doc, delta, dst_cid);
    let room = town_cap.saturating_sub(cur);
    let accept = crate_item.count.min(room);
    if accept == 0 {
        return crate_item.count;
    }

    let eco = EconomicScale::from_world(delta);
    let unit_price = quote_tavern_ration_copper(doc, delta, dst_cid, &dst_tn).max(2);
    let total_pay = ((accept as i64).saturating_mul(unit_price) / 3).max(1);
    if let Some(src_kid) = crate_item.owner_id.strip_prefix("transfer:")
        && src_kid != dst_kid
        && delta.actors.get(src_kid).is_some_and(|a| a.alive)
    {
        let payer = if delta
            .actors
            .get(&dst_kid)
            .is_some_and(|k| k.copper >= total_pay + 18)
        {
            dst_kid.as_str()
        } else if delta.municipal_treasury_copper > eco.treasury_food_stabilize_floor + total_pay {
            "municipal_treasury"
        } else {
            ""
        };
        if !payer.is_empty()
            && delta.transfer_copper(
                clock.game_days,
                clock.bell_index,
                "intertown_ration_transfer",
                payer,
                src_kid,
                total_pay,
                format!("跨鎮調撥 {accept} 份餘糧抵港結算"),
            )
            && let Some(sk) = delta.actors.get_mut(src_kid)
        {
            sk.mark_mutated();
        }
    }

    if let Some(dk) = delta.actors.get_mut(&dst_kid) {
        let tv = dk.inn_lockers.entry(dst_tn).or_default();
        add_carry_item(tv, make_home_ration(accept));
        dk.mark_mutated();
    }
    crate_item.count.saturating_sub(accept)
}
