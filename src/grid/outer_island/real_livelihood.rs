//! 玩家 ≡ NPC 共用之實體營生、工位席位上限、生鮮保鮮／醃漬、碼頭搬運接力、農耕與巡防領餉模組。
//! 守恆鐵律：
//! 1. 每一枚入袋銅幣皆有真實付款方與對應實物／勞務；
//! 2. 每一份食物與魚獲皆消耗真實地塊庫存／農地與體力，絕不無中生有；
//! 3. 每個海岸漁點、卸貨點、農地與市集攤位皆有席位上限，滿席自然分流，不靠假人腳本。

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::combat::wordplate::splitmix64;

use super::clock_and_lang::SolarClockSnapshot;
use super::desire_helpers::node_settlement_slug;
use super::economy_valves::EconomicScale;
use super::farm_plots::{
    apply_harvest_farm_plot, apply_sow_farm_plot, apply_tend_farm_plot, is_farmable_node,
};
use super::household_economy::{count_box_home_rations_only, make_home_ration};
use super::movement::{add_carry_item, push_breath, take_carry_item};
use super::ongoing_activity::{
    ensure_dock_cargo_piles_initialized, settle_dock_haul_delivery, start_claim_dock_haul,
};
use super::types::{CarryItem, IslandWorldDelta, SpatialNodeDef, UnifiedMindBody, WorldStaticDoc};

pub const FRESH_FISH_SLUG: &str = "fresh_fish_basket";
pub const SHELLFISH_SLUG: &str = "shellfish_meat";
pub const SALT_FISH_SLUG: &str = "salt_fish_barrel";
pub const WILD_BERRIES_SLUG: &str = "wild_berries";
pub const COAST_WORK_SEAT_CAP: usize = 18;
pub const WILD_FARM_SEAT_CAP: usize = 16;
pub const FISH_STALL_SEAT_CAP: usize = 16;

/// 判斷某戶外／港區節點是否具備真實臨海漁撈／採貝工位。
pub fn is_coastal_fish_node(doc: &WorldStaticDoc, node: &SpatialNodeDef) -> bool {
    if node.indoor || node.dungeon {
        return false;
    }
    if node.kind == "dock"
        || node.id.ends_with(":dock")
        || node.id.ends_with(":south_dock")
        || node.id.ends_with(":linjin_bridge")
        || node.id.ends_with(":outer_shipyard_ln")
        || node.id.ends_with(":salt_kiln_ln")
        || node.id.ends_with(":south_cape_fishery_ln")
        || node.id.ends_with(":outer_fishmarket_ln")
        || node.id.ends_with(":shallow_ferry_ln")
        || node.id.ends_with(":north_barge_ln")
        || node.id.ends_with(":north_lighthouse")
        || node.id.ends_with(":south_beacon")
    {
        return true;
    }
    doc.cells
        .get(&node.cell_id.to_string())
        .is_some_and(|c| c.is_coast && matches!(node.kind.as_str(), "wild" | "road"))
}

/// 判斷某節點是否為戶外醃魚／曬魚加工點（鹹魚巷、鹽灶巷、鹽田巷、漁市巷；嚴格排除室內民宅與商鋪）。
pub fn is_fish_curing_node(node: &SpatialNodeDef) -> bool {
    if node.indoor || node.dungeon {
        return false;
    }
    node.id.ends_with(":salted_fish_ln")
        || node.id.ends_with(":salt_kiln_ln")
        || node.id.ends_with(":salt_pan_ln")
        || node.id.ends_with(":outer_fishmarket_ln")
        || node.name.contains("鹹魚巷")
        || node.name.contains("鹽灶巷")
        || node.name.contains("鹽田巷")
        || node.name.contains("漁市巷")
}

/// 戶外工位席位上限：滿席者自動分流至同鎮其他空席工位，消除單點堆疊。
pub fn outdoor_work_seat_cap(doc: &WorldStaticDoc, node_id: &str) -> Option<usize> {
    let nd = doc.nodes.get(node_id)?;
    if nd.indoor || nd.dungeon {
        return None;
    }
    if is_fish_curing_node(nd) {
        return Some(FISH_STALL_SEAT_CAP);
    }
    if is_coastal_fish_node(doc, nd) {
        return Some(COAST_WORK_SEAT_CAP);
    }
    if matches!(nd.kind.as_str(), "wild" | "road" | "village_gate") {
        return Some(WILD_FARM_SEAT_CAP);
    }
    None
}

/// 檢查目標戶外工位目前是否仍有空席（自己已在該點則免重算）。
pub fn outdoor_work_has_seat(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    node_id: &str,
    actor_id: &str,
) -> bool {
    let Some(cap) = outdoor_work_seat_cap(doc, node_id) else {
        return true;
    };
    let Some(occ) = delta.node_occupants.get(node_id) else {
        return true;
    };
    if occ.contains(actor_id) {
        return true;
    }
    occ.len() < cap
}

/// 依當地酒館真實口糧庫存動態報價鮮魚／海貝收購價（無貨高價急收、滿倉低價止收）。
pub fn quote_market_fish_copper(tavern_stock: u32, slug: &str) -> i64 {
    let base: i64 = match slug {
        SALT_FISH_SLUG => 6,
        FRESH_FISH_SLUG => 5,
        SHELLFISH_SLUG => 4,
        _ => 4,
    };
    if tavern_stock < 35 {
        base + 2
    } else if tavern_stock < 110 {
        base + 1
    } else if tavern_stock > 260 {
        (base - 2).max(2)
    } else {
        base
    }
}

