//! 審辯室 Room `7eee7478-1493-4faf-b7e3-12de460402e3`「活人、真人玩家同構（`NPC ≡ 真人玩家`）」六大支柱整合與長程守恆驗證測試。

use super::actions::apply_world_action;
use super::clock_and_lang::SolarClockSnapshot;
use super::engine::load_static_world_doc;
use super::explore_and_combat::{apply_explore, resolve_skirmish_turn, trigger_non_lethal_defeat};
use super::movement::{add_carry_item, apply_setup_origin};
use super::pacts_and_peers::{
    accept_escrow_pact, apply_peer_assist_skirmish, apply_peer_consensual_spar,
    apply_peer_direct_speech, apply_peer_item_trade, fulfill_escrow_pact, propose_escrow_pact,
    settle_expired_escrow_pacts_as_world_events,
};
use super::phase_and_vessels::{
    ensure_chaos_rune_pool_seeded, equip_living_vessel, forge_living_vessel,
};
use super::sim_tick::{seed_genesis_actors_once, tick_outer_island_world};
use super::types::{CarryItem, IslandWorldDelta, SkirmishState};
use super::unified_kernel::build_new_homestead;

pub(super) fn seeded_world() -> (super::types::WorldStaticDoc, IslandWorldDelta) {
    let doc = load_static_world_doc();
    let mut delta = IslandWorldDelta {
        genesis_total_copper: doc.ledger_genesis.total_conserved_copper,
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..IslandWorldDelta::default()
    };
    seed_genesis_actors_once(&doc, &mut delta, false);
    ensure_chaos_rune_pool_seeded(&mut delta);
    assert_eq!(delta.conservation_diff(&doc), 0);
    (doc, delta)
}

pub(super) fn test_clock_for(day: i64, bell: u8) -> SolarClockSnapshot {
    let hour = u32::from(bell) * 2;
    SolarClockSnapshot {
        real_unix: 1_800_000_000 + day * 3_600 + i64::from(bell) * 300,
        game_days: day,
        hour,
        bell_index: bell,
        calendar_label: format!("太陽曆 329 年・初春・{} 日", day + 1),
        bell_label: format!("第{bell}鐘"),
        six_phase_key: format!("d{day}:p{}", hour / 4),
        is_night: !(3..=9).contains(&bell),
    }
}

#[test]
fn martial_phase_separates_private_skill_from_witnessed_renown_and_exposes_false_boast() {
    let (doc, mut delta) = seeded_world();
    let clock = test_clock_for(10, 5);
    apply_setup_origin(
        &doc,
        &mut delta,
        &clock,
        "hero_solo",
        "孤影客",
        "人類",
        "",
        "forest_hunter",
    )
    .unwrap();
    apply_setup_origin(
        &doc,
        &mut delta,
        &clock,
        "wit_peer",
        "見證鐵漢",
        "獸人",
        "",
        "deck_sailor",
    )
    .unwrap();

    // 1. 獨自在無人山徑連勝兩種不同對手 -> 獲得私有武相（物理生效），但因現場零目擊者，街頭公認名號必須為 None！
    let solo_node = "oi:cell4529:0";
    delta.relocate_actor("pl:hero_solo", solo_node, 4529, true);
    if let Some(occ) = delta.node_occupants.get(solo_node).cloned() {
        for oid in occ {
            if oid != "pl:hero_solo" {
                delta.relocate_actor(&oid, "oi:white_gull_harbor:dock", 4616, true);
            }
        }
    }

    delta
        .actors
        .get_mut("pl:hero_solo")
        .unwrap()
        .active_skirmish = Some(SkirmishState {
        foe_slug: "grey_ear_goblin".to_string(),
        foe_name: "灰耳哥布林斥候".to_string(),
        can_speak_goblin: false,
        foe_stagger: 0,
        player_guard: true,
        round_idx: 1,
    });
    resolve_skirmish_turn(&doc, &mut delta, &clock, "pl:hero_solo", "skirmish_heavy")
        .expect("win 1");

    delta
        .actors
        .get_mut("pl:hero_solo")
        .unwrap()
        .active_skirmish = Some(SkirmishState {
        foe_slug: "cave_lizard".to_string(),
        foe_name: "嗜石岩蜥".to_string(),
        can_speak_goblin: false,
        foe_stagger: 1,
        player_guard: true,
        round_idx: 1,
    });
    resolve_skirmish_turn(&doc, &mut delta, &clock, "pl:hero_solo", "skirmish_heavy")
        .expect("win 2");

    {
        let h = delta.actors.get("pl:hero_solo").unwrap();
        assert!(
            h.mind.ltm.mastery.private_martial_phase.is_some(),
            "cross-context victories must unlock private physical martial phase"
        );
        assert!(
            h.mind.ltm.mastery.witnessed_martial_phase.is_none(),
            "unwitnessed victory must NOT grant street renown"
        );
    }

    // 2. 回到有目擊者的碼頭當眾誇口「我斬了巨蛛」 -> 當場被在場者拆穿！
    delta.relocate_actor("pl:hero_solo", "oi:white_gull_harbor:dock", 4616, true);
    delta.relocate_actor("pl:wit_peer", "oi:white_gull_harbor:dock", 4616, true);
    let wit_tok = delta
        .actors
        .get("pl:wit_peer")
        .unwrap()
        .public_actor_token();
    let (_masked, callout) = apply_peer_direct_speech(
        &doc,
        &mut delta,
        &clock,
        "pl:hero_solo",
        &wit_tok,
        "昨天在坑底我斬了巨蛛，天下無敵！",
    )
    .expect("speech ok");
    assert!(
        callout.is_some_and(|c| c.contains("拆穿")),
        "unwitnessed boast must be called out by co-present witness"
    );

    // 3. 真人雙段切磋確認：先邀約（不強制扣對方疲勞），對方拱手應戰後正式過招見證武相！
    let solo_tok = delta
        .actors
        .get("pl:hero_solo")
        .unwrap()
        .public_actor_token();
    let fat_before = delta.actors.get("pl:wit_peer").unwrap().fatigue;
    let inv_msg = apply_peer_consensual_spar(&doc, &mut delta, &clock, "pl:hero_solo", &wit_tok)
        .expect("spar invite ok");
    assert!(inv_msg.contains("邀約"));
    assert_eq!(delta.actors.get("pl:wit_peer").unwrap().fatigue, fat_before);
    let _ = apply_peer_consensual_spar(&doc, &mut delta, &clock, "pl:wit_peer", &solo_tok)
        .expect("spar accept ok");
    let either_witnessed = delta
        .actors
        .get("pl:hero_solo")
        .unwrap()
        .mind
        .ltm
        .mastery
        .witnessed_martial_phase
        .is_some()
        || delta
            .actors
            .get("pl:wit_peer")
            .unwrap()
            .mind
            .ltm
            .mastery
            .martial_bouts
            >= 1;
    assert!(either_witnessed);
    assert_eq!(delta.conservation_diff(&doc), 0);
}

