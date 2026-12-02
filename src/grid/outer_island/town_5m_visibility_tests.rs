use std::collections::HashSet;
use std::time::Instant;

use super::*;
use crate::grid::outer_island::clock_and_lang::current_solar_clock;
use crate::grid::outer_island::engine::load_static_world_doc;
use crate::grid::outer_island::population_v6::apply_population_v6_upgrade;
use crate::grid::outer_island::sim_tick::seed_genesis_actors_once;
use crate::grid::outer_island::town_5m_walk::{
    Move5mIntentInput, handle_actor_move_5m_intent_with_bodies, step_5m_dir_with_bodies,
};
use crate::grid::outer_island::town_5m_world::compiled_town_5m_world;
use crate::grid::outer_island::views::build_view_json;

#[test]
fn actor_body_collision_blocks_overlap_and_allows_shoulder_slide() {
    let world = compiled_town_5m_world();
    let wgh = world
        .blueprints
        .iter()
        .find(|b| b.slug == "white_gull_harbor")
        .expect("wgh blueprint");
    let start_x = f64::from(wgh.cx) + 2.5;
    let start_y = f64::from(wgh.cy) + 0.5;
    let blocker = [start_x + 0.25, start_y];

    let ([nx, ny], _ang, _blk) = step_5m_dir_with_bodies(
        world,
        start_x,
        start_y,
        1.0,
        0.0,
        0.35,
        false,
        &[blocker],
    );
    let sep = (nx - blocker[0]).hypot(ny - blocker[1]);
    assert!(
        sep >= MIN_ACTOR_SEP_TILES - 1e-4,
        "mover must not overlap solid body: sep={sep:.4} < {MIN_ACTOR_SEP_TILES}"
    );
    assert!(can_stand_at_5m(world, nx, ny));

    // 被多人密集環繞時仍可借過脫困（不原地鎖死且嚴守地形可站立；含 vel_5m allow_sidestep=false）
    let ring: Vec<[f64; 2]> = (0..8)
        .map(|i| {
            let a = (i as f64) * std::f64::consts::FRAC_PI_4;
            [start_x + a.cos() * 0.19, start_y + a.sin() * 0.19]
        })
        .collect();
    for allow_side in [true, false] {
        let ([sx, sy], _ang2, blocked2) = step_5m_dir_with_bodies(
            world, start_x, start_y, 1.0, 0.0, 0.35, allow_side, &ring,
        );
        assert!(
            !blocked2 && (sx - start_x).hypot(sy - start_y) > 0.05,
            "surrounded mover (allow_side={allow_side}) must squeeze past dense crowd rather than deadlock"
        );
        assert!(can_stand_at_5m(world, sx, sy));
    }
}

#[test]
fn server_los_and_56m_cull_hidden_npcs_from_packets_and_indoors() {
    let doc = load_static_world_doc();
    let world = compiled_town_5m_world();
    let wgh = world
        .blueprints
        .iter()
        .find(|b| b.slug == "white_gull_harbor")
        .expect("wgh blueprint");
    let cx = f64::from(wgh.cx);
    let cy = f64::from(wgh.cy);
    let clk = current_solar_clock();

    let mut delta = IslandWorldDelta::default();
    let mut mk_actor = |id: &str, ctrl: Option<&str>, nid: &str, xy: [f32; 2]| {
        let mut a = UnifiedMindBody {
            actor_id: id.to_string(),
            controller_id: ctrl.map(str::to_string),
            display_name: id.to_string(),
            role: "港工".to_string(),
            race: "人類".to_string(),
            alive: true,
            setup_done: true,
            node_id: nid.to_string(),
            world_5m_xy: Some(xy),
            last_active_unix: clk.real_unix,
            ..Default::default()
        };
        a.mark_mutated();
        delta.actors.insert(id.to_string(), a);
        delta
            .node_occupants
            .entry(nid.to_string())
            .or_default()
            .insert(id.to_string());
    };

    let bld_tx = wgh.cx - 4;
    let bld_ty = wgh.cy - 1;
    assert_ne!(sample_5m_tile(world, bld_tx, bld_ty).bld, BLD_NONE);

    mk_actor(
        "pl:los_viewer",
        Some("u_los"),
        "oi:white_gull_harbor:plaza",
        [(bld_tx as f32) + 0.5, (bld_ty as f32) + 1.5],
    );
    mk_actor(
        "npc:visible_near",
        None,
        "oi:white_gull_harbor:market_avenue",
        [(cx + 0.5) as f32, (cy + 0.5) as f32],
    );
    mk_actor(
        "npc:behind_building",
        None,
        "oi:white_gull_harbor:plaza",
        [(bld_tx as f32) + 0.5, (bld_ty as f32) - 1.5],
    );
    mk_actor(
        "npc:too_far",
        None,
        "oi:white_gull_harbor:dock",
        [(bld_tx as f32) + 14.5, (bld_ty as f32) + 1.5],
    );

    let viewer = delta.actors.get("pl:los_viewer").unwrap();
    let vis = build_visible_5m_actors(world, &doc, &delta, viewer);
    let vis_ids: HashSet<&str> = vis.iter().map(|v| v.actor_id.as_str()).collect();
    assert!(vis_ids.contains("npc:visible_near"));
    assert!(!vis_ids.contains("npc:behind_building"));
    assert!(!vis_ids.contains("npc:too_far"));

    let view = build_view_json(&doc, &delta, viewer, &clk);
    let view_str = view.to_string();
    assert!(view_str.contains("npc:visible_near"));
    assert!(!view_str.contains("npc:behind_building"));
    assert!(!view_str.contains("npc:too_far"));

    delta.actors.get_mut("pl:los_viewer").unwrap().node_id =
        "oi:white_gull_harbor:rusty_anchor_tavern".to_string();
    let indoor_viewer = delta.actors.get("pl:los_viewer").unwrap();
    let indoor_vis = build_visible_5m_actors(world, &doc, &delta, indoor_viewer);
    assert!(indoor_vis.is_empty());
}

