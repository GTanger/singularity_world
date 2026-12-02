use super::*;
use crate::grid::outer_island::town_5m_collision::{is_segment_walkable_5m, sample_5m_tile};
use crate::grid::outer_island::town_5m_world::{OV_WALL, compiled_town_5m_world};

#[test]
fn wgh_streets_bridges_and_piers_walkable_while_buildings_walls_sea_and_stele_blocked() {
    let world = compiled_town_5m_world();
    let wgh_idx = world.town_by_slug["white_gull_harbor"];
    let [cx, cy] = world.towns[wgh_idx].tile;

    // Open street / plaza / White Gull Bridge / east wooden dock pier must be walkable.
    assert!(
        can_stand_at_5m(world, f64::from(cx) + 0.5, f64::from(cy) + 0.5),
        "WGH plaza center must be walkable"
    );
    assert!(
        can_stand_at_5m(world, f64::from(cx) + 0.5, f64::from(cy + 5) + 0.5),
        "White Gull Bridge over Zeon River must be walkable"
    );
    assert!(
        can_stand_at_5m(world, f64::from(cx + 11) + 0.5, f64::from(cy) + 0.5),
        "WGH eastern wooden dock pier must be walkable"
    );

    // Buildings, city walls, Zeon River off-bridge, open harbor sea, and plaza stele prop must be solid.
    assert!(
        !can_stand_at_5m(world, f64::from(cx - 1) + 0.5, f64::from(cy - 9) + 0.5),
        "Bal Forge building tile must be solid"
    );
    assert!(
        !can_stand_at_5m(world, f64::from(cx + 3) + 0.5, f64::from(cy - 15) + 0.5),
        "WGH north stone city wall must be solid"
    );
    assert!(
        !can_stand_at_5m(world, f64::from(cx + 3) + 0.5, f64::from(cy + 5) + 0.5),
        "Zeon River channel off-bridge must be solid"
    );
    assert!(
        !can_stand_at_5m(world, f64::from(cx + 30) + 0.5, f64::from(cy + 4) + 0.5),
        "East harbor sea must be solid"
    );
    assert!(
        !can_stand_at_5m(world, 28559.32, 18198.28),
        "WGH plaza stele prop must enforce circular collision"
    );
}

#[test]
fn segment_validation_rejects_wall_clipping_and_astar_routes_around_building() {
    let world = compiled_town_5m_world();
    let wgh_idx = world.town_by_slug["white_gull_harbor"];
    let [cx, cy] = world.towns[wgh_idx].tile;

    // Find a real stone north-wall tile (dy = -15) whose inside (dy = -14) & outside (dy = -16) are both open ground.
    let wall_dx = (-9i32..=9)
        .find(|&dx| {
            let wt = sample_5m_tile(world, cx + dx, cy - 15);
            (wt.ov & OV_WALL) != 0
                && can_stand_at_5m(world, f64::from(cx + dx) + 0.5, f64::from(cy - 14) + 0.5)
                && can_stand_at_5m(world, f64::from(cx + dx) + 0.5, f64::from(cy - 16) + 0.5)
        })
        .expect("must find a north wall segment with walkable interior & exterior");
    let inside_wall = [f64::from(cx + wall_dx) + 0.5, f64::from(cy - 14) + 0.5];
    let outside_wall = [f64::from(cx + wall_dx) + 0.5, f64::from(cy - 16) + 0.5];
    assert!(
        !is_segment_walkable_5m(
            world,
            inside_wall[0],
            inside_wall[1],
            outside_wall[0],
            outside_wall[1],
        ),
        "straight segment clipping through north city wall must fail"
    );

    // Walking from plaza around Bal Forge (-1, -9) to smithy street (0, -10) must yield valid walkable waypoints.
    let path = plan_walk_5m_path(
        world,
        f64::from(cx - 2) + 0.5,
        f64::from(cy - 9) + 0.5,
        f64::from(cx + 1) + 0.5,
        f64::from(cy - 9) + 0.5,
    );
    assert!(
        path.len() >= 2,
        "A* should route around Bal Forge instead of straight through"
    );
    for [px, py] in &path {
        assert!(
            can_stand_at_5m(world, *px, *py),
            "every A* waypoint ({px}, {py}) must be walkable"
        );
    }

    // Pushing straight north into the city wall via step_5m_dir must stop before the wall.
    let ([nx, ny], _, blocked) = step_5m_dir(
        world,
        f64::from(cx + wall_dx) + 0.5,
        f64::from(cy - 14) + 0.15,
        0.0,
        -1.0,
        1.2,
        false,
    );
    assert!(can_stand_at_5m(world, nx, ny));
    assert!(
        ny > f64::from(cy - 15) + 0.70,
        "must not penetrate north stone wall: ny={ny}"
    );
    let _ = blocked;
}

