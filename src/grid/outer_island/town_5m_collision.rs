//! 銀鷗島 5m×5m 伺服器權威碰撞、尋路與移動意圖裁決核心（單一真理來源）：
//! - 統一計算全島 5m 地表（海岸平滑 LUT、河流、山道與木橋、34 聚落藍圖建築／牆垣／柵欄／碼頭）、
//!   聚落與遺跡裝飾量體（燈塔、鐘樓、倉庫、水井、貨箱、廢墟）、世界石碑道具與林木／山岩圓形碰撞；
//! - 取代前端本地 `canStandAt`／`planLocalWalkPath` 物理權威：所有玩家點擊移動意圖（`intent_5m`）、
//!   節拍推進（`step_5m`）、方向鍵移動（`vel_5m`）與停步（`stop_5m`）一律在 Rust 伺服器端裁決與積分。



use super::town_5m_world::{
    BLD_NONE, CompiledTown5mWorld, DOOR_NONE, G_CLIFF, G_COBBLE, G_FOREST, G_GRASS, G_MOUNTAIN,
    G_SAND, G_SEA, G_SHALLOW, LUT_RIVER, OV_BRIDGE, OV_FENCE, OV_PIER, OV_RIVER, OV_ROAD_DIRT,
    OV_ROAD_STONE, OV_WALL, PROP_BUCKET_SIZE, SpecialSite5m, SpecialSiteKind5m, Town5mBlueprint,
    Town5mDecor, hash2, smooth_noise,
};

pub const TILE_M: f64 = 5.0;
pub const PERSON_DIAM_M: f64 = 1.0;
pub const PERSON_RADIUS_TILES: f64 = (PERSON_DIAM_M * 0.5) / TILE_M; // 0.10 tiles
const TREE_COLLIDE_M: [f64; 4] = [0.38, 0.36, 0.34, 0.0];
const BOULDER_COLLIDE_M: [f64; 4] = [0.72, 0.78, 0.56, 0.70];

#[derive(Debug, Clone, Copy)]
pub struct SampledTile5m {
    pub g: u8,
    pub ov: u8,
    pub bld: u8,
    pub door: u8,
}

#[derive(Debug, Clone, Copy)]
enum DecorHull {
    Circle(f64),
    Box { hx: f64, hy: f64 },
}

#[inline]
fn dist_seg_sq(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return (px - ax) * (px - ax) + (py - ay) * (py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0);
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    (px - cx) * (px - cx) + (py - cy) * (py - cy)
}

#[inline]
fn decor_hull_rule(key: &str) -> Option<DecorHull> {
    match key {
        "wgh_lm_lighthouse" | "wgh_lm_south_beacon" => Some(DecorHull::Circle(0.50)),
        "lighthouse_tower" => Some(DecorHull::Circle(0.80)),
        "north_watch_tower" => Some(DecorHull::Circle(0.62)),
        "wgh_lm_clocktower" => Some(DecorHull::Circle(0.46)),
        "wgh_lm_harbor_warehouse" => Some(DecorHull::Box { hx: 1.02, hy: 0.48 }),
        "well_plaza_fountain" | "campfire_ring" => Some(DecorHull::Circle(0.36)),
        "well_stone" => Some(DecorHull::Circle(0.34)),
        "barrels_crates" => Some(DecorHull::Circle(0.32)),
        "harbor_crane_crates" => Some(DecorHull::Circle(0.44)),
        "boat_drydock" => Some(DecorHull::Circle(0.48)),
        "farm_windmill_silo" => Some(DecorHull::Circle(0.56)),
        "market_tea_pavilion" => Some(DecorHull::Circle(0.52)),
        "strait_canopy_stall" => Some(DecorHull::Circle(0.46)),
        "fish_rack_yard" => Some(DecorHull::Circle(0.42)),
        "campfire_wagon_yard" | "pine_charcoal_hut" => Some(DecorHull::Circle(0.54)),
        "ruin_house" => Some(DecorHull::Circle(0.60)),
        _ => None,
    }
}