#[test]
fn primordial_spider_never_respawns_and_chaos_rune_pool_is_strictly_bounded() {
    let (doc, mut delta) = seeded_world();
    let clock_d10 = test_clock_for(10, 5);
    apply_setup_origin(
        &doc,
        &mut delta,
        &clock_d10,
        "delver",
        "探窟者",
        "矮人",
        "",
        "smith_apprentice",
    )
    .expect("setup");

    let lair = "oi:dng_pit:lair";
    let altar = "oi:dng_pit:altar";
    delta.relocate_actor("pl:delver", lair, 4246, true);
    let msg1 = apply_explore(&doc, &mut delta, &clock_d10, "pl:delver").expect("lair 1");
    assert!(msg1.contains("吞石巨蛛"));

    // 沉肩護腕後重擊斬殺元祖吞石巨蛛
    resolve_skirmish_turn(&doc, &mut delta, &clock_d10, "pl:delver", "skirmish_guard").unwrap();
    resolve_skirmish_turn(&doc, &mut delta, &clock_d10, "pl:delver", "skirmish_heavy").unwrap();
    assert!(delta.first_spider_slain.is_some());
    assert!(
        !delta.actors["pl:delver"]
            .known_rumors
            .contains("pit_cleared"),
        "R2-H3: clearing lair must NOT mark pit_cleared before visiting altar"
    );

    // 撬取一塊原石 -> chaos_rune_pool 由 8 減為 7，且此刻始標記 pit_cleared
    let pool_before = delta.chaos_rune_pool;
    delta.relocate_actor("pl:delver", altar, 4246, true);
    let pry_msg = apply_explore(&doc, &mut delta, &clock_d10, "pl:delver").expect("pry");
    assert!(pry_msg.contains("古符文原石"));
    assert_eq!(delta.chaos_rune_pool, pool_before - 1);
    assert!(
        delta.actors["pl:delver"]
            .known_rumors
            .contains("pit_cleared")
    );

    // 過 4 天（舊版 +3 天早就重刷了！）：巢穴必須仍為空巢！過 9 天後則為「空巢易主（嗜石岩蜥）」，元祖巨蛛永不復活！
    let clock_d14 = test_clock_for(14, 5);
    delta.relocate_actor("pl:delver", lair, 4246, true);
    let msg_d14 = apply_explore(&doc, &mut delta, &clock_d14, "pl:delver").expect("d14 empty");
    assert!(
        msg_d14.contains("伏誅")
            && delta
                .actors
                .get("pl:delver")
                .unwrap()
                .active_skirmish
                .is_none()
    );

    let clock_d20 = test_clock_for(20, 5);
    let move_ambush = super::movement::apply_move_step(
        &doc,
        &mut delta,
        &clock_d20,
        "pl:delver",
        altar,
        2_000_000,
    )
    .expect("d20 move ambush");
    assert!(
        move_ambush.contains("空巢易主") && move_ambush.contains("嗜石岩蜥"),
        "C2: moving lair->altar after 8 days must spawn cave_lizard, never stone_spider: {move_ambush}"
    );
    resolve_skirmish_turn(&doc, &mut delta, &clock_d20, "pl:delver", "skirmish_guard").unwrap();
    let liz_win =
        resolve_skirmish_turn(&doc, &mut delta, &clock_d20, "pl:delver", "skirmish_heavy").unwrap();
    assert!(
        liz_win.contains("嗜石岩蜥厚鱗皮") && !liz_win.contains("吞石巨蛛厚甲殼"),
        "C2: cave_lizard must drop lizard_scale, not spider_carapace"
    );
    assert_eq!(delta.conservation_diff(&doc), 0);
}