#[test]
fn move_5m_intent_and_hardened_pos_5m_enforce_server_collision_authority() {
    use crate::grid::outer_island::clock_and_lang::solar_clock_at;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::map_walk::handle_player_move_request;
    use crate::grid::outer_island::types::{IslandWorldDelta, UnifiedMindBody};

    let doc = load_static_world_doc();
    let world = compiled_town_5m_world();
    let wgh_idx = world.town_by_slug["white_gull_harbor"];
    let [cx, cy] = world.towns[wgh_idx].tile;
    let clk = solar_clock_at(1_760_000_000);

    let mut delta = IslandWorldDelta::default();
    let p = UnifiedMindBody {
        actor_id: "pl:col_test".to_string(),
        controller_id: Some("col_test".to_string()),
        display_name: "測試旅人".to_string(),
        node_id: "oi:white_gull_harbor:plaza".to_string(),
        setup_done: true,
        world_5m_xy: Some([cx as f32 + 0.5, cy as f32 + 0.5]),
        last_step_unix_ms: 1_760_000_000_000,
        ..UnifiedMindBody::default()
    };
    delta.actors.insert(p.actor_id.clone(), p);

    // 1. Hardened pos_5m must REJECT stepping into a building, sea, or jumping across a stone wall.
    assert!(
        handle_player_move_request(
            &doc,
            &mut delta,
            &clk,
            "pl:col_test",
            "",
            Some((cx - 1) as f32 + 0.5),
            Some((cy - 9) as f32 + 0.5),
            "pos_5m",
            None,
            1_760_000_001_000,
        )
        .is_err(),
        "pos_5m into Bal Forge building must be rejected"
    );
    assert!(
        handle_player_move_request(
            &doc,
            &mut delta,
            &clk,
            "pl:col_test",
            "",
            Some((cx + 30) as f32 + 0.5),
            Some((cy + 4) as f32 + 0.5),
            "pos_5m",
            None,
            1_760_000_001_000,
        )
        .is_err(),
        "pos_5m into open sea must be rejected"
    );

    let wall_dx = (-9i32..=9)
        .find(|&dx| {
            let wt = sample_5m_tile(world, cx + dx, cy - 15);
            (wt.ov & OV_WALL) != 0
                && can_stand_at_5m(world, f64::from(cx + dx) + 0.5, f64::from(cy - 14) + 0.5)
                && can_stand_at_5m(world, f64::from(cx + dx) + 0.5, f64::from(cy - 16) + 0.5)
        })
        .expect("open wall pair");
    delta.actors.get_mut("pl:col_test").unwrap().world_5m_xy =
        Some([(cx + wall_dx) as f32 + 0.5, (cy - 14) as f32 + 0.5]);
    assert!(
        handle_player_move_request(
            &doc,
            &mut delta,
            &clk,
            "pl:col_test",
            "",
            Some((cx + wall_dx) as f32 + 0.5),
            Some((cy - 16) as f32 + 0.5),
            "pos_5m",
            None,
            1_760_000_003_000,
        )
        .is_err(),
        "pos_5m jumping across north stone wall must be rejected"
    );

    // 2. Legal short step on open street succeeds.
    delta.actors.get_mut("pl:col_test").unwrap().world_5m_xy =
        Some([cx as f32 + 0.5, cy as f32 + 0.5]);
    assert!(
        handle_player_move_request(
            &doc,
            &mut delta,
            &clk,
            "pl:col_test",
            "",
            Some(cx as f32 + 1.2),
            Some(cy as f32 + 0.5),
            "pos_5m",
            None,
            1_760_000_004_000,
        )
        .is_ok(),
        "legal street step must succeed"
    );

    // 3. Server-authoritative intent_5m + step_5m moves along street and reaches goal without wall penetration.
    let a = delta.actors.get_mut("pl:col_test").unwrap();
    let start = handle_actor_move_5m_intent(
        world,
        &doc,
        a,
        Move5mIntentInput {
            mode: "intent_5m",
            gx: Some(cx as f32 + 4.5),
            gy: Some(cy as f32 + 0.5),
            run: true,
            now_ms: 1_760_000_005_000,
            real_unix: clk.real_unix,
        },
    )
    .expect("intent_5m on market avenue");
    assert!(start.moving);
    let mut t_ms = 1_760_000_005_000u64;
    let mut last = start;
    for _ in 0..40 {
        if !last.moving {
            break;
        }
        t_ms += 200;
        last = handle_actor_move_5m_intent(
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
        )
        .expect("step_5m");
        assert!(can_stand_at_5m(world, f64::from(last.x), f64::from(last.y)));
    }
    assert!(!last.moving, "should reach destination within 40 steps");
    assert!(
        (f64::from(last.x) - (f64::from(cx) + 4.5)).hypot(f64::from(last.y) - (f64::from(cy) + 0.5))
            < 0.25,
        "player must arrive near requested market avenue target: ({}, {})",
        last.x,
        last.y
    );

    // 4. vel_5m pushing north into stone wall must stay strictly inside walkable bounds.
    a.world_5m_xy = Some([(cx + wall_dx) as f32 + 0.5, (cy - 14) as f32 + 0.2]);
    a.walk_5m_last_tick_ms = t_ms;
    for _ in 0..8 {
        t_ms += 150;
        let st = handle_actor_move_5m_intent(
            world,
            &doc,
            a,
            Move5mIntentInput {
                mode: "vel_5m",
                gx: Some(0.0),
                gy: Some(-1.0),
                run: true,
                now_ms: t_ms,
                real_unix: clk.real_unix,
            },
        )
        .expect("vel_5m");
        assert!(can_stand_at_5m(world, f64::from(st.x), f64::from(st.y)));
        assert!(
            f64::from(st.y) > f64::from(cy - 15) + 0.70,
            "vel_5m must never penetrate north stone wall: y={}",
            st.y
        );
    }

    let stopped = handle_actor_move_5m_intent(
        world,
        &doc,
        a,
        Move5mIntentInput {
            mode: "stop_5m",
            gx: None,
            gy: None,
            run: false,
            now_ms: t_ms + 100,
            real_unix: clk.real_unix,
        },
    )
    .expect("stop_5m");
    assert!(!stopped.moving);
}