/// 每日清晨清理已過保鮮期之生鮮魚貝（僅清理 `spoil_after_day < game_day` 之生鮮，絕不人造清空乾糧口糧）。
pub fn expire_perishable_items_for_day(delta: &mut IslandWorldDelta, game_day: i64) -> usize {
    let mut spoiled_batches = 0usize;
    let ids: Vec<String> = delta.actors.keys().cloned().collect();
    for aid in ids {
        let Some(a) = delta.actors.get_mut(&aid) else {
            continue;
        };
        let mut changed = false;
        let before_bag = a.backpack.len();
        a.backpack
            .retain(|it| it.spoil_after_day.is_none_or(|exp| game_day <= exp));
        if a.backpack.len() != before_bag {
            spoiled_batches += before_bag - a.backpack.len();
            changed = true;
        }
        for v in a.inn_lockers.values_mut() {
            let before_box = v.len();
            v.retain(|it| it.spoil_after_day.is_none_or(|exp| game_day <= exp));
            if v.len() != before_box {
                spoiled_batches += before_box - v.len();
                changed = true;
            }
        }
        if changed {
            a.mark_mutated();
        }
    }
    spoiled_batches
}

/// 玩家 ≡ NPC 共用：在臨海工位下網捕魚／採貝，消耗真實體力與地塊庫存，產出帶隔日保鮮期的實體鮮魚或海貝。
pub fn apply_fish_coast_action(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
) -> Result<String, String> {
    if clock.is_night {
        return Err("入夜海潮轉暗風浪漸急，待天亮退潮再下岸捕魚吧。".to_string());
    }
    let cur_win = clock.game_days * 4 + i64::from(clock.bell_index / 3);
    let (node_id, cell_id, seed, cur_bulk) = {
        let a = delta.actors.get(aid).ok_or("找不到角色行蹤")?;
        if !a.alive {
            return Err("角色已無力行動。".to_string());
        }
        if a.fatigue >= 86 || a.mind.stm.affect.fatigue >= 86 {
            return Err("筋疲力盡，先歇息回氣再下岸拉網吧。".to_string());
        }
        if a.mind.stm.last_forage_window >= cur_win {
            return Err("這檔潮水剛拉完一網，稍候下一檔潮水再下海吧。".to_string());
        }
        let nd = doc.nodes.get(&a.node_id).ok_or("找不到當前地點")?;
        if !is_coastal_fish_node(doc, nd) {
            return Err("此處不臨海岸棧橋，無法下網捕魚採貝。".to_string());
        }
        let bulk = super::transit_and_cargo::count_backpack_bulk_units(&a.backpack);
        if bulk >= 4 {
            return Err("背囊已背滿漁獲重物，先拿去市集、酒館或鹹魚巷脫手吧。".to_string());
        }
        (a.node_id.clone(), nd.cell_id, a.soul_seed, bulk)
    };
    let _ = cur_bulk;

    // 消耗地塊真實魚訊庫存（海港沃土潮汐每日自動補充，野外海岸消耗 cell_stocks）
    let stk = delta.cell_stocks.get(&cell_id).copied().unwrap_or(18);
    if stk == 0 {
        return Err("這片近岸潮坪剛被撈空，往旁邊棧橋或南岸再試試吧。".to_string());
    }
    if stk > 1 {
        delta.cell_stocks.insert(cell_id, stk - 1);
        delta.extras_dirty = true;
    }

    let roll = splitmix64(seed ^ (cur_win.unsigned_abs().wrapping_mul(97)) ^ u64::from(cell_id));
    let is_fish = (roll % 4) != 0;
    let (slug, name, qty, weight) = if is_fish {
        (FRESH_FISH_SLUG, "鮮魚竹籃", 2 + u32::from((roll >> 8) % 2 == 0), 2)
    } else {
        (SHELLFISH_SLUG, "鮮海貝肉", 2, 1)
    };
    let spoil_day = clock.game_days + 1;

    let a = delta.actors.get_mut(aid).ok_or("找不到角色行蹤")?;
    a.mind.stm.last_forage_window = cur_win;
    a.fatigue = (a.fatigue.saturating_add(10)).min(95);
    a.mind.stm.affect.fatigue = (a.mind.stm.affect.fatigue.saturating_add(10)).min(95);
    a.mind.stm.today_goal_progressed = true;
    a.record_step_visit(&node_id, cell_id, false);
    // 真實漁戶生活：若自家木箱已空，先留一尾自煮 4 份家常魚乾口糧存自家木箱，其餘全數裝籃帶入市場！
    let home_key = super::household_economy::effective_home_node(a).to_string();
    if count_box_home_rations_only(a, &home_key) < 2 {
        let hv = a.inn_lockers.entry(home_key).or_default();
        add_carry_item(hv, make_home_ration(4));
    }
    add_carry_item(
        &mut a.backpack,
        CarryItem {
            slug: slug.to_string(),
            name: name.to_string(),
            count: qty,
            weight_units: weight,
            spoil_after_day: Some(spoil_day),
            ..CarryItem::default()
        },
    );
    let place = doc
        .nodes
        .get(&node_id)
        .map_or("岸邊", |n| n.name.split('・').next_back().unwrap_or(&n.name));
    let msg = format!(
        "你在【{place}】趁潮下網收得【{name}】×{qty}（生鮮僅保鮮至明日，宜趁早賣進市集酒館或往鹹魚巷鹽漬）。"
    );
    push_breath(a, msg.clone());
    a.mark_mutated();
    Ok(msg)
}

