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
