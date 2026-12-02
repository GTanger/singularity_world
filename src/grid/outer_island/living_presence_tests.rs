//! 第一刀「人物真活、現場群戲插話、對話世界後果、離線託管方針與經歷回顧」回歸單元測試。

use crate::grid::outer_island::actions::apply_world_action;
use crate::grid::outer_island::clock_and_lang::solar_clock_for_settled_bell;
use crate::grid::outer_island::dialogue_consequence::apply_dialogue_world_consequence;
use crate::grid::outer_island::engine::load_static_world_doc;
use crate::grid::outer_island::living_presence::{
    build_live_scene_happenings, build_living_npc_cue,
};
use crate::grid::outer_island::movement::apply_setup_origin;
use crate::grid::outer_island::offline_autonomy::{
    set_player_offline_policy, tick_offline_player_day_autonomy,
};
use crate::grid::outer_island::persona::derive_innate_persona;
use crate::grid::outer_island::sim_tick::seed_genesis_actors_once;
use crate::grid::outer_island::types::{ContractRecord, IslandWorldDelta};

#[test]
fn living_presence_cues_happenings_and_vignette_intervene_mutate_real_world() {
    let doc = load_static_world_doc();
    let mut delta = IslandWorldDelta {
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..IslandWorldDelta::default()
    };
    let day_clock = solar_clock_for_settled_bell(120 * 12 + 5, 1_750_000_000);
    seed_genesis_actors_once(&doc, &mut delta, false);

    apply_setup_origin(
        &doc,
        &mut delta,
        &day_clock,
        "p_live",
        "林遠行",
        "人類",
        "披舊斗篷",
        "smith_apprentice",
    )
    .expect("setup");

    // 把兩名真實居民移到市集廣場並立一筆真實逾期債契
    let plaza_id = "oi:white_gull_harbor:plaza";
    let npcs: Vec<String> = delta
        .actors
        .iter()
        .filter(|(_, a)| a.alive && a.controller_id.is_none())
        .take(2)
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(npcs.len(), 2);
    let a1 = npcs[0].clone();
    let a2 = npcs[1].clone();
    delta.relocate_actor("pl:p_live", plaza_id, 4616, true);
    delta.relocate_actor(&a1, plaza_id, 4616, true);
    delta.relocate_actor(&a2, plaza_id, 4616, true);

    delta.contracts.insert(
        "test:debt:1".to_string(),
        ContractRecord {
            contract_id: "test:debt:1".to_string(),
            kind: "meal_tab".to_string(),
            creditor_id: a1.clone(),
            debtor_id: a2.clone(),
            amount_copper: 9,
            due_day: 118,
            status: "defaulted".to_string(),
            note_zh: "酒館賒帳".to_string(),
        },
    );

    let viewer = delta.actors.get("pl:p_live").expect("viewer");
    let npc1 = delta.actors.get(&a1).expect("npc1");
    let inn1 = derive_innate_persona(npc1.soul_seed.max(1));
    let cue1 = build_living_npc_cue(&doc, &delta, &day_clock, viewer, npc1, &inn1);
    assert!(
        cue1.contains(&delta.actors[&a2].display_name),
        "同場債主外顯舉止應真實鎖定欠債人，而非套用固定貼紙: {cue1}"
    );

    let plaza_node = doc.nodes.get(plaza_id).expect("plaza");
    let haps = build_live_scene_happenings(&doc, &delta, viewer, plaza_node, &day_clock);
    assert!(
        haps.iter().any(|h| h["kind"] == "npc_duo_tension"),
        "同場真實欠債應浮現可插話的現場對峙活戲: {haps:?}"
    );

    let tok1 = delta.actors[&a1].public_actor_token();
    let tok2 = delta.actors[&a2].public_actor_token();
    let msg = apply_world_action(
        &doc,
        &mut delta,
        &day_clock,
        "p_live",
        "intervene_vignette",
        &format!("mediate|{tok1}|{tok2}"),
    )
    .expect("mediate ok");
    assert!(msg.contains("說和"), "調停應產生真實敘事回饋: {msg}");
    assert!(
        delta.actors[&a1]
            .mind
            .ltm
            .social
            .get("pl:p_live")
            .is_some_and(|s| s.acquainted && s.warmth > 0),
        "插話調停應真實寫入雙方結識與好感"
    );
}

