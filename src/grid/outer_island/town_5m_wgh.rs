//! 白鷗港 5m×5m 藍圖編譯器與共用 5m 藍圖格修補工具。

use std::collections::{HashMap, HashSet};

use super::town_5m_world::{
    BLD_NONE, BLD_ROOF_RED, BLD_ROOF_SLATE, BLD_TOWER, DOOR_E, DOOR_N, DOOR_S,
    DOOR_W, G_COBBLE, G_FARMLAND, G_GRASS, G_SAND, G_SHALLOW, OV_BRIDGE,
    OV_FENCE, OV_PIER, OV_RIVER, OV_ROAD_DIRT, OV_ROAD_STONE, OV_WALL, OrderedStringMap,
    OrderedTileMap, Town5mBlueprint, Town5mDecor, Town5mDoor, Town5mHouse,
    World5mTownRaw, hash2, smooth_noise,
};

#[derive(Clone, Copy)]
pub(crate) struct TilePatch {
    pub g: Option<u8>,
    pub ov: u8,
    pub clear_ov: u8,
    pub bld: Option<u8>,
    pub door: Option<u8>,
    pub outer: Option<bool>,
}

impl Default for TilePatch {
    fn default() -> Self {
        Self {
            g: None,
            ov: 0,
            clear_ov: 0,
            bld: None,
            door: None,
            outer: None,
        }
    }
}

struct WghShopSpec {
    node_id: &'static str,
    label: &'static str,
    dx: i32,
    dy: i32,
    door: u8,
    bld: u8,
}

const WGH_PERMANENT_SHOPS: &[WghShopSpec] = &[
    WghShopSpec { node_id: "oi:white_gull_harbor:herb_hall", label: "苦艾草藥堂", dx: 1, dy: -4, door: DOOR_W, bld: BLD_ROOF_SLATE },
    WghShopSpec { node_id: "oi:white_gull_harbor:tidewatch_teahouse", label: "望潮茶酒樓", dx: -1, dy: -4, door: DOOR_E, bld: BLD_ROOF_SLATE },
    WghShopSpec { node_id: "oi:white_gull_harbor:bal_forge", label: "巴爾鍛鐵鋪", dx: -1, dy: -9, door: DOOR_E, bld: BLD_ROOF_RED },
    WghShopSpec { node_id: "oi:white_gull_harbor:civic_hall", label: "市政廳與公庫銀號", dx: -4, dy: -1, door: DOOR_S, bld: BLD_ROOF_SLATE },
    WghShopSpec { node_id: "oi:white_gull_harbor:grain_market_hall", label: "白鷗市集糧行", dx: 7, dy: -1, door: DOOR_S, bld: BLD_ROOF_RED },
    WghShopSpec { node_id: "oi:white_gull_harbor:saltwave_shack", label: "鹹浪碼頭酒寮", dx: 11, dy: 2, door: DOOR_W, bld: BLD_ROOF_RED },
    WghShopSpec { node_id: "oi:white_gull_harbor:rusty_anchor_tavern", label: "鏽錨酒館", dx: -1, dy: 8, door: DOOR_E, bld: BLD_ROOF_RED },
    WghShopSpec { node_id: "oi:white_gull_harbor:gale_carriage", label: "疾風驛馬行", dx: 1, dy: 12, door: DOOR_W, bld: BLD_ROOF_SLATE },
    WghShopSpec { node_id: "oi:white_gull_harbor:tally_house", label: "港務記籌寮屋", dx: 9, dy: 10, door: DOOR_E, bld: BLD_ROOF_RED },
    WghShopSpec { node_id: "oi:white_gull_harbor:north_lighthouse", label: "北防波堤燈塔", dx: 14, dy: 0, door: DOOR_W, bld: BLD_TOWER },
    WghShopSpec { node_id: "oi:white_gull_harbor:south_beacon", label: "南棧烽火台", dx: 14, dy: 10, door: DOOR_W, bld: BLD_TOWER },
    WghShopSpec { node_id: "oi:white_gull_harbor:south_gate_inn", label: "南關車馬客棧", dx: 1, dy: 20, door: DOOR_W, bld: BLD_ROOF_RED },
    WghShopSpec { node_id: "oi:white_gull_harbor:shipyard_canteen", label: "船塢熱湯飯寮", dx: 9, dy: 19, door: DOOR_E, bld: BLD_ROOF_RED },
];

struct WghOutdoorLandmark {
    label: &'static str,
    dx: i32,
    dy: i32,
    door: u8,
    bld: u8,
}

const WGH_OUTDOOR_LANDMARKS: &[WghOutdoorLandmark] = &[WghOutdoorLandmark {
    label: "內城要塞軍堡",
    dx: -6,
    dy: -1,
    door: DOOR_S,
    bld: BLD_ROOF_SLATE,
}];

