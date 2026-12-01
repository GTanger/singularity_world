//! 全封閉實物經濟四根內循環穩定閥（嚴守 `conservation_diff == 0` 與物資絕對守恆）。
//!
//! 1. **人口與總幣量比例化水位（`EconomicScale`）**：公庫薪餉／採購／平準門檻與各鎮酒館倉容隨全島存活人口動態縮放；
//! 2. **富商多管道比例回流（`settle_wealth_recycling_and_craft_commissions`）**：拔除寫死 6 人上限，按超額現金比例動態僱工並向同鎮工坊下訂實體原料委託；
//! 3. **非現金底層緩衝（`settle_non_cash_subsistence_buffers`）**：幫手學徒工食供膳 ＋ 貧戶以工抵糧（實扣提供者木箱 → 實入家戶箱，零口糧增生）；
//! 4. **和平時期實體折舊與修繕閉環（`settle_daily_physical_depreciation_and_repair`）**：勞動工具確定性磨損 → 付費消耗工坊鐵／煤／木料修繕歸零。

use std::collections::BTreeMap;

use super::appraisal::ConcernCause;
use super::clock_and_lang::SolarClockSnapshot;
use super::household_economy::{
    MAX_HOUSEHOLD_LARDER, MAX_TAVERN_LARDER, build_household_larder_index,
    count_box_home_rations_only, deduct_box_home_rations, effective_home_node,
    household_bucket_key, is_craft_or_shop_master_role, is_food_producer_role,
    is_helper_or_apprentice_role, make_home_ration,
};
use super::movement::add_carry_item;
use super::rural_migrate::nearest_core_town_cell_id;
use super::types::{CarryItem, IslandWorldDelta, UnifiedMindBody, WorldStaticDoc};

/// 全島宏觀經濟比例尺：1,000 人時對齊既有基線（`scale_milli = 1000`），3,000～5,000 人自動等比擴張。
#[derive(Debug, Clone, Copy)]
pub struct EconomicScale {
    pub alive_npcs: usize,
    /// 千分比縮放係數（`>= 1000`，1,000 人為 `1000`，3,000 人約 `3000`）
    pub scale_milli: i64,
    pub treasury_wage_high: i64,
    pub treasury_wage_mid: i64,
    pub treasury_wage_floor: i64,
    pub treasury_low_levy_trigger: i64,
    pub treasury_craft_floor: i64,
    pub treasury_food_stabilize_floor: i64,
    pub max_craft_batches_per_shop: usize,
}

impl EconomicScale {
    pub fn from_world(delta: &IslandWorldDelta) -> Self {
        let alive_npcs = delta
            .actors
            .values()
            .filter(|a| a.alive && a.setup_done && a.controller_id.is_none() && !a.actor_id.starts_with("pl:"))
            .count();
        let pop_milli = (alive_npcs as i64).max(1_000);
        let money_milli = if delta.genesis_total_copper > 0 {
            ((delta.genesis_total_copper * 1_000) / 120_805).max(1_000)
        } else {
            1_000
        };
        // 取人口與總幣量之較小值作為保守公庫安全尺度，避免未擴幣時公庫門檻虛高鎖死
        let scale_milli = pop_milli.min(money_milli).max(1_000);
        let scaled = |base: i64| -> i64 { (base * scale_milli) / 1_000 };
        Self {
            alive_npcs,
            scale_milli,
            treasury_wage_high: scaled(26_500),
            treasury_wage_mid: scaled(20_500),
            treasury_wage_floor: scaled(8_000),
            treasury_low_levy_trigger: scaled(24_800),
            treasury_craft_floor: scaled(12_500),
            treasury_food_stabilize_floor: scaled(12_000),
            max_craft_batches_per_shop: ((6 * scale_milli) / 1_000).clamp(6, 24) as usize,
        }
    }
}

/// 計算指定核心城鎮（含該鎮直屬關廂與鄰近農村）之常駐存活人口。
pub fn core_town_resident_count(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    town_cid: u32,
) -> u32 {
    let core_cid = nearest_core_town_cell_id(doc, town_cid);
    delta
        .actors
        .values()
        .filter(|a| {
            a.alive
                && a.setup_done
                && doc
                    .nodes
                    .get(effective_home_node(a))
                    .is_some_and(|n| n.cell_id == core_cid)
        })
        .count() as u32
}

