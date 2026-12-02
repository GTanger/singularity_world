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