#[inline]
fn hits_decor_hull(wx: f64, wy: f64, key: &str, dtx: f64, dty: f64, pad_r: f64) -> bool {
    match decor_hull_rule(key) {
        Some(DecorHull::Box { hx, hy }) => (wx - dtx).abs() < hx + pad_r && (wy - dty).abs() < hy + pad_r,
        Some(DecorHull::Circle(r)) => (wx - dtx).hypot(wy - dty) < r + pad_r,
        None => false,
    }
}

fn special_site_decor_items(site: SpecialSite5m) -> [(&'static str, f64, f64); 6] {
    match site.kind {
        SpecialSiteKind5m::CoalPit => [
            ("harbor_crane_crates", site.tx + 1.5, site.ty - 0.9),
            ("ruin_house", site.tx - 2.8, site.ty - 2.0),
            ("pine_charcoal_hut", site.tx + 2.8, site.ty - 1.9),
            ("ruin_house", site.tx - 2.3, site.ty + 2.4),
            ("ruin_house", site.tx + 2.6, site.ty + 2.2),
            ("", 0.0, 0.0),
        ],
        SpecialSiteKind5m::Ruin => [
            ("well_stone", site.tx + 0.15, site.ty - 0.10),
            ("barrels_crates", site.tx + 1.35, site.ty + 0.65),
            ("ruin_house", site.tx - 2.6, site.ty - 2.0),
            ("ruin_house", site.tx + 2.5, site.ty - 1.7),
            ("ruin_house", site.tx - 2.2, site.ty + 2.3),
            ("ruin_house", site.tx + 2.7, site.ty + 2.1),
        ],
    }
}

/// 精準計算單一 5m 格之權威地貌、疊層（河道／木橋／碼頭／牆垣／道路）與建築量體。
pub fn sample_5m_tile(world: &CompiledTown5mWorld, tx: i32, ty: i32) -> SampledTile5m {
    if tx < 0 || ty < 0 || tx >= world.world_tiles || ty >= world.world_tiles {
        return SampledTile5m {
            g: G_SEA,
            ov: 0,
            bld: BLD_NONE,
            door: DOOR_NONE,
        };
    }

    let lut_view = world.lut_view();
    let lut = lut_view.sample_terrain_at_tile(tx, ty);
    let bw = lut_view.sample_lut_biome_weights(tx, ty);
    let ftx = f64::from(tx);
    let fty = f64::from(ty);
    let coast_wave = (smooth_noise(ftx, fty, 42.0, 173) - 0.5) * 0.22
        + (smooth_noise(ftx, fty, 15.0, 211) - 0.5) * 0.08;

    let mut g: u8;
    let mut ov: u8 = 0;
    let mut bld: u8 = BLD_NONE;
    let mut door: u8 = DOOR_NONE;

    if bw.water_w + coast_wave > 0.50 {
        g = if bw.deep_sea_w + coast_wave * 0.55 > 0.48 {
            G_SEA
        } else {
            G_SHALLOW
        };
    } else if lut.cls == LUT_RIVER {
        g = G_GRASS;
        ov |= OV_RIVER;
    } else {
        let m_noise = (smooth_noise(ftx, fty, 11.0, 71) - 0.5) * 0.44
            + (smooth_noise(ftx, fty, 4.8, 72) - 0.5) * 0.22;
        let f_noise = smooth_noise(ftx, fty, 11.0, 83) * 0.44
            + smooth_noise(ftx, fty, 4.8, 91) * 0.28;
        let rock_score = bw.mtn_w + m_noise;
        let forest_score = bw.forest_w * 0.68 + f_noise;
        let land_frac = (1.0 - bw.water_w).max(0.25);
        let sand_score = (bw.sand_w / land_frac) + coast_wave * 0.55;
        if rock_score > 0.54 {
            g = G_MOUNTAIN;
        } else if rock_score > 0.40 {
            g = G_CLIFF;
        } else if sand_score > 0.48 {
            g = G_SAND;
        } else if forest_score > 0.55 {
            g = G_FOREST;
        } else {
            g = G_GRASS;
        }
    }

    let cx = ftx + 0.5;
    let cy = fty + 0.5;
    let rbx = tx.div_euclid(128);
    let rby = ty.div_euclid(128);

    if g != G_SEA && g != G_SHALLOW {
        'river_loop: for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if let Some(segs) = world.river_buckets.get(&(rbx + dx, rby + dy)) {
                    for rv in segs {
                        let r_dist_sq = dist_seg_sq(cx, cy, rv.ax, rv.ay, rv.bx, rv.by);
                        if r_dist_sq <= rv.width_tiles * rv.width_tiles {
                            ov |= OV_RIVER;
                            if g == G_FOREST || g == G_CLIFF || g == G_MOUNTAIN {
                                g = G_GRASS;
                            }
                            break 'river_loop;
                        } else if g == G_SAND {
                            let bank_r =
                                rv.width_tiles + 2.2 + (smooth_noise(ftx, fty, 6.5, 513) - 0.5) * 2.6;
                            if r_dist_sq <= bank_r * bank_r {
                                g = G_GRASS;
                            }
                        }
                    }
                }
            }
        }
    }

    if g == G_CLIFF || g == G_MOUNTAIN {
        let pbx = tx.div_euclid(PROP_BUCKET_SIZE);
        let pby = ty.div_euclid(PROP_BUCKET_SIZE);
        let clear_r_sq = 8.5 + smooth_noise(ftx, fty, 4.2, 811) * 3.2;
        'prop_clear: for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if let Some(arr) = world.prop_buckets.get(&(pbx + dx, pby + dy)) {
                    for cp in arr {
                        let pdx = cx - cp.tx;
                        let pdy = cy - cp.ty;
                        if pdx * pdx + pdy * pdy <= clear_r_sq {
                            g = G_GRASS;
                            break 'prop_clear;
                        }
                    }
                }
            }
        }
    }

    if g != G_SEA && g != G_SHALLOW {
        let mtn_clear_sq = 4.0 + smooth_noise(ftx, fty, 4.2, 811) * 2.2;
        'pass_loop: for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if let Some(segs) = world.pass_buckets.get(&(rbx + dx, rby + dy)) {
                    for pseg in segs {
                        let p_sq = dist_seg_sq(cx, cy, pseg.ax, pseg.ay, pseg.bx, pseg.by);
                        if (ov & OV_RIVER) != 0 && p_sq <= 1.25 {
                            ov |= OV_BRIDGE;
                            break 'pass_loop;
                        }
                        if (g == G_MOUNTAIN || g == G_CLIFF) && p_sq <= mtn_clear_sq {
                            g = G_GRASS;
                            break 'pass_loop;
                        }
                    }
                }
            }
        }
    }

    if let Some(rec) = world.town_tile_at(tx, ty) {
        if let Some(rg) = rec.g {
            if rg == G_FOREST && (ov & (OV_ROAD_DIRT | OV_ROAD_STONE | OV_RIVER)) != 0 {
                g = G_GRASS;
            } else {
                g = rg;
            }
            if (rec.ov & OV_RIVER) == 0 {
                ov &= !(OV_RIVER | OV_BRIDGE);
            }
        } else if g == G_FOREST || g == G_CLIFF {
            g = G_GRASS;
        }
        if rec.ov != 0 {
            ov = (ov & !OV_ROAD_DIRT) | rec.ov;
        }
        if rec.bld != BLD_NONE {
            bld = rec.bld;
            door = rec.door;
        }
    }

    SampledTile5m { g, ov, bld, door }
}