#[test]
fn living_vessel_forging_peer_trade_homestead_building_and_escrow_pact_conserve_copper() {
    let (doc, mut delta) = seeded_world();
    let clock = test_clock_for(12, 5);
    apply_setup_origin(
        &doc,
        &mut delta,
        &clock,
        "smith_p",
        "鐵手阿成",
        "矮人",
        "",
        "smith_apprentice",
    )
    .unwrap();
    apply_setup_origin(
        &doc,
        &mut delta,
        &clock,
        "runner_p",
        "快腳阿風",
        "人類",
        "",
        "fallen_peddler",
    )
    .unwrap();
    for (to, amt) in [("pl:smith_p", 160), ("pl:runner_p", 40)] {
        assert!(delta.transfer_copper(
            clock.game_days,
            clock.bell_index,
            "test_seed",
            "municipal_treasury",
            to,
            amt,
            "測試撥款".to_string()
        ));
    }

    // 1. 鐵匠鋪開爐鍛打唯一落款活器物，並與同場真人旅人亮物報價交割、換握上手
    let forge_node = doc
        .nodes
        .iter()
        .find(|(_, n)| n.name.contains("鍛鐵"))
        .map(|(k, _)| k.clone())
        .expect("forge node");
    delta.relocate_actor("pl:smith_p", &forge_node, 4616, true);
    delta.relocate_actor("pl:runner_p", &forge_node, 4616, true);
    {
        let sm = delta.actors.get_mut("pl:smith_p").unwrap();
        add_carry_item(
            &mut sm.backpack,
            CarryItem {
                slug: "iron_ore".to_string(),
                name: "粗鐵礦石".to_string(),
                count: 2,
                weight_units: 3,
                ..CarryItem::default()
            },
        );
        add_carry_item(
            &mut sm.backpack,
            CarryItem {
                slug: "spider_carapace".to_string(),
                name: "吞石巨蛛厚甲殼".to_string(),
                count: 1,
                weight_units: 3,
                ..CarryItem::default()
            },
        );
    }
    let f_msg = forge_living_vessel(&doc, &mut delta, &clock, "pl:smith_p").expect("forge ok");
    assert!(f_msg.contains("鍛・甲脊獵刃"));

    let v_slug = delta
        .actors
        .get("pl:smith_p")
        .unwrap()
        .backpack
        .iter()
        .find(|i| i.vessel_meta.is_some())
        .unwrap()
        .slug
        .clone();
    let runner_tok = delta
        .actors
        .get("pl:runner_p")
        .unwrap()
        .public_actor_token();
    apply_peer_item_trade(
        &mut delta,
        &clock,
        "pl:smith_p",
        "offer_to_peer",
        &format!("{runner_tok}|{v_slug}|18"),
    )
    .expect("offer ok");
    apply_peer_item_trade(&mut delta, &clock, "pl:runner_p", "accept_peer_offer", "")
        .expect("accept offer ok");
    equip_living_vessel(&mut delta, "pl:runner_p", &v_slug).expect("equip ok");
    assert!(
        delta
            .actors
            .get("pl:runner_p")
            .unwrap()
            .bound_weapon
            .name
            .contains("鐵手阿成鍛・甲脊獵刃")
    );
    assert_eq!(delta.conservation_diff(&doc), 0);

    // 2. 銀號保人託管契：禁止環形轉包、正常履約結清、以及逾期掛牌退還押金（零無痕系統重置）
    let rec_npc = "res:west_strait_ferry:ferry_row_2_0";
    propose_escrow_pact(
        &doc,
        &mut delta,
        &clock,
        "pl:smith_p",
        "courier_errand",
        rec_npc,
        6,
    )
    .expect("propose courier");
    assert_eq!(delta.contract_escrow_copper, 6);
    assert_eq!(delta.conservation_diff(&doc), 0);

    let pact_id = delta
        .contracts
        .keys()
        .find(|k| k.starts_with("pact:courier_errand:"))
        .cloned()
        .unwrap();
    accept_escrow_pact(&doc, &mut delta, &clock, "pl:runner_p", &pact_id).expect("accept courier");

    // 測試環形轉包攔截：runner_p 正欠 smith_p 未結託付時，smith_p 反向接 runner_p 的託付必須被拒！
    propose_escrow_pact(
        &doc,
        &mut delta,
        &clock,
        "pl:runner_p",
        "supply_commission",
        "iron_ore",
        5,
    )
    .expect("propose rev");
    let rev_pact_id = delta
        .contracts
        .keys()
        .find(|k| k.starts_with("pact:supply_commission:"))
        .cloned()
        .unwrap();
    let cyc_err = accept_escrow_pact(&doc, &mut delta, &clock, "pl:smith_p", &rev_pact_id)
        .expect_err("circular subcontract must be rejected");
    assert!(cyc_err.contains("反向未結託付"));

    // runner_p 走到西峽渡口當面送交家書領賞
    let rec_node = delta.actors.get(rec_npc).unwrap().node_id.clone();
    delta.relocate_actor("pl:runner_p", &rec_node, 4800, true);
    fulfill_escrow_pact(&doc, &mut delta, &clock, "pl:runner_p", &pact_id)
        .expect("fulfill courier");
    assert_eq!(delta.contract_escrow_copper, 5); // 僅剩 rev_pact_id 的 5 銅

    // 推進 6 天使 rev_pact_id 逾期 -> 銀號自動退還 5 銅，contract_escrow 歸零，守恆恆等 0
    let clock_late = test_clock_for(18, 5);
    settle_expired_escrow_pacts_as_world_events(&doc, &mut delta, &clock_late);
    assert_eq!(delta.contract_escrow_copper, 0);
    assert_eq!(delta.conservation_diff(&doc), 0);

    // 3. 營造自立門戶石木新宅（破除 6 棟空屋硬頂）＋ 同場拔刀助戰 vs 袖手旁觀
    delta.relocate_actor("pl:smith_p", "oi:white_gull_harbor:plaza", 4616, true);
    {
        let sm = delta.actors.get_mut("pl:smith_p").unwrap();
        add_carry_item(
            &mut sm.backpack,
            CarryItem {
                slug: "driftwood".to_string(),
                name: "異國刻紋漂流木".to_string(),
                count: 2,
                weight_units: 2,
                ..CarryItem::default()
            },
        );
        add_carry_item(
            &mut sm.backpack,
            CarryItem {
                slug: "iron_ore".to_string(),
                name: "粗鐵礦石".to_string(),
                count: 1,
                weight_units: 3,
                ..CarryItem::default()
            },
        );
    }
    build_new_homestead(&doc, &mut delta, &clock_late, "pl:smith_p").expect("homestead built");
    let built_node = delta
        .actors
        .get("pl:smith_p")
        .unwrap()
        .owned_house_node
        .clone()
        .expect("owned_house_node set");
    assert_ne!(
        built_node, "oi:white_gull_harbor:plaza",
        "M1: homestead must anchor to residential alley, not open plaza"
    );
    assert!(
        delta
            .actors
            .get("pl:smith_p")
            .unwrap()
            .household_id
            .starts_with("hh:white_gull_harbor:homestead:"),
        "M1: household_id must preserve settlement slug"
    );
    assert_eq!(
        delta
            .actors
            .get("pl:smith_p")
            .unwrap()
            .backpack
            .iter()
            .filter(|i| i.slug == "driftwood")
            .count(),
        0,
        "H1: all 2 driftwoods must be consumed"
    );
    apply_world_action(&doc, &mut delta, &clock_late, "pl:smith_p", "rest_bed", "")
        .expect("can sleep in newly built homestead");

    // 測試拔刀助戰與見死不救
    delta.relocate_actor("pl:runner_p", &built_node, 4616, true);
    delta.actors.get_mut("pl:smith_p").unwrap().active_skirmish = Some(SkirmishState {
        foe_slug: "grey_ear_goblin".to_string(),
        foe_name: "流竄灰耳斥候".to_string(),
        can_speak_goblin: false,
        foe_stagger: 0,
        player_guard: false,
        round_idx: 1,
    });
    let sm_tok = delta.actors.get("pl:smith_p").unwrap().public_actor_token();
    apply_peer_assist_skirmish(&doc, &mut delta, &clock_late, "pl:runner_p", &sm_tok)
        .expect("assist ok");
    assert!(
        delta
            .actors
            .get("pl:smith_p")
            .unwrap()
            .active_skirmish
            .is_none()
    );

    // 見死不救測試
    let warm_before = delta
        .actors
        .get("pl:smith_p")
        .unwrap()
        .mind
        .ltm
        .social
        .get("pl:runner_p")
        .map_or(0, |s| s.warmth);
    trigger_non_lethal_defeat(
        &doc,
        &mut delta,
        &clock_late,
        "pl:smith_p",
        &built_node,
        "cave_lizard",
        "嗜石岩蜥",
    )
    .expect("defeat ok");
    let warm_after = delta
        .actors
        .get("pl:smith_p")
        .unwrap()
        .mind
        .ltm
        .social
        .get("pl:runner_p")
        .map_or(0, |s| s.warmth);
    assert!(warm_after < warm_before, "idle bystander must lose warmth");
    assert_eq!(delta.conservation_diff(&doc), 0);
}

