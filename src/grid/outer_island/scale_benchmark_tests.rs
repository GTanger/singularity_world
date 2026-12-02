//! 儲存拆表瘦身、跨鎮餘糧調撥與 1K／3K／5K／10K 全真活（零凍結）單機壓測套件。

use std::time::Instant;

use super::clock_and_lang::solar_clock_for_settled_bell;
use super::engine::load_static_world_doc;
use super::household_economy::{
    HOME_RATION_SLUG, count_box_home_rations_only, ensure_household_larders_seeded_once,
    find_town_tavern_and_keeper, make_home_ration,
};
use super::live_commodities::ensure_shop_material_stocks_seeded;
use super::movement::add_carry_item;
use super::persist_mind::{
    NodeInternTable, deserialize_compact_ltm_json, serialize_compact_ltm_json,
    serialize_hot_actor_json,
};
use super::persist_pg::prepare_commit_batch;
use super::sim_tick::{seed_genesis_actors_once, tick_outer_island_world};
use super::supply_transfer::{
    route_unloaded_freight_preserving_overflow, settle_intertown_transfer_crate,
    try_load_intertown_surplus_crate,
};
use super::types::{IslandWorldDelta, UnifiedMindBody, WorldStaticDoc};

fn read_self_vm_rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|txt| {
            txt.lines().find_map(|ln| {
                ln.strip_prefix("VmRSS:")
                    .and_then(|rest| rest.split_whitespace().next())
                    .and_then(|num| num.parse::<u64>().ok())
            })
        })
        .unwrap_or(0)
}

fn clone_extra_population(doc: &WorldStaticDoc, delta: &mut IslandWorldDelta, target_total: usize) {
    let base_actors: Vec<UnifiedMindBody> = delta
        .actors
        .values()
        .filter(|a| a.alive && a.controller_id.is_none() && !a.actor_id.starts_with("pl:"))
        .cloned()
        .collect();
    let base_n = base_actors.len();
    assert!(base_n > 0);
    let mut seq = 0usize;
    while delta.actors.len() < target_total {
        let src = &base_actors[seq % base_n];
        seq += 1;
        let mut clone = src.clone();
        clone.actor_id = format!("bench_npc_{seq:05}");
        clone.display_name = format!("行腳客{seq}");
        clone.soul_seed = 900_000_000u64 + seq as u64;
        clone.copper = 30;
        clone.dirty = false;
        clone.rev = 1;
        clone.flushed_rev = 1;
        clone.flushed_ltm_rev = clone.mind.ltm.rev();
        clone.flushed_copper = 30;
        delta.genesis_total_copper += 30;
        delta.upsert_actor(clone);
    }
    delta.rebuild_indexes();
    assert_eq!(delta.conservation_diff(doc), 0);
}

fn fresh_world_delta(doc: &WorldStaticDoc) -> IslandWorldDelta {
    let mut delta = IslandWorldDelta {
        genesis_total_copper: doc.ledger_genesis.total_conserved_copper,
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..IslandWorldDelta::default()
    };
    seed_genesis_actors_once(doc, &mut delta, false);
    ensure_household_larders_seeded_once(&mut delta);
    ensure_shop_material_stocks_seeded(doc, &mut delta);
    delta.node_intern = NodeInternTable::default();
    delta.node_intern.ensure_static_doc_nodes(doc);
    assert_eq!(delta.conservation_diff(doc), 0);
    delta
}

#[test]
fn split_mind_storage_roundtrip_and_incremental_ltm_guard() {
    let doc = load_static_world_doc();
    let mut delta = fresh_world_delta(&doc);

    // 挑選一名帶豐富 known_nodes 與記憶的居民驗證瘦身比與無損往返
    let sample_id = delta
        .actors
        .keys()
        .next()
        .expect("seeded actor exists")
        .clone();
    {
        let a = delta.actors.get_mut(&sample_id).expect("sample actor");
        for nid in doc.nodes.keys().take(400) {
            a.mind.ltm.known_nodes.insert(nid.clone());
        }
        a.mind.ltm.known_nodes.insert("oi:dynamic:test_hut_99".to_string());
        a.flushed_rev = 0;
        a.flushed_ltm_rev = 0;
        a.mark_mutated();
    }

    let a_ref = delta.actors.get(&sample_id).expect("sample actor");
    let full_json = serde_json::to_string(a_ref).expect("full serialize");
    let hot_json = serialize_hot_actor_json(a_ref).expect("hot serialize");
    assert!(
        hot_json.len() * 3 < full_json.len(),
        "hot actor json ({}) should be dramatically smaller than full json ({})",
        hot_json.len(),
        full_json.len()
    );

    let mut extra = std::collections::BTreeMap::new();
    let mut next_id = super::persist_mind::next_intern_id_hint(&delta.node_intern);
    let compact_ltm = serialize_compact_ltm_json(
        &a_ref.mind.ltm,
        &delta.node_intern,
        &mut extra,
        &mut next_id,
    )
    .expect("compact ltm serialize");
    let raw_ltm = serde_json::to_string(&*a_ref.mind.ltm).expect("raw ltm serialize");
    assert!(
        compact_ltm.len() + 4_000 < raw_ltm.len(),
        "interned known_nodes compact ltm ({}) should save >4KB over raw ltm ({})",
        compact_ltm.len(),
        raw_ltm.len()
    );

    let mut restored_intern = delta.node_intern.clone();
    let extra_pairs: Vec<(i32, String)> = extra
        .into_iter()
        .map(|(nid, id)| (id as i32, nid))
        .collect();
    restored_intern.ack_committed_nodes(&extra_pairs);
    let restored_ltm =
        deserialize_compact_ltm_json(&compact_ltm, &restored_intern).expect("restore ltm");
    assert_eq!(restored_ltm.known_nodes, a_ref.mind.ltm.known_nodes);
    assert_eq!(restored_ltm.known_cells, a_ref.mind.ltm.known_cells);

    // 驗證首次 commit 帶出 mind_rows，之後僅修改 stm/fatigue/walk 再次 commit 應完全不觸發 mind_rows！
    let b1 = prepare_commit_batch(&doc, &delta, true).expect("batch 1");
    assert_eq!(b1.mind_rows.len(), delta.actors.len());
    super::persist_pg::ack_commit_batch(&mut delta, &b1);

    let rev_before = delta.actors.get(&sample_id).expect("a").mind.ltm.rev();
    {
        let a = delta.actors.get_mut(&sample_id).expect("a");
        let cur_nid = a.node_id.clone();
        let cur_cid = doc.nodes.get(&cur_nid).map_or(4616, |n| n.cell_id);
        a.fatigue = a.fatigue.saturating_add(5);
        a.mind.stm.affect.hunger = a.mind.stm.affect.hunger.saturating_add(4);
        a.mind.record_footstep(&cur_nid, cur_cid);
        a.mark_mutated();
    }
    let rev_after = delta.actors.get(&sample_id).expect("a").mind.ltm.rev();
    assert_eq!(
        rev_before, rev_after,
        "stm-only mutation + revisiting known node must NOT bump ltm_rev"
    );

    let b2 = prepare_commit_batch(&doc, &delta, false).expect("batch 2");
    assert_eq!(b2.actor_rows.len(), 1, "hot row must still flush");
    assert_eq!(
        b2.mind_rows.len(),
        0,
        "unchanged ltm must NOT flush to oi_actor_minds"
    );
}