/// 判斷精確 5m 浮點點是否落入水體、建築量體、城牆或圍欄阻擋區。
#[inline]
pub fn is_solid_at_5m(world: &CompiledTown5mWorld, wx: f64, wy: f64) -> bool {
    let tx = wx.floor() as i32;
    let ty = wy.floor() as i32;
    let t = sample_5m_tile(world, tx, ty);
    if (t.ov & (OV_BRIDGE | OV_PIER)) != 0 {
        return false;
    }
    if t.g == G_SEA || t.g == G_SHALLOW || (t.ov & OV_RIVER) != 0 {
        return true;
    }
    if t.bld != BLD_NONE {
        return true;
    }
    if (t.ov & OV_WALL) != 0 {
        let fx = wx - f64::from(tx);
        let fy = wy - f64::from(ty);
        return fx > 0.25 && fx < 0.75 && fy > 0.25 && fy < 0.75;
    }
    if (t.ov & OV_FENCE) != 0 {
        let fx = wx - f64::from(tx);
        let fy = wy - f64::from(ty);
        return fx > 0.34 && fx < 0.66 && fy > 0.34 && fy < 0.66;
    }
    false
}

fn nearby_town_blueprints<'a>(
    world: &'a CompiledTown5mWorld,
    tx: i32,
    ty: i32,
    out: &mut Vec<&'a Town5mBlueprint>,
) {
    out.clear();
    let bx = tx.div_euclid(1024);
    let by = ty.div_euclid(1024);
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            if let Some(indices) = world.town_spatial.get(&(bx + dx, by + dy)) {
                for &idx in indices {
                    out.push(&world.blueprints[idx]);
                }
            }
        }
    }
}

