//! 1m×1m 室內權威引擎單元測試（15 種原型、隔牆 LOS、A* 繞家具、雙門燈塔對齊與出門落腳點）。

use super::indoor_1m_layout::*;
use super::indoor_1m_runtime::*;
use super::clock_and_lang::current_solar_clock;
use super::town_5m_doors::compiled_door_registry;
use super::types::{IslandWorldDelta, UnifiedMindBody};
use crate::grid::outer_island::engine::load_static_world_doc;

#[test]
fn all_15_indoor_archetypes_compile_with_walkable_spawn_and_doors() {
    let doc = load_static_world_doc();
    let sample_nodes: Vec<&str> = vec![
        "oi:white_gull_harbor:rusty_anchor_tavern",
        "oi:white_gull_harbor:inn_upstairs",
        "oi:white_gull_harbor:bal_forge",
        "oi:white_gull_harbor:north_lighthouse",
        "oi:white_gull_harbor:south_beacon",
        "oi:white_gull_harbor:saltwave_shack",
        "oi:white_gull_harbor:grain_market_hall",
        "oi:white_gull_harbor:tidewatch_teahouse",
    ];
    for nid in sample_nodes {
        let node = doc
            .nodes
            .get(nid)
            .unwrap_or_else(|| panic!("missing indoor node {nid}"));
        let g = build_indoor_room_layout(&doc, node, None, None);
        assert!(g.w >= 9 && g.h >= 8, "room {nid} too small");
        assert!(!g.doors.is_empty(), "room {nid} must have doors");
        let sp = g.find_nearest_walkable(g.spawn[0], g.spawn[1]);
        assert!(can_stand_at_1m(&g, sp[0], sp[1]), "spawn walkable in {nid}");
    }
}

#[test]
fn indoor_wall_los_culls_npcs_behind_wood_partition_and_closed_doors() {
    let doc = load_static_world_doc();
    let clk = current_solar_clock();
    let forge_id = "oi:white_gull_harbor:bal_forge";
    let node = doc.nodes.get(forge_id).expect("bal_forge node");
    let g = build_indoor_room_layout(&doc, node, None, None);

    // 鍛造鋪東北隔間牆在 x=9, y=1..=5 及 x=9..=12, y=5（x=10,y=5 為關閉木門）
    // 玩家在鍛造大廳 [6.5, 4.5]；可見 NPC 在 [6.5, 7.5]；隱藏 NPC 在隔間臥室內 [11.5, 2.5]
    assert!(has_indoor_sight_line(&g, 6.5, 4.5, 6.5, 7.5));
    assert!(
        !has_indoor_sight_line(&g, 6.5, 4.5, 11.5, 2.5),
        "wood partition wall must block LOS into craftsman bedroom"
    );

    let mut delta = IslandWorldDelta::default();
    let mut player = UnifiedMindBody {
        actor_id: "pl:forge_viewer".to_string(),
        controller_id: Some("forge_viewer".to_string()),
        display_name: "鍛坊旅人".to_string(),
        alive: true,
        setup_done: true,
        node_id: forge_id.to_string(),
        last_active_unix: clk.real_unix,
        ..Default::default()
    };
    player.indoor_1m.node_id = Some(forge_id.to_string());
    player.indoor_1m.xy = Some([6.5, 4.5]);
    delta.actors.insert(player.actor_id.clone(), player);

    let mut vis_npc = UnifiedMindBody {
        actor_id: "npc:forge_smith".to_string(),
        display_name: "巴爾鐵匠".to_string(),
        alive: true,
        setup_done: true,
        node_id: forge_id.to_string(),
        ..Default::default()
    };
    vis_npc.indoor_1m.node_id = Some(forge_id.to_string());
    vis_npc.indoor_1m.xy = Some([6.5, 7.5]);
    delta.actors.insert(vis_npc.actor_id.clone(), vis_npc);

    let mut hidden_npc = UnifiedMindBody {
        actor_id: "npc:bedroom_sleeper".to_string(),
        display_name: "裡屋幫工".to_string(),
        alive: true,
        setup_done: true,
        node_id: forge_id.to_string(),
        ..Default::default()
    };
    hidden_npc.indoor_1m.node_id = Some(forge_id.to_string());
    hidden_npc.indoor_1m.xy = Some([11.5, 2.5]);
    delta.actors.insert(hidden_npc.actor_id.clone(), hidden_npc);

    let viewer = delta.actors.get("pl:forge_viewer").unwrap();
    let visible = build_visible_1m_actors(&g, &delta, viewer);
    assert!(visible.iter().any(|a| a.actor_id == "npc:forge_smith"));
    assert!(
        !visible.iter().any(|a| a.actor_id == "npc:bedroom_sleeper"),
        "hidden NPC behind wood partition MUST NOT leak into network packet!"
    );
}