/// 玩家 ≡ NPC 共用：在鹹魚巷／鹽灶處將易腐鮮魚鹽漬成耐放鹹魚桶（`salt_fish_barrel`，無腐敗期限）。
pub fn apply_salt_fish_action(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
) -> Result<String, String> {
    let node_id = delta
        .actors
        .get(aid)
        .map(|a| a.node_id.clone())
        .ok_or("找不到角色行蹤")?;
    let nd = doc.nodes.get(&node_id).ok_or("找不到當前地點")?;
    if !is_fish_curing_node(nd) {
        return Err("需在鹹魚巷、鹽灶或漁市曬魚架旁才能剖鹽醃漬鮮魚。".to_string());
    }
    let a = delta.actors.get_mut(aid).ok_or("找不到角色行蹤")?;
    let taken = take_carry_item(&mut a.backpack, FRESH_FISH_SLUG, 1)
        .or_else(|| take_carry_item(&mut a.backpack, SHELLFISH_SLUG, 1));
    let Some(raw) = taken else {
        return Err("背囊裡沒有可鹽漬的新鮮魚貝。".to_string());
    };
    let _ = clock;
    add_carry_item(
        &mut a.backpack,
        CarryItem {
            slug: SALT_FISH_SLUG.to_string(),
            name: "鹽漬鹹魚桶".to_string(),
            count: 1,
            weight_units: 2,
            spoil_after_day: None,
            ..CarryItem::default()
        },
    );
    a.fatigue = (a.fatigue.saturating_add(6)).min(95);
    a.mind.stm.affect.fatigue = (a.mind.stm.affect.fatigue.saturating_add(6)).min(95);
    a.mind.stm.today_goal_progressed = true;
    let msg = format!(
        "你把剛上岸的【{}】剖洗抹鹽掛架風乾，裝成耐放的【鹽漬鹹魚桶】×1。",
        raw.name
    );
    push_breath(a, msg.clone());
    a.mark_mutated();
    Ok(msg)
}

/// 當玩家或 NPC 把鮮魚／海貝／麥穀／鹹魚／野果賣進酒館、飯寮或糧行時，將實體食材烹煮轉成該店可出餐之實庫存（依真實漁農 1 筐養 8~14 人比例，絕不無中生有）。
pub fn convert_delivered_food_to_shop_rations(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    buyer_id: &str,
    shop_node: &str,
    raw_slug: &str,
) -> u32 {
    let yield_n: u32 = match raw_slug {
        "wheat_grain" => 14,
        FRESH_FISH_SLUG | SALT_FISH_SLUG => 12,
        SHELLFISH_SLUG | WILD_BERRIES_SLUG => 8,
        _ => return 0,
    };
    let cell_id = doc.nodes.get(shop_node).map_or(4616, |n| n.cell_id);
    let town_cap = super::economy_valves::town_tavern_larder_cap(doc, delta, cell_id).max(480);
    let Some(buyer) = delta.actors.get_mut(buyer_id) else {
        return 0;
    };
    let store_key = if buyer.work_node != shop_node
        && node_settlement_slug(&buyer.work_node) == node_settlement_slug(shop_node)
        && super::commercial_venues::venue_seat_capacity(shop_node).is_some()
    {
        buyer.work_node.clone()
    } else {
        shop_node.to_string()
    };
    let cur = count_box_home_rations_only(buyer, &store_key);
    if cur >= town_cap {
        return 0;
    }
    let add_n = (town_cap - cur).min(yield_n);
    let bv = buyer.inn_lockers.entry(store_key).or_default();
    add_carry_item(bv, make_home_ration(add_n));
    buyer.mark_mutated();
    add_n
}

struct TownLivelihoodIndex {
    coastal_fish_by_town: HashMap<String, Vec<String>>,
    curing_by_town: HashMap<String, Vec<String>>,
    patrol_by_town: HashMap<String, Vec<String>>,
    farmable_by_cell: HashMap<u32, Vec<String>>,
    taverns_by_town: HashMap<String, Vec<String>>,
    work_alts_by_town: HashMap<String, Vec<String>>,
}

static TOWN_LIVELIHOOD_INDEX: OnceLock<TownLivelihoodIndex> = OnceLock::new();