/// 判斷是否撞及聚落大型地標裝飾量體（燈塔／鐘樓／倉庫／水井／起重機／廢墟屋舍）。
pub fn is_blocked_by_decor_5m(world: &CompiledTown5mWorld, wx: f64, wy: f64, pad_r: f64) -> bool {
    let tx = wx.floor() as i32;
    let ty = wy.floor() as i32;
    let bx = tx.div_euclid(1024);
    let by = ty.div_euclid(1024);
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            if let Some(indices) = world.town_spatial.get(&(bx + dx, by + dy)) {
                for &idx in indices {
                    let bp = &world.blueprints[idx];
                    if wx < f64::from(bp.min_tx) - 4.0
                        || wx > f64::from(bp.max_tx) + 4.0
                        || wy < f64::from(bp.min_ty) - 4.0
                        || wy > f64::from(bp.max_ty) + 4.0
                    {
                        continue;
                    }
                    for dp in &bp.decor_props {
                        if hits_decor_hull(wx, wy, &dp.key, dp.tx, dp.ty, pad_r) {
                            return true;
                        }
                    }
                }
            }
        }
    }

    for &site in &world.special_sites {
        if (wx - site.tx).abs() > 6.0 || (wy - site.ty).abs() > 6.0 {
            continue;
        }
        for (key, dtx, dty) in special_site_decor_items(site) {
            if !key.is_empty() && hits_decor_hull(wx, wy, key, dtx, dty, pad_r) {
                return true;
            }
        }
    }
    false
}