#[test]
fn unified_door_dock_works_identically_for_player_and_npc() {
    let doc = load_static_world_doc();
    let world = compiled_town_5m_world();
    let registry = compiled_door_registry(&doc);
    let tavern_id = "oi:white_gull_harbor:rusty_anchor_tavern";
    let door = registry
        .door_for_node(tavern_id)
        .expect("rusty anchor tavern must have door signal");
    let clk = current_solar_clock();

    let mut delta = IslandWorldDelta::default();
    for (id, ctrl) in [("pl:dock_hero", Some("u_dock")), ("npc:dock_patron", None)] {
        let mut a = UnifiedMindBody {
            actor_id: id.to_string(),
            controller_id: ctrl.map(str::to_string),
            display_name: id.to_string(),
            role: "旅人".to_string(),
            race: "人類".to_string(),
            alive: true,
            setup_done: true,
            node_id: "oi:white_gull_harbor:river_tavern_st".to_string(),
            world_5m_xy: Some([door.stand_x, door.stand_y + 1.8]),
            last_active_unix: clk.real_unix,
            ..Default::default()
        };
        a.mark_mutated();
        delta.actors.insert(id.to_string(), a);
        delta
            .node_occupants
            .entry("oi:white_gull_harbor:river_tavern_st".to_string())
            .or_default()
            .insert(id.to_string());
    }

    let mut t_ms = 1_760_000_100_000u64;
    let mut st = dock_actor_with_door(
        world,
        &doc,
        &mut delta,
        &clk,
        "pl:dock_hero",
        tavern_id,
        true,
        t_ms,
    )
    .expect("player door_dock");
    for _ in 0..25 {
        if st.entered_door {
            break;
        }
        t_ms += 180;
        let cur = delta
            .actors
            .get("pl:dock_hero")
            .unwrap()
            .world_5m_xy
            .unwrap();
        let bodies = collect_nearby_outdoor_bodies(
            world,
            &doc,
            &delta,
            "pl:dock_hero",
            f64::from(cur[0]),
            f64::from(cur[1]),
            4.0,
        );
        st = {
            let a = delta.actors.get_mut("pl:dock_hero").unwrap();
            handle_actor_move_5m_intent_with_bodies(
                world,
                &doc,
                a,
                Move5mIntentInput {
                    mode: "step_5m",
                    gx: None,
                    gy: None,
                    run: true,
                    now_ms: t_ms,
                    real_unix: clk.real_unix,
                },
                &bodies,
            )
            .expect("step_5m")
        };
        maybe_complete_pending_door_after_step(
            world,
            &doc,
            &mut delta,
            &clk,
            "pl:dock_hero",
            &mut st,
        );
    }
    assert!(st.entered_door);
    assert_eq!(delta.actors.get("pl:dock_hero").unwrap().node_id, tavern_id);

    let mut watcher = UnifiedMindBody {
        actor_id: "pl:watcher".to_string(),
        controller_id: Some("u_watch".to_string()),
        display_name: "觀察者".to_string(),
        alive: true,
        setup_done: true,
        node_id: "oi:white_gull_harbor:river_tavern_st".to_string(),
        world_5m_xy: Some([door.stand_x + 2.0, door.stand_y]),
        last_active_unix: clk.real_unix,
        ..Default::default()
    };
    watcher.mark_mutated();
    delta.actors.insert("pl:watcher".to_string(), watcher);
    delta
        .actors
        .get_mut("npc:dock_patron")
        .unwrap()
        .route_plan
        .push_back(tavern_id.to_string());

    for _ in 0..40 {
        if delta.actors.get("npc:dock_patron").unwrap().node_id == tavern_id {
            break;
        }
        t_ms += 200;
        tick_active_5m_bubble(world, &doc, &mut delta, &clk, t_ms);
        let npc = delta.actors.get("npc:dock_patron").unwrap();
        if npc.node_id != tavern_id {
            let [nx, ny] = npc.world_5m_xy.unwrap();
            assert!(can_stand_at_5m(world, f64::from(nx), f64::from(ny)));
        }
    }
    assert_eq!(
        delta.actors.get("npc:dock_patron").unwrap().node_id,
        tavern_id
    );
}