/// 依城鎮常駐人口動態計算該鎮酒館／糧行總倉容上限（1,000 人基準 640，大鎮隨人口等比放大至最多 2,800）。
pub fn town_tavern_larder_cap(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    town_cid: u32,
) -> u32 {
    let pop = core_town_resident_count(doc, delta, town_cid);
    pop.saturating_mul(3).clamp(MAX_TAVERN_LARDER, 2_800)
}

/// 依超額銅幣與全島規模計算累進港堤／驛道維護公費（確保富商不過度抽乾流動性，亦不傷及小戶生計）。
pub fn compute_progressive_levy(
    a: &UnifiedMindBody,
    operates_active_shop: bool,
    low_treasury: bool,
) -> Option<i64> {
    if operates_active_shop && a.copper >= 75 {
        let levy = if a.copper > 500 {
            28 + (a.copper - 500) / 6
        } else if a.copper > 320 {
            10 + (a.copper - 320) / 10
        } else {
            ((a.copper - 60) / 14).clamp(2, 10)
        };
        Some(levy.min(a.copper - 60))
    } else if a.copper >= 220 {
        let levy = if a.copper > 420 {
            16 + (a.copper - 420) / 8
        } else {
            ((a.copper - 200) / 14).clamp(1, 14)
        };
        Some(levy.min(a.copper - 160))
    } else if low_treasury && a.copper >= 72 {
        Some(((a.copper - 62) / 12).clamp(1, 6))
    } else {
        None
    }
}

fn deduct_clean_raw_material(items: &mut Vec<CarryItem>, slug: &str) -> bool {
    for idx in 0..items.len() {
        if items[idx].slug == slug
            && items[idx].bound_owner.is_none()
            && items[idx].stolen_from.is_none()
            && items[idx].count > 0
        {
            items[idx].count -= 1;
            if items[idx].count == 0 {
                items.remove(idx);
            }
            return true;
        }
    }
    false
}

fn count_clean_raw_material(items: &[CarryItem], slug: &str) -> u32 {
    items
        .iter()
        .filter(|i| {
            i.slug == slug
                && i.bound_owner.is_none()
                && i.stolen_from.is_none()
                && i.count > 0
        })
        .map(|i| i.count)
        .sum()
}

