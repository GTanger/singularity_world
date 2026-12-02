//! 四座外港／驛站 5m×5m 藍圖編譯器（鷗尾漁港、西峽渡口、灰松林驛、北岬燈塔）與區域建構器。

use std::collections::{HashMap, HashSet};

use super::town_5m_wgh::{TilePatch, apply_tile_patch, decor_with_door, is_road_at, key_xy};
use super::town_5m_world::{
    BLD_NONE, BLD_ROOF_RED, BLD_ROOF_SLATE, BLD_TOWER, DOOR_E, DOOR_N, DOOR_NONE, DOOR_S,
    DOOR_VEC, DOOR_W, G_COBBLE, G_FARMLAND, G_FOREST, G_GRASS, G_SAND, G_SHALLOW, OV_FENCE,
    OV_PIER, OV_RIVER, OV_ROAD_DIRT, OV_ROAD_STONE, OV_WALL, OrderedStringMap, OrderedTileMap,
    Terrain5mLut, Town5mBlueprint, Town5mDecor, Town5mDoor, Town5mHouse, World5mTownRaw, hash2,
    js_round, smooth_noise,
};

/// 區域聚落共用藍圖建構上下文（供四座外港／驛站及 29 座鄉村使用）。
pub struct RegionalBlueprintCtx<'a> {
    pub town: &'a World5mTownRaw,
    pub lut: &'a Terrain5mLut<'a>,
    pub cx: i32,
    pub cy: i32,
    half_w: i32,
    half_h: i32,
    pub tmap: OrderedTileMap,
    labels: OrderedStringMap<String>,
    permanent_doors: OrderedStringMap<Town5mDoor>,
    landmark_sprites: OrderedStringMap<Option<String>>,
    house_sprites: OrderedStringMap<String>,
    pub shop_coords: OrderedStringMap<[f64; 2]>,
    shop_doors_by_key: OrderedStringMap<Town5mDoor>,
    pub decor_props: Vec<Town5mDecor>,
    shop_front_clear: HashSet<(i32, i32)>,
}

impl<'a> RegionalBlueprintCtx<'a> {
    pub fn new(town: &'a World5mTownRaw, lut: &'a Terrain5mLut<'a>, half_w: i32, half_h: i32) -> Self {
        Self {
            town,
            lut,
            cx: town.tile[0],
            cy: town.tile[1],
            half_w,
            half_h,
            tmap: OrderedTileMap::default(),
            labels: OrderedStringMap::default(),
            permanent_doors: OrderedStringMap::default(),
            landmark_sprites: OrderedStringMap::default(),
            house_sprites: OrderedStringMap::default(),
            shop_coords: OrderedStringMap::default(),
            shop_doors_by_key: OrderedStringMap::default(),
            decor_props: Vec::new(),
            shop_front_clear: HashSet::new(),
        }
    }

    pub fn set_rec(&mut self, tx: i32, ty: i32, g: Option<u8>, ov: u8, clear_ov: u8, bld: Option<u8>, door: Option<u8>, outer: Option<bool>) {
        apply_tile_patch(&mut self.tmap, tx, ty, TilePatch { g, ov, clear_ov, bld, door, outer });
    }

    pub fn set_g(&mut self, tx: i32, ty: i32, g: u8) {
        self.set_rec(tx, ty, Some(g), 0, 0, None, None, None);
    }

    pub fn set_ov(&mut self, tx: i32, ty: i32, ov: u8) {
        self.set_rec(tx, ty, None, ov, 0, None, None, None);
    }

    pub fn set_g_ov(&mut self, tx: i32, ty: i32, g: u8, ov: u8) {
        self.set_rec(tx, ty, Some(g), ov, 0, None, None, None);
    }

    pub fn is_road_at(&self, tx: i32, ty: i32) -> bool {
        is_road_at(&self.tmap, tx, ty)
    }

    pub fn carve_path(&mut self, pts: &[[i32; 2]], ov_flag: u8, g_opt: Option<u8>) {
        for win in pts.windows(2) {
            let [ax, ay] = win[0];
            let [bx, by] = win[1];
            let steps = 1.max((bx - ax).abs()).max((by - ay).abs());
            for s in 0..=steps {
                let t = f64::from(s) / f64::from(steps);
                let rx = js_round(f64::from(ax) + f64::from(bx - ax) * t);
                let ry = js_round(f64::from(ay) + f64::from(by - ay) * t);
                self.set_rec(self.cx + rx, self.cy + ry, g_opt, ov_flag, 0, None, None, None);
            }
        }
    }

    #[expect(clippy::too_many_arguments, reason = "mirrors JS placeShop blueprint API")]
    pub fn place_shop(
        &mut self,
        sub_key: Option<&str>,
        dx: i32,
        dy: i32,
        door: u8,
        bld: u8,
        label: &str,
        sprite: Option<&str>,
    ) {
        let tx = self.cx + dx;
        let ty = self.cy + dy;
        let k = key_xy(tx, ty);
        self.set_rec(
            tx,
            ty,
            None,
            0,
            OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_FENCE,
            Some(bld),
            Some(door),
            None,
        );
        self.labels.insert(k.clone(), label.to_string());
        self.landmark_sprites.insert(k.clone(), sprite.map(str::to_string));
        self.permanent_doors.insert(
            k,
            Town5mDoor {
                tx,
                ty,
                side: door,
                bld,
                label: label.to_string(),
                node_id: None,
            },
        );
        if let Some(dv) = DOOR_VEC.get(usize::from(door)) {
            let ftx = tx + dv[0];
            let fty = ty + dv[1];
            self.shop_front_clear.insert((ftx, fty));
            self.shop_front_clear.insert((ftx + dv[1], fty + dv[0]));
            self.shop_front_clear.insert((ftx - dv[1], fty - dv[0]));
        }
        if let Some(sk) = sub_key {
            self.shop_coords.insert(sk.to_string(), [f64::from(tx) + 0.5, f64::from(ty) + 0.5]);
            self.shop_doors_by_key.insert(
                sk.to_string(),
                Town5mDoor {
                    tx,
                    ty,
                    side: door,
                    bld,
                    label: label.to_string(),
                    node_id: Some(format!("oi:{}:{sk}", self.town.slug)),
                },
            );
        }
    }

    pub fn place_decor(&mut self, dx: f64, dy: f64, key: &str, size_tiles: f64, rot: f64) {
        self.decor_props.push(Town5mDecor {
            key: key.to_string(),
            tx: f64::from(self.cx) + dx,
            ty: f64::from(self.cy) + dy,
            size_tiles: if size_tiles == 0.0 { 1.35 } else { size_tiles },
            rot,
            pad_x: None,
            pad_y: None,
            door_tx: None,
            door_ty: None,
            no_oval_shadow: None,
        });
    }