#[test]
fn dialogue_world_consequence_transfers_route_knowledge_and_mutates_npc_plan() {
    let doc = load_static_world_doc();
    let mut delta = IslandWorldDelta {
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..IslandWorldDelta::default()
    };
    let day_clock = solar_clock_for_settled_bell(120 * 12 + 5, 1_750_000_000);
    seed_genesis_actors_once(&doc, &mut delta, false);

    apply_setup_origin(
        &doc,
        &mut delta,
        &day_clock,
        "p_talk",
        "阿明",
        "人類",
        "麻布衣",
        "smith_apprentice",
    )
    .expect("setup");

    let plaza_id = "oi:white_gull_harbor:plaza";
    let npc_id = delta
        .actors
        .iter()
        .find(|(_, a)| a.alive && a.controller_id.is_none())
        .map(|(k, _)| k.clone())
        .expect("npc");
    delta.relocate_actor("pl:p_talk", plaza_id, 4616, true);
    delta.relocate_actor(&npc_id, plaza_id, 4616, true);

    // 讓 NPC 認識北城門，而玩家尚未踏足
    {
        let npc = delta.actors.get_mut(&npc_id).expect("npc mut");
        npc.mind
            .ltm
            .known_nodes
            .insert("oi:white_gull_harbor:north_gate".to_string());
        npc.mind
            .ltm
            .known_nodes
            .insert("oi:white_gull_harbor:smithy_st".to_string());
        npc.mind
            .ltm
            .known_nodes
            .insert("oi:white_gull_harbor:craft_south_st".to_string());
        npc.mind.ltm.known_nodes.insert(plaza_id.to_string());
        let s = npc
            .mind
            .ltm
            .social
            .entry("pl:p_talk".to_string())
            .or_default();
        s.acquainted = true;
        s.warmth = 24;
    }
    delta
        .actors
        .get_mut("pl:p_talk")
        .expect("player")
        .mind
        .ltm
        .known_nodes
        .remove("oi:white_gull_harbor:north_gate");

    let ask_res = apply_dialogue_world_consequence(
        &doc,
        &mut delta,
        &day_clock,
        "pl:p_talk",
        &npc_id,
        plaza_id,
        "請問北城門怎麼走？",
    );
    assert!(ask_res.is_some(), "問路應產生具體世界後果");
    assert!(
        delta.actors["pl:p_talk"]
            .mind
            .ltm
            .known_nodes
            .contains("oi:white_gull_harbor:north_gate"),
        "對方指路應真實將地標寫入玩家腦海地圖"
    );

    let invite_res = apply_dialogue_world_consequence(
        &doc,
        &mut delta,
        &day_clock,
        "pl:p_talk",
        &npc_id,
        plaza_id,
        "熟人一場，一起去北城門走一趟吧",
    );
    assert!(invite_res.is_some(), "熟人邀約應產生具體後果");
    assert!(
        !delta.actors[&npc_id].route_plan.is_empty(),
        "對方答應邀約後應真實改寫 route_plan 開始動身"
    );
}