/// 穩定閥 2：富商與大戶多管道比例回流（動態擴編僱工 ＋ 向同鎮工坊下訂實體原料委託，拔除 6 人硬上限）。
pub fn settle_wealth_recycling_and_craft_commissions(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    cell_low_workers: &BTreeMap<u32, Vec<(String, String)>>,
) {
    let mut rich_patrons: Vec<(String, u32, String, i64)> = Vec::new();
    let mut cell_artisans: BTreeMap<u32, Vec<(String, String, String)>> = BTreeMap::new();

    for (aid, a) in &delta.actors {
        if !a.alive || !a.setup_done || a.controller_id.is_some() || aid.starts_with("pl:") {
            continue;
        }
        let hk = effective_home_node(a);
        let raw_cid = doc.nodes.get(hk).map_or(4616, |n| n.cell_id);
        let cid = nearest_core_town_cell_id(doc, raw_cid);

        let is_master = is_craft_or_shop_master_role(&a.role);
        let reserve = if is_master { 260 } else { 220 };
        if a.copper >= reserve + 60 {
            rich_patrons.push((aid.clone(), cid, a.display_name.clone(), reserve));
        }

        if matches!(
            a.role.as_str(),
            "鍛鐵匠" | "木匠" | "皮匠" | "草藥師" | "石工"
        ) {
            cell_artisans.entry(cid).or_default().push((
                aid.clone(),
                a.display_name.clone(),
                a.work_node.clone(),
            ));
        }
    }

    for (pid, cid, pname, reserve) in rich_patrons {
        // 管道 A：超額資金優先向同鎮工匠訂購實體修繕件（實扣工坊原料，把錢導入第二產業）
        if let Some(artisans) = cell_artisans.get(&cid)
            && !artisans.is_empty()
        {
            let cur_copper = delta.actors.get(&pid).map_or(0, |a| a.copper);
            let excess = (cur_copper - reserve).max(0);
            let commission_quota = ((excess / 90) as usize).clamp(1, 8);
            let base = (clock.game_days.unsigned_abs() as usize) * 3;

            for slot in 0..commission_quota {
                if delta.actors.get(&pid).is_none_or(|p| p.copper < reserve + 12) {
                    break;
                }
                let (art_id, art_name, art_work) = &artisans[(base + slot) % artisans.len()];
                if art_id == &pid {
                    continue;
                }
                let material_hit = delta.actors.get(art_id).and_then(|art| {
                    let wv = art.inn_lockers.get(art_work)?;
                    [
                        ("iron_ore", 7_i64, "鐵箍與船鉚件"),
                        ("timber_log", 6_i64, "修屋乾松木料"),
                        ("driftwood", 5_i64, "防水木板與桶箍"),
                        ("herb_bundle", 5_i64, "驅潮防病苦艾包"),
                        ("beast_tallow", 5_i64, "防水塗油蠟脂"),
                    ]
                    .into_iter()
                    .find(|(slug, _, _)| count_clean_raw_material(wv, slug) >= 2)
                });
                let Some((mat_slug, price, prod_zh)) = material_hit else {
                    continue;
                };
                let deducted = delta
                    .actors
                    .get_mut(art_id)
                    .and_then(|art| art.inn_lockers.get_mut(art_work))
                    .is_some_and(|wv| deduct_clean_raw_material(wv, mat_slug));
                if !deducted {
                    continue;
                }
                let ok = delta.transfer_copper(
                    clock.game_days,
                    clock.bell_index,
                    "craft_commission",
                    &pid,
                    art_id,
                    price,
                    format!("{pname}向{art_name}訂購【{prod_zh}】修繕鋪宅"),
                );
                if ok {
                    if let Some(p) = delta.actors.get_mut(&pid) {
                        p.mark_mutated();
                    }
                    if let Some(art) = delta.actors.get_mut(art_id) {
                        art.mind.stm.today_goal_progressed = true;
                        art.mark_mutated();
                    }
                } else if let Some(art) = delta.actors.get_mut(art_id) {
                    let wv = art.inn_lockers.entry(art_work.clone()).or_default();
                    add_carry_item(
                        wv,
                        CarryItem {
                            slug: mat_slug.to_string(),
                            name: prod_zh.to_string(),
                            count: 1,
                            weight_units: 1,
                            ..CarryItem::default()
                        },
                    );
                }
            }
        }

        // 管道 B：動態比例僱工（名額依超額現金比例擴張，不再寫死 6 人，優先流向同鎮底層）
        let Some(local_workers) = cell_low_workers.get(&cid) else {
            continue;
        };
        if local_workers.is_empty() {
            continue;
        }
        let cur_copper = delta.actors.get(&pid).map_or(0, |a| a.copper);
        let excess = (cur_copper - reserve).max(0);
        let hire_slots = ((excess / 36) as usize).clamp(2, 40).min(local_workers.len());
        let base_off = (clock.game_days.unsigned_abs() as usize) * 7;

        for slot in 0..hire_slots {
            if delta.actors.get(&pid).is_none_or(|p| p.copper < reserve) {
                break;
            }
            let (wid, wname) = &local_workers[(base_off + slot) % local_workers.len()];
            if wid == &pid {
                continue;
            }
            let wage = if excess >= 360 { 5 } else { 4 };
            let paid = delta.transfer_copper(
                clock.game_days,
                clock.bell_index,
                "tavern_upkeep",
                &pid,
                wid,
                wage,
                format!("{pname}僱請{wname}修繕屋瓦水渠、搬貨添柴"),
            );
            if paid {
                if let Some(p) = delta.actors.get_mut(&pid) {
                    p.mark_mutated();
                }
                if let Some(w) = delta.actors.get_mut(wid) {
                    w.mind.stm.today_goal_progressed = true;
                    w.mark_mutated();
                }
            }
        }
    }
}