    #[expect(clippy::too_many_arguments, reason = "mirrors JS placeHouses blueprint API")]
    pub fn place_houses<F>(
        &mut self,
        min_dx: i32,
        max_dx: i32,
        min_dy: i32,
        max_dy: i32,
        max_h: usize,
        sprite_pool: &[&str],
        fixed_bld: Option<u8>,
        allow_fn: F,
        is_outer_flag: bool,
    ) -> usize
    where
        F: Fn(&Self, i32, i32) -> bool,
    {
        let mut placed = 0usize;
        for pass in 0..3 {
            if placed >= max_h {
                break;
            }
            struct Cand {
                htx: i32,
                hty: i32,
                score: f64,
            }
            let mut cands: Vec<Cand> = Vec::new();
            for dy in min_dy..=max_dy {
                for dx in min_dx..=max_dx {
                    if !allow_fn(self, dx, dy) {
                        continue;
                    }
                    let htx = self.cx + dx;
                    let hty = self.cy + dy;
                    if self.tmap.get(htx, hty).is_some_and(|cur| {
                        cur.bld != BLD_NONE
                            || cur.g == Some(G_FARMLAND)
                            || cur.g == Some(G_SHALLOW)
                            || (cur.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_FENCE | OV_PIER | OV_RIVER)) != 0
                    }) {
                        continue;
                    }
                    if self.shop_front_clear.contains(&(htx, hty)) {
                        continue;
                    }
                    let adj_road = self.is_road_at(htx + 1, hty)
                        || self.is_road_at(htx - 1, hty)
                        || self.is_road_at(htx, hty + 1)
                        || self.is_road_at(htx, hty - 1);
                    if pass == 0 && !adj_road {
                        continue;
                    }
                    if pass >= 1 && !adj_road {
                        let near2 = self.is_road_at(htx + 2, hty)
                            || self.is_road_at(htx - 2, hty)
                            || self.is_road_at(htx, hty + 2)
                            || self.is_road_at(htx, hty - 2)
                            || self.is_road_at(htx + 1, hty + 1)
                            || self.is_road_at(htx - 1, hty + 1)
                            || self.is_road_at(htx + 1, hty - 1)
                            || self.is_road_at(htx - 1, hty - 1);
                        if !near2 {
                            continue;
                        }
                    }
                    let mut near_decor = false;
                    for dp in &self.decor_props {
                        let rad = 1.35_f64.max(dp.size_tiles * 0.58 + 0.52);
                        if ((f64::from(htx) + 0.5) - dp.tx).abs() < rad
                            && ((f64::from(hty) + 0.5) - dp.ty).abs() < rad
                        {
                            near_decor = true;
                            break;
                        }
                    }
                    if !near_decor && self.lut.has_world_prop_within(htx, hty, 1.15) {
                        near_decor = true;
                    }
                    if near_decor {
                        continue;
                    }
                    cands.push(Cand {
                        htx,
                        hty,
                        score: hash2(htx, hty, self.town.cell_id + 17 + pass * 31),
                    });
                }
            }
            cands.sort_by(|a, b| a.score.total_cmp(&b.score));
            for c in &cands {
                if placed >= max_h {
                    break;
                }
                let htx = c.htx;
                let hty = c.hty;
                let n_adj = usize::from(self.tmap.get(htx + 1, hty).is_some_and(|r| r.bld != BLD_NONE))
                    + usize::from(self.tmap.get(htx - 1, hty).is_some_and(|r| r.bld != BLD_NONE))
                    + usize::from(self.tmap.get(htx, hty + 1).is_some_and(|r| r.bld != BLD_NONE))
                    + usize::from(self.tmap.get(htx, hty - 1).is_some_and(|r| r.bld != BLD_NONE));
                if pass == 0 && n_adj > 0 {
                    continue;
                }
                if pass == 1 && n_adj > 1 {
                    continue;
                }
                if pass == 2 && n_adj > 2 {
                    continue;
                }
                let can_exit = |exx: i32, exy: i32| -> bool {
                    match self.tmap.get(exx, exy) {
                        None => true,
                        Some(er) => er.bld == BLD_NONE && (er.ov & (OV_WALL | OV_FENCE | OV_RIVER)) == 0,
                    }
                };
                let door = if self.is_road_at(htx, hty + 1) && can_exit(htx, hty + 1) {
                    DOOR_S
                } else if self.is_road_at(htx, hty - 1) && can_exit(htx, hty - 1) {
                    DOOR_N
                } else if self.is_road_at(htx + 1, hty) && can_exit(htx + 1, hty) {
                    DOOR_E
                } else if self.is_road_at(htx - 1, hty) && can_exit(htx - 1, hty) {
                    DOOR_W
                } else if can_exit(htx, hty + 1) {
                    DOOR_S
                } else if can_exit(htx, hty - 1) {
                    DOOR_N
                } else if can_exit(htx + 1, hty) {
                    DOOR_E
                } else if can_exit(htx - 1, hty) {
                    DOOR_W
                } else {
                    DOOR_NONE
                };
                if door == DOOR_NONE {
                    continue;
                }
                let bld = fixed_bld.unwrap_or_else(|| {
                    if hash2(htx, hty, self.town.cell_id) < 0.48 {
                        BLD_ROOF_SLATE
                    } else {
                        BLD_ROOF_RED
                    }
                });
                let base_g = self
                    .tmap
                    .get(htx, hty)
                    .and_then(|r| r.g)
                    .filter(|&g| g != 0)
                    .unwrap_or(G_GRASS);
                self.set_rec(htx, hty, Some(base_g), 0, 0, Some(bld), Some(door), Some(is_outer_flag));

                let mut used_near: HashSet<&str> = HashSet::new();
                let mut town_use_counts: HashMap<&str, usize> = HashMap::new();
                for (used_k, used_sp) in &self.house_sprites.entries {
                    *town_use_counts.entry(used_sp.as_str()).or_insert(0) += 1;
                    if let Some((uxs, uys)) = used_k.split_once(',')
                        && let (Ok(ux), Ok(uy)) = (uxs.parse::<i32>(), uys.parse::<i32>())
                        && f64::from(ux - htx).hypot(f64::from(uy - hty)) <= 4.2
                    {
                        used_near.insert(used_sp.as_str());
                    }
                }
                let mut avail: Vec<&str> = sprite_pool.iter().copied().filter(|s| !used_near.contains(s)).collect();
                if avail.is_empty() {
                    avail = sprite_pool.to_vec();
                }
                let min_use = avail
                    .iter()
                    .map(|s| town_use_counts.get(s).copied().unwrap_or(0))
                    .min()
                    .unwrap_or(0);
                let least: Vec<&str> = avail
                    .into_iter()
                    .filter(|s| town_use_counts.get(s).copied().unwrap_or(0) == min_use)
                    .collect();
                let pick_idx = (hash2(htx * 11 + 3, hty * 17 + 5, self.town.cell_id + 41) * (least.len() as f64)).floor()
                    as usize
                    % least.len();
                let sp = least[pick_idx].to_string();
                self.house_sprites.insert(key_xy(htx, hty), sp);
                placed += 1;
            }
        }
        placed
    }

    pub fn finalize(self, extra_r: i32, is_forest_town: bool) -> Town5mBlueprint {
        let mut houses = Vec::new();
        for &((tx, ty), rec) in &self.tmap.entries {
            if rec.bld != BLD_NONE && !self.labels.contains_key(&key_xy(tx, ty)) {
                houses.push(Town5mHouse {
                    tx,
                    ty,
                    bld: rec.bld,
                    door: rec.door,
                    is_outer: rec.outer,
                });
            }
        }
        Town5mBlueprint {
            slug: self.town.slug.clone(),
            name: self.town.name.clone(),
            cx: self.cx,
            cy: self.cy,
            is_forest_town,
            min_tx: self.cx - self.half_w - extra_r,
            max_tx: self.cx + self.half_w + extra_r,
            min_ty: self.cy - self.half_h - extra_r,
            max_ty: self.cy + self.half_h + extra_r,
            tiles: self.tmap,
            labels: self.labels,
            permanent_doors: self.permanent_doors,
            landmark_sprites: self.landmark_sprites,
            house_sprites: self.house_sprites,
            shop_coords: self.shop_coords,
            shop_doors_by_key: self.shop_doors_by_key,
            decor_props: self.decor_props,
            houses,
        }
    }
}