#[test]
fn sixty_day_autonomous_island_emerges_living_player_behaviors_without_breaking_economy() {
    let (doc, mut delta) = seeded_world();

    // 連續推進 60 遊戲日（720 響鐘，每響鐘 2 拍加速驗證）
    for day in 1..=60 {
        for bell in 0..12_u8 {
            let clk1 = test_clock_for(day, bell);
            let ms1 = (clk1.real_unix as u64) * 1000;
            tick_outer_island_world(&doc, &mut delta, &clk1, ms1);
            let mut clk2 = clk1.clone();
            clk2.real_unix += 120;
            tick_outer_island_world(&doc, &mut delta, &clk2, ms1 + 120_000);
        }
        if day % 5 == 0 {
            assert_eq!(
                delta.conservation_diff(&doc),
                0,
                "copper conservation violated at day {day}"
            );
        }
    }

    assert_eq!(delta.conservation_diff(&doc), 0);
    let active_escrow_sum: i64 = delta
        .contracts
        .values()
        .filter(|c| c.status == "escrowed" || c.status == "in_progress")
        .map(|c| c.amount_copper)
        .sum();
    assert_eq!(
        delta.contract_escrow_copper, active_escrow_sum,
        "escrow ledger balance must equal sum of active escrow contracts"
    );

    let forged_or_traded_vessels: usize = delta
        .actors
        .values()
        .map(|a| {
            usize::from(
                a.bound_weapon.name.contains("鍛・") || a.bound_weapon.name.contains("製・"),
            ) + a
                .backpack
                .iter()
                .filter(|i| i.vessel_meta.is_some())
                .count()
        })
        .sum();
    let practiced_actors = delta
        .actors
        .values()
        .filter(|a| a.mind.ltm.mastery.martial_bouts > 0 || a.mind.ltm.mastery.craft_works > 0)
        .count();
    let pacts_created = delta
        .contracts
        .keys()
        .filter(|k| k.starts_with("pact:"))
        .count();
    let starving = delta
        .actors
        .values()
        .filter(|a| a.controller_id.is_none() && a.mind.stm.affect.hunger >= 92)
        .count();

    assert!(forged_or_traded_vessels >= 1 && practiced_actors >= 3 && pacts_created >= 1);
    let starving_samples: Vec<String> = delta
        .actors
        .values()
        .filter(|a| a.controller_id.is_none() && a.mind.stm.affect.hunger >= 92)
        .take(10)
        .map(|a| {
            let last = a
                .mind
                .stm
                .intentions
                .back()
                .map_or("none", |i| i.kind.as_str());
            format!(
                "{}@{}(cu={},h={},f={},int={})",
                a.actor_id, a.node_id, a.copper, a.mind.stm.affect.hunger, a.fatigue, last
            )
        })
        .collect();
    assert!(
        starving <= 15,
        "town livelihood supply chain must not collapse (starving={starving}, samples={starving_samples:?})"
    );
}