#[test]
fn intertown_surplus_transfer_and_overflow_preserve_stock_and_copper() {
    let doc = load_static_world_doc();
    let mut delta = fresh_world_delta(&doc);

    let gp_cid = 4525u32; // 灰松林驛
    let wgh_cid = 4616u32; // 白鷗港
    let (Some(gp_tn), Some(gp_kid)) = find_town_tavern_and_keeper(&doc, &delta, gp_cid) else {
        panic!("greypine tavern missing");
    };
    let (Some(wgh_tn), Some(wgh_kid)) = find_town_tavern_and_keeper(&doc, &delta, wgh_cid) else {
        panic!("wgh tavern missing");
    };

    // 讓灰松林驛滿倉 400、白鷗港見底 5
    {
        let gk = delta.actors.get_mut(&gp_kid).expect("gp keeper");
        gk.inn_lockers
            .entry(gp_tn.clone())
            .or_default()
            .retain(|i| i.slug != HOME_RATION_SLUG);
        add_carry_item(
            gk.inn_lockers.entry(gp_tn.clone()).or_default(),
            make_home_ration(400),
        );
    }
    {
        let wk = delta.actors.get_mut(&wgh_kid).expect("wgh keeper");
        wk.inn_lockers
            .entry(wgh_tn.clone())
            .or_default()
            .retain(|i| i.slug != HOME_RATION_SLUG);
        add_carry_item(
            wk.inn_lockers.entry(wgh_tn.clone()).or_default(),
            make_home_ration(5),
        );
    }

    // 1. 東西幹線運麥進滿倉灰松林驛時，溢倉部分必須留車不蒸發
    let overflow = route_unloaded_freight_preserving_overflow(
        &doc,
        &mut delta,
        gp_cid,
        vec![("wheat_grain".to_string(), "飽滿黑麥穀袋".to_string(), 6)],
    );
    assert!(
        !overflow.is_empty(),
        "surplus wheat arriving at full Greypine tavern must remain on cart for starving towns"
    );

    // 2. 滿倉灰松林驛主動裝箱跨鎮餘糧支援缺糧白鷗港，運抵後實卸入庫且銅幣嚴格守恆
    let route = vec![
        "oi:greypine_post:plaza".to_string(),
        "oi:white_gull_harbor:plaza".to_string(),
    ];
    let crate_item = try_load_intertown_surplus_crate(&doc, &mut delta, gp_cid, &route)
        .expect("full town should dispatch surplus crate to deficit port");
    assert_eq!(crate_item.dest_node, "oi:white_gull_harbor:plaza");
    let gp_after_load = count_box_home_rations_only(delta.actors.get(&gp_kid).expect("gk"), &gp_tn);
    assert_eq!(gp_after_load, 400 - crate_item.count);

    let clock = solar_clock_for_settled_bell(6675 * 12 + 5, 1_796_000_000);
    let rem = settle_intertown_transfer_crate(&doc, &mut delta, &clock, wgh_cid, &crate_item);
    assert_eq!(rem, 0);
    let wgh_after = count_box_home_rations_only(delta.actors.get(&wgh_kid).expect("wk"), &wgh_tn);
    assert_eq!(wgh_after, 5 + crate_item.count);
    assert_eq!(
        delta.conservation_diff(&doc),
        0,
        "intertown transfer must preserve exact copper conservation"
    );
}