fn landmark_name<'a>(town: &'a World5mTownRaw, idx: usize, fallback: &'a str) -> &'a str {
    town.landmarks
        .as_ref()
        .and_then(|v| v.get(idx))
        .map(String::as_str)
        .unwrap_or(fallback)
}

/// 2. 鷗尾漁港
pub fn build_gull_tail_port_blueprint(town: &World5mTownRaw, lut: &Terrain5mLut<'_>) -> Town5mBlueprint {
    let mut b = RegionalBlueprintCtx::new(town, lut, 16, 14);
    let cx = b.cx;
    let cy = b.cy;
    for dy in -12..=11 {
        for dx in -14..=14 {
            let wall_y = -10 + js_round(f64::from(dx * dx) / 26.0);
            if dy < wall_y {
                continue;
            }
            b.set_g(cx + dx, cy + dy, G_COBBLE);
        }
    }
    for sdx in -14..=14 {
        for sdy in 12..=16 {
            b.set_g(cx + sdx, cy + sdy, G_SHALLOW);
        }
    }
    for wx in -14i32..=14 {
        let wy = -10 + js_round(f64::from(wx * wx) / 26.0);
        if wx.abs() > 1 {
            b.set_ov(cx + wx, cy + wy, OV_WALL);
            if wx.abs() == 14 {
                for side_y in wy..=15 {
                    b.set_ov(cx + wx, cy + side_y, OV_WALL);
                }
            }
        }
    }
    b.carve_path(&[[-12, 9], [-6, 9], [0, 9], [7, 9], [12, 9]], OV_ROAD_STONE, None);
    b.carve_path(&[[-12, 4], [-7, 3], [0, 3], [7, 3], [12, 4]], OV_ROAD_STONE, None);
    b.carve_path(&[[-10, -2], [-5, -3], [0, -3], [6, -3], [11, -1]], OV_ROAD_STONE, None);
    b.carve_path(&[[-7, -6], [-2, -7], [3, -7], [8, -5]], OV_ROAD_STONE, None);
    b.carve_path(&[[0, -10], [0, -3], [0, 11]], OV_ROAD_STONE, None);
    b.carve_path(&[[-6, -6], [-6, 11]], OV_ROAD_STONE, None);
    b.carve_path(&[[6, -5], [6, 3], [7, 4], [7, 11]], OV_ROAD_STONE, None);
    b.carve_path(&[[-11, 0], [-11, 9]], OV_ROAD_STONE, None);
    b.carve_path(&[[11, 0], [11, 9]], OV_ROAD_STONE, None);
    for py in -1..=1 {
        for px in -1..=1 {
            b.set_g_ov(cx + px, cy + py, G_COBBLE, OV_ROAD_STONE);
        }
    }
    for (px, end_y, is_t) in [(-6, 15, false), (0, 16, true), (7, 15, false)] {
        for psy in 12..=end_y {
            b.set_ov(cx + px, cy + psy, OV_PIER);
        }
        if is_t {
            for pwx in -1..=1 {
                b.set_ov(cx + px + pwx, cy + end_y, OV_PIER);
            }
        }
    }
    b.place_shop(Some("bal_forge"), -8, -4, DOOR_S, BLD_ROOF_SLATE, landmark_name(town, 0, "鷗尾漁港鐵匠鋪"), Some("forge_shop"));
    b.place_shop(Some("herb_hall"), 8, -4, DOOR_S, BLD_ROOF_RED, landmark_name(town, 1, "苦艾草藥堂"), Some("herb_shop"));
    b.place_shop(Some("rusty_anchor_tavern"), 3, 2, DOOR_S, BLD_ROOF_RED, landmark_name(town, 2, "鷗尾漁港木桶酒館"), Some("tavern_inn"));
    b.place_shop(Some("grain_market_hall"), -3, 2, DOOR_S, BLD_ROOF_RED, "漁市鹽糧行", Some("gtp_lm_grain_hall"));
    b.place_shop(Some("saltwave_shack"), -8, 8, DOOR_S, BLD_ROOF_RED, "黑潮魚湯酒寮", Some("gtp_lm_saltwave_shack"));
    b.place_shop(Some("gale_carriage"), -2, -8, DOOR_E, BLD_ROOF_SLATE, landmark_name(town, 3, "鷗尾漁港車馬站"), Some("coast_fish_shed"));
    b.place_shop(Some("tally_house"), 1, 8, DOOR_S, BLD_ROOF_SLATE, "港務記籌寮屋", Some("coast_fish_shed"));

    let cxf = f64::from(cx);
    let cyf = f64::from(cy);
    for (k, dx, dy) in [
        ("plaza", 0.5, 0.5), ("north_gate", 0.5, -9.5), ("south_gate", 0.5, 9.5), ("dock", 0.5, 11.5),
        ("smithy_st", -5.5, -2.5), ("tavern_st", 3.5, 3.5), ("net_drying_ln", 8.5, 3.5),
        ("whalebone_ln", -8.5, -2.5), ("oyster_ln", 9.5, -1.5), ("cliff_steps_ln", -5.5, -5.5), ("kelp_ln", -9.5, 3.5),
    ] {
        b.shop_coords.insert(k.to_string(), [cxf + dx, cyf + dy]);
    }
    b.place_decor(-3.2, 10.6, "strait_canopy_stall", 1.32, 0.03);
    b.place_decor(3.4, 10.6, "strait_canopy_stall", 1.32, -0.03);
    b.place_decor(-9.4, 10.6, "fish_rack_yard", 1.38, 0.04);
    b.place_decor(9.6, 10.6, "fish_rack_yard", 1.38, -0.04);
    b.place_decor(-12.2, 10.5, "boat_drydock", 1.28, 0.10);
    b.place_decor(12.0, 10.6, "strait_canopy_stall", 1.22, -0.06);
    b.place_decor(-7.5, 10.6, "barrels_crates", 0.92, -0.08);
    b.place_decor(8.2, 10.6, "barrels_crates", 0.92, 0.10);
    b.place_decor(-1.5, 10.7, "barrels_crates", 0.92, 0.08);
    b.place_decor(1.5, 10.7, "barrels_crates", 0.92, -0.10);
    b.place_decor(-3.2, 7.6, "fish_rack_yard", 1.28, 0.05);
    b.place_decor(3.6, 7.6, "fish_rack_yard", 1.28, -0.05);
    b.place_decor(-1.0, -0.6, "well_plaza_fountain", 1.15, 0.0);

    const GTP_POOL: &[&str] = &[
        "coast_net_house", "coast_stilt_hut", "coast_blue_tile", "coast_fish_shed",
        "gtp_driftwood_low_gable", "gtp_seablue_patch_roof", "gtp_smokehouse_twin_flue", "gtp_net_awning_shack",
        "gtp_salt_drying_terrace", "gtp_boatyard_long_shed", "gtp_oyster_slate_l", "gtp_weighted_shingle_hip",
        "gtp_cheese_cellar_roof", "gtp_teal_dormer_cottage", "gtp_double_fish_barn", "gtp_tar_canvas_lean",
        "gtp_kelp_thatch_hut", "gtp_harbor_t_shack", "gtp_courtyard_net_house", "gtp_copper_salt_manor",
        "gtp_b_sail_patch_gable", "gtp_b_oyster_shell_hip", "gtp_b_twin_net_lean", "gtp_b_salt_brine_barn",
        "gtp_b_cross_drift_shack", "gtp_b_aqua_step_gable", "gtp_b_curved_keel_shed", "gtp_b_split_blue_wood",
        "gtp_b_oct_fish_pavilion", "gtp_b_rope_lashed_l", "gtp_b_blue_awning_bakery", "gtp_b_triple_gable_row",
        "gtp_b_flat_tar_deck", "gtp_b_courtyard_salt_inn", "gtp_b_moss_kelp_t", "gtp_b_lantern_wharf_hall",
    ];
    b.place_houses(-13, 13, -9, 8, town.roof_count.unwrap_or(97).max(1), GTP_POOL, None, |_, dx, dy| {
        let wall_y = -10 + js_round(f64::from(dx * dx) / 26.0);
        dy > wall_y && dy <= 8 && !(dx.abs() <= 1 && dy.abs() <= 1)
    }, false);

    for gdy in -23..=-11 {
        for gdx in -16i32..=16 {
            let g_wall_y = if gdx.abs() <= 14 { -10 + js_round(f64::from(gdx * gdx) / 26.0) } else { -2 };
            if gdy >= g_wall_y - 1 {
                continue;
            }
            if b.tmap.get(cx + gdx, cy + gdy).is_none() {
                b.set_g(cx + gdx, cy + gdy, G_GRASS);
            }
        }
    }
    b.carve_path(&[[0, -10], [0, -20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-13, -15], [0, -15], [13, -15]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-11, -20], [0, -20], [11, -20]], OV_ROAD_DIRT, Some(G_GRASS));
    for gx_lane in [-11, -5, 5, 11] {
        b.carve_path(&[[gx_lane, -15], [gx_lane, -20]], OV_ROAD_DIRT, Some(G_GRASS));
    }
    b.place_decor(-13.2, -17.5, "boat_drydock", 1.24, 0.08);
    b.place_decor(13.2, -17.5, "fish_rack_yard", 1.24, -0.06);
    b.place_decor(2.4, -17.2, "strait_canopy_stall", 1.18, 0.04);
    b.place_decor(-2.4, -17.2, "barrels_crates", 0.88, -0.08);
    b.place_houses(-14, 14, -22, -12, town.outer_roof_count.unwrap_or(32), GTP_POOL, None, |_, dx, dy| {
        let g_wall_y2 = if dx.abs() <= 14 { -10 + js_round(f64::from(dx * dx) / 26.0) } else { -2 };
        if dx.abs() <= 1 && dy >= -14 {
            return false;
        }
        dy <= g_wall_y2 - 2 && dy >= -22
    }, true);
    b.finalize(24, false)
}