/// 穩定閥 3：非現金底層緩衝（工食供膳 ＋ 以工抵糧）。
///
/// 嚴格物資守恆：每一份口糧都必須從同鎮餘糧充裕的酒館或農漁大戶實倉扣減，再存入受助家戶木箱，絕不憑空造糧。
pub fn settle_non_cash_subsistence_buffers(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    cell_tavern_cache: &BTreeMap<u32, (Option<String>, Option<String>)>,
) {
    let hh_larders = build_household_larder_index(delta);

    // 預先整理各核心鎮餘糧充裕之農漁戶（存糧 >= 9 份），供酒館見底時接力承接以工抵糧
    let mut surplus_producers: BTreeMap<u32, Vec<(String, String)>> = BTreeMap::new();
    let mut needy_actors: Vec<(String, u32, String, bool)> = Vec::new();

    for (aid, a) in &delta.actors {
        if !a.alive || !a.setup_done || a.controller_id.is_some() || aid.starts_with("pl:") {
            continue;
        }
        let hk = effective_home_node(a).to_string();
        let raw_cid = doc.nodes.get(&hk).map_or(4616, |n| n.cell_id);
        let cid = nearest_core_town_cell_id(doc, raw_cid);

        if is_food_producer_role(&a.role) && count_box_home_rations_only(a, &hk) >= 9 {
            surplus_producers.entry(cid).or_default().push((aid.clone(), hk.clone()));
            continue;
        }

        let hh_key = household_bucket_key(a);
        let larder = hh_larders.get(&hh_key).copied().unwrap_or(0);
        if larder > 0 {
            continue;
        }
        let is_board_staff = is_helper_or_apprentice_role(&a.role)
            || a.role.contains("學徒")
            || a.role.contains("苦力")
            || a.role.contains("手");
        if (is_board_staff && a.copper < 4) || a.copper < 2 {
            needy_actors.push((aid.clone(), cid, hk, is_board_staff));
        }
    }

    if needy_actors.is_empty() {
        return;
    }

    // 避免同家戶在同響鐘重複領取多份工抵糧
    let mut served_households = std::collections::BTreeSet::new();

    for (aid, cid, home_key, is_board_staff) in needy_actors {
        let Some(hh_key) = delta.actors.get(&aid).map(household_bucket_key) else {
            continue;
        };
        if !served_households.insert(hh_key) {
            continue;
        }

        let ration_grant: u32 = 2;
        let mut granted = false;

        // 優先向同鎮酒館倉位領取工食供膳／以工抵糧（保留酒館至少 18 份底線）
        if let Some((Some(tav_nid), Some(keeper_id))) = cell_tavern_cache.get(&cid)
            && keeper_id != &aid
            && delta
                .actors
                .get(keeper_id)
                .is_some_and(|k| count_box_home_rations_only(k, tav_nid) >= 18 + ration_grant)
            && delta
                .actors
                .get_mut(keeper_id)
                .is_some_and(|k| deduct_box_home_rations(k, tav_nid, ration_grant))
        {
            if let Some(k) = delta.actors.get_mut(keeper_id) {
                k.mark_mutated();
            }
            granted = true;
        }

        // 次選向同鎮餘糧充裕之農漁戶挑水曬網換糧（依遊戲日輪轉分擔）
        if !granted
            && let Some(prods) = surplus_producers.get(&cid)
            && !prods.is_empty()
        {
            let rot = (clock.game_days.unsigned_abs() as usize) % prods.len();
            for step in 0..prods.len() {
                let (pid, phk) = &prods[(rot + step) % prods.len()];
                if pid == &aid {
                    continue;
                }
                if delta
                    .actors
                    .get(pid)
                    .is_some_and(|p| count_box_home_rations_only(p, phk) >= 7 + ration_grant)
                    && delta
                        .actors
                        .get_mut(pid)
                        .is_some_and(|p| deduct_box_home_rations(p, phk, ration_grant))
                {
                    if let Some(p) = delta.actors.get_mut(pid) {
                        p.mark_mutated();
                    }
                    granted = true;
                    break;
                }
            }
        }

        if granted && let Some(a) = delta.actors.get_mut(&aid) {
            let cur = count_box_home_rations_only(a, &home_key);
            if cur < MAX_HOUSEHOLD_LARDER {
                let add_n = (MAX_HOUSEHOLD_LARDER - cur).min(ration_grant);
                let bv = a.inn_lockers.entry(home_key).or_default();
                add_carry_item(bv, make_home_ration(add_n));
            }
            if !is_board_staff {
                a.fatigue = a.fatigue.saturating_add(12).min(95);
            }
            a.mind
                .resolve_concerns_matching(ConcernCause::LivelihoodShortfall, None, 32);
            a.mind.stm.today_goal_progressed = true;
            a.mark_mutated();
        }
    }
}