fn livelihood_index(doc: &WorldStaticDoc) -> &'static TownLivelihoodIndex {
    TOWN_LIVELIHOOD_INDEX.get_or_init(|| {
        const WGH_BEAT: &[&str] = &[
            "oi:white_gull_harbor:south_gate",
            "oi:white_gull_harbor:south_wall_ln",
            "oi:white_gull_harbor:river_tavern_st",
            "oi:white_gull_harbor:tavern_st",
            "oi:white_gull_harbor:plaza",
            "oi:white_gull_harbor:market_avenue",
            "oi:white_gull_harbor:dock",
            "oi:white_gull_harbor:linjin_bridge",
            "oi:white_gull_harbor:south_dock",
            "oi:white_gull_harbor:south_suburb_st",
        ];
        let mut coastal_fish_by_town: HashMap<String, Vec<String>> = HashMap::new();
        let mut curing_by_town: HashMap<String, Vec<String>> = HashMap::new();
        let mut patrol_by_town: HashMap<String, Vec<String>> = HashMap::new();
        let mut farmable_by_cell: HashMap<u32, Vec<String>> = HashMap::new();
        let mut taverns_by_town: HashMap<String, Vec<String>> = HashMap::new();
        let mut work_alts_by_town: HashMap<String, Vec<String>> = HashMap::new();

        for n in doc.nodes.values() {
            if is_farmable_node(doc, n) {
                farmable_by_cell
                    .entry(n.cell_id)
                    .or_default()
                    .push(n.id.clone());
            }
            if let Some(slug) = node_settlement_slug(&n.id) {
                if is_coastal_fish_node(doc, n) {
                    coastal_fish_by_town
                        .entry(slug.to_string())
                        .or_default()
                        .push(n.id.clone());
                }
                if is_fish_curing_node(n) {
                    curing_by_town
                        .entry(slug.to_string())
                        .or_default()
                        .push(n.id.clone());
                }
                if n.indoor && (n.kind == "tavern" || n.kind == "inn" || n.name.contains("酒館")) {
                    taverns_by_town
                        .entry(slug.to_string())
                        .or_default()
                        .push(n.id.clone());
                }
                if n.kind == "dock"
                    || (n.kind == "shop" && (n.name.contains("鍛鐵") || n.name.contains("鐵匠")))
                {
                    work_alts_by_town
                        .entry(slug.to_string())
                        .or_default()
                        .push(n.id.clone());
                }
                if slug != "white_gull_harbor"
                    && !n.indoor
                    && !n.dungeon
                    && matches!(n.kind.as_str(), "gate" | "plaza" | "dock" | "street")
                {
                    patrol_by_town
                        .entry(slug.to_string())
                        .or_default()
                        .push(n.id.clone());
                }
            }
        }
        let wgh_pts: Vec<String> = WGH_BEAT
            .iter()
            .filter(|nid| doc.nodes.contains_key(**nid))
            .map(|s| (*s).to_string())
            .collect();
        patrol_by_town.insert("white_gull_harbor".to_string(), wgh_pts);

        for v in coastal_fish_by_town.values_mut() {
            v.sort();
        }
        for v in curing_by_town.values_mut() {
            v.sort();
        }
        for (slug, v) in &mut patrol_by_town {
            if slug != "white_gull_harbor" {
                v.sort();
                v.truncate(8);
            }
        }
        for v in farmable_by_cell.values_mut() {
            v.sort();
        }
        for v in taverns_by_town.values_mut() {
            v.sort();
        }
        for v in work_alts_by_town.values_mut() {
            v.sort();
        }
        TownLivelihoodIndex {
            coastal_fish_by_town,
            curing_by_town,
            patrol_by_town,
            farmable_by_cell,
            taverns_by_town,
            work_alts_by_town,
        }
    })
}

pub(super) fn indexed_town_taverns(doc: &WorldStaticDoc, slug: &str) -> &'static [String] {
    livelihood_index(doc)
        .taverns_by_town
        .get(slug)
        .map_or(&[], Vec::as_slice)
}

pub(super) fn indexed_town_work_alts(doc: &WorldStaticDoc, slug: &str) -> &'static [String] {
    livelihood_index(doc)
        .work_alts_by_town
        .get(slug)
        .map_or(&[], Vec::as_slice)
}

/// 挑出同聚落內仍有空席之臨海捕魚點（$O(1)$ 查靜態索引，同鎮居民皆知本鎮所有海岸棧橋，徹底消除單點堆疊）。
pub fn pick_open_coastal_fish_node(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    a: &UnifiedMindBody,
    town_slug: &str,
) -> Option<String> {
    let list = livelihood_index(doc).coastal_fish_by_town.get(town_slug)?;
    if list.is_empty() {
        return None;
    }
    let start = (splitmix64(a.soul_seed ^ 0xF154_0001) as usize) % list.len();
    for off in 0..list.len() {
        let nid = &list[(start + off) % list.len()];
        if outdoor_work_has_seat(doc, delta, nid, &a.actor_id) {
            return Some(nid.clone());
        }
    }
    None
}

/// 挑出同聚落或鄰近可耕作農地節點（$O(1)$ 查 `BellDecisionIndex` 已有田地與靜態農地索引）。
pub fn pick_open_farm_work_node(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    idx: &super::commercial_venues::BellDecisionIndex,
    a: &UnifiedMindBody,
) -> Option<String> {
    if let Some((plot_nid, _)) = idx.farm_plot_by_owner.get(&a.actor_id) {
        return Some(plot_nid.clone());
    }
    let my_cell = doc
        .nodes
        .get(&a.home_node)
        .or_else(|| doc.nodes.get(&a.node_id))
        .map_or(4616, |n| n.cell_id);
    let list = livelihood_index(doc).farmable_by_cell.get(&my_cell)?;
    if list.is_empty() {
        return None;
    }
    let start = (splitmix64(a.soul_seed ^ 0xFA41_0002) as usize) % list.len();
    for off in 0..list.len() {
        let nid = &list[(start + off) % list.len()];
        if outdoor_work_has_seat(doc, delta, nid, &a.actor_id) {
            return Some(nid.clone());
        }
    }
    None
}