/// 3. 西峽渡口
pub fn build_west_strait_ferry_blueprint(town: &World5mTownRaw, lut: &Terrain5mLut<'_>) -> Town5mBlueprint {
    let mut b = RegionalBlueprintCtx::new(town, lut, 14, 15);
    let cx = b.cx;
    let cy = b.cy;
    for dy in -13..=13 {
        let shore_x = -7 + js_round((f64::from(dy) * 0.20).sin() * 1.4);
        let min_shore_x = shore_x - 18;
        for dx in min_shore_x..=10 {
            if dx < shore_x - 2 && lut.is_smooth_water_at(cx + dx, cy + dy) {
                continue;
            }
            let in_core_cobble = (-5..=9).contains(&dx) && (-11..=11).contains(&dy) && dx > shore_x + 1;
            let g = if dx <= shore_x + 1 { G_SAND } else if in_core_cobble { G_COBBLE } else { G_GRASS };
            b.set_g(cx + dx, cy + dy, g);
        }
    }
    b.carve_path(&[[-5, -12], [-6, -6], [-6, 0], [-5, 6], [-4, 12]], OV_ROAD_STONE, None);
    b.carve_path(&[[-1, -11], [-1, -2]], OV_ROAD_STONE, None);
    b.carve_path(&[[-1, 2], [-1, 11]], OV_ROAD_STONE, None);
    b.carve_path(&[[3, -11], [4, -4], [3, 2], [4, 11]], OV_ROAD_STONE, None);
    b.carve_path(&[[9, -11], [9, 11]], OV_ROAD_STONE, None);
    b.carve_path(&[[-5, -11], [9, -11]], OV_ROAD_STONE, None);
    b.carve_path(&[[-6, -7], [9, -7]], OV_ROAD_STONE, None);
    b.carve_path(&[[-6, 0], [0, 0], [4, 1], [9, 1]], OV_ROAD_STONE, None);
    b.carve_path(&[[-5, 7], [9, 7]], OV_ROAD_STONE, None);
    b.carve_path(&[[-4, 11], [9, 11]], OV_ROAD_STONE, None);
    for py in -1..=1 {
        for px in -2..=1 {
            b.set_g_ov(cx + px, cy + py, G_COBBLE, OV_ROAD_STONE);
        }
    }

    let mut causeway_ends: [i32; 2] = [10, 10];
    for (idx, (pdy, sea_len, is_t)) in [(-3, 4, true), (5, 3, false)].into_iter().enumerate() {
        let mut water_start = 18;
        for sx in 8..=28 {
            if lut.is_smooth_water_at(cx - sx, cy + pdy) {
                water_start = sx;
                break;
            }
        }
        let causeway_end = 10.max(water_start - 1);
        let pier_end = water_start + sea_len;
        causeway_ends[idx] = causeway_end;
        for cax in 6..=causeway_end {
            b.set_g_ov(cx - cax, cy + pdy, G_SAND, OV_ROAD_STONE);
        }
        for psx in water_start..=pier_end {
            b.set_g_ov(cx - psx, cy + pdy, G_SHALLOW, OV_PIER);
        }
        if is_t {
            for pwy in -1..=1 {
                b.set_g_ov(cx - pier_end, cy + pdy + pwy, G_SHALLOW, OV_PIER);
            }
        }
    }
    let prom_x = causeway_ends[0].min(causeway_ends[1]);
    for prmy in -3..=5 {
        let mut safe_prom_x = prom_x;
        while safe_prom_x > 7 && lut.is_smooth_water_at(cx - safe_prom_x, cy + prmy) {
            safe_prom_x -= 1;
        }
        b.set_g_ov(cx - safe_prom_x, cy + prmy, G_SAND, OV_ROAD_STONE);
    }

    b.place_shop(Some("gale_carriage"), -3, -3, DOOR_W, BLD_ROOF_SLATE, landmark_name(town, 3, "西峽渡口車馬站"), Some("strait_warehouse"));
    b.place_shop(Some("grain_market_hall"), 1, -3, DOOR_S, BLD_ROOF_RED, "渡頭茶糧棧", Some("wsf_lm_tea_grain_hall"));
    b.place_shop(Some("rusty_anchor_tavern"), -3, 4, DOOR_W, BLD_ROOF_RED, landmark_name(town, 2, "西峽渡口木桶酒館"), Some("strait_guild_inn"));
    b.place_shop(Some("bal_forge"), 5, -5, DOOR_W, BLD_ROOF_SLATE, landmark_name(town, 0, "西峽渡口鐵匠鋪"), Some("forge_shop"));
    b.place_shop(Some("herb_hall"), 6, 3, DOOR_W, BLD_ROOF_RED, landmark_name(town, 1, "苦艾草藥堂"), Some("strait_teal_manor"));
    b.place_shop(Some("tally_house"), -7, -2, DOOR_N, BLD_ROOF_SLATE, "港務記籌寮屋", Some("coast_fish_shed"));

    let cxf = f64::from(cx);
    let cyf = f64::from(cy);
    let prom_xf = f64::from(prom_x);
    for (k, dx, dy) in [
        ("plaza", 0.5, 0.5), ("north_gate", -4.5, -11.5), ("south_gate", -3.5, 11.5),
        ("dock", -prom_xf + 0.5, -2.5), ("smithy_st", 4.5, -4.5), ("tavern_st", -5.5, 4.5),
        ("ferry_row", -5.5, -5.5), ("rope_shed_ln", -4.5, 7.5), ("star_watch_ln", 4.5, 6.5),
    ] {
        b.shop_coords.insert(k.to_string(), [cxf + dx, cyf + dy]);
    }
    b.place_decor(-prom_xf + 1.8, -4.55, "harbor_crane_crates", 1.18, 2.55);
    b.place_decor(-prom_xf + 2.4, 6.85, "fish_rack_yard", 1.32, 1.52);
    b.place_decor(-prom_xf + 1.6, 3.45, "barrels_crates", 0.92, 0.12);
    b.place_decor(-prom_xf + 1.6, -1.45, "barrels_crates", 0.92, -0.08);
    b.place_decor(-1.2, -1.2, "strait_canopy_stall", 1.38, 0.05);
    b.place_decor(1.0, 2.6, "strait_canopy_stall", 1.30, -0.08);
    b.place_decor(-prom_xf + 2.6, 9.8, "boat_drydock", 1.30, 1.48);

    const WSF_POOL: &[&str] = &[
        "strait_warehouse", "strait_guild_inn", "strait_teal_manor", "town_mansard_ochre",
        "town_copper_cupola", "town_teal_l_house",
        "wsf_mansard_indigo", "wsf_copper_dome_exchange", "wsf_burgundy_guildhall", "wsf_hoist_warehouse",
        "wsf_ochre_mansard_l", "wsf_twin_spire_inn", "wsf_customs_u_court", "wsf_striped_silk_arcade",
        "wsf_diamond_slate_manor", "wsf_verdigris_pavilion", "wsf_amber_step_gable", "wsf_glass_atrium_hall",
        "wsf_slate_balcony_suite", "wsf_dual_copper_warehouse", "wsf_crimson_hip_turret", "wsf_continental_row_trio",
        "wsf_b_mansard_copper_cap", "wsf_b_burgundy_l_exchange", "wsf_b_oct_clock_hall", "wsf_b_ochre_arcade_shop",
        "wsf_b_twin_mansard_villa", "wsf_b_glass_gallery_long", "wsf_b_turret_t_manor", "wsf_b_hanseatic_step_pair",
        "wsf_b_verdigris_hip_rotunda", "wsf_b_customs_ring_depot", "wsf_b_plum_balcony_house", "wsf_b_checkered_tile_hall",
        "wsf_b_copper_u_guild", "wsf_b_dormer_row_inn", "wsf_b_amber_wing_manor", "wsf_b_vaulted_copper_shed",
    ];
    for wdy in -17..=17 {
        let w_shore_x = -7 + js_round((f64::from(wdy) * 0.20).sin() * 1.4);
        for wdx in (w_shore_x + 2)..=16 {
            if wdx <= 10 && (-13..=13).contains(&wdy) {
                continue;
            }
            if lut.is_smooth_water_at(cx + wdx, cy + wdy) {
                continue;
            }
            if b.tmap.get(cx + wdx, cy + wdy).is_none() {
                b.set_g(cx + wdx, cy + wdy, if wdx <= w_shore_x + 3 { G_SAND } else { G_GRASS });
            }
        }
    }
    b.carve_path(&[[-5, -12], [-4, -15], [14, -15]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[3, -11], [3, -15]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[9, -11], [9, -15]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[-4, 12], [-3, 15], [14, 15]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[4, 11], [4, 15]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[9, 11], [9, 15]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[14, -15], [14, 15]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[9, -7], [14, -7]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[9, 1], [14, 0]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[9, 7], [14, 7]], OV_ROAD_STONE, Some(G_GRASS));
    b.place_decor(-1.5, -13.2, "barrels_crates", 0.90, 0.12);
    b.place_decor(-0.5, 13.4, "boat_drydock", 1.22, 1.48);
    b.place_decor(12.2, -3.5, "harbor_crane_crates", 1.12, 0.25);
    b.place_houses(-7, 10, -11, 11, town.roof_count.unwrap_or(61).max(1), WSF_POOL, None, |_, dx, dy| {
        (-5..=10).contains(&dx) && !((-2..=1).contains(&dx) && dy.abs() <= 1)
    }, false);
    b.place_houses(-4, 15, -16, 16, town.outer_roof_count.unwrap_or(28), WSF_POOL, None, |ctx, dx, dy| {
        let in_old_core = dx <= 10 && (-11..=11).contains(&dy);
        if in_old_core {
            return false;
        }
        !ctx.lut.is_smooth_water_at(ctx.cx + dx, ctx.cy + dy) && dx >= -3
    }, true);
    b.finalize(20, false)
}