#[test]
fn economy_valves_non_cash_and_depreciation_invariants() {
    let doc = load_static_world_doc();
    let mut delta = fresh_world_delta(&doc);
    let clock = solar_clock_for_settled_bell(6690 * 12 + 5, 1_796_200_000);

    // 1. 測試非現金底層緩衝（零銅幣斷糧平民以工抵糧：酒館實扣 2 份 → 平民家箱實入 2 份，零口糧增生）
    let wgh_cid = 4616u32;
    let (Some(tav_nid), Some(keeper_id)) = find_town_tavern_and_keeper(&doc, &delta, wgh_cid) else {
        panic!("wgh tavern missing");
    };
    let needy_id = delta
        .actors
        .iter()
        .find_map(|(aid, a)| {
            (a.alive
                && !aid.starts_with("pl:")
                && aid != &keeper_id
                && !super::household_economy::is_food_producer_role(&a.role)
                && doc
                    .nodes
                    .get(super::household_economy::effective_home_node(a))
                    .is_some_and(|n| n.cell_id == wgh_cid))
            .then(|| aid.clone())
        })
        .expect("wgh needy candidate");

    // 確保酒館有餘糧、受助家戶全員清零存糧且該角色現金清零（銅幣轉入公庫保守恆）
    {
        let k = delta.actors.get_mut(&keeper_id).expect("keeper");
        let tv = k.inn_lockers.entry(tav_nid.clone()).or_default();
        add_carry_item(tv, make_home_ration(60));
    }
    let needy_hh = super::household_economy::household_bucket_key(
        delta.actors.get(&needy_id).expect("needy"),
    );
    let needy_home = super::household_economy::effective_home_node(
        delta.actors.get(&needy_id).expect("needy"),
    )
    .to_string();
    let hh_ids: Vec<String> = delta
        .actors
        .iter()
        .filter(|(_, a)| super::household_economy::household_bucket_key(a) == needy_hh)
        .map(|(id, _)| id.clone())
        .collect();
    for hid in hh_ids {
        if let Some(a) = delta.actors.get_mut(&hid) {
            a.inn_lockers.clear();
            a.backpack.clear();
        }
    }
    let cur_c = delta.actors.get(&needy_id).expect("needy").copper;
    if cur_c > 0 {
        assert!(delta.transfer_copper(
            clock.game_days,
            clock.bell_index,
            "test_drain",
            &needy_id,
            "municipal_treasury",
            cur_c,
            "測試歸零現金".to_string(),
        ));
    }
    let tav_before = count_box_home_rations_only(delta.actors.get(&keeper_id).expect("k"), &tav_nid);
    let mut cache = std::collections::BTreeMap::new();
    cache.insert(wgh_cid, (Some(tav_nid.clone()), Some(keeper_id.clone())));

    super::economy_valves::settle_non_cash_subsistence_buffers(&doc, &mut delta, &clock, &cache);

    let tav_after = count_box_home_rations_only(delta.actors.get(&keeper_id).expect("k"), &tav_nid);
    let needy_after =
        count_box_home_rations_only(delta.actors.get(&needy_id).expect("needy"), &needy_home);
    assert_eq!(needy_after, 2, "needy household must receive 2 rations via work-for-food/board");
    assert_eq!(
        tav_before.saturating_sub(tav_after),
        2,
        "tavern stock must decrease by exact 2 rations (zero ration creation)"
    );
    assert_eq!(delta.conservation_diff(&doc), 0);

    // 2. 測試日常實體工具折舊與同鎮工坊修繕閉環
    let worker_id = delta
        .actors
        .iter()
        .find_map(|(aid, a)| {
            (a.alive
                && !aid.starts_with("pl:")
                && a.copper >= 30
                && !matches!(a.role.as_str(), "鍛鐵匠" | "木匠" | "鍛鐵匠學徒")
                && doc
                    .nodes
                    .get(super::household_economy::effective_home_node(a))
                    .is_some_and(|n| n.cell_id == wgh_cid))
            .then(|| aid.clone())
        })
        .expect("worker candidate");
    delta.actors.get_mut(&worker_id).expect("w").bound_weapon.wear_stage = 2;
    let c_before = delta.actors.get(&worker_id).expect("w").copper;
    super::economy_valves::settle_daily_physical_depreciation_and_repair(&doc, &mut delta, &clock);
    let w_after = delta.actors.get(&worker_id).expect("w");
    assert_eq!(w_after.bound_weapon.wear_stage, 0, "worn tool must be repaired back to 0");
    assert!(w_after.copper < c_before, "repair must pay copper to local smith/carpenter");
    assert_eq!(delta.conservation_diff(&doc), 0);
}