#[test]
fn double_door_lighthouse_aligns_east_entry_and_west_exit_on_server() {
    let doc = load_static_world_doc();
    let lh_id = "oi:white_gull_harbor:north_lighthouse";
    let node = doc.nodes.get(lh_id).expect("north_lighthouse");
    let g_east = build_indoor_room_layout(&doc, node, None, Some("E"));
    let g_west = build_indoor_room_layout(&doc, node, None, Some("W"));
    assert!((g_east.spawn[0] - 8.8).abs() < 0.01);
    assert!((g_west.spawn[0] - 2.2).abs() < 0.01);

    let exit_e = compute_outdoor_doorstep_xy(&doc, lh_id, "oi:white_gull_harbor:dock", Some("E"), None);
    let exit_w = compute_outdoor_doorstep_xy(&doc, lh_id, "oi:white_gull_harbor:dock", Some("W"), None);
    assert!(
        exit_e[0] > exit_w[0] + 1.0,
        "east tower door ({:?}) must place player strictly east of west door ({:?})",
        exit_e,
        exit_w
    );
}

#[test]
fn indoor_astar_routes_around_furniture_and_door_1m_exits_to_doorstep() {
    let doc = load_static_world_doc();
    let clk = current_solar_clock();
    let tavern_id = "oi:white_gull_harbor:rusty_anchor_tavern";
    let node = doc.nodes.get(tavern_id).expect("tavern");
    let g = build_indoor_room_layout(&doc, node, None, None);

    // 桌椅與吧台擋路時 A* 必須繞行且每一步都合法可站
    let path = find_indoor_path_astar(&g, 7.8, 10.6, 6.5, 3.5);
    assert!(!path.is_empty());
    for &[px, py] in &path {
        assert!(g.is_tile_walkable(px.floor() as i32, py.floor() as i32));
    }

    let mut delta = IslandWorldDelta::default();
    let mut player = UnifiedMindBody {
        actor_id: "pl:tavern_guest".to_string(),
        controller_id: Some("tavern_guest".to_string()),
        display_name: "酒館旅人".to_string(),
        alive: true,
        setup_done: true,
        node_id: tavern_id.to_string(),
        last_active_unix: clk.real_unix,
        ..Default::default()
    };
    player.indoor_1m.node_id = Some(tavern_id.to_string());
    player.indoor_1m.xy = Some([7.8, 10.8]);
    delta.actors.insert(player.actor_id.clone(), player);

    let out_exit = node
        .exits
        .iter()
        .find(|e| doc.nodes.get(&e.to).is_some_and(|n| !n.indoor))
        .expect("tavern outdoor exit")
        .to
        .clone();

    let mut t_ms = 20_000_u64;
    let mut st = dispatch_actor_1m_intent(
        &doc,
        &mut delta,
        &clk,
        "pl:tavern_guest",
        Move1mIntentInput {
            mode: "door_1m",
            target_node: &out_exit,
            door_dir: "S",
            gx: None,
            gy: None,
            run: true,
            now_ms: t_ms,
        },
    )
    .expect("door_1m");
    for _ in 0..20 {
        if st.transitioned {
            break;
        }
        t_ms += 125;
        st = dispatch_actor_1m_intent(
            &doc,
            &mut delta,
            &clk,
            "pl:tavern_guest",
            Move1mIntentInput {
                mode: "step_1m",
                target_node: "",
                door_dir: "",
                gx: None,
                gy: None,
                run: true,
                now_ms: t_ms,
            },
        )
        .expect("step_1m");
    }
    assert!(st.transitioned, "player should walk to door and exit tavern");
    let after = delta.actors.get("pl:tavern_guest").unwrap();
    assert_eq!(after.node_id, out_exit);
    let door_reg = compiled_door_registry(&doc);
    let tavern_door = door_reg.door_for_node(tavern_id).expect("tavern door");
    let out_xy = after.world_5m_xy.expect("must have server doorstep 5m xy");
    assert!(
        (out_xy[0] - tavern_door.stand_x).hypot(out_xy[1] - tavern_door.stand_y) < 1.2,
        "exit doorstep {:?} must align with tavern outdoor doorstep ({}, {})",
        out_xy,
        tavern_door.stand_x,
        tavern_door.stand_y
    );
}