/// 4. 灰松林驛
pub fn build_greypine_post_blueprint(town: &World5mTownRaw, lut: &Terrain5mLut<'_>) -> Town5mBlueprint {
    let mut b = RegionalBlueprintCtx::new(town, lut, 16, 15);
    let cx = b.cx;
    let cy = b.cy;
    for dy in -24..=24 {
        for dx in -26..=26 {
            let r_norm = (f64::from(dx) / 13.5).hypot(f64::from(dy) / 12.2)
                + (smooth_noise(f64::from(cx + dx), f64::from(cy + dy), 5.5, 673) - 0.5) * 0.34;
            if r_norm <= 1.0 {
                b.set_g(cx + dx, cy + dy, G_GRASS);
            } else if dx.abs() > 2 && dy.abs() > 2 && hash2(cx + dx, cy + dy, 683) < 0.76 {
                b.set_g(cx + dx, cy + dy, G_FOREST);
            }
        }
    }
    b.carve_path(&[[-11, 1], [-6, 0], [0, 0], [6, -1], [11, 0]], OV_ROAD_DIRT, None);
    b.carve_path(&[[0, -10], [-1, -5], [0, 0], [1, 5], [0, 10]], OV_ROAD_DIRT, None);
    b.carve_path(&[[-6, -5], [0, -6], [6, -4], [7, 2], [2, 6], [-5, 5], [-7, 0], [-6, -5]], OV_ROAD_DIRT, None);
    for py in -2i32..=2 {
        for px in -2i32..=2 {
            if px.abs() + py.abs() <= 2 {
                b.set_g_ov(cx + px, cy + py, G_GRASS, OV_ROAD_DIRT);
            }
        }
    }
    for arc in [
        [[-10, -6], [-7, -9], [-3, -10]],
        [[3, -10], [8, -8], [11, -4]],
        [[10, 5], [7, 9], [3, 10]],
        [[-3, 10], [-8, 8], [-11, 4]],
    ] {
        b.carve_path(&arc, OV_FENCE, None);
    }
    b.place_shop(Some("rusty_anchor_tavern"), 4, -3, DOOR_S, BLD_ROOF_RED, landmark_name(town, 2, "灰松林驛木桶酒館"), Some("pine_lodge_long"));
    b.place_shop(Some("tidewatch_teahouse"), -2, 2, DOOR_S, BLD_ROOF_SLATE, "松香茶寮糧棧", Some("gp_lm_tea_grain_hall"));
    b.place_shop(Some("gale_carriage"), -5, 3, DOOR_E, BLD_ROOF_SLATE, landmark_name(town, 3, "灰松林驛車馬站"), Some("pine_horse_stable"));
    b.place_shop(Some("bal_forge"), -5, -4, DOOR_S, BLD_ROOF_SLATE, landmark_name(town, 0, "灰松林驛鐵匠鋪"), Some("forge_shop"));
    b.place_shop(Some("herb_hall"), 5, 4, DOOR_W, BLD_ROOF_RED, landmark_name(town, 1, "苦艾草藥堂"), Some("herb_shop"));

    let cxf = f64::from(cx);
    let cyf = f64::from(cy);
    for (k, dx, dy) in [
        ("plaza", 0.5, 0.5), ("north_gate", 0.5, -9.5), ("south_gate", 0.5, 9.5),
        ("smithy_st", -4.5, -2.5), ("tavern_st", 3.5, -1.5), ("pine_resin_ln", 6.5, -3.5),
        ("sawmill_ln", -5.5, 4.5), ("moss_well_ln", 4.5, 4.5),
    ] {
        b.shop_coords.insert(k.to_string(), [cxf + dx, cyf + dy]);
    }
    b.place_decor(-0.4, -1.2, "campfire_wagon_yard", 1.65, 0.08);
    b.place_decor(2.4, 7.2, "market_tea_pavilion", 1.35, 0.0);
    b.place_decor(2.3, 1.8, "strait_canopy_stall", 1.24, -0.04);
    b.place_decor(-2.4, -1.8, "strait_canopy_stall", 1.22, 0.05);
    b.place_decor(1.8, -2.0, "barrels_crates", 0.88, 0.12);

    const GP_POOL: &[&str] = &[
        "pine_log_cabin", "pine_lodge_long", "pine_horse_stable", "pine_charcoal_hut",
        "gp_cedar_moss_gable", "gp_elven_leaf_pavilion", "gp_bark_shingle_l", "gp_herb_drying_lodge",
        "gp_round_woodland_hut", "gp_curved_eave_hall", "gp_wheelwright_timber", "gp_twin_pine_compound",
        "gp_mossy_hip_lodge", "gp_hex_forest_study", "gp_ferns_veranda_house", "gp_split_shingle_t",
        "gp_arched_timber_barn", "gp_u_courtyard_lodge", "gp_three_leaf_cluster", "gp_steep_chalet_pine",
        "gp_b_twin_leaf_cottage", "gp_b_pine_sawmill_long", "gp_b_moss_domed_apothecary", "gp_b_elven_porch_hall",
        "gp_b_oct_ranger_lodge", "gp_b_vine_arbor_l", "gp_b_bark_cross_hall", "gp_b_wagon_canopy_stable",
        "gp_b_tiered_pagoda_wood", "gp_b_round_bark_twin", "gp_b_herb_skylight_gable", "gp_b_courtyard_tree_inn",
        "gp_b_steep_moss_t", "gp_b_curved_deck_house", "gp_b_charcoal_log_shed", "gp_b_petal_pavilion_five",
    ];
    b.place_houses(-10, 10, -9, 9, town.roof_count.unwrap_or(27).max(1), GP_POOL, None, |_, dx, dy| {
        f64::from(dx).hypot(f64::from(dy)) >= 2.8 && (f64::from(dx) / 10.5).hypot(f64::from(dy) / 9.5) <= 0.96
    }, false);

    for gfy in -28..=28 {
        for gfx in -28..=28 {
            if b.tmap.get(cx + gfx, cy + gfy).is_none() && hash2(cx + gfx, cy + gfy, 689) < 0.78 {
                b.set_g(cx + gfx, cy + gfy, G_FOREST);
            }
        }
    }
    let gp_clearings: [(f64, f64, f64, f64); 3] = [
        (0.0, 17.0, 11.5, 6.8),
        (0.0, -17.0, 11.5, 6.8),
        (-17.0, 4.0, 6.8, 10.5),
    ];
    for cy2 in -25..=25 {
        for cx2 in -25..=14 {
            for (ci, &(cx0, cy0, rx, ry)) in gp_clearings.iter().enumerate() {
                let d_cl = ((f64::from(cx2) - cx0) / rx).hypot((f64::from(cy2) - cy0) / ry)
                    + (smooth_noise(f64::from(cx + cx2), f64::from(cy + cy2), 4.5, 701 + ci as i32) - 0.5) * 0.24;
                if d_cl <= 1.0 {
                    let can_clear = match b.tmap.get(cx + cx2, cy + cy2) {
                        None => true,
                        Some(rec) => rec.g == Some(G_FOREST),
                    };
                    if can_clear {
                        b.set_g(cx + cx2, cy + cy2, G_GRASS);
                    }
                }
            }
        }
    }
    b.carve_path(&[[0, 10], [0, 20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-8, 15], [8, 15]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-8, 20], [8, 20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-8, 15], [-8, 20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[8, 15], [8, 20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[0, -10], [0, -20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-8, -15], [8, -15]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-8, -20], [8, -20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-8, -15], [-8, -20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[8, -15], [8, -20]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-11, 1], [-16, 1], [-16, 11], [-8, 15]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-21, -3], [-21, 9], [-16, 9]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-16, -3], [-16, 1]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-21, -3], [-16, -3]], OV_ROAD_DIRT, Some(G_GRASS));
    b.carve_path(&[[-21, 5], [-16, 5]], OV_ROAD_DIRT, Some(G_GRASS));
    b.place_decor(2.6, 17.5, "campfire_wagon_yard", 1.48, 0.06);
    b.place_decor(-2.6, -17.5, "barrels_crates", 0.94, -0.08);
    b.place_decor(-18.5, 2.8, "well_stone", 0.94, 0.0);
    b.place_houses(-23, 11, -23, 23, town.outer_roof_count.unwrap_or(48), GP_POOL, None, |ctx, dx, dy| {
        if (f64::from(dx) / 11.2).hypot(f64::from(dy) / 10.2) <= 1.0 {
            return false;
        }
        ctx.tmap.get(ctx.cx + dx, ctx.cy + dy).is_some_and(|r| r.g == Some(G_GRASS))
    }, true);
    b.finalize(28, true)
}