#[test]
fn population_v6_3000_residents_closed_loop_30_day_economy_and_prose_audit() {
    let doc = load_static_world_doc();
    let mut delta = fresh_world_delta(&doc);

    // 1. 驗證白鷗港城外關廂與四鎮擴坊節點均已連通註冊
    for required_node in [
        "oi:white_gull_harbor:south_suburb_st",
        "oi:white_gull_harbor:wagon_wright_ln",
        "oi:white_gull_harbor:outer_shipyard_ln",
        "oi:white_gull_harbor:salt_kiln_ln",
        "oi:white_gull_harbor:south_gate_inn",
        "oi:white_gull_harbor:shipyard_canteen",
        "oi:gull_tail_port:south_cape_fishery_ln",
        "oi:west_strait_ferry:shallow_ferry_ln",
        "oi:greypine_post:relay_stable_ln",
        "oi:north_cape_beacon:leeward_cliff_ln",
    ] {
        assert!(
            doc.nodes.contains_key(required_node),
            "missing population_v6 node {required_node}"
        );
    }

    // 2. 執行冪等 population_v6 熱遷移至精確 3,000 名全真活人
    let spawned = super::population_v6::apply_population_v6_upgrade(&doc, &mut delta, 6680, false);
    assert_eq!(spawned, super::population_v6::POPULATION_V6_TARGET_NEW_ACTORS);
    assert_eq!(delta.actors.len(), 3_000, "Silver Gull Island must reach exact 3,000 live residents");
    assert_eq!(
        delta.conservation_diff(&doc),
        0,
        "population_v6 upgrade must preserve exact copper conservation"
    );

    // 冪等再呼叫一次必須零重複新增、零銅幣漂移
    let respawn = super::population_v6::apply_population_v6_upgrade(&doc, &mut delta, 6680, false);
    assert_eq!(respawn, 0);
    assert_eq!(delta.actors.len(), 3_000);
    assert_eq!(delta.conservation_diff(&doc), 0);

    // 3. 核查所有 3,000 名居民靈魂種子唯一、白鷗港與濱海三鎮城內連排增密與外坊精簡配額精確一致、且 100% 新居民列傳通過文學守門員
    let mut seeds = std::collections::BTreeSet::new();
    let mut wgh_walled_count = 0usize;
    let mut wgh_suburb_count = 0usize;
    let mut gtp_inner_count = 0usize;
    let mut gtp_outer_count = 0usize;
    let mut wsf_inner_count = 0usize;
    let mut wsf_outer_count = 0usize;
    let mut ncb_inner_count = 0usize;
    let mut ncb_outer_count = 0usize;
    for a in delta.actors.values() {
        assert!(seeds.insert(a.soul_seed), "duplicate soul_seed {}", a.soul_seed);
        if a.home_node.starts_with("oi:white_gull_harbor:") {
            if super::population_v6_nodes::wgh_is_outer_suburb_house(&a.home_node) {
                wgh_suburb_count += 1;
            } else {
                wgh_walled_count += 1;
            }
        } else if a.home_node.starts_with("oi:gull_tail_port:") {
            if super::population_v6_nodes::coastal_town_is_outer_suburb_house(&a.home_node) {
                gtp_outer_count += 1;
            } else {
                gtp_inner_count += 1;
            }
        } else if a.home_node.starts_with("oi:west_strait_ferry:") {
            if super::population_v6_nodes::coastal_town_is_outer_suburb_house(&a.home_node) {
                wsf_outer_count += 1;
            } else {
                wsf_inner_count += 1;
            }
        } else if a.home_node.starts_with("oi:north_cape_beacon:") {
            if super::population_v6_nodes::coastal_town_is_outer_suburb_house(&a.home_node) {
                ncb_outer_count += 1;
            } else {
                ncb_inner_count += 1;
            }
        }
        if a.origin_pack == "island_v6_expansion" {
            let tslug = super::world_weave_bio::settlement_slug_of(&a.household_id);
            let tzh = super::world_weave_bio::settlement_name_zh(&doc, a);
            if let Err(err) = super::causal_arcs::validate_biography_prose(
                &a.display_name,
                tslug,
                &tzh,
                &a.bio_core_zh,
            ) {
                panic!(
                    "v6 actor {} bio prose violation: {err} -> {}",
                    a.actor_id, a.bio_core_zh
                );
            }
        }
    }
    assert!(
        (515..=545).contains(&wgh_walled_count),
        "WGH walled inner town must hold ~527 residents after 44-house infill (got {wgh_walled_count})"
    );
    assert_eq!(
        wgh_suburb_count, 252,
        "WGH outer suburbs must hold exact 252 residents (42 houses x 6)"
    );
    assert!(
        (375..=405).contains(&gtp_inner_count),
        "Gull Tail Port inner walled town must hold ~390 residents after 36-house infill (got {gtp_inner_count})"
    );
    assert_eq!(
        gtp_outer_count, 192,
        "Gull Tail Port outer suburb must hold exact 192 residents (32 houses x 6)"
    );
    assert!(
        (255..=285).contains(&wsf_inner_count),
        "West Strait Ferry inner core must hold ~268 residents after 30-house infill (got {wsf_inner_count})"
    );
    assert_eq!(
        wsf_outer_count, 168,
        "West Strait Ferry outer districts must hold exact 168 residents (28 houses x 6)"
    );
    assert!(
        (160..=185).contains(&ncb_inner_count),
        "North Cape Beacon inner fort must hold ~171 residents after 16-house infill (got {ncb_inner_count})"
    );
    assert_eq!(
        ncb_outer_count, 90,
        "North Cape Beacon outer suburb must hold exact 90 residents (15 houses x 6)"
    );
    // 驗證 wgh_infill_v1 與 coastal_infill_v1 遷移均可重複執行且零銅幣漂移、列傳仍 100% 合規
    let moved_infill = super::population_v6::apply_wgh_inner_infill_v1_upgrade(&doc, &mut delta, false);
    assert_eq!(moved_infill, 264, "wgh_infill_v1 must touch exact 264 relocated residents (44 houses)");
    let moved_coastal =
        super::population_v6::apply_coastal_towns_infill_v1_upgrade(&doc, &mut delta, false);
    assert_eq!(
        moved_coastal, 492,
        "coastal_infill_v1 must touch exact 492 relocated residents (82 houses across 3 coastal towns)"
    );
    assert_eq!(delta.conservation_diff(&doc), 0);

    // 4. 在 3,000 全真活人規模下連跑 30 個遊戲日（360 響鐘）實證經濟閉環穩定性
    let base_day = 6681i64;
    delta.last_settled_bell = base_day * 12 - 1;
    let mut max_bell_ms = 0.0f64;
    let mut total_bell_ms = 0.0f64;
    let total_bells = 30 * 12i64;
    for step in 0..total_bells {
        let target_bell = base_day * 12 + step;
        let clock = solar_clock_for_settled_bell(target_bell, 1_796_300_000 + step * 300);
        let now_ms = (1_796_300_000u64 + (step as u64) * 300) * 1000;
        let t0 = Instant::now();
        tick_outer_island_world(&doc, &mut delta, &clock, now_ms);
        let dt = t0.elapsed().as_secs_f64() * 1000.0;
        total_bell_ms += dt;
        if dt > max_bell_ms {
            max_bell_ms = dt;
        }
    }

    assert_eq!(
        delta.conservation_diff(&doc),
        0,
        "3,000-resident 30-day closed loop must keep conservation_diff == 0"
    );

    let alive_npcs: Vec<&UnifiedMindBody> = delta
        .actors
        .values()
        .filter(|a| a.alive && a.controller_id.is_none() && !a.actor_id.starts_with("pl:"))
        .collect();
    let starving = alive_npcs.iter().filter(|a| a.mind.stm.affect.hunger >= 90).count();
    let hungry = alive_npcs.iter().filter(|a| a.mind.stm.affect.hunger >= 75).count();
    let mut coppers: Vec<i64> = alive_npcs.iter().map(|a| a.copper).collect();
    coppers.sort_unstable();
    let total_actor_copper: i64 = coppers.iter().sum();
    let top10_copper: i64 = coppers.iter().rev().take(10).sum();
    let top10_share_pct = (top10_copper as f64 * 100.0) / (total_actor_copper.max(1) as f64);

    let mut min_town_stock = u32::MAX;
    let mut town_stocks = Vec::new();
    for cid in [4616u32, 4613, 4321, 4525, 4073] {
        let stk = find_town_tavern_and_keeper(&doc, &delta, cid)
            .0
            .map_or(0, |tn| {
                super::live_commodities::count_tavern_ration_stock(&doc, &delta, cid, &tn)
            });
        min_town_stock = min_town_stock.min(stk);
        town_stocks.push((cid, stk));
    }

    let avg_bell_ms = total_bell_ms / (total_bells as f64);
    println!(
        "[3K-30D-AUDIT] alive={} starving={} hungry={} treasury={} top10_share={:.1}% \
         town_stocks={:?} avg_bell={:.1}ms max_bell={:.1}ms",
        alive_npcs.len(),
        starving,
        hungry,
        delta.municipal_treasury_copper,
        top10_share_pct,
        town_stocks,
        avg_bell_ms,
        max_bell_ms,
    );

    assert!(
        starving <= 30,
        "starving (>=90 hunger) at 3,000 pop must stay <= 1% (got {starving})"
    );
    assert!(
        min_town_stock >= 20,
        "every core town tavern must stay stocked after 30 days (got {:?})",
        town_stocks
    );
    assert!(
        top10_share_pct < 25.0,
        "top-10 wealth concentration must stay below 25% (got {:.1}%)",
        top10_share_pct
    );
    assert!(
        delta.municipal_treasury_copper >= 20_000,
        "municipal treasury must remain solvent (got {})",
        delta.municipal_treasury_copper
    );
}

