//! 29 座鄉野聚落 5m×5m 有機藍圖編譯器（漁塢、林間、石寨、集市、農莊五大地域原型）。

use super::town_5m_major::RegionalBlueprintCtx;
use super::town_5m_world::{
    BLD_ROOF_RED, DOOR_N, DOOR_S, G_COBBLE, G_FARMLAND, G_FOREST, G_GRASS, G_SAND, LUT_DEEP_SEA,
    LUT_SAND, LUT_SHALLOW_SEA, OV_FENCE, OV_PIER, OV_ROAD_DIRT, OV_ROAD_STONE, OV_WALL,
    Terrain5mLut, Town5mBlueprint, World5mTownRaw, hash2, smooth_noise,
};

fn contains_any_char(s: &str, chars: &[char]) -> bool {
    s.chars().any(|c| chars.contains(&c))
}

/// 6. 29 座鄉野聚落藍圖
pub fn build_rural_village_blueprint(
    town: &World5mTownRaw,
    lut: &Terrain5mLut<'_>,
) -> Town5mBlueprint {
    let mut b = RegionalBlueprintCtx::new(town, lut, 9, 9);
    let cx = b.cx;
    let cy = b.cy;
    let t_name = town.name.as_str();

    let rural_kind = if town.has_port || contains_any_char(t_name, &['灣', '塢', '濱']) {
        "wharf"
    } else if town.walled || contains_any_char(t_name, &['堡', '寨', '哨', '崖', '石']) {
        "keep"
    } else if contains_any_char(t_name, &['林', '松', '炭', '橡', '煤']) {
        "woodland"
    } else if contains_any_char(t_name, &['橋', '溪', '河', '泉', '谷', '集']) {
        "market"
    } else {
        "farmstead"
    };

    let flip_x: i32 = if town.cell_id % 2 == 0 { 1 } else { -1 };
    let flip_y: i32 = if town.cell_id % 3 == 0 { 1 } else { -1 };
    let fx_f = f64::from(flip_x);
    let fy_f = f64::from(flip_y);

    let rpdx0: i32 = match town.coast_dir.as_deref() {
        Some("east") => 1,
        Some("west") => -1,
        _ => 0,
    };
    let rpdy0: i32 = match town.coast_dir.as_deref() {
        Some("south") => 1,
        Some("north") => -1,
        _ => 0,
    };

    let mut has_near_sea = false;
    if rural_kind == "wharf" && (rpdx0 != 0 || rpdy0 != 0) {
        for cs in 4..=14 {
            let sc0 = lut.sample_terrain_at_tile(cx + rpdx0 * cs, cy + rpdy0 * cs).cls;
            if sc0 == LUT_SHALLOW_SEA || sc0 == LUT_DEEP_SEA {
                has_near_sea = true;
                break;
            }
        }
    }

    let base_g = if (rural_kind == "wharf" && has_near_sea)
        || lut.sample_terrain_at_tile(cx, cy).cls == LUT_SAND
    {
        G_SAND
    } else {
        G_GRASS
    };
    let is_forest_site =
        rural_kind == "woodland" || lut.sample_lut_biome_weights(cx, cy).forest_w >= 0.28;

    let max_h = town.roof_count.unwrap_or(1).max(1);
    let has_workshop = town.roof_count.unwrap_or(0) >= 8;
    let (clear_rx, clear_ry) = if is_forest_site && rural_kind != "keep" && rural_kind != "wharf" {
        if max_h >= 8 { (7.6, 7.2) } else { (6.6, 6.2) }
    } else if max_h >= 8 {
        (8.8, 8.2)
    } else {
        (7.8, 7.2)
    };

    for dy in -9..=9 {
        for dx in -9..=9 {
            let nr = (f64::from(dx) / clear_rx).hypot(f64::from(dy) / clear_ry)
                + (smooth_noise(f64::from(cx + dx), f64::from(cy + dy), 4.5, town.cell_id + 13)
                    - 0.5)
                    * 0.28;
            if nr <= 1.0 {
                b.set_g(cx + dx, cy + dy, base_g);
            }
        }
    }

    let keep_r: i32 = if max_h <= 5 { 5 } else { 6 };
    let pool: &[&str] = match rural_kind {
        "wharf" => {
            let pdx = rpdx0;
            let pdy = rpdy0;
            if pdx != 0 {
                b.carve_path(&[[0, -6], [-pdx, -2], [0, 2], [-pdx, 6]], OV_ROAD_DIRT, None);
                b.carve_path(&[[-pdx * 5, 0], [0, 0], [pdx * 4, 0]], OV_ROAD_DIRT, None);
            } else {
                b.carve_path(&[[-6, 0], [-2, -pdy], [2, 0], [6, -pdy]], OV_ROAD_DIRT, None);
                b.carve_path(&[[0, -pdy * 5], [0, 0], [0, pdy * 4]], OV_ROAD_DIRT, None);
            }
            if has_near_sea {
                for ps in 4..=11 {
                    b.set_ov(cx + pdx * ps, cy + pdy * ps, OV_PIER);
                }
                for pt2 in -1..=1 {
                    b.set_ov(cx + pdx * 11 + pdy * pt2, cy + pdy * 11 + pdx * pt2, OV_PIER);
                }
                b.place_decor(2.4 * fx_f, 1.8 * fy_f, "fish_rack_yard", 1.30, 0.08 * fx_f);
                b.place_decor(-2.8 * fx_f, 2.8 * fy_f, "boat_drydock", 1.25, -0.10 * fx_f);
            } else {
                let b_dir_x = if pdx != 0 {
                    pdx
                } else if pdy == 0 {
                    flip_x
                } else {
                    0
                };
                let b_dir_y = if pdy != 0 { pdy } else { 0 };
                let bx_f = f64::from(b_dir_x);
                let by_f = f64::from(b_dir_y);
                b.place_decor(
                    bx_f * 3.8 + if b_dir_x == 0 { 1.8 * fx_f } else { 0.0 },
                    by_f * 3.8 + if b_dir_y == 0 { 1.8 * fy_f } else { 0.0 },
                    "boat_drydock",
                    1.30,
                    if b_dir_x != 0 { 0.06 * fy_f } else { 1.52 },
                );
                b.place_decor(
                    bx_f * 2.4 - if b_dir_x == 0 { 2.1 * fx_f } else { 0.0 },
                    by_f * 2.4 - if b_dir_y == 0 { 2.0 * fy_f } else { 0.0 },
                    "strait_canopy_stall",
                    1.22,
                    0.04 * fx_f,
                );
                b.place_decor(2.4 * fx_f, -2.0 * fy_f, "fish_rack_yard", 1.26, 0.08 * fx_f);
                b.place_decor(-2.4 * fx_f, 2.2 * fy_f, "barrels_crates", 0.92, -0.10 * fx_f);
            }
            &["coast_net_house", "coast_stilt_hut", "coast_blue_tile", "coast_fish_shed", "house_wood_a"]
        }
        "woodland" => {
            for wfy in -13..=13 {
                for wfx in -13..=13 {
                    let wfd = (f64::from(wfx) / 6.6).hypot(f64::from(wfy) / 6.2)
                        + (smooth_noise(f64::from(cx + wfx), f64::from(cy + wfy), 4.2, town.cell_id + 5)
                            - 0.5)
                            * 0.34;
                    if wfd > 1.0 && wfx.abs() > 2 && wfy.abs() > 2 && hash2(cx + wfx, cy + wfy, town.cell_id + 31) < 0.74 {
                        b.set_g(cx + wfx, cy + wfy, G_FOREST);
                    }
                }
            }
            b.carve_path(
                &[[-6 * flip_x, -2 * flip_y], [-2 * flip_x, 0], [0, 0], [3 * flip_x, flip_y], [6 * flip_x, -flip_y]],
                OV_ROAD_DIRT,
                None,
            );
            b.carve_path(&[[0, -5 * flip_y], [0, 0], [flip_x, 5 * flip_y]], OV_ROAD_DIRT, None);
            b.place_decor(2.4 * fx_f, -2.5 * fy_f, "campfire_wagon_yard", 1.40, 0.06 * fx_f);
            b.place_decor(3.7 * fx_f, -2.7 * fy_f, "barrels_crates", 0.90, 0.12 * fx_f);
            &["pine_log_cabin", "pine_lodge_long", "pine_charcoal_hut", "pine_horse_stable", "house_wood_b"]
        }
        "keep" => {
            let kr = keep_r;
            let kc = if kr == 5 { 2 } else { 3 };
            let k_in = kr - 1;
            let k_man = if kr == 5 { 6 } else { 8 };
            for kdy in -k_in..=k_in {
                for kdx in -k_in..=k_in {
                    if kdx.abs() + kdy.abs() <= k_man {
                        b.set_g(cx + kdx, cy + kdy, G_COBBLE);
                    }
                }
            }
            b.carve_path(
                &[[-kr, -kc], [-kc, -kr], [kc, -kr], [kr, -kc], [kr, kc], [kc, kr], [-kc, kr], [-kr, kc], [-kr, -kc]],
                OV_WALL,
                None,
            );
            b.set_rec(cx, cy + kr, Some(G_COBBLE), OV_ROAD_STONE, OV_WALL, None, None, None);
            b.carve_path(&[[0, kr + 1], [0, 0], [-(kr - 3) * flip_x, -1], [(kr - 3) * flip_x, -1]], OV_ROAD_STONE, None);
            for kpy in -1i32..=1 {
                for kpx in -1i32..=1 {
                    if kpx.abs() + kpy.abs() <= 1 {
                        b.set_g_ov(cx + kpx, cy + kpy, G_COBBLE, OV_ROAD_STONE);
                    }
                }
            }
            if has_workshop {
                let ws_label = format!("{t_name}百工農具集坊");
                b.place_shop(Some("workshop"), -2 * flip_x, -2, DOOR_S, BLD_ROOF_RED, &ws_label, Some("keep_stone_hall"));
            }
            let krf = f64::from(kr);
            b.place_decor((krf - 2.3) * fx_f, -(krf - 2.3), "north_watch_tower", 1.38, 0.0);
            b.place_decor(-(krf - 2.4) * fx_f, krf - 2.5, "well_stone", 0.90, 0.0);
            b.place_decor((krf - 2.4) * fx_f, krf - 2.5, "barrels_crates", 0.88, -0.10 * fx_f);
            &["keep_barracks", "north_basalt_croft", "keep_stone_hall", "house_slate_b"]
        }
        "market" => {
            b.carve_path(
                &[[-7 * flip_x, 2 * flip_y], [-3 * flip_x, 0], [0, 0], [4 * flip_x, -flip_y], [7 * flip_x, -3 * flip_y]],
                OV_ROAD_DIRT,
                None,
            );
            b.carve_path(&[[0, 0], [flip_x, 3 * flip_y], [3 * flip_x, 6 * flip_y]], OV_ROAD_DIRT, None);
            b.carve_path(&[[0, 0], [-flip_x, -4 * flip_y], [-3 * flip_x, -6 * flip_y]], OV_ROAD_DIRT, None);
            for mpy in -1i32..=1 {
                for mpx in -1i32..=1 {
                    if mpx.abs() + mpy.abs() <= 1 {
                        b.set_g_ov(cx + mpx, cy + mpy, G_GRASS, OV_ROAD_DIRT);
                    }
                }
            }
            if has_workshop {
                let ws_label = format!("{t_name}百工農具集坊");
                b.place_shop(
                    Some("workshop"),
                    -2 * flip_x,
                    -2 * flip_y,
                    if flip_y > 0 { DOOR_S } else { DOOR_N },
                    BLD_ROOF_RED,
                    &ws_label,
                    Some("market_hall"),
                );
            }
            b.place_decor(2.2 * fx_f, -2.0 * fy_f, "strait_canopy_stall", 1.32, 0.05);
            if is_forest_site {
                b.place_decor(-2.0 * fx_f, 1.9 * fy_f, "well_stone", 0.96, 0.0);
                b.place_decor(3.5 * fx_f, -2.5 * fy_f, "barrels_crates", 0.90, -0.08 * fx_f);
                &["pine_log_cabin", "house_wood_a", "house_wood_b", "farm_thatch_a", "farm_timber_barn"]
            } else {
                b.place_decor(-2.2 * fx_f, 2.0 * fy_f, "well_plaza_fountain", 1.06, 0.0);
                &["farm_thatch_a", "farm_thatch_b", "wgh_villa_warm", "house_terra_a", "house_wood_a"]
            }
        }
        _ => {
            b.carve_path(
                &[[-6 * flip_x, flip_y], [-2 * flip_x, 0], [flip_x, -flip_y], [6 * flip_x, -2 * flip_y]],
                OV_ROAD_DIRT,
                None,
            );
            b.carve_path(&[[0, 0], [0, 5 * flip_y]], OV_ROAD_DIRT, None);
            for fpy in -1i32..=1 {
                for fpx in -1i32..=1 {
                    if fpx.abs() + fpy.abs() <= 1 {
                        b.set_g_ov(cx + fpx, cy + fpy, G_GRASS, OV_ROAD_DIRT);
                    }
                }
            }
            let p_base_x = if flip_x > 0 { 4 } else { -9 };
            let p_base_y = if flip_y > 0 { 1 } else { -5 };
            for pfy in 0..5 {
                for pfx in 0..6 {
                    let ptx = cx + p_base_x + pfx;
                    let pty = cy + p_base_y + pfy;
                    if b.tmap
                        .get(ptx, pty)
                        .is_some_and(|pex| (pex.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL)) != 0)
                    {
                        continue;
                    }
                    let p_border = pfx == 0 || pfy == 0 || pfx == 5 || pfy == 4;
                    let p_gate = (if flip_x > 0 { pfx == 0 } else { pfx == 5 }) && pfy == 2;
                    if p_border {
                        b.set_g_ov(ptx, pty, G_GRASS, if p_gate { 0 } else { OV_FENCE });
                    } else {
                        b.set_g(ptx, pty, G_FARMLAND);
                    }
                }
            }
            b.place_decor(2.4 * fx_f, -3.2 * fy_f, "farm_windmill_silo", 1.55, 0.20 * fx_f);
            &["farm_thatch_a", "farm_thatch_b", "farm_timber_barn", "house_wood_a"]
        }
    };

    let placed_in_core = b.place_houses(-7, 7, -7, 7, max_h, pool, None, |_, dx, dy| {
        if rural_kind == "keep" {
            let safe_r = keep_r - 2;
            let safe_man = if keep_r == 5 { 5 } else { 6 };
            return dx.abs() <= safe_r
                && dy.abs() <= safe_r
                && (dx.abs() + dy.abs()) <= safe_man
                && !(dx.abs() <= 1 && dy.abs() <= 1);
        }
        let max_rad = if max_h >= 8 { 7.4 } else { 6.4 };
        let h = f64::from(dx).hypot(f64::from(dy));
        (2.0..=max_rad).contains(&h)
    }, false);

    if rural_kind == "keep" && placed_in_core < max_h {
        let remain_keep = max_h - placed_in_core;
        for oy in (keep_r + 1)..=(keep_r + 8) {
            for ox in -6..=6 {
                if b.tmap.get(cx + ox, cy + oy).is_none() {
                    b.set_g(cx + ox, cy + oy, G_GRASS);
                }
            }
        }
        b.carve_path(&[[0, keep_r + 1], [0, keep_r + 7]], OV_ROAD_DIRT, Some(G_GRASS));
        b.carve_path(&[[-5, keep_r + 3], [5, keep_r + 3]], OV_ROAD_DIRT, Some(G_GRASS));
        b.carve_path(&[[-4, keep_r + 6], [4, keep_r + 6]], OV_ROAD_DIRT, Some(G_GRASS));
        const KEEP_OUTER_POOL: &[&str] = &["farm_thatch_a", "farm_thatch_b", "house_wood_a", "rural_stone_barn", "north_basalt_croft"];
        b.place_houses(-5, 5, keep_r + 2, keep_r + 7, remain_keep, KEEP_OUTER_POOL, None, |_, dx, dy| {
            dy >= keep_r + 2 && dy <= keep_r + 7 && dx.abs() <= 5
        }, false);
    } else if placed_in_core < max_h {
        let remain_rural = max_h - placed_in_core;
        b.carve_path(&[[-7, 0], [7, 0]], OV_ROAD_DIRT, Some(base_g));
        b.carve_path(&[[0, -7], [0, 7]], OV_ROAD_DIRT, Some(base_g));
        b.place_houses(-8, 8, -8, 8, remain_rural, pool, None, |ctx, dx, dy| {
            let r_cls = ctx.lut.sample_terrain_at_tile(ctx.cx + dx, ctx.cy + dy).cls;
            let h = f64::from(dx).hypot(f64::from(dy));
            r_cls != LUT_SHALLOW_SEA && r_cls != LUT_DEEP_SEA && (2.0..=8.2).contains(&h)
        }, false);
    }

    let extra_r = if rural_kind == "woodland" || rural_kind == "keep" { 16 } else { 12 };
    let is_forest_town = is_forest_site && rural_kind != "keep" && rural_kind != "wharf";
    b.finalize(extra_r, is_forest_town)
}