/// 5. 北岬燈塔（海風北塢）
pub fn build_north_cape_beacon_blueprint(town: &World5mTownRaw, lut: &Terrain5mLut<'_>) -> Town5mBlueprint {
    let mut b = RegionalBlueprintCtx::new(town, lut, 13, 13);
    let cx = b.cx;
    let cy = b.cy;
    for dy in -9..=7 {
        for dx in -9..=9 {
            b.set_g(cx + dx, cy + dy, G_COBBLE);
        }
    }
    for ndx in -9..=9 {
        for ndy in -16..=-10 {
            b.set_g(cx + ndx, cy + ndy, G_SHALLOW);
        }
    }
    for nwx in -9..=9 {
        if nwx != 0 {
            b.set_ov(cx + nwx, cy + 7, OV_WALL);
        }
    }
    for nwy in -16..=7 {
        b.set_ov(cx - 9, cy + nwy, OV_WALL);
        b.set_ov(cx + 9, cy + nwy, OV_WALL);
    }
    b.carve_path(&[[-7, -8], [0, -8], [7, -8]], OV_ROAD_STONE, None);
    b.carve_path(&[[-7, -2], [-4, -4], [0, -4], [4, -4], [7, -2]], OV_ROAD_STONE, None);
    b.carve_path(&[[-7, 3], [0, 3], [7, 3]], OV_ROAD_STONE, None);
    b.carve_path(&[[0, -9], [0, 7]], OV_ROAD_STONE, None);
    b.carve_path(&[[-7, -2], [-7, 6]], OV_ROAD_STONE, None);
    b.carve_path(&[[7, -2], [7, 6]], OV_ROAD_STONE, None);
    for py in -1..=1 {
        for px in -1..=1 {
            b.set_g_ov(cx + px, cy + py, G_COBBLE, OV_ROAD_STONE);
        }
    }
    for psy in 10..=16 {
        b.set_ov(cx, cy - psy, OV_PIER);
    }
    for pwx in -1..=1 {
        b.set_ov(cx + pwx, cy - 16, OV_PIER);
    }
    b.place_shop(Some("rusty_anchor_tavern"), -4, 1, DOOR_S, BLD_ROOF_SLATE, landmark_name(town, 2, "北岬燈塔木桶酒館"), Some("north_driftwood_hall"));
    b.place_shop(Some("saltwave_shack"), -3, -2, DOOR_S, BLD_ROOF_RED, "避風暖湯灶房", Some("ncb_lm_warm_soup_hall"));
    b.place_shop(Some("bal_forge"), 4, 1, DOOR_S, BLD_ROOF_SLATE, landmark_name(town, 0, "北岬燈塔鐵匠鋪"), Some("forge_shop"));
    b.place_shop(Some("herb_hall"), -3, 5, DOOR_N, BLD_ROOF_RED, landmark_name(town, 1, "苦艾草藥堂"), Some("north_turf_hut"));
    b.place_shop(Some("gale_carriage"), 4, 5, DOOR_N, BLD_ROOF_SLATE, landmark_name(town, 3, "北岬燈塔車馬站"), Some("keep_stone_hall"));
    b.place_shop(Some("tally_house"), -2, -5, DOOR_S, BLD_ROOF_SLATE, "港務記籌寮屋", Some("coast_fish_shed"));
    b.place_shop(Some("lighthouse"), -6, -6, DOOR_S, BLD_TOWER, "長明燈塔", None);
    b.place_shop(Some("watchtower"), 6, -6, DOOR_S, BLD_TOWER, "東北烽火望樓", None);

    let cxf = f64::from(cx);
    let cyf = f64::from(cy);
    for (k, dx, dy) in [
        ("plaza", 0.5, 0.5), ("north_gate", 0.5, -5.5), ("south_gate", 0.5, 6.5), ("dock", 0.5, -8.5),
        ("smithy_st", 6.5, 2.5), ("tavern_st", -5.5, 2.5), ("beacon_foot_ln", -5.5, -2.5), ("driftwood_ln", 5.5, -2.5),
    ] {
        b.shop_coords.insert(k.to_string(), [cxf + dx, cyf + dy]);
    }
    b.decor_props.push(decor_with_door("lighthouse_tower", cxf - 5.5, cyf - 6.0, 2.15, 0.0, cx - 6, cy - 6));
    b.decor_props.push(decor_with_door("north_watch_tower", cxf + 6.5, cyf - 6.0, 1.65, 0.0, cx + 6, cy - 6));
    b.place_decor(-3.2, -6.5, "boat_drydock", 1.28, 0.10);
    b.place_decor(3.2, -6.4, "fish_rack_yard", 1.24, -0.06);
    b.place_decor(2.0, -8.8, "harbor_crane_crates", 1.22, -0.35);
    b.place_decor(-2.0, -8.8, "barrels_crates", 0.92, 0.14);
    b.place_decor(2.2, -1.6, "well_stone", 0.92, 0.0);
    b.place_decor(2.4, 1.5, "strait_canopy_stall", 1.20, 0.04);
    b.place_decor(3.7, -1.6, "strait_canopy_stall", 1.16, -0.05);
    b.place_decor(-2.0, 1.6, "barrels_crates", 0.88, -0.08);

    const NCB_POOL: &[&str] = &[
        "north_basalt_croft", "north_turf_hut", "north_driftwood_hall", "town_stone_slab_cottage",
        "ncb_basalt_slab_croft", "ncb_nordic_turf_long", "ncb_rounded_blackhouse", "ncb_storm_flagstone_l",
        "ncb_turf_stone_split", "ncb_beacon_keeper_keep", "ncb_boulder_ridge_hut", "ncb_driftwood_rib_hall",
        "ncb_double_blackhouse", "ncb_lichen_slate_hip", "ncb_turf_l_croft", "ncb_round_stone_broch",
        "ncb_u_windbreak_yard", "ncb_peat_smokehouse", "ncb_cliff_step_slab", "ncb_heather_ridge_t",
        "ncb_b_turf_oval_croft", "ncb_b_basalt_cross_keep", "ncb_b_weighted_drift_shed", "ncb_b_stone_porch_bunker",
        "ncb_b_twin_turf_long", "ncb_b_hex_cairn_tower", "ncb_b_lichen_t_croft", "ncb_b_heather_boulder_hip",
        "ncb_b_courtyard_fort_o", "ncb_b_stepped_sod_l", "ncb_b_iron_strap_barracks", "ncb_b_rounded_granite_hall",
        "ncb_b_turf_u_shelter", "ncb_b_split_slate_bunker", "ncb_b_whalebone_drift_hut", "ncb_b_brazier_parapet_hall",
    ];
    b.place_houses(-8, 8, -7, 6, town.roof_count.unwrap_or(39).max(1), NCB_POOL, Some(BLD_ROOF_SLATE), |_, dx, dy| {
        if dx.abs() <= 1 && dy.abs() <= 1 {
            return false;
        }
        if dy <= -5 && dx.abs() <= 4 {
            return false;
        }
        dx.abs() <= 8 && (-7..=6).contains(&dy)
    }, false);

    for ndy2 in 8..=16 {
        for ndx2 in -11..=11 {
            if b.tmap.get(cx + ndx2, cy + ndy2).is_none() {
                b.set_g(cx + ndx2, cy + ndy2, G_GRASS);
            }
        }
    }
    b.carve_path(&[[0, 7], [0, 15]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[-9, 12], [0, 12], [9, 12]], OV_ROAD_STONE, Some(G_GRASS));
    b.carve_path(&[[-5, 15], [0, 15], [5, 15]], OV_ROAD_DIRT, Some(G_GRASS));
    for nx_lane in [-5, 5] {
        b.carve_path(&[[nx_lane, 12], [nx_lane, 15]], OV_ROAD_DIRT, Some(G_GRASS));
    }
    b.place_decor(7.6, 13.8, "barrels_crates", 0.90, 0.10);
    b.place_decor(-7.6, 13.8, "well_stone", 0.88, 0.0);
    b.place_houses(-10, 10, 10, 16, town.outer_roof_count.unwrap_or(15), NCB_POOL, Some(BLD_ROOF_SLATE), |_, dx, dy| {
        if dx.abs() <= 1 && dy <= 10 {
            return false;
        }
        (10..=16).contains(&dy) && dx.abs() <= 10
    }, true);
    b.finalize(18, false)
}