#[test]
#[ignore]
fn benchmark_full_live_1k_3k_5k_10k_and_commit_payload() {
    let doc = load_static_world_doc();
    for target_pop in [1_000usize, 3_000, 5_000, 10_000] {
        let mut delta = fresh_world_delta(&doc);
        clone_extra_population(&doc, &mut delta, target_pop);

        // 先做一次完整基準落盤模擬，使 flushed_rev / flushed_ltm_rev 對齊真實運作中狀態
        let init_batch = prepare_commit_batch(&doc, &delta, true).expect("init batch");
        let full_init_hot_kb: usize = init_batch
            .actor_rows
            .iter()
            .map(|r| r.state_json.len())
            .sum::<usize>()
            / 1024;
        let full_init_mind_kb: usize = init_batch
            .mind_rows
            .iter()
            .map(|r| r.ltm_json.len())
            .sum::<usize>()
            / 1024;
        super::persist_pg::ack_commit_batch(&mut delta, &init_batch);

        let rss_before_mb = read_self_vm_rss_kb() as f64 / 1024.0;
        let mut bell_times_ms = Vec::new();
        let mut prep_times_ms = Vec::new();
        let mut total_hot_kb = 0usize;
        let mut total_mind_kb = 0usize;
        let mut total_hot_rows = 0usize;
        let mut total_mind_rows = 0usize;

        // 連跑 6 個真實鐘點（白晝→黃昏→暮色→入夜，全體零凍結演算）
        let base_day = 6680i64;
        delta.last_settled_bell = base_day * 12 + 3;
        for step in 0..6i64 {
            let target_bell = base_day * 12 + 4 + step;
            let clock = solar_clock_for_settled_bell(target_bell, 1_796_000_000 + step * 300);
            let t0 = Instant::now();
            let now_ms = (1_796_000_000u64 + (step as u64) * 300) * 1000;
            tick_outer_island_world(&doc, &mut delta, &clock, now_ms);
            let dt_bell = t0.elapsed().as_secs_f64() * 1000.0;
            bell_times_ms.push(dt_bell);

            let t1 = Instant::now();
            let batch = prepare_commit_batch(&doc, &delta, false).expect("inc batch");
            let dt_prep = t1.elapsed().as_secs_f64() * 1000.0;
            prep_times_ms.push(dt_prep);

            total_hot_rows += batch.actor_rows.len();
            total_mind_rows += batch.mind_rows.len();
            total_hot_kb += batch
                .actor_rows
                .iter()
                .map(|r| r.state_json.len())
                .sum::<usize>()
                / 1024;
            total_mind_kb += batch
                .mind_rows
                .iter()
                .map(|r| r.ltm_json.len())
                .sum::<usize>()
                / 1024;

            super::persist_pg::ack_commit_batch(&mut delta, &batch);
        }

        let rss_after_mb = read_self_vm_rss_kb() as f64 / 1024.0;
        let avg_bell_ms = bell_times_ms.iter().sum::<f64>() / bell_times_ms.len() as f64;
        let max_bell_ms = bell_times_ms
            .iter()
            .copied()
            .fold(0.0f64, f64::max);
        let avg_prep_ms = prep_times_ms.iter().sum::<f64>() / prep_times_ms.len() as f64;
        assert_eq!(delta.conservation_diff(&doc), 0);

        println!(
            "[BENCH pop={target_pop:>5}] RSS={rss_before_mb:.1}->{rss_after_mb:.1} MB | \
             init(hot={full_init_hot_kb}KB, mind={full_init_mind_kb}KB) | \
             bell_tick avg={avg_bell_ms:.1}ms max={max_bell_ms:.1}ms | \
             commit_prep avg={avg_prep_ms:.1}ms | \
             per_bell_inc: hot_rows={}/{}KB, mind_rows={}/{}KB (vs legacy ~{}KB)",
            total_hot_rows / 6,
            total_hot_kb / 6,
            total_mind_rows / 6,
            total_mind_kb / 6,
            (total_hot_rows / 6) * 86,
        );
    }
}