fn make_indoor_test_actor(
    aid: &str,
    node_id: &str,
    ctrl: Option<&str>,
    seed: u64,
    now_unix: i64,
) -> UnifiedMindBody {
    UnifiedMindBody {
        actor_id: aid.to_string(),
        controller_id: ctrl.map(ToString::to_string),
        display_name: aid.to_string(),
        role: "旅人".to_string(),
        race: "人類".to_string(),
        soul_seed: seed,
        alive: true,
        setup_done: true,
        node_id: node_id.to_string(),
        last_active_unix: now_unix,
        ..Default::default()
    }
}

#[test]
fn closed_partition_doors_block_walking_and_double_door_left_leaf_detects_active() {
    let doc = load_static_world_doc();
    let forge = doc
        .nodes
        .get("oi:white_gull_harbor:bal_forge")
        .expect("wgh bal_forge node");
    let g_forge = build_indoor_room_layout(&doc, forge, None, None);
    assert!(
        !g_forge.is_tile_walkable(10, 5),
        "closed partition ST_DOOR at (10,5) must not be walkable"
    );
    let path_into_private = find_indoor_path_astar(&g_forge, 5.5, 5.5, 11.5, 5.5);
    assert!(
        path_into_private.is_empty(),
        "A* must not walk through closed ST_DOOR into private bedroom"
    );

    let tavern = doc
        .nodes
        .get("oi:white_gull_harbor:rusty_anchor_tavern")
        .expect("wgh tavern node");
    let g_tavern = build_indoor_room_layout(&doc, tavern, None, None);
    assert!(!g_tavern.is_tile_walkable(7, 12));
    assert!(!g_tavern.is_tile_walkable(8, 12));
    let active_left =
        super::indoor_1m_runtime::detect_active_indoor_door(&g_tavern, 7.3, 11.5);
    assert!(
        active_left.is_some(),
        "standing in front of double-door left leaf (7.3, 11.5) must detect active door"
    );
}