fn is_blocked_by_props_5m(world: &CompiledTown5mWorld, wx: f64, wy: f64) -> bool {
    let min_bx = ((wx - 2.0) / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
    let max_bx = ((wx + 2.0) / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
    let min_by = ((wy - 2.0) / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
    let max_by = ((wy + 2.0) / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
    for by in min_by..=max_by {
        for bx in min_bx..=max_bx {
            if let Some(arr) = world.prop_buckets.get(&(bx, by)) {
                for p in arr {
                    if p.collide_m <= 0.0 {
                        continue;
                    }
                    let min_dist = (p.collide_m + PERSON_DIAM_M * 0.5) / TILE_M;
                    if (wx - p.tx).hypot(wy - p.ty) < min_dist {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn is_blocked_by_local_trees_5m(world: &CompiledTown5mWorld, wx: f64, wy: f64) -> bool {
    let min_tx = (wx - 1.2).floor() as i32;
    let max_tx = (wx + 1.2).floor() as i32;
    let min_ty = (wy - 1.2).floor() as i32;
    let max_ty = (wy + 1.2).floor() as i32;
    let mut near_bps = Vec::new();
    nearby_town_blueprints(world, wx.floor() as i32, wy.floor() as i32, &mut near_bps);

    for tty in min_ty..=max_ty {
        for ttx in min_tx..=max_tx {
            let t = sample_5m_tile(world, ttx, tty);
            if t.bld != BLD_NONE
                || (t.ov
                    & (OV_RIVER | OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_PIER | OV_BRIDGE | OV_FENCE))
                    != 0
            {
                continue;
            }
            let is_forest = t.g == G_FOREST;
            let mut is_edge_scatter = false;
            let mut active_bps: Vec<&Town5mBlueprint> = Vec::new();
            for &bp in &near_bps {
                if ttx >= bp.min_tx && ttx <= bp.max_tx && tty >= bp.min_ty && tty <= bp.max_ty {
                    active_bps.push(bp);
                }
            }
            if !is_forest && t.g == G_GRASS {
                let adj_f = sample_5m_tile(world, ttx - 1, tty).g == G_FOREST
                    || sample_5m_tile(world, ttx + 1, tty).g == G_FOREST
                    || sample_5m_tile(world, ttx, tty - 1).g == G_FOREST
                    || sample_5m_tile(world, ttx, tty + 1).g == G_FOREST;
                if active_bps.is_empty() {
                    if adj_f && hash2(ttx, tty, 829) < 0.24 {
                        is_edge_scatter = true;
                    }
                } else {
                    let mut in_forest_town = false;
                    let mut clear_from_center = true;
                    for &bp in &active_bps {
                        if bp.is_forest_town {
                            in_forest_town = true;
                            if f64::from(ttx - bp.cx).hypot(f64::from(tty - bp.cy)) < 2.4 {
                                clear_from_center = false;
                            }
                        }
                    }
                    if adj_f && hash2(ttx, tty, 829) < 0.24 {
                        is_edge_scatter = true;
                    } else if in_forest_town && clear_from_center && hash2(ttx, tty, 887) < 0.14 {
                        is_edge_scatter = true;
                    }
                    if is_edge_scatter {
                        let mut blocked_yard = false;
                        'yard_check: for ny in -1i32..=1 {
                            for nx in -1i32..=1 {
                                if nx == 0 && ny == 0 {
                                    continue;
                                }
                                let nt = sample_5m_tile(world, ttx + nx, tty + ny);
                                if nt.bld != BLD_NONE
                                    || ((nx == 0 || ny == 0)
                                        && (nt.ov
                                            & (OV_ROAD_DIRT
                                                | OV_ROAD_STONE
                                                | OV_WALL
                                                | OV_FENCE
                                                | OV_RIVER
                                                | OV_PIER))
                                            != 0)
                                {
                                    blocked_yard = true;
                                    break 'yard_check;
                                }
                            }
                        }
                        if !blocked_yard {
                            'decor_yard: for &bp in &active_bps {
                                for dp in &bp.decor_props {
                                    if (f64::from(ttx) + 0.5 - dp.tx)
                                        .hypot(f64::from(tty) + 0.5 - dp.ty)
                                        < 2.15
                                    {
                                        blocked_yard = true;
                                        break 'decor_yard;
                                    }
                                }
                            }
                        }
                        if blocked_yard {
                            is_edge_scatter = false;
                        }
                    }
                }
            } else if !is_forest && (t.g == G_SAND || t.g == G_COBBLE) && !active_bps.is_empty() {
                for &bp in &active_bps {
                    if bp.slug == "white_gull_harbor" {
                        let wdx = ttx - bp.cx;
                        let wdy = tty - bp.cy;
                        if (-12..=8).contains(&wdx)
                            && (-13..=14).contains(&wdy)
                            && (wdx.abs() > 2 || wdy.abs() > 2)
                            && hash2(ttx, tty, 913) < 0.10
                        {
                            is_edge_scatter = true;
                        }
                    }
                }
            }
            if !is_forest && !is_edge_scatter {
                continue;
            }

            let nf = sample_5m_tile(world, ttx, tty - 1).g == G_FOREST;
            let sf = sample_5m_tile(world, ttx, tty + 1).g == G_FOREST;
            let wf = sample_5m_tile(world, ttx - 1, tty).g == G_FOREST;
            let ef = sample_5m_tile(world, ttx + 1, tty).g == G_FOREST;
            let is_iso = is_edge_scatter || (!nf && !sf && !wf && !ef);
            let count: i32 = if is_iso {
                1
            } else if nf && sf && wf && ef {
                2
            } else {
                1
            };
            for ci in 0..count {
                let jx = if is_iso {
                    (hash2(ttx, tty, 701) - 0.5) * if is_edge_scatter { 0.45 } else { 0.12 }
                } else {
                    (hash2(ttx * 3 + ci, tty * 5 + 1, 701) - 0.5) * 0.52
                };
                let jy = if is_iso {
                    (hash2(ttx, tty, 709) - 0.5) * if is_edge_scatter { 0.45 } else { 0.12 }
                } else {
                    (hash2(ttx * 5 + 2, tty * 3 + ci, 709) - 0.5) * 0.52
                };
                let ptx = f64::from(ttx) + 0.5 + jx;
                let pty = f64::from(tty) + 0.5 + jy;
                if world
                    .special_sites
                    .iter()
                    .any(|s| (ptx - s.tx).powi(2) + (pty - s.ty).powi(2) < 23.04)
                {
                    continue;
                }
                let h_kind = hash2(ttx * 5 + ci * 13, tty * 7 + 3, 733);
                let sp_idx = if is_iso {
                    if h_kind < 0.52 {
                        0
                    } else if h_kind < 0.85 {
                        2
                    } else {
                        1
                    }
                } else if h_kind < 0.34 {
                    0
                } else if h_kind < 0.60 {
                    1
                } else if h_kind < 0.82 {
                    2
                } else {
                    3
                };
                let collide_m = TREE_COLLIDE_M[sp_idx];
                if collide_m <= 0.0 {
                    continue;
                }
                let min_trunk = (collide_m + PERSON_DIAM_M * 0.5) / TILE_M;
                if (wx - ptx).hypot(wy - pty) < min_trunk {
                    return true;
                }
            }
        }
    }
    false
}

fn is_blocked_by_local_rocks_5m(world: &CompiledTown5mWorld, wx: f64, wy: f64) -> bool {
    let center_t = sample_5m_tile(world, wx.floor() as i32, wy.floor() as i32);
    if center_t.g != G_MOUNTAIN && center_t.g != G_CLIFF && center_t.g != G_GRASS {
        return false;
    }
    let min_tx = (wx - 3.6).floor() as i32;
    let max_tx = (wx + 3.6).floor() as i32;
    let min_ty = (wy - 3.6).floor() as i32;
    let max_ty = (wy + 3.6).floor() as i32;
    let lut_view = world.lut_view();
    let rbx = (wx.floor() as i32).div_euclid(128);
    let rby = (wy.floor() as i32).div_euclid(128);

    for rty in min_ty..=max_ty {
        for rtx in min_tx..=max_tx {
            let t = sample_5m_tile(world, rtx, rty);
            if t.bld != BLD_NONE
                || (t.ov & (OV_RIVER | OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_PIER | OV_BRIDGE))
                    != 0
            {
                continue;
            }
            if t.g == G_MOUNTAIN || t.g == G_CLIFF {
                let adj_grass = {
                    let g_l = sample_5m_tile(world, rtx - 1, rty).g;
                    let g_r = sample_5m_tile(world, rtx + 1, rty).g;
                    let g_u = sample_5m_tile(world, rtx, rty - 1).g;
                    let g_d = sample_5m_tile(world, rtx, rty + 1).g;
                    (g_l != G_MOUNTAIN && g_l != G_CLIFF)
                        || (g_r != G_MOUNTAIN && g_r != G_CLIFF)
                        || (g_u != G_MOUNTAIN && g_u != G_CLIFF)
                        || (g_d != G_MOUNTAIN && g_d != G_CLIFF)
                };
                let mut min_rd_sq = 9999.0_f64;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if let Some(segs) = world.pass_buckets.get(&(rbx + dx, rby + dy)) {
                            for pseg in segs {
                                let ds = dist_seg_sq(
                                    f64::from(rtx) + 0.5,
                                    f64::from(rty) + 0.5,
                                    pseg.ax,
                                    pseg.ay,
                                    pseg.bx,
                                    pseg.by,
                                );
                                if ds < min_rd_sq {
                                    min_rd_sq = ds;
                                }
                            }
                        }
                    }
                }
                let loc_elev = lut_view.sample_lut_elev(f64::from(rtx) + 0.5, f64::from(rty) + 0.5);
                let mod_x5 = rtx.rem_euclid(5);
                let mod_y5 = rty.rem_euclid(5);
                let is_macro_peak = !adj_grass
                    && min_rd_sq >= 28.0
                    && ((mod_x5 == 0 && mod_y5 == 0)
                        || (mod_x5 == 2 && mod_y5 == 3 && hash2(rtx, rty, 953) < 0.72));
                if is_macro_peak {
                    let p3x = f64::from(rtx) + 0.5 + (hash2(rtx * 3 + 1, rty * 5 + 2, 911) - 0.5) * 1.8;
                    let p3y = f64::from(rty) + 0.5 + (hash2(rtx * 5 + 3, rty * 3 + 7, 919) - 0.5) * 1.8;
                    let sz3 = 32.0 + loc_elev * 10.0 + hash2(rtx, rty, 977) * 8.0;
                    let collide_m = sz3 * 0.20;
                    let min_rk = (collide_m + PERSON_DIAM_M * 0.5) / TILE_M;
                    if (wx - p3x).hypot(wy - p3y) < min_rk {
                        return true;
                    }
                }
                let mod_x3 = rtx.rem_euclid(3);
                let mod_y3 = rty.rem_euclid(3);
                let is_edge_crag = adj_grass && min_rd_sq >= 4.2 && hash2(rtx, rty, 967) < 0.64;
                let is_inner_crag = !adj_grass
                    && min_rd_sq >= 6.8
                    && ((mod_x3 == 1 && mod_y3 == 1 && hash2(rtx, rty, 961) < 0.68)
                        || (mod_x3 == 0 && mod_y3 == 2 && hash2(rtx, rty, 963) < 0.56));
                if is_edge_crag || is_inner_crag {
                    let p2x = f64::from(rtx) + 0.5 + (hash2(rtx * 5 + 1, rty * 7 + 3, 913) - 0.5) * 0.78;
                    let p2y = f64::from(rty) + 0.5 + (hash2(rtx * 7 + 2, rty * 5 + 9, 921) - 0.5) * 0.78;
                    let sz2 = if is_edge_crag {
                        10.0 + hash2(rtx, rty, 979) * 5.5
                    } else {
                        16.0 + hash2(rtx, rty, 979) * 8.0
                    };
                    let collide_m = sz2 * 0.16;
                    let min_rk = (collide_m + PERSON_DIAM_M * 0.5) / TILE_M;
                    if (wx - p2x).hypot(wy - p2y) < min_rk {
                        return true;
                    }
                }
            } else if t.g == G_GRASS && world.town_tile_at(rtx, rty).is_none() {
                let adj_rock = {
                    let g_l = sample_5m_tile(world, rtx - 1, rty).g;
                    let g_r = sample_5m_tile(world, rtx + 1, rty).g;
                    let g_u = sample_5m_tile(world, rtx, rty - 1).g;
                    let g_d = sample_5m_tile(world, rtx, rty + 1).g;
                    g_l == G_MOUNTAIN
                        || g_l == G_CLIFF
                        || g_r == G_MOUNTAIN
                        || g_r == G_CLIFF
                        || g_u == G_MOUNTAIN
                        || g_u == G_CLIFF
                        || g_d == G_MOUNTAIN
                        || g_d == G_CLIFF
                };
                if adj_rock && hash2(rtx, rty, 941) < 0.44 {
                    let btx = f64::from(rtx) + 0.5 + (hash2(rtx, rty, 929) - 0.5) * 0.62;
                    let bty = f64::from(rty) + 0.5 + (hash2(rtx, rty, 937) - 0.5) * 0.62;
                    let sp_b = ((hash2(rtx * 5, rty * 7, 947) * 4.0).floor() as usize).min(3);
                    let b_sz = 2.5 + hash2(rtx + 3, rty + 9, 991) * 1.8;
                    let collide_m = BOULDER_COLLIDE_M[sp_b] * (b_sz / 3.0);
                    let min_rk = (collide_m + PERSON_DIAM_M * 0.5) / TILE_M;
                    if (wx - btx).hypot(wy - bty) < min_rk {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// 伺服器唯一權威可行走站立裁決：檢查 1m 人形外接四角、地標裝飾、石碑道具、林木樹幹與山峰巨岩。
pub fn can_stand_at_5m(world: &CompiledTown5mWorld, wx: f64, wy: f64) -> bool {
    if !wx.is_finite() || !wy.is_finite() {
        return false;
    }
    let max_w = f64::from(world.world_tiles);
    if wx < 1.0 || wy < 1.0 || wx >= max_w - 1.0 || wy >= max_w - 1.0 {
        return false;
    }
    let r = PERSON_RADIUS_TILES;
    if is_solid_at_5m(world, wx - r, wy - r)
        || is_solid_at_5m(world, wx + r, wy - r)
        || is_solid_at_5m(world, wx - r, wy + r)
        || is_solid_at_5m(world, wx + r, wy + r)
    {
        return false;
    }
    if is_blocked_by_decor_5m(world, wx, wy, r) {
        return false;
    }
    if is_blocked_by_props_5m(world, wx, wy) {
        return false;
    }
    if is_blocked_by_local_trees_5m(world, wx, wy) {
        return false;
    }
    if is_blocked_by_local_rocks_5m(world, wx, wy) {
        return false;
    }
    true
}

/// 尋找距離指定點最近之可站立 5m 座標（搜尋半徑 `max_r` 格）。
pub fn find_nearest_walkable_5m_within(
    world: &CompiledTown5mWorld,
    wx: f64,
    wy: f64,
    max_r: i32,
) -> Option<[f64; 2]> {
    if can_stand_at_5m(world, wx, wy) {
        return Some([wx, wy]);
    }
    let bx = wx.floor() as i32;
    let by = wy.floor() as i32;
    for r in 1..=max_r {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                let cx = f64::from(bx + dx) + 0.5;
                let cy = f64::from(by + dy) + 0.5;
                if can_stand_at_5m(world, cx, cy) {
                    return Some([cx, cy]);
                }
            }
        }
    }
    None
}

pub fn find_nearest_walkable_5m(world: &CompiledTown5mWorld, wx: f64, wy: f64) -> [f64; 2] {
    find_nearest_walkable_5m_within(world, wx, wy, 12).unwrap_or([wx, wy])
}

/// 嚴格檢驗兩點之間直線段是否全程可通行（防止 `pos_5m` 穿牆瞬移）。
pub fn is_segment_walkable_5m(
    world: &CompiledTown5mWorld,
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
) -> bool {
    if !can_stand_at_5m(world, to_x, to_y) {
        return false;
    }
    let dist = (to_x - from_x).hypot(to_y - from_y);
    let steps = (dist / 0.22).ceil().max(1.0) as usize;
    for s in 1..=steps {
        let t = (s as f64) / (steps as f64);
        let x = from_x + (to_x - from_x) * t;
        let y = from_y + (to_y - from_y) * t;
        if !can_stand_at_5m(world, x, y) {
            return false;
        }
    }
    true
}


pub fn terrain_slope_factor_5m(world: &CompiledTown5mWorld, wx: f64, wy: f64) -> f64 {
    let under = sample_5m_tile(world, wx.floor() as i32, wy.floor() as i32);
    let on_paved = (under.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_BRIDGE | OV_PIER)) != 0;
    if !on_paved && under.g == G_MOUNTAIN {
        0.65
    } else if !on_paved && under.g == G_CLIFF {
        0.78
    } else {
        1.0
    }
}

/// 以子步長（`<= 0.12` 格）沿指定方向推進，附帶牆面滑移與單樹／岩石微側避（永不穿牆穿水）。

/// 供 `town_5m_world` 與外部除錯檢視之裝飾碰撞查詢。
pub fn decor_is_solid(dp: &Town5mDecor) -> bool {
    decor_hull_rule(&dp.key).is_some()
}