#[test]
fn population_v6_history_lineage_and_full_memory_reconcile_invariants() {
    let doc = load_static_world_doc();
    let mut delta = fresh_world_delta(&doc);

    // 記錄既有五鎮創世原住民精修列傳，確認重跑歷史變革絕不破壞原有精修成果
    let orig_wgh_head = "res:white_gull_harbor:shop_0_0";
    let orig_bio = delta
        .actors
        .get(orig_wgh_head)
        .expect("shop_0_0")
        .bio_core_zh
        .clone();

    let spawned = super::population_v6::apply_population_v6_upgrade(&doc, &mut delta, 6680, false);
    assert_eq!(spawned, super::population_v6::POPULATION_V6_TARGET_NEW_ACTORS);
    assert_eq!(delta.conservation_diff(&doc), 0);

    // 模擬線上異常記憶殘留（超 64 槽、過期 target_name、空白 region、重複 event_id），再重跑一次歷史盤整驗證完全修復與冪等
    if let Some(a) = delta.actors.get_mut(orig_wgh_head) {
        for idx in 0..75 {
            a.mind.ltm.social.insert(
                format!("res:white_gull_harbor:v6_south_suburb_h_01_{}", idx % 6),
                super::mind::SocialEvidenceSummary {
                    target_id: format!("res:white_gull_harbor:v6_south_suburb_h_01_{}", idx % 6),
                    target_name: "舊名字殘留".to_string(),
                    target_region_zh: String::new(),
                    familiarity: 10,
                    warmth: 0,
                    ..Default::default()
                },
            );
        }
        if let Some(first_ep) = a.mind.ltm.episodic.first().cloned() {
            a.mind.ltm.episodic.push(first_ep);
        }
    }

    let stats = super::population_v6_history::apply_population_v6_history_and_memory_reconcile(
        &doc, &mut delta, 6680,
    );
    assert_eq!(delta.conservation_diff(&doc), 0);
    assert!(stats.bios_preserved >= 600, "must preserve refined five-town native bios");
    assert_eq!(
        delta.actors.get(orig_wgh_head).expect("shop_0_0").bio_core_zh,
        orig_bio,
        "five-town native refined bio must remain untouched"
    );

    // 1. 驗證全島 3,000 名活著的 NPC 零通用工種、零樣板列傳、100% 通過文學守門員，且無任何完全重複的列傳
    let mut full_bios = std::collections::BTreeSet::new();
    let mut v6_with_hist = 0usize;
    let mut v6_with_arc = 0usize;
    let mut v6_with_weave = 0usize;
    let mut v6_by_hh: std::collections::BTreeMap<String, Vec<&UnifiedMindBody>> =
        std::collections::BTreeMap::new();

    for a in delta.actors.values() {
        if a.controller_id.is_some() || a.actor_id.starts_with("pl:") || !a.alive {
            continue;
        }
        assert!(
            a.role != "家眷" && a.role != "年輕幫手",
            "generic role left on {}",
            a.actor_id
        );
        let tslug = super::world_weave_bio::settlement_slug_of(&a.household_id);
        let tzh = super::world_weave_bio::settlement_name_zh(&doc, a);
        super::causal_arcs::validate_biography_prose(&a.display_name, tslug, &tzh, &a.bio_core_zh)
            .unwrap_or_else(|e| panic!("bio gate failed for {} ({tslug}/{tzh}): {e}\n{}", a.actor_id, a.bio_core_zh));
        assert!(
            full_bios.insert(a.bio_core_zh.clone()),
            "duplicate full bio detected on {}",
            a.actor_id
        );

        // 記憶盤整不變量：上限、零自我指涉、零過期名、零空白 region、零重複 event_id
        assert!(
            a.mind.ltm.social.len() <= super::mind::MAX_SOCIAL_JUDGMENTS,
            "social overflow on {}: {}",
            a.actor_id,
            a.mind.ltm.social.len()
        );
        assert!(a.mind.ltm.episodic.len() <= super::mind::MAX_HOT_EPISODIC_LTM);
        assert!(a.mind.ltm.turning_points.len() <= super::mind::MAX_TURNING_POINTS);
        assert!(!a.mind.ltm.social.contains_key(&a.actor_id));
        for (tid, soc) in &a.mind.ltm.social {
            if let Some(target) = delta.actors.get(tid) {
                assert_eq!(
                    soc.target_name, target.display_name,
                    "stale target_name in {} -> {}",
                    a.actor_id, tid
                );
            }
            assert!(
                !soc.tie_label_zh.contains("同屋親人"),
                "legacy pop_v6 label leaked in {} -> {}: {}",
                a.actor_id,
                tid,
                soc.tie_label_zh
            );
            assert!(
                !soc.target_region_zh.is_empty(),
                "empty target_region_zh in {} -> {}",
                a.actor_id,
                tid
            );
        }
        let mut ev_seen = std::collections::BTreeSet::new();
        for ep in &a.mind.ltm.episodic {
            if !ep.event_id.is_empty() {
                assert!(
                    ev_seen.insert(ep.event_id.as_str()),
                    "dup event_id {} on {}",
                    ep.event_id,
                    a.actor_id
                );
            }
            assert!(!ep.event_id.starts_with("pop_v6:"));
        }

        if a.origin_pack == "island_v6_expansion" {
            v6_by_hh.entry(a.household_id.clone()).or_default().push(a);
            if a.mind
                .ltm
                .episodic
                .iter()
                .any(|e| e.event_id.starts_with("hist:"))
            {
                v6_with_hist += 1;
            }
            if a.mind
                .ltm
                .episodic
                .iter()
                .any(|e| e.event_id.starts_with("arc:v3:"))
            {
                v6_with_arc += 1;
            }
            if a.mind.ltm.social.values().any(|s| {
                s.folded_events
                    .iter()
                    .any(|ev| ev.starts_with("weave:") || ev.starts_with("rural_v5:"))
            }) {
                v6_with_weave += 1;
            }
        }
    }

    assert!(v6_with_hist >= 1_800, "expected v6 actors anchored to island public history, got {v6_with_hist}");
    assert_eq!(v6_with_arc, 2_006, "every v6 actor must receive bilateral canonical arcs");
    assert_eq!(v6_with_weave, 2_006, "every v6 actor must be woven into world_weave social web");

    // 2. 驗證 674 戶 v6 家庭姓氏／氏族一致、配偶與寄居學徒異姓／異氏族、世代年齡嚴格單調
    let clan_of = |race: &str, name: &str| -> String {
        if race == "人類" {
            name.chars().next().map_or_else(String::new, |c| c.to_string())
        } else {
            super::world_weave_bio::extract_clan_prefix(name)
                .unwrap_or("")
                .to_string()
        }
    };
    for (hh_id, mut mems) in v6_by_hh {
        mems.sort_by(|a, b| a.actor_id.cmp(&b.actor_id));
        let head = mems[0];
        let head_clan = clan_of(&head.race, &head.display_name);
        assert!(!head_clan.is_empty(), "empty clan on {}", head.display_name);
        for m in mems.iter().skip(1) {
            let mc = clan_of(&m.race, &m.display_name);
            if matches!(m.household_bond.as_str(), "同堂伴侶" | "寄居學徒") {
                assert_ne!(
                    mc, head_clan,
                    "spouse/apprentice in {hh_id} should have external clan ({} vs {})",
                    m.display_name, head.display_name
                );
            } else {
                assert_eq!(
                    mc, head_clan,
                    "blood kin in {hh_id} must share clan ({} vs {})",
                    m.display_name, head.display_name
                );
            }
            if m.household_bond.contains("老輩") || m.household_bond.contains("長老") {
                assert!(
                    m.birth_year <= head.birth_year - 20,
                    "elder age inversion in {hh_id}: {} vs {}",
                    m.birth_year,
                    head.birth_year
                );
            } else if m.household_bond == "隨業大輩" {
                assert!(
                    m.birth_year >= head.birth_year + 18,
                    "parent-child gap too small in {hh_id}: {} vs {}",
                    m.birth_year,
                    head.birth_year
                );
            }
        }
    }
}