#[test]
fn r104_unseeded_outdoor_bodies_two_person_solid_collision_and_continuous_talk_reach() {
    let doc = load_static_world_doc();
    let world = compiled_town_5m_world();
    let mut delta = IslandWorldDelta::default();
    let plaza = "oi:white_gull_harbor:plaza";
    let mkt = "oi:white_gull_harbor:market_avenue";
    let [px, py] = resolve_node_anchor_5m(world, &doc, plaza);

    // 1. Unseeded outdoor NPC (world_5m_xy == None) MUST be collected as a solid body matching its visible spot.
    let unseeded = UnifiedMindBody {
        actor_id: "npc:unseeded_sailor".to_string(),
        display_name: "老水手".to_string(),
        alive: true,
        setup_done: true,
        node_id: plaza.to_string(),
        world_5m_xy: None,
        ..Default::default()
    };
    let expected_spot = deterministic_street_spot(world, &doc, &unseeded, &[]);
    delta.actors.insert(unseeded.actor_id.clone(), unseeded);
    delta.rebuild_indexes();

    let bodies = collect_nearby_outdoor_bodies(world, &doc, &delta, "pl:hero", px, py, 6.0);
    assert!(
        bodies
            .iter()
            .any(|&[bx, by]| (bx - expected_spot[0]).hypot(by - expected_spot[1]) < 1e-4),
        "unseeded outdoor NPC must appear in solid collision bodies at exact visible coordinate"
    );

    // 2. Two people within 22.5m (not surrounding on 4 sides) must NEVER trigger ghost phase-through!
    let two_bodies = [[px + 0.25, py], [px + 2.0, py]];
    let ([nx, ny], _, blk) =
        step_5m_dir_with_bodies(world, px, py, 1.0, 0.0, 0.40, false, &two_bodies);
    assert!(blk, "head-on WASD push into solid person must stop cleanly");
    assert!(
        (nx - two_bodies[0][0]).hypot(ny - two_bodies[0][1]) >= MIN_ACTOR_SEP_TILES - 1e-4,
        "must never phase through person when >= 2 bodies exist nearby"
    );

    // 3. Continuous 5m outdoor talk reach allows talking across adjacent street nodes within 22.5m & clear LOS,
    //    and rejects distant (> 22.5m) outdoor actors.
    let hero = UnifiedMindBody {
        actor_id: "pl:hero".to_string(),
        controller_id: Some("hero".to_string()),
        display_name: "旅人".to_string(),
        alive: true,
        setup_done: true,
        node_id: plaza.to_string(),
        world_5m_xy: Some([px as f32, py as f32]),
        ..Default::default()
    };
    let near_other_node = UnifiedMindBody {
        actor_id: "npc:mkt_peddler".to_string(),
        display_name: "商販".to_string(),
        alive: true,
        setup_done: true,
        node_id: mkt.to_string(),
        world_5m_xy: Some([(px + 1.8) as f32, py as f32]),
        ..Default::default()
    };
    let far_other_node = UnifiedMindBody {
        actor_id: "npc:far_dock".to_string(),
        display_name: "遠方水手".to_string(),
        alive: true,
        setup_done: true,
        node_id: "oi:white_gull_harbor:dock".to_string(),
        world_5m_xy: Some([(px + 10.5) as f32, py as f32]),
        ..Default::default()
    };
    delta.actors.insert(hero.actor_id.clone(), hero);
    delta
        .actors
        .insert(near_other_node.actor_id.clone(), near_other_node);
    delta
        .actors
        .insert(far_other_node.actor_id.clone(), far_other_node);
    delta.rebuild_indexes();

    let sp = delta.actors.get("pl:hero").unwrap();
    let near = delta.actors.get("npc:mkt_peddler").unwrap();
    let far = delta.actors.get("npc:far_dock").unwrap();
    assert!(
        is_actor_in_talk_reach(world, &doc, &delta, sp, near),
        "adjacent outdoor street NPC within 9m + LOS must be talkable"
    );
    assert!(
        !is_actor_in_talk_reach(world, &doc, &delta, sp, far),
        "distant outdoor NPC > 22.5m away must not be talkable"
    );
}