#[test]
fn offline_autonomy_conserves_copper_and_records_non_numeric_diary() {
    let doc = load_static_world_doc();
    let mut delta = IslandWorldDelta {
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..IslandWorldDelta::default()
    };
    let day_clock = solar_clock_for_settled_bell(120 * 12 + 5, 1_750_000_000);
    seed_genesis_actors_once(&doc, &mut delta, false);

    apply_setup_origin(
        &doc,
        &mut delta,
        &day_clock,
        "p_off",
        "遠遊客",
        "人類",
        "舊斗篷",
        "smith_apprentice",
    )
    .expect("setup");

    let total_before: i64 = delta.municipal_treasury_copper
        + delta.silver_bank_reserve_copper
        + delta.actors.values().map(|a| a.copper).sum::<i64>();

    set_player_offline_policy(&mut delta, &day_clock, "p_off", "work_livelihood").expect("policy");
    // 模擬離線超過活躍保護視窗
    delta.actors.get_mut("pl:p_off").expect("p").last_active_unix = day_clock.real_unix - 3600;
    delta.relocate_actor("pl:p_off", "oi:white_gull_harbor:dock", 4616, true);

    tick_offline_player_day_autonomy(&doc, &mut delta, &day_clock, "pl:p_off", 120 * 12 + 5);

    let total_after: i64 = delta.municipal_treasury_copper
        + delta.silver_bank_reserve_copper
        + delta.actors.values().map(|a| a.copper).sum::<i64>();
    assert_eq!(total_before, total_after, "離線幫工必須嚴格保持全島銅幣守恆");

    let p = &delta.actors["pl:p_off"];
    assert!(
        !p.offline_diary.is_empty() && p.offline_recap_unread,
        "離線自主行動後應寫入去數值化經歷日誌與未讀回顧旗標"
    );
}