/// 穩定閥 4：和平時期實體工具折舊與同鎮工坊修繕閉環。
///
/// 每日 `bell 8` 依確定性輪轉對勞動角色隨身器具產生真實耗損，並由具支付能力者向同鎮鍛鐵匠／木匠付費整修
/// （優先實扣工坊 1 份 `iron_ore` / `black_coal` / `driftwood`），形成和平時期穩定實體物資消耗匯流口。
pub fn settle_daily_physical_depreciation_and_repair(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
) {
    let mut cell_smiths: BTreeMap<u32, Vec<(String, String, String)>> = BTreeMap::new();
    let mut wear_candidates: Vec<String> = Vec::new();
    let mut repair_candidates: Vec<(String, u32, String)> = Vec::new();

    for (aid, a) in &delta.actors {
        if !a.alive || !a.setup_done || a.controller_id.is_some() || aid.starts_with("pl:") {
            continue;
        }
        let hk = effective_home_node(a);
        let raw_cid = doc.nodes.get(hk).map_or(4616, |n| n.cell_id);
        let cid = nearest_core_town_cell_id(doc, raw_cid);

        if matches!(a.role.as_str(), "鍛鐵匠" | "木匠" | "鍛鐵匠學徒") {
            cell_smiths.entry(cid).or_default().push((
                aid.clone(),
                a.display_name.clone(),
                a.work_node.clone(),
            ));
        }

        // 每位實體勞動者約每 6 個遊戲日累積一次器具磨損（最高至 wear_stage = 2，留餘地避免折斷鎖死）
        let heavy_labor = is_food_producer_role(&a.role)
            || matches!(
                a.role.as_str(),
                "碼頭苦力" | "石工" | "巡城衛兵" | "扛包理艙手" | "木匠" | "鍛鐵匠" | "皮匠"
            );
        if heavy_labor
            && a.bound_weapon.wear_stage < 2
            && (a.soul_seed.wrapping_add(clock.game_days.unsigned_abs())) % 6 == 0
        {
            wear_candidates.push(aid.clone());
        }

        if a.bound_weapon.wear_stage >= 1 && a.copper >= 14 {
            repair_candidates.push((aid.clone(), cid, a.display_name.clone()));
        }
    }

    for aid in wear_candidates {
        if let Some(a) = delta.actors.get_mut(&aid) {
            a.bound_weapon.wear_stage = a.bound_weapon.wear_stage.saturating_add(1).min(2);
            a.mark_mutated();
        }
    }

    for (idx, (aid, cid, aname)) in repair_candidates.into_iter().enumerate() {
        let Some(smiths) = cell_smiths.get(&cid) else {
            continue;
        };
        if smiths.is_empty() {
            continue;
        }
        let (sid, sname, swork) = &smiths[(idx + clock.game_days.unsigned_abs() as usize) % smiths.len()];
        if sid == &aid {
            continue;
        }
        let repair_fee: i64 = 3;
        if delta.actors.get(&aid).is_none_or(|a| a.copper < repair_fee + 8) {
            continue;
        }
        // 優先消耗工坊實倉 1 份鍛料／木料（若工坊暫無存料仍可做基礎磨刃校木，不硬卡死）
        let consumed_mat: Option<&'static str> = delta.actors.get_mut(sid).and_then(|s| {
            let wv = s.inn_lockers.get_mut(swork)?;
            for slug in ["iron_ore", "black_coal", "driftwood", "timber_log"] {
                if deduct_clean_raw_material(wv, slug) {
                    return Some(slug);
                }
            }
            None
        });
        let paid = delta.transfer_copper(
            clock.game_days,
            clock.bell_index,
            "tool_repair",
            &aid,
            sid,
            repair_fee,
            format!("{aname}託{sname}磨刃修繕日常生計器具"),
        );
        if paid {
            if let Some(a) = delta.actors.get_mut(&aid) {
                a.bound_weapon.wear_stage = 0;
                a.mark_mutated();
            }
            if let Some(s) = delta.actors.get_mut(sid) {
                s.mind.stm.today_goal_progressed = true;
                s.mark_mutated();
            }
        } else if let Some(mat_slug) = consumed_mat
            && let Some(s) = delta.actors.get_mut(sid)
        {
            let wv = s.inn_lockers.entry(swork.clone()).or_default();
            add_carry_item(
                wv,
                CarryItem {
                    slug: mat_slug.to_string(),
                    name: mat_slug.to_string(),
                    count: 1,
                    weight_units: 1,
                    ..CarryItem::default()
                },
            );
        }
    }
}