#[test]
fn town_doors_catalog_and_same_settlement_doorstep_entry() {
    let (doc, mut delta) = seeded_world();
    let clock = test_clock_for(1, 5);
    apply_setup_origin(
        &doc,
        &mut delta,
        &clock,
        "door_tester",
        "巡街客阿海",
        "人類",
        "披舊灰布衣",
        "smith_apprentice",
    )
    .expect("setup ok");
    let pid = "pl:door_tester";
    delta.relocate_actor(pid, "oi:white_gull_harbor:plaza", 4616, true);

    // 1. Standing on WGH plaza exposes ALL 189 street-level town doors (101 walled inner town + 86 outer-suburb houses + 2 outer-suburb commercial venues; 0 inn_rooms, 0 dungeons)
    let viewer = delta.actors.get(pid).expect("player exists");
    let view = super::views::build_view_json(&doc, &delta, viewer, &clock);
    let town_doors = view["scene"]["town_doors"]
        .as_array()
        .expect("town_doors array");
    assert_eq!(
        town_doors.len(),
        189,
        "WGH must expose all 189 street-level doors (101 walled + 88 outer suburb)"
    );
    for expected_venue in [
        "oi:white_gull_harbor:saltwave_shack",
        "oi:white_gull_harbor:grain_market_hall",
        "oi:white_gull_harbor:tidewatch_teahouse",
        "oi:white_gull_harbor:south_gate_inn",
        "oi:white_gull_harbor:shipyard_canteen",
    ] {
        assert!(
            town_doors
                .iter()
                .any(|d| d["node_id"].as_str() == Some(expected_venue)),
            "WGH town_doors must include {expected_venue}"
        );
    }
    assert!(
        town_doors
            .iter()
            .all(|d| d["kind"].as_str() != Some("inn_room") && d["kind"].as_str() != Some("dungeon"))
    );
    assert!(
        town_doors
            .iter()
            .any(|d| d["node_id"].as_str() == Some("oi:white_gull_harbor:cooper_ln:h1"))
    );
    assert!(
        town_doors
            .iter()
            .any(|d| d["node_id"].as_str() == Some("oi:white_gull_harbor:north_lighthouse"))
    );
    assert!(
        town_doors
            .iter()
            .any(|d| d["node_id"].as_str() == Some("oi:white_gull_harbor:south_beacon"))
    );

    // 2. Entering a cooper_ln house directly after walking up to its doorstep in the same town succeeds
    let enter_res = super::movement::apply_move_step(
        &doc,
        &mut delta,
        &clock,
        pid,
        "oi:white_gull_harbor:cooper_ln:h1",
        0,
    );
    assert!(enter_res.is_ok(), "same-town house entry failed: {enter_res:?}");
    assert_eq!(
        delta.actors.get(pid).unwrap().node_id,
        "oi:white_gull_harbor:cooper_ln:h1"
    );

    // 3. Anti-cheat guards remain intact: cannot jump straight into upstairs inn_room, dungeon, or another town's house
    delta.relocate_actor(pid, "oi:white_gull_harbor:plaza", 4616, true);
    assert!(
        super::movement::apply_move_step(
            &doc,
            &mut delta,
            &clock,
            pid,
            "oi:white_gull_harbor:inn_room_1",
            0,
        )
        .is_err(),
        "must not enter upstairs inn_room directly from street"
    );
    assert!(
        super::movement::apply_move_step(
            &doc,
            &mut delta,
            &clock,
            pid,
            "oi:gull_tail_port:bal_forge",
            0,
        )
        .is_err(),
        "must not enter another town's building"
    );
}