#[test]
fn population_v6_night_return_home_and_all_houses_reachable() {
    let doc = load_static_world_doc();
    let mut delta = fresh_world_delta(&doc);
    let spawned = super::population_v6::apply_population_v6_upgrade(&doc, &mut delta, 6670, false);
    assert_eq!(spawned, super::population_v6::POPULATION_V6_TARGET_NEW_ACTORS);

    // 1. 全數 378 棟 v6 新宅邸皆存在於靜態拓撲、為室內民宅、具備雙向出口，且所有 2,006 名 v6 居民皆認識自家門牌
    let mut v6_houses = std::collections::BTreeSet::new();
    let mut v6_ids = Vec::new();
    for (aid, a) in &delta.actors {
        if a.alive && a.origin_pack == "island_v6_expansion" {
            v6_ids.push(aid.clone());
            v6_houses.insert(a.home_node.clone());
            let nd = doc
                .nodes
                .get(&a.home_node)
                .unwrap_or_else(|| panic!("missing home_node {}", a.home_node));
            assert!(nd.indoor && nd.kind == "house", "home_node must be indoor house: {}", nd.id);
            assert!(
                !nd.exits.is_empty(),
                "home_node {} must have exit back to lane/yard",
                nd.id
            );
            assert!(
                a.mind.ltm.known_nodes.contains(&a.home_node),
                "v6 actor {} missing own home_node in known_nodes",
                aid
            );
            let path = super::movement::shortest_walk_path(
                &doc,
                &a.work_node,
                &a.home_node,
                &a.mind.ltm.known_nodes,
            );
            assert!(
                path.is_some(),
                "v6 actor {} cannot walk home from {} to {}",
                aid,
                a.work_node,
                a.home_node
            );
        }
    }
    assert_eq!(v6_houses.len(), 378, "expected 378 distinct v6 houses");

    // 2. 將 v6 居民先置於白晝工作處，模擬入夜兩個響鐘（bell 10, 11）＋多步 tick 步行，驗證真實返家入厝
    for aid in &v6_ids {
        let (wn, cell) = {
            let a = &delta.actors[aid];
            let c = doc.nodes.get(&a.work_node).map_or(4616, |n| n.cell_id);
            (a.work_node.clone(), c)
        };
        delta.relocate_actor(aid, &wn, cell, false);
        if let Some(a) = delta.actors.get_mut(aid) {
            a.route_plan.clear();
            a.walk_waypoints.clear();
            a.walk_goal_enter_node = None;
        }
    }

    let base_day = 6670i64;
    let base_unix = 1_796_000_000i64;
    delta.last_settled_bell = base_day * 12 + 9;
    for bell_idx in [10u8, 11u8] {
        let abs_b = base_day * 12 + i64::from(bell_idx);
        let clk = solar_clock_for_settled_bell(abs_b, base_unix + i64::from(bell_idx) * 300);
        assert!(clk.is_night, "bell {bell_idx} must be night");
        for step in 0..12 {
            let now_ms = ((base_unix + i64::from(bell_idx) * 300 + step * 10) * 1000) as u64;
            let _ = tick_outer_island_world(&doc, &mut delta, &clk, now_ms);
        }
    }

    let mut at_home_v6 = 0usize;
    let mut occupied_v6_houses = std::collections::BTreeSet::new();
    for aid in &v6_ids {
        let a = &delta.actors[aid];
        if a.node_id == a.home_node {
            at_home_v6 += 1;
            occupied_v6_houses.insert(a.home_node.clone());
        }
    }
    eprintln!(
        "night return-home audit: {at_home_v6}/{} v6 residents at home, {}/378 v6 houses occupied",
        v6_ids.len(),
        occupied_v6_houses.len()
    );
    assert!(
        at_home_v6 >= 1_700,
        "expected >= 1700/2006 v6 residents to walk back home at night, got {at_home_v6}"
    );
    assert!(
        occupied_v6_houses.len() >= 360,
        "expected >= 360/378 v6 houses occupied at night, got {}",
        occupied_v6_houses.len()
    );
}