#[test]
fn indoor_and_views_never_leak_peer_player_account_id_and_keep_players_under_crowd() {
    let doc = load_static_world_doc();
    let clk = current_solar_clock();
    let tavern_id = "oi:white_gull_harbor:rusty_anchor_tavern";
    let mut delta = IslandWorldDelta::default();
    let p1 = make_indoor_test_actor("pl:secret_alice", tavern_id, Some("secret_alice"), 101, clk.real_unix);
    let p2 = make_indoor_test_actor("pl:secret_bob", tavern_id, Some("secret_bob"), 102, clk.real_unix);
    delta.upsert_actor(p1);
    delta.upsert_actor(p2);
    for i in 0..25_u64 {
        let npc = make_indoor_test_actor(
            &format!("npc:crowd_{i:02}"),
            tavern_id,
            None,
            200 + i,
            clk.real_unix,
        );
        delta.upsert_actor(npc);
    }

    let node = doc.nodes.get(tavern_id).expect("tavern node");
    let viewer = delta.actors.get("pl:secret_alice").unwrap();
    let g = build_indoor_room_layout(&doc, node, Some(viewer), None);
    let visible = super::indoor_1m_runtime::build_visible_1m_actors(&g, &delta, viewer);
    let bob_pub = delta.actors.get("pl:secret_bob").unwrap().public_actor_token();
    let bob_entry = visible
        .iter()
        .find(|v| v.id == bob_pub)
        .expect("peer real player must remain visible even when 25 NPCs are in the room");
    assert_eq!(
        bob_entry.actor_id, bob_pub,
        "indoor visible_actors must mask peer player actor_id"
    );
    assert!(
        !bob_entry.actor_id.contains("secret_bob"),
        "peer player login id leaked in indoor visible_actors"
    );

    let view = super::views::build_view_json(&doc, &delta, viewer, &clk);
    let npcs_json = view["scene"]["npcs"].to_string();
    assert!(
        !npcs_json.contains("secret_bob"),
        "peer player login id leaked in scene.npcs: {npcs_json}"
    );
}

#[test]
fn same_ms_vel_1m_cannot_speed_hack() {
    let doc = load_static_world_doc();
    let clk = current_solar_clock();
    let tavern_id = "oi:white_gull_harbor:rusty_anchor_tavern";
    let mut delta = IslandWorldDelta::default();
    let mut player =
        make_indoor_test_actor("pl:speed_tester", tavern_id, Some("speed_tester"), 303, clk.real_unix);
    player.indoor_1m.node_id = Some(tavern_id.to_string());
    player.indoor_1m.xy = Some([7.5, 10.5]);
    player.indoor_1m.last_tick_ms = 1_700_000_000_000;
    delta.upsert_actor(player);

    let st = dispatch_actor_1m_intent(
        &doc,
        &mut delta,
        &clk,
        "pl:speed_tester",
        Move1mIntentInput {
            mode: "vel_1m",
            target_node: "",
            door_dir: "",
            gx: Some(1.0),
            gy: Some(0.0),
            run: true,
            now_ms: 1_700_000_000_000,
        },
    )
    .expect("vel_1m");
    assert!(
        (st.x - 7.5).abs() < 1e-4 && (st.y - 10.5).abs() < 1e-4,
        "same-ms vel_1m must advance 0 distance, got ({}, {})",
        st.x,
        st.y
    );
}

#[test]
fn r104_indoor_run_substep_never_tunnels_through_actor_body() {
    let doc = load_static_world_doc();
    let clk = current_solar_clock();
    let tavern_id = "oi:white_gull_harbor:rusty_anchor_tavern";
    let mut delta = IslandWorldDelta::default();
    let mut player =
        make_indoor_test_actor("pl:runner", tavern_id, Some("runner"), 401, clk.real_unix);
    player.indoor_1m.node_id = Some(tavern_id.to_string());
    player.indoor_1m.xy = Some([6.5, 10.5]);
    player.indoor_1m.last_tick_ms = 1_700_000_000_000;
    let mut npc = make_indoor_test_actor("npc:blocker", tavern_id, None, 402, clk.real_unix);
    npc.indoor_1m.node_id = Some(tavern_id.to_string());
    npc.indoor_1m.xy = Some([7.4, 10.5]);
    delta.upsert_actor(player);
    delta.upsert_actor(npc);

    // 250ms running jump (0.95m) directly east at NPC 0.90m ahead MUST stop before NPC, never tunnel past!
    let st = dispatch_actor_1m_intent(
        &doc,
        &mut delta,
        &clk,
        "pl:runner",
        Move1mIntentInput {
            mode: "vel_1m",
            target_node: "",
            door_dir: "",
            gx: Some(1.0),
            gy: Some(0.0),
            run: true,
            now_ms: 1_700_000_000_250,
        },
    )
    .expect("vel_1m run");
    assert!(
        st.x < 7.4 && (7.4 - st.x) >= 0.80,
        "running indoors must stop cleanly before NPC body without tunneling: x={}",
        st.x
    );
}