#[test]
fn all_five_towns_commercial_venues_doors_and_counter_checkout() {
    let doc = super::engine::load_static_world_doc();
    let mut delta = super::types::IslandWorldDelta {
        genesis_total_copper: doc.ledger_genesis.total_conserved_copper,
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..super::types::IslandWorldDelta::default()
    };
    super::sim_tick::seed_genesis_actors_once(&doc, &mut delta, false);
    let clock = super::clock_and_lang::solar_clock_at(1_777_000_000);
    super::movement::apply_setup_origin(
        &doc,
        &mut delta,
        &clock,
        "five_town_tester",
        "五鎮食客阿誠",
        "人類",
        "布衣行旅",
        "smith_apprentice",
    )
    .expect("setup ok");
    let pid = "pl:five_town_tester";
    // 給玩家足夠銅幣（自公庫實轉維持零守恆差）
    assert!(delta.transfer_copper(
        clock.game_days,
        clock.bell_index,
        "test_stipend",
        "municipal_treasury",
        pid,
        40,
        "測試旅資".to_string(),
    ));

    let checks = [
        ("oi:gull_tail_port:plaza", 4613u32, "oi:gull_tail_port:saltwave_shack", "fish_soup|2"),
        ("oi:gull_tail_port:plaza", 4613u32, "oi:gull_tail_port:grain_market_hall", "grain_pack|2"),
        ("oi:west_strait_ferry:plaza", 4321u32, "oi:west_strait_ferry:grain_market_hall", "spiced_tea|4"),
        ("oi:greypine_post:plaza", 4525u32, "oi:greypine_post:tidewatch_teahouse", "grain_bulk|5"),
        ("oi:north_cape_beacon:plaza", 4073u32, "oi:north_cape_beacon:saltwave_shack", "fish_soup|2"),
    ];

    for (plaza_nid, cid, venue_nid, buy_param) in checks {
        assert!(
            doc.nodes.contains_key(venue_nid),
            "static world JSON must contain {venue_nid}"
        );
        assert!(
            super::commercial_venues::venue_seat_capacity(venue_nid).is_some(),
            "{venue_nid} must have physical seat capacity"
        );
        delta.relocate_actor(pid, plaza_nid, cid, true);
        let view_out = super::views::build_view_json(&doc, &delta, delta.actors.get(pid).unwrap(), &clock);
        let doors = view_out["scene"]["town_doors"].as_array().expect("town_doors");
        assert!(
            doors.iter().any(|d| d["node_id"].as_str() == Some(venue_nid)),
            "{plaza_nid} town_doors must expose {venue_nid}"
        );

        let enter = super::movement::apply_move_step(&doc, &mut delta, &clock, pid, venue_nid, 0);
        assert!(enter.is_ok(), "entering {venue_nid} failed: {enter:?}");

        let view_in = super::views::build_view_json(&doc, &delta, delta.actors.get(pid).unwrap(), &clock);
        let objs = view_in["scene"]["objects"].as_array().expect("scene objects");
        assert!(
            objs.iter().any(|o| {
                o["options"]
                    .as_array()
                    .is_some_and(|opts| opts.iter().any(|op| op["id"].as_str() == Some("venue_patron")))
            }),
            "{venue_nid} must expose venue_patron counter object"
        );

        let buy = super::actions::apply_world_action(
            &doc,
            &mut delta,
            &clock,
            "five_town_tester",
            "venue_patron",
            buy_param,
        );
        assert!(buy.is_ok(), "venue_patron {buy_param} at {venue_nid} failed: {buy:?}");
    }

    assert_eq!(delta.conservation_diff(&doc), 0);
}