#[test]
fn r103_remote_actions_farm_theft_and_shop_lease_house_guard() {
    let doc = load_static_world_doc();
    let mut delta = IslandWorldDelta {
        genesis_total_copper: doc.ledger_genesis.total_conserved_copper,
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..IslandWorldDelta::default()
    };
    let clk = solar_clock_for_settled_bell(120 * 12 + 5, 1_750_000_000);
    seed_genesis_actors_once(&doc, &mut delta, false);
    super::live_land::ensure_live_land_seeded(&doc, &mut delta, clk.game_days);

    apply_setup_origin(
        &doc,
        &mut delta,
        &clk,
        "p_guard_a",
        "守界甲",
        "人類",
        "粗麻衫",
        "smith_apprentice",
    )
    .expect("setup a");
    apply_setup_origin(
        &doc,
        &mut delta,
        &clk,
        "p_guard_b",
        "守界乙",
        "人類",
        "灰短袍",
        "smith_apprentice",
    )
    .expect("setup b");

    // 1. 遠距修橋／遠距修空屋必須遭拒
    delta.relocate_actor("pl:p_guard_a", "oi:white_gull_harbor:rusty_anchor_tavern", 4616, true);
    if let Some(cl) = delta.live_land.cells.get_mut(&4527) {
        cl.has_river_crossing = true;
        cl.bridge_integrity = 30;
    }
    assert!(
        apply_world_action(&doc, &mut delta, &clk, "p_guard_a", "repair_river_bridge", "4527")
            .is_err(),
        "indoor or remote repair_river_bridge must be rejected"
    );
    delta.relocate_actor("pl:p_guard_a", "oi:white_gull_harbor:plaza", 4616, true);
    assert!(
        apply_world_action(&doc, &mut delta, &clk, "p_guard_a", "repair_river_bridge", "4527")
            .is_err(),
        "cross-island repair_river_bridge must be rejected"
    );
    let remote_vac = "oi:white_gull_harbor:rope_ln:h9";
    delta.live_land.house_integrity.insert(remote_vac.to_string(), 35);
    assert!(
        apply_world_action(
            &doc,
            &mut delta,
            &clk,
            "p_guard_a",
            "repair_vacant_house",
            remote_vac
        )
        .is_err(),
        "non-adjacent repair_vacant_house must be rejected"
    );

    // 2. 同節點他人不可盜收或篡改他人熟成農田
    let farm_nid = "oi:white_gull_harbor:north_gate";
    delta.relocate_actor("pl:p_guard_a", farm_nid, 4616, true);
    delta.relocate_actor("pl:p_guard_b", farm_nid, 4616, true);
    let plot_key = format!("plot:{farm_nid}:pl:p_guard_a");
    delta.farm_plots.insert(
        plot_key.clone(),
        super::living_sim_and_farm::FarmPlotRecord {
            plot_id: plot_key.clone(),
            node_id: farm_nid.to_string(),
            node_name_zh: "白鷗港北城門".to_string(),
            cell_id: 4616,
            owner_id: "pl:p_guard_a".to_string(),
            owner_name: "守界甲".to_string(),
            crop_kind: "wheat".to_string(),
            crop_name_zh: "黑麥".to_string(),
            planted_day: clk.game_days - 4,
            mature_day: clk.game_days - 1,
            tended_day: clk.game_days - 2,
        },
    );
    assert!(
        apply_world_action(&doc, &mut delta, &clk, "p_guard_b", "harvest_farm_plot", &plot_key)
            .is_err(),
        "another player must not harvest someone else's farm plot"
    );
    assert!(
        apply_world_action(&doc, &mut delta, &clk, "p_guard_b", "tend_farm_plot", &plot_key)
            .is_err(),
        "another player must not tend someone else's farm plot"
    );
    assert!(delta.farm_plots.contains_key(&plot_key));

    // 3. 遠距頂讓遭拒；已有私宅之玩家到場頂讓鋪面不覆寫原私宅
    let herb_shop = "oi:white_gull_harbor:herb_hall";
    let herb_keeper = "res:white_gull_harbor:shop_3_0";
    super::shop_leases::seal_shop_for_venture(
        &doc,
        &mut delta,
        &clk,
        herb_shop,
        herb_keeper,
        "測試掛牌頂讓",
        12,
    )
    .expect("seal herb shop");
    let _ = delta.transfer_copper(
        clk.game_days,
        clk.bell_index,
        "test_fund",
        "municipal_treasury",
        "pl:p_guard_a",
        40,
        "頂讓測試資金".to_string(),
    );
    delta.actors.get_mut("pl:p_guard_a").unwrap().owned_house_node =
        Some("oi:white_gull_harbor:sail_ln:h5".to_string());
    // 站在北城門遠距頂讓必須遭拒
    assert!(
        apply_world_action(&doc, &mut delta, &clk, "p_guard_a", "lease_vacant_shop", herb_shop)
            .is_err(),
        "remote lease_vacant_shop must be rejected for player"
    );
    // 親自走到藥堂門內頂讓成功，且原有私宅 owned_house_node 必須完好保留
    delta.relocate_actor("pl:p_guard_a", herb_shop, 4616, true);
    apply_world_action(&doc, &mut delta, &clk, "p_guard_a", "lease_vacant_shop", herb_shop)
        .expect("on-site lease_vacant_shop ok");
    assert_eq!(
        delta.actors["pl:p_guard_a"].owned_house_node.as_deref(),
        Some("oi:white_gull_harbor:sail_ln:h5"),
        "leasing a shop must never overwrite existing owned_house_node"
    );
}