#[test]
fn player_view_only_exposes_adjacent_outdoor_crowd_never_whole_town() {
    let doc = load_static_world_doc();
    let clock = solar_clock_for_settled_bell(6681 * 12 + 3, 1_796_300_900);
    let mut delta = IslandWorldDelta::default();
    seed_genesis_actors_once(&doc, &mut delta, clock.is_night);

    // 建立測試玩家站於白鷗港臨河酒館街，並將一批活人分置於相鄰街道與隔河遠處廣場／北門
    let tavern_st = "oi:white_gull_harbor:tavern_st";
    let node = &doc.nodes[tavern_st];
    let mut allowed_set: std::collections::HashSet<&str> = node
        .exits
        .iter()
        .filter_map(|ex| {
            let nd = doc.nodes.get(&ex.to)?;
            if !nd.indoor && !nd.dungeon {
                Some(ex.to.as_str())
            } else {
                None
            }
        })
        .collect();
    allowed_set.insert(tavern_st);
    assert!(allowed_set.len() > 1, "tavern_st must have adjacent outdoor exits");

    let distant_nodes = [
        "oi:white_gull_harbor:plaza",
        "oi:white_gull_harbor:north_gate",
        "oi:white_gull_harbor:south_gate",
    ];
    let mut viewer = delta.actors.values().next().cloned().expect("at least one actor");
    viewer.actor_id = "pl:sight_test".to_string();
    viewer.controller_id = Some("sight_test_ctrl".to_string());
    viewer.node_id = tavern_st.to_string();
    viewer.setup_done = true;

    // 確認遠處廣場與北門有活人在場，但玩家視圖封包絕不可洩漏他們
    let npcs_to_place: Vec<String> = delta
        .actors
        .keys()
        .take(9)
        .cloned()
        .collect();
    for (i, aid) in npcs_to_place.iter().enumerate() {
        let target_nid = distant_nodes[i % distant_nodes.len()];
        let target_cell = doc.nodes[target_nid].cell_id;
        delta.relocate_actor(aid, target_nid, target_cell, false);
    }

    let view = super::views::build_view_json(&doc, &delta, &viewer, &clock);
    let crowd = view["scene"]["town_outdoor_npcs"]
        .as_array()
        .expect("town_outdoor_npcs must be an array");
    assert!(crowd.len() <= 24, "adjacent outdoor crowd must be capped <= 24, got {}", crowd.len());
    for entry in crowd {
        let nid = entry["node_id"].as_str().unwrap_or("");
        let dist_m = entry["dist_m"].as_f64().unwrap_or(999.0);
        assert!(
            dist_m <= 56.5,
            "player view leaked outdoor actor beyond 56m sight radius: {nid} dist={dist_m}"
        );
        assert!(
            nid != "oi:white_gull_harbor:plaza" && nid != "oi:white_gull_harbor:north_gate",
            "player view leaked distant outdoor actor at {nid}"
        );
        assert!(
            allowed_set.contains(nid),
            "player view leaked non-adjacent town_outdoor_npc at {nid} (allowed: {allowed_set:?})"
        );
    }
}