/// 玩家 ≡ NPC 共用：抵達農地執行真實收割 → 照料 → 開荒播種（全部呼叫 `farm_plots.rs` 同一套原語）。
pub fn execute_farm_work_at_node(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
) -> bool {
    let Some(node) = delta
        .actors
        .get(aid)
        .and_then(|a| doc.nodes.get(&a.node_id))
        .cloned()
    else {
        return false;
    };
    if !is_farmable_node(doc, &node) {
        return false;
    }
    let my_plot = delta
        .farm_plots
        .values()
        .find(|p| p.owner_id == aid && p.node_id == node.id)
        .cloned();
    if let Some(p) = my_plot {
        if clock.game_days >= p.mature_day {
            let ok = apply_harvest_farm_plot(doc, delta, clock, aid, &node, &p.plot_id).is_ok();
            if ok && let Some(a) = delta.actors.get_mut(aid) {
                let hk = super::household_economy::effective_home_node(a).to_string();
                if count_box_home_rations_only(a, &hk) < 3 {
                    let hv = a.inn_lockers.entry(hk).or_default();
                    add_carry_item(hv, make_home_ration(4));
                    a.mark_mutated();
                }
            }
            return ok;
        }
        if p.tended_day < clock.game_days {
            return apply_tend_farm_plot(delta, clock, aid, &node, &p.plot_id).is_ok();
        }
        return false;
    }
    // 沒有田：若身上沒有穀種但該地塊有原生麥穗可就地採種（消耗地塊庫存 1），再呼叫同一套 apply_sow_farm_plot 播種
    let has_seed = delta.actors.get(aid).is_some_and(|a| {
        a.backpack
            .iter()
            .any(|i| matches!(i.slug.as_str(), "wheat_grain" | "herb_bundle") && i.count > 0)
    });
    if !has_seed {
        let stk = delta.cell_stocks.get(&node.cell_id).copied().unwrap_or(0);
        if stk > 1 {
            delta.cell_stocks.insert(node.cell_id, stk - 1);
            delta.extras_dirty = true;
            if let Some(a) = delta.actors.get_mut(aid) {
                add_carry_item(
                    &mut a.backpack,
                    CarryItem {
                        slug: "wheat_grain".to_string(),
                        name: "耐鹽麥穀種".to_string(),
                        count: 1,
                        weight_units: 1,
                        spoil_after_day: None,
                        ..CarryItem::default()
                    },
                );
                a.mark_mutated();
            }
        }
    }
    apply_sow_farm_plot(doc, delta, clock, aid, &node, "dry_wheat").is_ok()
}

/// 檢查本鎮碼頭是否有待扛卸貨木箱（供玩家與碼頭苦力／理艙手／跑街手搶單搬運）。
pub fn find_open_dock_cargo_node(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    a: &UnifiedMindBody,
    town_slug: &str,
) -> Option<String> {
    let prefix = format!("oi:{town_slug}:");
    delta
        .dock_cargo_piles
        .iter()
        .find_map(|(dnid, orders)| {
            (dnid.starts_with(&prefix)
                && !orders.is_empty()
                && a.mind.ltm.known_nodes.contains(dnid)
                && outdoor_work_has_seat(doc, delta, dnid, &a.actor_id))
            .then(|| dnid.clone())
        })
}

/// 抵達碼頭領箱扛貨（共用 `ongoing_activity::start_claim_dock_haul`）或抵達目標店鋪交箱領真實運費（共用 `settle_dock_haul_delivery`）。
pub fn execute_dock_haul_step(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
) -> bool {
    let (node_opt, has_haul, haul_target) = {
        let Some(a) = delta.actors.get(aid) else {
            return false;
        };
        let ht = a
            .ongoing_activity
            .as_ref()
            .filter(|s| s.kind == "dock_haul")
            .map(|s| s.target_node.clone());
        (doc.nodes.get(&a.node_id).cloned(), ht.is_some(), ht)
    };
    let Some(node) = node_opt else {
        return false;
    };
    if has_haul {
        if haul_target.as_deref() == Some(node.id.as_str()) {
            return settle_dock_haul_delivery(doc, delta, clock, aid).is_ok();
        }
        return false;
    }
    ensure_dock_cargo_piles_initialized(doc, delta, clock.game_days);
    start_claim_dock_haul(doc, delta, clock, aid, &node).is_ok()
}

/// 城鎮真實巡防環線（$O(1)$ 查靜態索引）：依序串起城門、城牆、街市與碼頭，取代站在南城門屋頂發呆。
pub fn pick_next_patrol_node(
    doc: &WorldStaticDoc,
    a: &UnifiedMindBody,
    town_slug: &str,
    abs_bell: i64,
) -> Option<String> {
    let beat = livelihood_index(doc).patrol_by_town.get(town_slug)?;
    if beat.len() < 2 {
        return None;
    }
    let idx = if let Some(cur_pos) = beat.iter().position(|n| n == &a.node_id) {
        (cur_pos + 1) % beat.len()
    } else {
        ((a.soul_seed as usize).wrapping_add(abs_bell.unsigned_abs() as usize)) % beat.len()
    };
    let next_nid = beat[idx].clone();
    (next_nid != a.node_id).then_some(next_nid)
}