pub(crate) fn key_xy(tx: i32, ty: i32) -> String {
    format!("{tx},{ty}")
}

pub(crate) fn apply_tile_patch(tmap: &mut OrderedTileMap, tx: i32, ty: i32, p: TilePatch) {
    let cur = tmap.upsert(tx, ty);
    if let Some(g) = p.g {
        cur.g = Some(g);
    }
    if p.ov != 0 {
        cur.ov |= p.ov;
    }
    if p.clear_ov != 0 {
        cur.ov &= !p.clear_ov;
    }
    if let Some(bld) = p.bld {
        cur.bld = bld;
    }
    if let Some(door) = p.door {
        cur.door = door;
    }
    if let Some(outer) = p.outer {
        cur.outer = outer;
    }
}

pub(crate) fn is_road_at(tmap: &OrderedTileMap, tx: i32, ty: i32) -> bool {
    tmap.get(tx, ty)
        .is_some_and(|r| (r.ov & (OV_ROAD_STONE | OV_ROAD_DIRT)) != 0)
}

fn decor_with_pad(
    key: &str,
    tx: f64,
    ty: f64,
    size_tiles: f64,
    rot: f64,
    pad_x: f64,
    pad_y: f64,
    no_oval_shadow: bool,
) -> Town5mDecor {
    Town5mDecor {
        key: key.to_string(),
        tx,
        ty,
        size_tiles,
        rot,
        pad_x: Some(pad_x),
        pad_y: Some(pad_y),
        door_tx: None,
        door_ty: None,
        no_oval_shadow: no_oval_shadow.then_some(true),
    }
}

pub(crate) fn decor_with_door(
    key: &str,
    tx: f64,
    ty: f64,
    size_tiles: f64,
    rot: f64,
    door_tx: i32,
    door_ty: i32,
) -> Town5mDecor {
    Town5mDecor {
        key: key.to_string(),
        tx,
        ty,
        size_tiles,
        rot,
        pad_x: None,
        pad_y: None,
        door_tx: Some(door_tx),
        door_ty: Some(door_ty),
        no_oval_shadow: None,
    }
}