#[test]
fn r103_peer_privacy_vignette_anti_farm_and_negative_transfer_guard() {
    let doc = load_static_world_doc();
    let mut delta = IslandWorldDelta {
        genesis_total_copper: doc.ledger_genesis.total_conserved_copper,
        municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
        silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
        ..IslandWorldDelta::default()
    };
    let clk = solar_clock_for_settled_bell(120 * 12 + 5, 1_750_000_000);
    seed_genesis_actors_once(&doc, &mut delta, false);

    apply_setup_origin(
        &doc,
        &mut delta,
        &clk,
        "secret_alice_99",
        "愛麗絲",
        "人類",
        "布衣",
        "smith_apprentice",
    )
    .expect("setup alice");
    apply_setup_origin(
        &doc,
        &mut delta,
        &clk,
        "secret_bob_77",
        "鮑伯",
        "人類",
        "皮甲",
        "smith_apprentice",
    )
    .expect("setup bob");
    let _ = delta.transfer_copper(
        clk.game_days,
        clk.bell_index,
        "test_fund",
        "municipal_treasury",
        "pl:secret_alice_99",
        30,
        "測試資金".to_string(),
    );

    // 1. 負數銅幣過戶必須失敗且零變動
    let before_a = delta.actors["pl:secret_alice_99"].copper;
    assert!(!delta.transfer_copper(
        clk.game_days,
        clk.bell_index,
        "neg_test",
        "pl:secret_alice_99",
        "pl:secret_bob_77",
        -5,
        "負額測試".to_string()
    ));
    assert_eq!(delta.actors["pl:secret_alice_99"].copper, before_a);

    // 2. 契約 contract_id 絕不可外洩 pl:<account_id>，且不可透過原帳號 ID 跨島枚舉陌生真人
    delta.relocate_actor("pl:secret_alice_99", "oi:white_gull_harbor:plaza", 4616, true);
    delta.relocate_actor("pl:secret_bob_77", "oi:west_strait_ferry:plaza", 4525, true);
    assert!(
        apply_world_action(
            &doc,
            &mut delta,
            &clk,
            "secret_alice_99",
            "propose_courier_pact",
            "secret_bob_77"
        )
        .is_err(),
        "propose_courier_pact must reject raw player account_id enumeration"
    );
    apply_world_action(
        &doc,
        &mut delta,
        &clk,
        "secret_alice_99",
        "propose_escort_pact",
        "",
    )
    .expect("escort pact ok");
    for cid in delta.contracts.keys() {
        assert!(
            !cid.contains("secret_alice_99") && !cid.contains("pl:"),
            "contract_id must mask player account id, got: {cid}"
        );
    }

    // 3. intervene_vignette：禁止自刷、禁止非矮人刷拓片矮人語、禁止同日重複刷滿好感
    let alice_tok = delta.actors["pl:secret_alice_99"].public_actor_token();
    assert!(
        apply_world_action(
            &doc,
            &mut delta,
            &clk,
            "secret_alice_99",
            "intervene_vignette",
            &format!("greet_back|{alice_tok}")
        )
        .is_err(),
        "self-targeted vignette must be rejected"
    );
    let human_npc = delta
        .actors
        .iter()
        .find(|(_, a)| {
            a.alive
                && a.controller_id.is_none()
                && a.race == "人類"
                && a.languages.get("dwarven").copied().unwrap_or(0) < 35
        })
        .map(|(k, _)| k.clone())
        .expect("human npc");
    delta.relocate_actor(&human_npc, "oi:white_gull_harbor:plaza", 4616, true);
    let npc_tok = delta.actors[&human_npc].public_actor_token();
    delta.actors.get_mut("pl:secret_alice_99").unwrap().backpack.push(
        super::types::CarryItem {
            slug: "stele_rubbing".to_string(),
            name: "古碑拓片".to_string(),
            count: 1,
            weight_units: 1,
            ..super::types::CarryItem::default()
        },
    );
    assert!(
        apply_world_action(
            &doc,
            &mut delta,
            &clk,
            "secret_alice_99",
            "intervene_vignette",
            &format!("show_rubbing|{npc_tok}")
        )
        .is_err(),
        "show_rubbing on non-dwarven npc must be rejected"
    );
    apply_world_action(
        &doc,
        &mut delta,
        &clk,
        "secret_alice_99",
        "intervene_vignette",
        &format!("greet_back|{npc_tok}"),
    )
    .expect("first greet_back ok");
    assert!(
        apply_world_action(
            &doc,
            &mut delta,
            &clk,
            "secret_alice_99",
            "intervene_vignette",
            &format!("greet_back|{npc_tok}")
        )
        .is_err(),
        "repeat greet_back same day must be rejected"
    );
}