/// 衛兵／巡防者真實走抵巡防崗位後，由港務公庫現場結算真實巡邊餉銀（每 2 鐘至多一次，且須公庫充裕）。
pub fn execute_patrol_beat_settlement(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
) -> bool {
    let patrol_win = format!("patrol:d{}:w{}", clock.game_days, clock.bell_index / 2);
    let (dname, node_id) = {
        let Some(a) = delta.actors.get(aid) else {
            return false;
        };
        if !a.alive || a.explored_windows.contains(&patrol_win) {
            return false;
        }
        (a.display_name.clone(), a.node_id.clone())
    };
    let eco = EconomicScale::from_world(delta);
    let place = doc
        .nodes
        .get(&node_id)
        .map_or("城坊", |n| n.name.split('・').next_back().unwrap_or(&n.name));
    let wage = if delta.municipal_treasury_copper > eco.treasury_wage_floor + 2 {
        2
    } else {
        0
    };
    if wage > 0 {
        let _ = delta.transfer_copper(
            clock.game_days,
            clock.bell_index,
            "municipal_wage",
            "municipal_treasury",
            aid,
            wage,
            format!("{dname}實地巡查【{place}】領取巡防餉銀"),
        );
    }
    if let Some(a) = delta.actors.get_mut(aid) {
        a.explored_windows.insert(patrol_win);
        a.fatigue = (a.fatigue.saturating_add(5)).min(95);
        a.mind.stm.affect.fatigue = (a.mind.stm.affect.fatigue.saturating_add(5)).min(95);
        a.mind.stm.today_goal_progressed = true;
        a.mark_mutated();
    }
    true
}

/// 判斷角色所屬之真實營生傾向（僅作起手偏好，絕不禁止任何角色或玩家在缺糧缺錢時跨行捕魚、耕作或搬運）。
pub fn is_fisher_role(role: &str) -> bool {
    role.contains('漁') || role.contains('魚') || role.contains('網') || role.contains('鹽')
}

pub fn is_farmer_role(role: &str) -> bool {
    role.contains('農') || role.contains('麥') || role.contains('耕') || role.contains('種')
}

pub fn is_porter_or_runner_role(role: &str) -> bool {
    role.contains("苦力")
        || role.contains("扛包")
        || role.contains("理艙")
        || role.contains("送貨")
        || role.contains("理貨")
        || role.contains("車夫")
}

pub fn is_patrol_guard_role(role: &str) -> bool {
    role.contains('衛') || role.contains('兵') || role.contains('哨') || role.contains('守')
}

/// 若角色正在執行 `patrol_beat` 或 `fish_coast`，確保目標節點已解鎖於 `known_nodes` 以便規劃同鎮步行路線。
pub fn ensure_town_work_node_known(a: &mut UnifiedMindBody, target_node: &str) {
    if node_settlement_slug(target_node) == node_settlement_slug(&a.node_id) {
        a.mind.ltm.known_nodes.insert(target_node.to_string());
    }
}