#[test]
fn legacy_supply_anomalies_reconciliation_and_no_recurrence() {
    let doc = super::engine::load_static_world_doc();
    let mut delta = super::types::IslandWorldDelta {
        genesis_total_copper: doc.ledger_genesis.total_conserved_copper,
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..super::types::IslandWorldDelta::default()
    };
    super::sim_tick::seed_genesis_actors_once(&doc, &mut delta, false);
    super::rural_migrate::ensure_rural_runtime_initialized(&doc, &mut delta, 6670);

    // 1. 驗證在崗鋪主即使零銅幣也不會被 should_trigger_livelihood_shift 誤抽走當碼頭苦力
    let smith_id = "res:white_gull_harbor:shop_0_0";
    if let Some(smith) = delta.actors.get_mut(smith_id) {
        smith.copper = 0;
        smith.mind.stm.focus_concerns[0] = Some(super::appraisal::FocusConcern {
            event_hash: 1,
            target_id: None,
            cause: super::appraisal::ConcernCause::LivelihoodShortfall,
            axis: super::persona::ValueAxis::SurvivalSafety,
            emotion: super::appraisal::PrimaryEmotion::Fear,
            valence: -60,
            intensity: 90,
            born_bell: 80000,
            last_boost_day: 6668,
            ttl_bells: 48,
            privacy: 0,
        });
    }
    let smith_ref = delta.actors.get(smith_id).expect("smith exists");
    assert!(
        !super::live_agency::should_trigger_livelihood_shift(&doc, &delta, smith_ref),
        "active shopkeeper must NOT be yanked into dock porter by livelihood shift"
    );

    // 2. 驗證鐵匠鋪主買入小麥時（即使酒館存糧 >= 12）會直接入酒館烘焙，不再囤在 bal_forge
    let (wgh_tav, wgh_keeper) = super::household_economy::find_town_tavern_and_keeper(&doc, &delta, 4616);
    let wgh_tav = wgh_tav.expect("wgh tavern");
    let wgh_keeper = wgh_keeper.expect("wgh keeper");
    let before_tav = super::household_economy::count_box_home_rations_only(
        delta.actors.get(&wgh_keeper).unwrap(),
        &wgh_tav,
    );
    super::live_commodities::store_purchased_specialty_in_town(
        &doc,
        &mut delta,
        smith_id,
        4616,
        super::types::CarryItem {
            slug: "wheat_grain".to_string(),
            name: "飽滿黑麥穀袋".to_string(),
            count: 5,
            weight_units: 3,
            ..super::types::CarryItem::default()
        },
    );
    let after_tav = super::household_economy::count_box_home_rations_only(
        delta.actors.get(&wgh_keeper).unwrap(),
        &wgh_tav,
    );
    assert!(
        after_tav >= before_tav + 15,
        "wheat_grain bought in town must bake into tavern rations (before={before_tav}, after={after_tav})"
    );
    let smith_wheat: u32 = delta
        .actors
        .get(smith_id)
        .unwrap()
        .inn_lockers
        .get("oi:white_gull_harbor:bal_forge")
        .map_or(0, |v| {
            v.iter()
                .filter(|i| i.slug == "wheat_grain")
                .map(|i| i.count)
                .sum()
        });
    assert_eq!(smith_wheat, 0, "bal_forge must not accumulate wheat_grain");

    // 3. 合成四大舊存檔異常並驗證 reconcile_legacy_supply_anomalies_once 一次治本且二次執行冪等為 0
    if let Some(s) = delta.actors.get_mut(smith_id) {
        s.role = "碼頭苦力".to_string();
        s.work_node = "oi:white_gull_harbor:dock".to_string();
        s.inn_lockers
            .entry("oi:white_gull_harbor:bal_forge".to_string())
            .or_default()
            .push(super::types::CarryItem {
                slug: "wheat_grain".to_string(),
                name: "飽滿黑麥穀袋".to_string(),
                count: 900,
                weight_units: 3,
                ..super::types::CarryItem::default()
            });
    }
    // 合成鄉村單戶 50,000 份失控口糧
    let rural_aid = delta
        .actors
        .keys()
        .find(|k| k.starts_with("res:burg_"))
        .cloned()
        .expect("rural actor exists");
    let rural_home = delta.actors.get(&rural_aid).unwrap().home_node.clone();
    delta
        .actors
        .get_mut(&rural_aid)
        .unwrap()
        .inn_lockers
        .entry(rural_home.clone())
        .or_default()
        .push(super::types::CarryItem {
            slug: super::household_economy::HOME_RATION_SLUG.to_string(),
            name: super::household_economy::HOME_RATION_NAME.to_string(),
            count: 50_000,
            weight_units: 1,
            ..super::types::CarryItem::default()
        });
    // 合成 230 天前過期碼頭貨箱
    delta.dock_cargo_piles.insert(
        "oi:white_gull_harbor:dock".to_string(),
        vec![super::types::DockCargoOrder {
            order_id: "dc:white_gull_harbor:6436:0".to_string(),
            dock_node: "oi:white_gull_harbor:dock".to_string(),
            dest_shop_node: "oi:white_gull_harbor:bal_forge".to_string(),
            shop_name_zh: "白鷗港・巴爾鍛鐵鋪".to_string(),
            shopkeeper_id: smith_id.to_string(),
            item_slug: "iron_ore".to_string(),
            item_name_zh: "鍛爐補炭精鐵木箱".to_string(),
            count: 3,
            wage_copper: 5,
        }],
    );

    let copper_before = delta.conservation_diff(&doc);
    let touched1 = super::live_commodities::reconcile_legacy_supply_anomalies_once(&doc, &mut delta, 6670);
    assert!(touched1 >= 4, "first reconcile pass must heal all 4 anomalies (got {touched1})");
    assert_eq!(delta.conservation_diff(&doc), copper_before);
    assert_eq!(
        delta.actors.get(smith_id).unwrap().work_node,
        "oi:white_gull_harbor:bal_forge",
        "unleased genesis shopkeeper must return to bal_forge"
    );
    assert!(
        super::household_economy::count_box_home_rations_only(
            delta.actors.get(&rural_aid).unwrap(),
            &rural_home,
        ) <= super::household_economy::MAX_HOUSEHOLD_LARDER,
        "rural larder must be capped to MAX_HOUSEHOLD_LARDER"
    );
    assert!(
        !delta.dock_cargo_piles.contains_key("oi:white_gull_harbor:dock"),
        "stale day-6436 dock pile must be cleared for fresh refill"
    );

    let touched2 = super::live_commodities::reconcile_legacy_supply_anomalies_once(&doc, &mut delta, 6670);
    assert_eq!(touched2, 0, "second reconcile pass must be 100% idempotent");
}