/// 1. 白鷗港 — 東岸石牆海港主城＋澤昂河運河雙橋＋南關城外民居與西門麥田。
pub fn build_white_gull_harbor_blueprint(town: &World5mTownRaw) -> Town5mBlueprint {
    let cx = town.tile[0];
    let cy = town.tile[1];
    let mut tmap = OrderedTileMap::default();
    let mut labels = OrderedStringMap::default();
    let mut permanent_doors = OrderedStringMap::default();

    for dy in -15..=16 {
        for dx in -14..=14 {
            apply_tile_patch(&mut tmap, cx + dx, cy + dy, TilePatch { g: Some(G_COBBLE), ..Default::default() });
        }
        apply_tile_patch(&mut tmap, cx + 15, cy + dy, TilePatch { g: Some(G_SHALLOW), ..Default::default() });
        apply_tile_patch(&mut tmap, cx + 16, cy + dy, TilePatch { g: Some(G_SHALLOW), ..Default::default() });
    }

    for rx in -28..=15 {
        if rx < -14 {
            for ry_clr in 2..=9 {
                apply_tile_patch(&mut tmap, cx + rx, cy + ry_clr, TilePatch { g: Some(G_GRASS), ..Default::default() });
            }
            let top_r = if rx >= -20 { 5 } else { 4 };
            let bot_r = if rx >= -24 { 6 } else { 7 };
            for ryf in top_r..=bot_r {
                apply_tile_patch(
                    &mut tmap,
                    cx + rx,
                    cy + ryf,
                    TilePatch { g: Some(G_GRASS), ov: OV_RIVER, ..Default::default() },
                );
            }
        } else {
            let g_val = if rx >= 15 { G_SHALLOW } else { G_COBBLE };
            let ov_val = if rx >= 15 { 0 } else { OV_RIVER };
            apply_tile_patch(&mut tmap, cx + rx, cy + 5, TilePatch { g: Some(g_val), ov: ov_val, ..Default::default() });
            apply_tile_patch(&mut tmap, cx + rx, cy + 6, TilePatch { g: Some(g_val), ov: ov_val, ..Default::default() });
        }
    }

    for sy in -15..=16 {
        apply_tile_patch(&mut tmap, cx, cy + sy, TilePatch { ov: OV_ROAD_STONE, ..Default::default() });
    }
    for sub_gy in 17..=28 {
        for sub_gx in -17..=14 {
            if tmap.get(cx + sub_gx, cy + sub_gy).is_some() {
                continue;
            }
            let norm_sub = ((f64::from(sub_gx) + 1.0) / 16.0).hypot((f64::from(sub_gy) - 21.8) / 6.4)
                + (smooth_noise(f64::from(cx + sub_gx), f64::from(cy + sub_gy), 4.4, 751) - 0.5) * 0.28;
            if norm_sub <= 1.0 || ((-13..=12).contains(&sub_gx) && (18..=26).contains(&sub_gy)) {
                let is_coast_sand = sub_gx >= 13
                    || (sub_gx >= 12
                        && smooth_noise(f64::from(cx + sub_gx), f64::from(cy + sub_gy), 3.2, 757) > 0.45);
                apply_tile_patch(
                    &mut tmap,
                    cx + sub_gx,
                    cy + sub_gy,
                    TilePatch { g: Some(if is_coast_sand { G_SAND } else { G_GRASS }), ..Default::default() },
                );
            }
        }
    }
    for sub_y in 17..=25 {
        apply_tile_patch(&mut tmap, cx, cy + sub_y, TilePatch { g: Some(G_GRASS), ov: OV_ROAD_DIRT, ..Default::default() });
        if sub_y >= 19 {
            apply_tile_patch(&mut tmap, cx + 11, cy + sub_y, TilePatch { g: Some(G_GRASS), ov: OV_ROAD_DIRT, ..Default::default() });
        }
        if (21..=25).contains(&sub_y) {
            apply_tile_patch(&mut tmap, cx - 13, cy + sub_y, TilePatch { g: Some(G_GRASS), ov: OV_ROAD_DIRT, ..Default::default() });
            apply_tile_patch(&mut tmap, cx - 8, cy + sub_y, TilePatch { g: Some(G_GRASS), ov: OV_ROAD_DIRT, ..Default::default() });
            apply_tile_patch(&mut tmap, cx + 6, cy + sub_y, TilePatch { g: Some(G_GRASS), ov: OV_ROAD_DIRT, ..Default::default() });
        }
    }
    apply_tile_patch(&mut tmap, cx + 10, cy + 19, TilePatch { g: Some(G_GRASS), ov: OV_ROAD_DIRT, ..Default::default() });
    for ry_sub in [21, 25] {
        for sub_x in -13..=11 {
            apply_tile_patch(&mut tmap, cx + sub_x, cy + ry_sub, TilePatch { g: Some(G_GRASS), ov: OV_ROAD_DIRT, ..Default::default() });
        }
    }
    for sx in -14..=14 {
        apply_tile_patch(&mut tmap, cx + sx, cy, TilePatch { ov: OV_ROAD_STONE, ..Default::default() });
    }
    for wy in -13..=15 {
        apply_tile_patch(&mut tmap, cx + 10, cy + wy, TilePatch { g: Some(G_COBBLE), ov: OV_ROAD_STONE, ..Default::default() });
    }
    for spx in 10..=14 {
        apply_tile_patch(&mut tmap, cx + spx, cy + 10, TilePatch { g: Some(G_COBBLE), ov: OV_ROAD_STONE, ..Default::default() });
    }
    for wy2 in -13..=13 {
        apply_tile_patch(&mut tmap, cx - 9, cy + wy2, TilePatch { ov: OV_ROAD_STONE, ..Default::default() });
        apply_tile_patch(&mut tmap, cx - 5, cy + wy2, TilePatch { ov: OV_ROAD_STONE, ..Default::default() });
        apply_tile_patch(&mut tmap, cx + 5, cy + wy2, TilePatch { ov: OV_ROAD_STONE, ..Default::default() });
    }
    for wx2 in -9..=10 {
        for ry in [-13, -10, -5, 9, 13] {
            apply_tile_patch(&mut tmap, cx + wx2, cy + ry, TilePatch { ov: OV_ROAD_STONE, ..Default::default() });
        }
    }
    for py in -1..=1 {
        for px in -1..=1 {
            apply_tile_patch(&mut tmap, cx + px, cy + py, TilePatch { g: Some(G_COBBLE), ov: OV_ROAD_STONE, ..Default::default() });
        }
    }

    for px1 in 15..=20 {
        apply_tile_patch(&mut tmap, cx + px1, cy, TilePatch { ov: OV_PIER, ..Default::default() });
    }
    for py1 in -2..=2 {
        apply_tile_patch(&mut tmap, cx + 20, cy + py1, TilePatch { ov: OV_PIER, ..Default::default() });
    }
    for px2 in 15..=21 {
        apply_tile_patch(&mut tmap, cx + px2, cy + 10, TilePatch { ov: OV_PIER, ..Default::default() });
    }
    for py3 in 8..=12 {
        apply_tile_patch(&mut tmap, cx + 21, cy + py3, TilePatch { ov: OV_PIER, ..Default::default() });
    }

    for wx in -14..=18 {
        if wx != 0 {
            if wx <= 17 {
                apply_tile_patch(&mut tmap, cx + wx, cy - 15, TilePatch { ov: OV_WALL, ..Default::default() });
            }
            apply_tile_patch(&mut tmap, cx + wx, cy + 16, TilePatch { ov: OV_WALL, ..Default::default() });
        }
    }
    for wly in -15..=16 {
        if wly != 0 && wly != 5 && wly != 6 {
            apply_tile_patch(&mut tmap, cx - 14, cy + wly, TilePatch { ov: OV_WALL, ..Default::default() });
        }
    }

    for (_, rec) in &mut tmap.entries {
        if (rec.ov & OV_RIVER) != 0 && (rec.ov & (OV_ROAD_STONE | OV_ROAD_DIRT)) != 0 {
            rec.ov |= OV_BRIDGE;
        }
    }

    for shop in WGH_PERMANENT_SHOPS {
        let stx = cx + shop.dx;
        let sty = cy + shop.dy;
        apply_tile_patch(&mut tmap, stx, sty, TilePatch { bld: Some(shop.bld), door: Some(shop.door), ..Default::default() });
        let k = key_xy(stx, sty);
        labels.insert(k.clone(), shop.label.to_string());
        permanent_doors.insert(
            k,
            Town5mDoor {
                tx: stx,
                ty: sty,
                side: shop.door,
                bld: shop.bld,
                label: shop.label.to_string(),
                node_id: Some(shop.node_id.to_string()),
            },
        );
    }
    for lmk in WGH_OUTDOOR_LANDMARKS {
        let ltx = cx + lmk.dx;
        let lty = cy + lmk.dy;
        apply_tile_patch(&mut tmap, ltx, lty, TilePatch { bld: Some(lmk.bld), door: Some(lmk.door), ..Default::default() });
        labels.insert(key_xy(ltx, lty), lmk.label.to_string());
    }

    let cxf = f64::from(cx);
    let cyf = f64::from(cy);
    let mut decor_props = vec![
        decor_with_pad("well_plaza_fountain", cxf - 0.72, cyf - 0.95, 0.88, 0.0, 0.55, 0.55, false),
        decor_with_pad("wgh_lm_clocktower", cxf - 2.25, cyf - 1.35, 1.18, 0.0, 0.75, 0.75, false),
        decor_with_pad("strait_canopy_stall", cxf + 2.25, cyf - 2.15, 1.32, 0.04, 0.80, 0.75, false),
        decor_with_pad("strait_canopy_stall", cxf + 2.35, cyf + 2.15, 1.32, -0.04, 0.80, 0.75, false),
        decor_with_pad("strait_canopy_stall", cxf - 2.35, cyf + 2.15, 1.28, 0.05, 0.80, 0.75, false),
        decor_with_pad("barrels_crates", cxf + 3.65, cyf - 1.85, 0.92, 0.12, 0.52, 0.52, false),
        decor_with_pad("barrels_crates", cxf - 3.65, cyf + 2.10, 0.92, -0.10, 0.52, 0.52, false),
        decor_with_pad("wgh_lm_north_gate", cxf + 0.5, cyf - 14.5, 3.45, 0.0, 1.95, 1.25, true),
        decor_with_pad("wgh_lm_south_gate", cxf + 0.5, cyf + 16.5, 3.45, 0.0, 1.95, 1.95, true),
        decor_with_pad("wgh_lm_west_gate", cxf - 13.5, cyf + 0.5, 3.30, -std::f64::consts::FRAC_PI_2, 1.45, 1.95, true),
        decor_with_pad("wgh_lm_watergate_wheel", cxf - 12.66, cyf + 6.0, 3.29, 0.0, 1.75, 1.95, true),
        decor_with_pad("wgh_lm_harbor_warehouse", cxf + 12.60, cyf - 3.6, 2.35, 0.0, 1.35, 0.90, false),
        decor_with_pad("wgh_lm_harbor_warehouse", cxf + 12.60, cyf - 11.4, 2.25, 0.0, 1.30, 0.90, false),
        decor_with_pad("harbor_crane_crates", cxf + 13.70, cyf - 8.4, 1.28, -0.55, 0.85, 0.85, false),
        decor_with_pad("barrels_crates", cxf + 12.10, cyf - 7.8, 0.95, 0.14, 0.55, 0.55, false),
        decor_with_pad("strait_canopy_stall", cxf + 11.75, cyf - 5.6, 1.28, -0.03, 0.80, 0.75, false),
        decor_with_door("wgh_lm_lighthouse", cxf + 14.50, cyf + 0.50, 1.88, 0.0, cx + 14, cy),
        decor_with_door("wgh_lm_south_beacon", cxf + 14.50, cyf + 10.50, 1.66, 0.0, cx + 14, cy + 10),
        decor_with_pad("harbor_crane_crates", cxf + 13.70, cyf - 2.05, 1.28, 0.72, 0.85, 0.85, false),
        decor_with_pad("barrels_crates", cxf + 11.75, cyf - 1.5, 0.92, 0.08, 0.52, 0.52, false),
        decor_with_pad("strait_canopy_stall", cxf + 13.15, cyf + 2.35, 1.32, 0.03, 0.80, 0.76, false),
        decor_with_pad("barrels_crates", cxf + 13.55, cyf + 3.7, 0.95, -0.12, 0.55, 0.55, false),
        decor_with_pad("harbor_crane_crates", cxf + 13.70, cyf + 8.05, 1.28, 0.78, 0.85, 0.85, false),
        decor_with_pad("barrels_crates", cxf + 11.75, cyf + 7.9, 0.92, -0.14, 0.52, 0.52, false),
        decor_with_pad("boat_drydock", cxf + 12.80, cyf + 12.4, 1.35, 0.14, 0.85, 0.85, false),
        decor_with_pad("strait_canopy_stall", cxf + 11.65, cyf + 13.8, 1.24, 0.05, 0.78, 0.72, false),
        decor_with_pad("fish_rack_yard", cxf + 13.10, cyf + 14.6, 1.22, -0.06, 0.78, 0.72, false),
    ];

    let overlaps_decor = |decor: &[Town5mDecor], htx: i32, hty: i32| -> bool {
        let hcx = f64::from(htx) + 0.5;
        let hcy = f64::from(hty) + 0.5;
        for dp in decor {
            let hx_pad = dp.pad_x.unwrap_or(dp.size_tiles * 0.55) + 0.52;
            let hy_pad = dp.pad_y.unwrap_or(dp.size_tiles * 0.55) + 0.52;
            if (hcx - dp.tx).abs() < hx_pad && (hcy - dp.ty).abs() < hy_pad {
                return true;
            }
        }
        false
    };

    let wgh_lane_offsets: [[i32; 2]; 15] = [
        [5, -5], [5, -8], [5, -10], [5, -13], [5, 9], [5, 13],
        [-5, -13], [-5, -10], [-5, -5], [-9, -10], [-9, -5], [-9, 0], [-9, 11], [-5, 9], [-5, 13],
    ];
    let mut cand_occupied: HashSet<(i32, i32)> = HashSet::new();
    for shop in WGH_PERMANENT_SHOPS {
        cand_occupied.insert((cx + shop.dx, cy + shop.dy));
    }
    for lmk in WGH_OUTDOOR_LANDMARKS {
        cand_occupied.insert((cx + lmk.dx, cy + lmk.dy));
    }

    struct WghCand {
        htx: i32,
        hty: i32,
        door: u8,
        bld: u8,
        lane_dist: f64,
        tie: f64,
    }
    let mut wgh_candidates: Vec<WghCand> = Vec::new();
    for hy in -14i32..=15 {
        for hx in -13i32..=9 {
            if hx.abs() <= 1 && hy.abs() <= 1 {
                continue;
            }
            let htx = cx + hx;
            let hty = cy + hy;
            if cand_occupied.contains(&(htx, hty)) {
                continue;
            }
            if tmap.get(htx, hty).is_some_and(|cur| {
                cur.bld != BLD_NONE
                    || (cur.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_RIVER | OV_PIER)) != 0
            }) {
                continue;
            }
            if overlaps_decor(&decor_props, htx, hty) {
                continue;
            }
            let adj_road = is_road_at(&tmap, htx + 1, hty)
                || is_road_at(&tmap, htx - 1, hty)
                || is_road_at(&tmap, htx, hty + 1)
                || is_road_at(&tmap, htx, hty - 1);
            if !adj_road {
                continue;
            }
            if cand_occupied.contains(&(htx + 1, hty))
                || cand_occupied.contains(&(htx - 1, hty))
                || cand_occupied.contains(&(htx, hty + 1))
                || cand_occupied.contains(&(htx, hty - 1))
            {
                continue;
            }
            if ((hx + hy) & 1) != 0 && hash2(htx, hty, 701) < 0.55 {
                continue;
            }
            let door = if is_road_at(&tmap, htx, hty + 1) {
                DOOR_S
            } else if is_road_at(&tmap, htx, hty - 1) {
                DOOR_N
            } else if is_road_at(&tmap, htx + 1, hty) {
                DOOR_E
            } else if is_road_at(&tmap, htx - 1, hty) {
                DOOR_W
            } else {
                DOOR_S
            };
            let mut min_lane_dist = f64::INFINITY;
            for &[lx, ly] in &wgh_lane_offsets {
                let ld = f64::from(hx - lx).hypot(f64::from(hy - ly));
                if ld < min_lane_dist {
                    min_lane_dist = ld;
                }
            }
            cand_occupied.insert((htx, hty));
            wgh_candidates.push(WghCand {
                htx,
                hty,
                door,
                bld: if hash2(htx, hty, 709) < 0.45 { BLD_ROOF_SLATE } else { BLD_ROOF_RED },
                lane_dist: min_lane_dist,
                tie: hash2(htx, hty, 719),
            });
        }
    }
    let wgh_target_res = town.roof_count.unwrap_or(135).max(1);
    wgh_candidates.sort_by(|a, b| {
        a.lane_dist
            .total_cmp(&b.lane_dist)
            .then_with(|| a.tie.total_cmp(&b.tie))
            .then_with(|| a.htx.cmp(&b.htx))
            .then_with(|| a.hty.cmp(&b.hty))
    });
    let mut wgh_placed_inner = 0usize;
    for wc in &wgh_candidates {
        if wgh_placed_inner >= wgh_target_res {
            break;
        }
        apply_tile_patch(&mut tmap, wc.htx, wc.hty, TilePatch { bld: Some(wc.bld), door: Some(wc.door), ..Default::default() });
        wgh_placed_inner += 1;
    }

    for i_pass in 0..2 {
        if wgh_placed_inner >= wgh_target_res {
            break;
        }
        let mut wgh_extra: Vec<WghCand> = Vec::new();
        for hy2 in -14i32..=15 {
            for hx2 in -13i32..=9 {
                if hx2.abs() <= 1 && hy2.abs() <= 1 {
                    continue;
                }
                let htx2 = cx + hx2;
                let hty2 = cy + hy2;
                if cand_occupied.contains(&(htx2, hty2)) {
                    continue;
                }
                if tmap.get(htx2, hty2).is_some_and(|cur| {
                    cur.bld != BLD_NONE
                        || (cur.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_RIVER | OV_PIER)) != 0
                }) {
                    continue;
                }
                if overlaps_decor(&decor_props, htx2, hty2) {
                    continue;
                }
                if !(is_road_at(&tmap, htx2 + 1, hty2)
                    || is_road_at(&tmap, htx2 - 1, hty2)
                    || is_road_at(&tmap, htx2, hty2 + 1)
                    || is_road_at(&tmap, htx2, hty2 - 1))
                {
                    continue;
                }
                let door2 = if is_road_at(&tmap, htx2, hty2 + 1) {
                    DOOR_S
                } else if is_road_at(&tmap, htx2, hty2 - 1) {
                    DOOR_N
                } else if is_road_at(&tmap, htx2 + 1, hty2) {
                    DOOR_E
                } else {
                    DOOR_W
                };
                let mut min_lane_dist2 = f64::INFINITY;
                for &[lx, ly] in &wgh_lane_offsets {
                    let ld2 = f64::from(hx2 - lx).hypot(f64::from(hy2 - ly));
                    if ld2 < min_lane_dist2 {
                        min_lane_dist2 = ld2;
                    }
                }
                wgh_extra.push(WghCand {
                    htx: htx2,
                    hty: hty2,
                    door: door2,
                    bld: if hash2(htx2, hty2, 709) < 0.45 { BLD_ROOF_SLATE } else { BLD_ROOF_RED },
                    lane_dist: min_lane_dist2,
                    tie: hash2(htx2, hty2, 723 + i_pass * 17),
                });
            }
        }
        wgh_extra.sort_by(|a, b| {
            let ba = (a.lane_dist / 2.2).floor() as i64;
            let bb = (b.lane_dist / 2.2).floor() as i64;
            ba.cmp(&bb).then_with(|| a.tie.total_cmp(&b.tie))
        });
        for we in &wgh_extra {
            if wgh_placed_inner >= wgh_target_res {
                break;
            }
            let n_adj_in = usize::from(cand_occupied.contains(&(we.htx + 1, we.hty)))
                + usize::from(cand_occupied.contains(&(we.htx - 1, we.hty)))
                + usize::from(cand_occupied.contains(&(we.htx, we.hty + 1)))
                + usize::from(cand_occupied.contains(&(we.htx, we.hty - 1)));
            if i_pass == 0 && n_adj_in > 1 {
                continue;
            }
            if i_pass == 1 && n_adj_in > 2 {
                continue;
            }
            cand_occupied.insert((we.htx, we.hty));
            apply_tile_patch(&mut tmap, we.htx, we.hty, TilePatch { bld: Some(we.bld), door: Some(we.door), ..Default::default() });
            wgh_placed_inner += 1;
        }
    }

    decor_props.push(decor_with_pad("campfire_wagon_yard", cxf - 10.5, cyf + 23.0, 1.45, 0.05, 0.85, 0.85, false));
    decor_props.push(decor_with_pad("boat_drydock", cxf + 13.0, cyf + 22.0, 1.32, 0.08, 0.82, 0.82, false));
    decor_props.push(decor_with_pad("fish_rack_yard", cxf + 13.0, cyf + 25.4, 1.26, -0.05, 0.78, 0.74, false));
    decor_props.push(decor_with_pad("barrels_crates", cxf - 1.5, cyf + 19.5, 0.90, 0.08, 0.55, 0.55, false));

    let wgh_outer_target = town.outer_roof_count.unwrap_or(42);
    let mut wgh_suburb_placed = 0usize;
    for s_pass in 0..3 {
        if wgh_suburb_placed >= wgh_outer_target {
            break;
        }
        struct SubCand {
            htx: i32,
            hty: i32,
            bld: u8,
            tie: f64,
        }
        let mut cands: Vec<SubCand> = Vec::new();
        for shy in 18..=26 {
            for shx in -14..=13 {
                let shtx = cx + shx;
                let shty = cy + shy;
                if cand_occupied.contains(&(shtx, shty)) {
                    continue;
                }
                if tmap.get(shtx, shty).is_some_and(|scur| {
                    scur.bld != BLD_NONE
                        || (scur.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_RIVER | OV_PIER)) != 0
                }) {
                    continue;
                }
                if overlaps_decor(&decor_props, shtx, shty) {
                    continue;
                }
                if (shx == 0 && shy == 20) || (shx == 10 && shy == 19) {
                    continue;
                }
                let s_adj_road = is_road_at(&tmap, shtx + 1, shty)
                    || is_road_at(&tmap, shtx - 1, shty)
                    || is_road_at(&tmap, shtx, shty + 1)
                    || is_road_at(&tmap, shtx, shty - 1);
                if s_pass < 2 && !s_adj_road {
                    continue;
                }
                if s_pass == 2 && !s_adj_road {
                    let s_near2 = is_road_at(&tmap, shtx + 2, shty)
                        || is_road_at(&tmap, shtx - 2, shty)
                        || is_road_at(&tmap, shtx, shty + 2)
                        || is_road_at(&tmap, shtx, shty - 2);
                    if !s_near2 {
                        continue;
                    }
                }
                cands.push(SubCand {
                    htx: shtx,
                    hty: shty,
                    bld: if hash2(shtx, shty, 733) < 0.44 { BLD_ROOF_SLATE } else { BLD_ROOF_RED },
                    tie: hash2(shtx, shty, 739 + s_pass * 29),
                });
            }
        }
        cands.sort_by(|a, b| a.tie.total_cmp(&b.tie));
        for swc in &cands {
            if wgh_suburb_placed >= wgh_outer_target {
                break;
            }
            let ax = swc.htx;
            let ay = swc.hty;
            let n_adj_sub = usize::from(cand_occupied.contains(&(ax + 1, ay)))
                + usize::from(cand_occupied.contains(&(ax - 1, ay)))
                + usize::from(cand_occupied.contains(&(ax, ay + 1)))
                + usize::from(cand_occupied.contains(&(ax, ay - 1)));
            if s_pass == 0 && n_adj_sub > 0 {
                continue;
            }
            if s_pass == 1 && n_adj_sub > 1 {
                continue;
            }
            if s_pass == 2 && n_adj_sub > 2 {
                continue;
            }
            let s_door = if is_road_at(&tmap, ax, ay + 1) {
                DOOR_S
            } else if is_road_at(&tmap, ax, ay - 1) {
                DOOR_N
            } else if is_road_at(&tmap, ax + 1, ay) {
                DOOR_E
            } else if is_road_at(&tmap, ax - 1, ay) {
                DOOR_W
            } else {
                DOOR_S
            };
            cand_occupied.insert((ax, ay));
            apply_tile_patch(
                &mut tmap,
                ax,
                ay,
                TilePatch { bld: Some(swc.bld), door: Some(s_door), outer: Some(true), ..Default::default() },
            );
            wgh_suburb_placed += 1;
        }
    }

    for my in -10..=2 {
        for mx in -28..=-15 {
            let md = (f64::from(mx + 21) / 7.2).hypot(f64::from(my + 4) / 6.2);
            if md <= 1.05 + (smooth_noise(f64::from(cx + mx), f64::from(cy + my), 4.5, 431) - 0.5) * 0.25
                || (mx >= -18 && (-2..=2).contains(&my))
            {
                let blocked = tmap
                    .get(cx + mx, cy + my)
                    .is_some_and(|mcur| (mcur.ov & (OV_RIVER | OV_WALL)) != 0);
                if !blocked {
                    apply_tile_patch(&mut tmap, cx + mx, cy + my, TilePatch { g: Some(G_GRASS), ..Default::default() });
                }
            }
        }
    }
    for wgx in -18..=-15 {
        apply_tile_patch(&mut tmap, cx + wgx, cy, TilePatch { g: Some(G_GRASS), ov: OV_ROAD_DIRT, ..Default::default() });
    }
    for fy in 0..9 {
        for fx in 0..8 {
            let ftx = cx - 25 + fx;
            let fty = cy - 8 + fy;
            if tmap
                .get(ftx, fty)
                .is_some_and(|ex| (ex.ov & (OV_RIVER | OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL)) != 0)
            {
                continue;
            }
            let border = fx == 0 || fy == 0 || fx == 7 || fy == 8;
            let gate = (fx == 4 && fy == 8) || (fx == 7 && fy == 4);
            let patch = if border {
                TilePatch { g: Some(G_GRASS), ov: if gate { 0 } else { OV_FENCE }, ..Default::default() }
            } else {
                TilePatch { g: Some(G_FARMLAND), ..Default::default() }
            };
            apply_tile_patch(&mut tmap, ftx, fty, patch);
        }
    }

    const WGH_RES_POOL_RED: &[&str] = &[
        "wgh_villa_warm", "wgh_courtyard_house", "house_terra_a", "house_terra_b",
        "wgh_terrace_duplex", "wgh_dormer_cottage", "wgh_arch_courtyard", "wgh_octagonal_bay",
        "wgh_cedar_gable", "wgh_t_shape_cottage", "wgh_balcony_house", "wgh_split_level_red",
        "wgh_striped_awning_shop", "wgh_cream_plaster_flat", "town_hip_amber", "town_garden_patio",
        "town_twin_red_step", "town_terracotta_lean", "town_ochre_twin_chimney",
        "wgh_bakery_oven_roof", "wgh_clock_dormer_house", "wgh_courtyard_well_villa", "wgh_red_awning_mercer",
        "wgh_patchwork_ochre", "wgh_river_balcony_flat", "wgh_twin_hearth_duplex", "wgh_corner_shop_l",
        "wgh_ropewalk_narrow", "wgh_amber_hip_cupola",
    ];
    const WGH_RES_POOL_SLATE: &[&str] = &[
        "wgh_sailmaker", "wgh_narrow_row", "house_slate_a", "house_slate_b",
        "wgh_verdigris_manor", "wgh_blue_dormer_row", "wgh_slate_l_wing", "wgh_skylight_atelier",
        "wgh_mossy_slate_gable", "wgh_twin_gable_timber", "town_blue_cross_gable", "town_slate_courtyard",
        "town_blue_veranda",
        "wgh_coopery_longhouse", "wgh_slate_oct_turret", "wgh_chandler_canopy", "wgh_sawtooth_workshop",
        "wgh_herb_conservatory", "wgh_slate_patio_u",
    ];

    let mut house_sprites = OrderedStringMap::default();
    let mut houses = Vec::new();
    let mut placed_visuals: Vec<(i32, i32, &'static str)> = Vec::new();
    let mut usage_counts: HashMap<&'static str, usize> = HashMap::new();

    for &((htx, hty), rec) in &tmap.entries {
        let k = key_xy(htx, hty);
        if rec.bld != BLD_NONE && !labels.contains_key(&k) {
            houses.push(Town5mHouse {
                tx: htx,
                ty: hty,
                bld: rec.bld,
                door: rec.door,
                is_outer: rec.outer,
            });
            let pool = if rec.bld == BLD_ROOF_SLATE { WGH_RES_POOL_SLATE } else { WGH_RES_POOL_RED };
            let mut near_used: HashSet<&'static str> = HashSet::new();
            let mut close_used: HashSet<&'static str> = HashSet::new();
            for &(ptx, pty, sp) in &placed_visuals {
                let d = f64::from(ptx - htx).hypot(f64::from(pty - hty));
                if d <= 4.4 {
                    near_used.insert(sp);
                }
                if d <= 2.6 {
                    close_used.insert(sp);
                }
            }
            let mut avail: Vec<&'static str> = pool.iter().copied().filter(|s| !near_used.contains(s)).collect();
            if avail.is_empty() {
                avail = pool.iter().copied().filter(|s| !close_used.contains(s)).collect();
            }
            if avail.is_empty() {
                avail = pool.to_vec();
            }
            let min_use = avail
                .iter()
                .map(|s| usage_counts.get(s).copied().unwrap_or(0))
                .min()
                .unwrap_or(0);
            let least_used: Vec<&'static str> = avail
                .into_iter()
                .filter(|s| usage_counts.get(s).copied().unwrap_or(0) == min_use)
                .collect();
            let pick_idx = (hash2(htx * 13 + 7, hty * 19 + 3, 911) * (least_used.len() as f64)).floor() as usize
                % least_used.len();
            let pick = least_used[pick_idx];
            *usage_counts.entry(pick).or_insert(0) += 1;
            placed_visuals.push((htx, hty, pick));
            house_sprites.insert(k, pick.to_string());
        }
    }

    Town5mBlueprint {
        slug: town.slug.clone(),
        name: town.name.clone(),
        cx,
        cy,
        is_forest_town: false,
        min_tx: cx - 32,
        max_tx: cx + 25,
        min_ty: cy - 18,
        max_ty: cy + 29,
        tiles: tmap,
        labels,
        permanent_doors,
        landmark_sprites: OrderedStringMap::default(),
        house_sprites,
        shop_coords: OrderedStringMap::default(),
        shop_doors_by_key: OrderedStringMap::default(),
        decor_props,
        houses,
    }
}