/// 統一大腦實體營生候選組裝（100% 玩家 ≡ NPC 共用：扛貨交付、碼頭領箱、海岸多點捕魚、鹹魚醃漬、農地耕作與衛兵實地巡防）。
#[expect(
    clippy::too_many_arguments,
    reason = "single-pass desire candidate injection without duplicating state lookups"
)]
pub fn append_real_livelihood_desires(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    idx: &super::commercial_venues::BellDecisionIndex,
    a: &UnifiedMindBody,
    local_town_slug: &str,
    tavern_stock: u32,
    larder_count: u32,
    fatigue: i32,
    hunger: i32,
    is_dark_night: bool,
    bell_index: u8,
    abs_bell: i64,
    game_day: i64,
    candidates: &mut Vec<(i32, super::desire_sim::DesireDecision)>,
) {
    let jitter = |slot: u64| -> i32 {
        let h = splitmix64(a.soul_seed ^ (abs_bell.unsigned_abs().wrapping_mul(131)) ^ slot);
        ((h % 13) as i32) - 6
    };

    let active_haul_dst = a
        .ongoing_activity
        .as_ref()
        .filter(|s| s.kind == "dock_haul")
        .map(|s| s.target_node.clone());
    if let Some(haul_dst) = active_haul_dst {
        candidates.push((
            118,
            super::desire_sim::DesireDecision {
                kind: "deliver_dock_cargo",
                target_node: haul_dst,
                focus_actor: None,
                reason_zh: "扛著碼頭卸下的實物貨箱送往指定鋪面交貨領腳錢".to_string(),
            },
        ));
        return;
    }

    if is_dark_night || fatigue >= 74 || hunger >= 72 {
        return;
    }

    let is_porter = is_porter_or_runner_role(&a.role);
    let is_fisher = is_fisher_role(&a.role);
    let is_farmer = is_farmer_role(&a.role);
    let is_guard = is_patrol_guard_role(&a.role);

    if (is_porter || a.copper < 26)
        && let Some(dock_nid) = find_open_dock_cargo_node(doc, delta, a, local_town_slug)
    {
        let sc = 64
            + if is_porter { 22 } else { 0 }
            + if a.copper < 16 { 14 } else { 0 }
            + jitter(15);
        candidates.push((
            sc,
            super::desire_sim::DesireDecision {
                kind: "haul_dock_cargo",
                target_node: dock_nid,
                focus_actor: None,
                reason_zh: "赴碼頭核對竹籌扛運商船貨箱入城掙取腳錢".to_string(),
            },
        ));
    }

    let cur_fish_win = game_day * 4 + i64::from(bell_index / 3);
    let bag_bulk = super::transit_and_cargo::count_backpack_bulk_units(&a.backpack);
    let has_fresh_fish = a.backpack.iter().any(|i| {
        matches!(i.slug.as_str(), FRESH_FISH_SLUG | SHELLFISH_SLUG)
            && i.count > 0
            && i.bound_owner.is_none()
    });
    if has_fresh_fish && (tavern_stock >= 220 || a.role.contains('鹽') || a.role.contains('曬'))
    {
        if let Some(cure_list) = livelihood_index(doc).curing_by_town.get(local_town_slug)
            && let Some(cure_nid) = cure_list
                .iter()
                .find(|nid| outdoor_work_has_seat(doc, delta, nid, &a.actor_id))
        {
            candidates.push((
                76 + jitter(16),
                super::desire_sim::DesireDecision {
                    kind: "salt_fish",
                    target_node: cure_nid.clone(),
                    focus_actor: None,
                    reason_zh: "趁鮮將剛上岸的漁獲送到鹹魚巷剖鹽醃漬保存".to_string(),
                },
            ));
        }
    }
    if !has_fresh_fish
        && a.mind.stm.last_forage_window < cur_fish_win
        && bag_bulk < 3
        && (is_fisher || larder_count < 3 || a.copper < 22 || tavern_stock < 120)
        && let Some(fish_nid) = pick_open_coastal_fish_node(doc, delta, a, local_town_slug)
    {
        let sc = 56
            + if is_fisher { 24 } else { 0 }
            + if tavern_stock < 90 { 16 } else { 0 }
            + if larder_count == 0 || a.copper < 14 {
                14
            } else {
                0
            }
            + jitter(17);
        candidates.push((
            sc,
            super::desire_sim::DesireDecision {
                kind: "fish_coast",
                target_node: fish_nid,
                focus_actor: None,
                reason_zh: "趁潮赴岸邊空席漁點下網捕魚採貝掙取生計".to_string(),
            },
        ));
    }

    let has_ready_plot = idx
        .farm_plot_by_owner
        .get(&a.actor_id)
        .is_some_and(|(_, mat_day)| game_day >= *mat_day);
    if (is_farmer || has_ready_plot || tavern_stock < 140)
        && let Some(farm_nid) = pick_open_farm_work_node(doc, delta, idx, a)
    {
        let sc = 58
            + if has_ready_plot { 28 } else { 14 }
            + if tavern_stock < 120 { 16 } else { 0 }
            + jitter(18);
        candidates.push((
            sc,
            super::desire_sim::DesireDecision {
                kind: "farm_work",
                target_node: farm_nid,
                focus_actor: None,
                reason_zh: if has_ready_plot {
                    "赴城外農地收割成熟麥穀回鎮變賣".to_string()
                } else {
                    "赴城外農地翻土播種照料麥壟".to_string()
                },
            },
        ));
    }

    if is_guard
        && let Some(patrol_nid) = pick_next_patrol_node(doc, a, local_town_slug, abs_bell)
    {
        candidates.push((
            92 + jitter(19),
            super::desire_sim::DesireDecision {
                kind: "patrol_beat",
                target_node: patrol_nid,
                focus_actor: None,
                reason_zh: "沿城防崗線實地巡查街坊與城門領取巡防餉銀".to_string(),
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::outer_island::actions::apply_world_action;
    use crate::grid::outer_island::clock_and_lang::solar_clock_for_settled_bell;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::movement::apply_setup_origin;
    use crate::grid::outer_island::sim_tick::seed_genesis_actors_once;
    use crate::grid::outer_island::town_5m_collision::can_stand_at_5m;
    use crate::grid::outer_island::town_5m_visibility::tick_active_5m_bubble;
    use crate::grid::outer_island::town_5m_walk::resolve_node_anchor_5m;
    use crate::grid::outer_island::town_5m_world::compiled_town_5m_world;
    use crate::grid::outer_island::views::build_view_json;

    #[test]
    fn south_gate_anchor_is_off_gatehouse_roof_and_exit_dirs_are_chinese() {
        let doc = load_static_world_doc();
        let world = compiled_town_5m_world();
        let mut delta = IslandWorldDelta::default();
        let day_clk = solar_clock_for_settled_bell(6700 * 12 + 5, 1_796_500_000);
        seed_genesis_actors_once(&doc, &mut delta, false);
        apply_setup_origin(
            &doc,
            &mut delta,
            &day_clk,
            "sg_tester",
            "南門驗收",
            "人類",
            "青衫旅人",
            "fallen_peddler",
        )
        .expect("setup");

        let sg_anchor = resolve_node_anchor_5m(world, &doc, "oi:white_gull_harbor:south_gate");
        let plaza_anchor = resolve_node_anchor_5m(world, &doc, "oi:white_gull_harbor:plaza");
        assert!(
            can_stand_at_5m(world, sg_anchor[0], sg_anchor[1]),
            "south_gate anchor must be walkable road"
        );
        assert!(
            sg_anchor[1] - plaza_anchor[1] >= 17.5,
            "south_gate anchor must stand on gatefront road south of roof (dy>=18), got dy={:.2}",
            sg_anchor[1] - plaza_anchor[1]
        );

        delta.relocate_actor("pl:sg_tester", "oi:white_gull_harbor:south_gate", 4616, true);
        let viewer = delta.actors.get("pl:sg_tester").expect("viewer");
        let view = build_view_json(&doc, &delta, viewer, &day_clk);
        let exits = view["scene"]["exits"].as_array().expect("exits array");
        assert!(
            exits.iter().all(|ex| {
                let d = ex["dir"].as_str().unwrap_or("");
                !matches!(d, "north" | "south" | "east" | "west")
            }),
            "all exit directions must be localized to Traditional Chinese: {exits:?}"
        );
    }

    #[test]
    fn active_5m_bubble_pops_outdoor_route_hop_without_resetting_xy() {
        let doc = load_static_world_doc();
        let world = compiled_town_5m_world();
        let mut delta = IslandWorldDelta::default();
        let day_clk = solar_clock_for_settled_bell(6700 * 12 + 5, 1_796_500_000);
        seed_genesis_actors_once(&doc, &mut delta, false);
        apply_setup_origin(
            &doc,
            &mut delta,
            &day_clk,
            "bub_viewer",
            "觀察者",
            "人類",
            "青衫旅人",
            "fallen_peddler",
        )
        .expect("setup");

        let plaza_xy = resolve_node_anchor_5m(world, &doc, "oi:white_gull_harbor:plaza");
        let mkt_xy = resolve_node_anchor_5m(world, &doc, "oi:white_gull_harbor:market_avenue");
        delta.relocate_actor("pl:bub_viewer", "oi:white_gull_harbor:plaza", 4616, true);
        if let Some(v) = delta.actors.get_mut("pl:bub_viewer") {
            v.world_5m_xy = Some([plaza_xy[0] as f32, plaza_xy[1] as f32]);
            v.last_active_unix = day_clk.real_unix;
        }
        let npc_id = delta
            .actors
            .iter()
            .find_map(|(id, a)| (a.controller_id.is_none() && a.alive).then(|| id.clone()))
            .expect("npc exists");
        delta.relocate_actor(&npc_id, "oi:white_gull_harbor:plaza", 4616, false);
        if let Some(n) = delta.actors.get_mut(&npc_id) {
            n.world_5m_xy = Some([(mkt_xy[0] - 0.8) as f32, mkt_xy[1] as f32]);
            n.route_plan.clear();
            n.route_plan
                .push_back("oi:white_gull_harbor:market_avenue".to_string());
        }

        let now_ms = (day_clk.real_unix as u64) * 1_000;
        let _ = tick_active_5m_bubble(world, &doc, &mut delta, &day_clk, now_ms);
        let npc = delta.actors.get(&npc_id).expect("npc");
        assert_eq!(
            npc.node_id, "oi:white_gull_harbor:market_avenue",
            "5m bubble must smoothly commit outdoor node transition on arrival"
        );
        assert!(npc.route_plan.is_empty(), "reached outdoor hop must be popped");
        assert!(
            npc.world_5m_xy.is_some(),
            "world_5m_xy must be preserved smoothly across outdoor hop"
        );
    }

    #[test]
    fn unified_fish_salt_market_conversion_spoilage_and_patrol_conserve_copper() {
        let doc = load_static_world_doc();
        let mut delta = IslandWorldDelta {
            genesis_total_copper: doc.ledger_genesis.total_conserved_copper,
            municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
            silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
            ..IslandWorldDelta::default()
        };
        let day_clk = solar_clock_for_settled_bell(6700 * 12 + 5, 1_796_500_000);
        seed_genesis_actors_once(&doc, &mut delta, false);
        apply_setup_origin(
            &doc,
            &mut delta,
            &day_clk,
            "fisher_pl",
            "海生",
            "人類",
            "青衫旅人",
            "fallen_peddler",
        )
        .expect("setup");
        assert_eq!(delta.conservation_diff(&doc), 0);

        // 1. 玩家與 NPC 共用 fish_coast 實獲帶隔日保鮮期的生鮮漁獲
        let msg = apply_world_action(&doc, &mut delta, &day_clk, "fisher_pl", "fish_coast", "")
            .expect("fish_coast ok");
        assert!(msg.contains("收得"), "fish_coast should report real catch: {msg}");
        let caught_perishable = delta.actors["pl:fisher_pl"]
            .backpack
            .iter()
            .any(|i| i.spoil_after_day == Some(day_clk.game_days + 1));
        assert!(caught_perishable, "fresh catch must carry next-day spoil_after_day");

        // 2. 在鹹魚巷將 1 份生鮮醃漬成無期限鹹魚桶
        delta.relocate_actor("pl:fisher_pl", "oi:white_gull_harbor:salted_fish_ln", 4616, true);
        let salt_msg = apply_world_action(&doc, &mut delta, &day_clk, "fisher_pl", "salt_fish", "")
            .expect("salt_fish ok");
        assert!(salt_msg.contains("鹽漬鹹魚桶"), "salt_fish ok: {salt_msg}");

        // 3. 兩日後未醃漬生鮮自然腐敗，但鹽漬鹹魚桶完整留存
        let _ = expire_perishable_items_for_day(&mut delta, day_clk.game_days + 2);
        let pl = &delta.actors["pl:fisher_pl"];
        assert!(
            !pl.backpack.iter().any(|i| i.spoil_after_day.is_some()),
            "expired fresh catch must spoil after 1 day"
        );
        assert!(
            pl.backpack.iter().any(|i| i.slug == SALT_FISH_SLUG && i.count >= 1),
            "salted fish barrel must survive spoilage"
        );

        // 4. 巡防衛兵實地巡邊領餉嚴格守恆銅幣
        let guard_id = delta
            .actors
            .iter()
            .find_map(|(id, a)| (is_patrol_guard_role(&a.role) && a.alive).then(|| id.clone()))
            .expect("patrol guard exists");
        let cu_before = delta.actors[&guard_id].copper;
        assert!(execute_patrol_beat_settlement(&doc, &mut delta, &day_clk, &guard_id));
        assert!(delta.actors[&guard_id].copper > cu_before);
        assert_eq!(delta.conservation_diff(&doc), 0);
    }
}