#[cfg(test)]
mod tests {
    use super::super::town_5m_world::{BLD_NONE, OV_WALL, compiled_town_5m_world};

    #[test]
    fn compiles_all_34_town_5m_blueprints_with_valid_houses_and_walls() {
        let world = compiled_town_5m_world();
        assert_eq!(world.blueprints.len(), 34, "must compile all 34 settlements");
        assert_eq!(world.version_hash.len(), 64);

        let wgh_idx = *world
            .blueprint_by_slug
            .get("white_gull_harbor")
            .expect("white_gull_harbor blueprint");
        let wgh = &world.blueprints[wgh_idx];
        // 白鷗港 135 內城民宅 + 42 城外民宅 = 177 棟獨立民宅，外加 13 處永久店鋪門牌
        assert_eq!(wgh.houses.len(), 177, "WGH must have 135 inner + 42 outer houses");
        assert_eq!(wgh.permanent_doors.entries.len(), 13);
        // 驗證城牆阻擋查詢 (cx - 14, cy - 10) 為實牆、中央廣場 (cx, cy) 可通行
        assert!(world.is_blocked_by_town_building_or_wall(wgh.cx - 14, wgh.cy - 10));
        assert!(!world.is_blocked_by_town_building_or_wall(wgh.cx, wgh.cy));

        let wall_tiles: usize = wgh
            .tiles
            .entries
            .iter()
            .filter(|(_, t)| (t.ov & OV_WALL) != 0)
            .count();
        assert!(wall_tiles > 80, "WGH must have continuous stone city walls");

        let total_tiles: usize = world.blueprints.iter().map(|bp| bp.tiles.entries.len()).sum();
        let total_houses: usize = world.blueprints.iter().map(|bp| bp.houses.len()).sum();
        assert_eq!(total_tiles, 14_912, "34-town canonical 5m tile count must stay locked");
        assert_eq!(total_houses, 711, "34-town residential house count must stay locked at 711");
        assert!(
            world.version_hash.starts_with("93088cd75fe771c1"),
            "34-town canonical blueprint hash drifted: {}",
            world.version_hash
        );
        for bp in &world.blueprints {
            assert!(!bp.tiles.entries.is_empty(), "town {} has empty tiles", bp.slug);
            for h in &bp.houses {
                let t = bp.tiles.get(h.tx, h.ty).expect("house tile exists");
                assert_ne!(t.bld, BLD_NONE);
            }
        }
    }
}