#[test]
fn all_five_towns_run_strict_need_driven_behavior_without_fake_strolls_then_sleep() {
    let (doc, mut delta) = seeded_world();
    let towns = [
        "white_gull_harbor",
        "gull_tail_port",
        "west_strait_ferry",
        "greypine_post",
        "north_cape_beacon",
    ];
    let outdoor_count = |d: &IslandWorldDelta, slug: &str| -> usize {
        let prefix = format!("oi:{slug}:");
        d.actors
            .values()
            .filter(|a| {
                a.alive
                    && a.controller_id.is_none()
                    && a.node_id.starts_with(&prefix)
                    && doc.nodes.get(&a.node_id).is_some_and(|n| !n.indoor && !n.dungeon)
            })
            .count()
    };

    // 推進白晝（bell 4..=8）→ 黃昏（bell 9）→ 初夜（bell 10）：嚴格零假散步（harbor_market_stroll = 0），
    // 且全鎮任何 tavern_unwind 都必須指向真實室內餐飲場地或鄉村集場，絕不把人踢去馬路發呆！
    let mut dusk_counts = std::collections::BTreeMap::new();
    for bell in 4..=10_u8 {
        let clk = test_clock_for(3, bell);
        let ms = (clk.real_unix as u64) * 1000;
        tick_outer_island_world(&doc, &mut delta, &clk, ms);
        tick_outer_island_world(&doc, &mut delta, &clk, ms + 60_000);
        for a in delta.actors.values() {
            if a.controller_id.is_some() || !a.alive {
                continue;
            }
            if let Some(last) = a.mind.stm.intentions.back() {
                assert_ne!(
                    last.kind, "harbor_market_stroll",
                    "fake crowd stroll script must never exist: actor={} target={}",
                    a.actor_id, last.target_node
                );
                if last.kind == "tavern_unwind" {
                    assert!(
                        super::commercial_venues::is_indoor_dining_venue(&last.target_node)
                            || last.target_node.ends_with(":yard"),
                        "tavern_unwind must only target real dining venue, never street fallback: {}",
                        last.target_node
                    );
                }
            }
        }
        if bell == 9 {
            for t in towns {
                dusk_counts.insert(t, outdoor_count(&delta, t));
            }
        }
    }

    // 深夜（bell 11 與隔日 bell 0..=1）自然依疲勞與夜色收斂回屋安睡，且銅幣嚴格守恆
    for (day, bell) in [(3, 11_u8), (4, 0_u8), (4, 1_u8)] {
        let clk = test_clock_for(day, bell);
        let ms = (clk.real_unix as u64) * 1000;
        tick_outer_island_world(&doc, &mut delta, &clk, ms);
        tick_outer_island_world(&doc, &mut delta, &clk, ms + 60_000);
    }
    for t in towns {
        let night_out = outdoor_count(&delta, t);
        assert!(
            night_out <= dusk_counts[t],
            "{t} deep-night outdoor count ({night_out}) must not exceed dusk ({})",
            dusk_counts[t]
        );
    }
    assert_eq!(delta.conservation_diff(&doc), 0);
}

#[test]
fn sell_foraged_routes_to_real_buyer_and_skips_when_no_buyer_can_buy() {
    let (doc, mut delta) = seeded_world();
    let tav = "oi:white_gull_harbor:rusty_anchor_tavern";
    let forge = "oi:white_gull_harbor:bal_forge";
    let (_, keeper_opt) = super::household_economy::find_town_tavern_and_keeper(&doc, &delta, 4616);

    // 選一名非店主的白鷗港居民，背上一塊粗鐵礦石
    let seller_id = delta
        .actors
        .iter()
        .find(|(aid, a)| {
            aid.starts_with("res:white_gull_harbor:")
                && a.controller_id.is_none()
                && a.work_node != forge
                && a.work_node != tav
        })
        .map(|(aid, _)| aid.clone())
        .expect("seller actor");
    {
        let s = delta.actors.get_mut(&seller_id).unwrap();
        s.backpack.clear();
        s.backpack.push(super::types::CarryItem {
            slug: "iron_ore".to_string(),
            name: "粗鐵礦石".to_string(),
            count: 1,
            weight_units: 3,
            ..Default::default()
        });
        s.copper = 20;
        s.fatigue = 10;
        s.mind.stm.affect.hunger = 10;
        s.mind.ltm.known_nodes.insert(forge.to_string());
        s.mind.ltm.known_nodes.insert(tav.to_string());
        s.mind.stm.last_forage_window = 0;
    }

    // 1. 確保鐵匠鋪主有足夠銅幣收購，即使酒館客滿，賣鐵礦的居民應直赴鍛造鋪而非卡去酒館！
    for a in delta.actors.values_mut() {
        if a.work_node == forge {
            a.copper = a.copper.max(80);
        }
    }
    let idx = super::desire_sim::BellDecisionIndex::build(&doc, &delta);
    let seller = &delta.actors[&seller_id];
    let innate = super::persona::derive_innate_persona(seller.soul_seed.max(1));
    let dec_with_buyer = super::desire_sim::evaluate_personalized_desire(
        &doc,
        &delta,
        &idx,
        seller,
        &innate,
        Some(tav),
        keeper_opt.as_deref(),
        5,
        65,
    );
    assert_eq!(
        dec_with_buyer.kind, "sell_foraged",
        "seller with iron_ore and solvent smithy must choose sell_foraged"
    );
    assert_eq!(
        dec_with_buyer.target_node, forge,
        "iron_ore seller must route directly to real buyer (smithy), never blindly to tavern"
    );

    // 2. 抽乾本鎮所有鍛造鋪主與酒館掌櫃銅幣（低於收購留底），賣家絕不產生無效的 sell_foraged 堵門決策！
    for a in delta.actors.values_mut() {
        if a.work_node == forge || keeper_opt.as_deref() == Some(a.actor_id.as_str()) {
            a.copper = 0;
        }
    }
    let idx2 = super::desire_sim::BellDecisionIndex::build(&doc, &delta);
    let seller2 = &delta.actors[&seller_id];
    let dec_no_buyer = super::desire_sim::evaluate_personalized_desire(
        &doc,
        &delta,
        &idx2,
        seller2,
        &innate,
        Some(tav),
        keeper_opt.as_deref(),
        5,
        65,
    );
    assert_ne!(
        dec_no_buyer.kind, "sell_foraged",
        "when no town buyer can afford or store the item, must not generate deadlocked sell_foraged"
    );
}