#[test]
fn r106_3000_resident_outdoor_bubble_tick_and_ws_sample_stay_fast() {
    let doc = load_static_world_doc();
    let world = compiled_town_5m_world();
    let clk = current_solar_clock();
    let mut delta = IslandWorldDelta::default();
    seed_genesis_actors_once(&doc, &mut delta, false);
    apply_population_v6_upgrade(&doc, &mut delta, clk.game_days, false);
    assert!(delta.actors.len() >= 2500, "full 3000-resident world expected");

    let dock = "oi:white_gull_harbor:dock";
    let [dx, dy] = resolve_node_anchor_5m(world, &doc, dock);
    let hero = UnifiedMindBody {
        actor_id: "pl:perf_hero".to_string(),
        controller_id: Some("perf_hero".to_string()),
        display_name: "測速旅人".to_string(),
        alive: true,
        setup_done: true,
        node_id: dock.to_string(),
        world_5m_xy: Some([dx as f32, dy as f32]),
        last_active_unix: clk.real_unix,
        ..Default::default()
    };
    delta.upsert_actor(hero);

    // Warm up OnceLock caches on first tick, then benchmark 5 steady-state ticks + 5 WS samples.
    let mut t_ms = 1_760_000_200_000u64;
    tick_active_5m_bubble(world, &doc, &mut delta, &clk, t_ms);

    let t0 = Instant::now();
    for _ in 0..5 {
        t_ms += 200;
        tick_active_5m_bubble(world, &doc, &mut delta, &clk, t_ms);
        let sample = sample_player_5m_ws_frame(world, &doc, &delta, "perf_hero")
            .expect("outdoor ws sample");
        assert!(!sample.indoor);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 5.0;
    assert!(
        avg_ms < 40.0,
        "outdoor bubble tick + ws sample with 3000 residents regressed: avg={avg_ms:.2}ms"
    );
}

#[test]
fn idle_outdoor_npc_without_route_plan_never_fabricates_random_stroll_paths() {
    let doc = load_static_world_doc();
    let world = compiled_town_5m_world();
    let clk = current_solar_clock();
    let mut delta = IslandWorldDelta::default();
    let plaza = "oi:white_gull_harbor:plaza";
    let [px, py] = resolve_node_anchor_5m(world, &doc, plaza);

    let viewer = UnifiedMindBody {
        actor_id: "pl:stroll_audit_viewer".to_string(),
        controller_id: Some("stroll_audit_viewer".to_string()),
        display_name: "觀察旅人".to_string(),
        alive: true,
        setup_done: true,
        node_id: plaza.to_string(),
        world_5m_xy: Some([px as f32, py as f32]),
        last_active_unix: clk.real_unix,
        ..Default::default()
    };
    let idle_npc = UnifiedMindBody {
        actor_id: "npc:idle_no_need".to_string(),
        display_name: "無事居民".to_string(),
        role: "木匠".to_string(),
        alive: true,
        setup_done: true,
        node_id: plaza.to_string(),
        home_node: "oi:white_gull_harbor:plaza".to_string(),
        work_node: "oi:white_gull_harbor:dock".to_string(),
        world_5m_xy: Some([(px + 1.5) as f32, py as f32]),
        ..Default::default()
    };
    delta.upsert_actor(viewer);
    delta.upsert_actor(idle_npc);

    let mut t_ms = 1_760_000_500_000u64;
    for _ in 0..15 {
        t_ms += 400;
        tick_active_5m_bubble(world, &doc, &mut delta, &clk, t_ms);
        let npc = delta.actors.get("npc:idle_no_need").unwrap();
        assert!(
            npc.walk_5m_path.is_empty(),
            "NPC with empty route_plan must never fabricate fake stroll paths, got {:?}",
            npc.walk_5m_path
        );
        assert_eq!(
            npc.world_5m_xy,
            Some([(px + 1.5) as f32, py as f32]),
            "idle outdoor NPC must not pace randomly without real need"
        );
    }
}
