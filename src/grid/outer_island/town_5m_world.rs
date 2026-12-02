//! 銀鷗島 5m×5m 伺服器權威幾何底盤與 34 聚落藍圖總控（單一真理來源）：
//! - 由 Rust 唯一讀取 `web/data/island-5m-world.json` 與 `web/maps/tiles5m/terrain_lut.png`，
//!   編譯 34 座城鎮聚落（5 主鎮＋29 鄉村）之街道、城牆、碼頭、建築屋頂、門牌與裝飾碰撞箱；
//! - 對外輸出版本化唯讀 JSON（`GET /api/island/town_blueprints`）供前端純顯示渲染，
//!   同時常駐於 Rust 記憶體供伺服器端 5m 碰撞驗證、門位判定與射線視線遮蔽（LOS）直接查詢。

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::town_5m_major::{
    build_greypine_post_blueprint, build_gull_tail_port_blueprint,
    build_north_cape_beacon_blueprint, build_west_strait_ferry_blueprint,
};
use super::town_5m_rural::build_rural_village_blueprint;
use super::town_5m_wgh::build_white_gull_harbor_blueprint;

pub const LUT_DEEP_SEA: u8 = 0;
pub const LUT_SHALLOW_SEA: u8 = 1;
pub const LUT_SAND: u8 = 2;
pub const LUT_MEADOW: u8 = 3;
pub const LUT_FOREST: u8 = 4;
pub const LUT_HIGHLAND: u8 = 5;
pub const LUT_MOUNTAIN: u8 = 6;
pub const LUT_RIVER: u8 = 7;

pub const G_SEA: u8 = 0;
pub const G_SHALLOW: u8 = 1;
pub const G_SAND: u8 = 2;
pub const G_GRASS: u8 = 3;
pub const G_COBBLE: u8 = 4;
pub const G_FARMLAND: u8 = 5;
pub const G_FOREST: u8 = 6;
pub const G_CLIFF: u8 = 7;
pub const G_MOUNTAIN: u8 = 8;

pub const OV_RIVER: u8 = 1 << 0;
pub const OV_ROAD_STONE: u8 = 1 << 1;
pub const OV_ROAD_DIRT: u8 = 1 << 2;
pub const OV_WALL: u8 = 1 << 3;
pub const OV_FENCE: u8 = 1 << 4;
pub const OV_PIER: u8 = 1 << 5;
pub const OV_BRIDGE: u8 = 1 << 6;

pub const BLD_NONE: u8 = 0;
pub const BLD_ROOF_RED: u8 = 1;
pub const BLD_ROOF_SLATE: u8 = 2;
pub const BLD_TOWER: u8 = 3;

pub const DOOR_N: u8 = 0;
pub const DOOR_E: u8 = 1;
pub const DOOR_S: u8 = 2;
pub const DOOR_W: u8 = 3;
pub const DOOR_NONE: u8 = 255;

pub const DOOR_VEC: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];
pub const PROP_BUCKET_SIZE: i32 = 64;

#[derive(Debug, Clone, Deserialize)]
pub struct World5mTownRaw {
    pub slug: String,
    pub name: String,
    pub cell_id: i32,
    #[serde(default)]
    pub major: bool,
    #[serde(default)]
    pub walled: bool,
    #[serde(default)]
    pub has_port: bool,
    #[serde(default)]
    pub coast_dir: Option<String>,
    pub tile: [i32; 2],
    #[serde(default)]
    pub roof_count: Option<usize>,
    #[serde(default)]
    pub outer_roof_count: Option<usize>,
    #[serde(default)]
    pub landmarks: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct World5mBoundsRaw {
    #[serde(rename = "minX")]
    pub min_x: f64,
    #[serde(rename = "maxX")]
    pub max_x: f64,
    #[serde(rename = "minY")]
    pub min_y: f64,
    #[serde(rename = "maxY")]
    pub max_y: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct World5mCellRaw {
    pub cell_id: i32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub center_tile: Option<[f64; 2]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct World5mRiverRaw {
    #[serde(default)]
    pub width_tiles: Option<f64>,
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct World5mHighwayRaw {
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct World5mPropRaw {
    pub tx: f64,
    pub ty: f64,
    #[serde(default)]
    pub collide_m: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct World5mPropColl {
    pub tx: f64,
    pub ty: f64,
    pub collide_m: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct PolySeg5m {
    pub ax: f64,
    pub ay: f64,
    pub bx: f64,
    pub by: f64,
    pub width_tiles: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialSiteKind5m {
    CoalPit,
    Ruin,
}

#[derive(Debug, Clone, Copy)]
pub struct SpecialSite5m {
    pub kind: SpecialSiteKind5m,
    pub tx: f64,
    pub ty: f64,
    pub seed: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct World5mDocRaw {
    pub world_tiles: i32,
    pub world_span_km: f64,
    pub lut_size: usize,
    pub bounds: World5mBoundsRaw,
    #[serde(default)]
    pub cells: Vec<World5mCellRaw>,
    #[serde(default)]
    pub rivers: Vec<World5mRiverRaw>,
    #[serde(default)]
    pub highways: Vec<World5mHighwayRaw>,
    pub towns: Vec<World5mTownRaw>,
    #[serde(default)]
    pub props: Vec<World5mPropRaw>,
}

#[derive(Debug, Clone, Copy)]
pub struct LutSample {
    pub cls: u8,
    pub elev: u8,
    pub cell_idx: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct BiomeWeights {
    pub deep_sea_w: f64,
    pub shallow_w: f64,
    pub water_w: f64,
    pub sand_w: f64,
    pub forest_w: f64,
    pub mtn_w: f64,
}

/// 單一 5m 藍圖格記錄（與前端 `tmap` 結構一對一）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Town5mTile {
    pub g: Option<u8>,
    pub ov: u8,
    pub bld: u8,
    pub door: u8,
    pub outer: bool,
}

impl Default for Town5mTile {
    fn default() -> Self {
        Self {
            g: None,
            ov: 0,
            bld: BLD_NONE,
            door: DOOR_NONE,
            outer: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Town5mDoor {
    pub tx: i32,
    pub ty: i32,
    pub side: u8,
    pub bld: u8,
    pub label: String,
    #[serde(rename = "nodeId", skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Town5mDecor {
    pub key: String,
    pub tx: f64,
    pub ty: f64,
    #[serde(rename = "sizeTiles")]
    pub size_tiles: f64,
    pub rot: f64,
    #[serde(rename = "padX", skip_serializing_if = "Option::is_none")]
    pub pad_x: Option<f64>,
    #[serde(rename = "padY", skip_serializing_if = "Option::is_none")]
    pub pad_y: Option<f64>,
    #[serde(rename = "doorTx", skip_serializing_if = "Option::is_none")]
    pub door_tx: Option<i32>,
    #[serde(rename = "doorTy", skip_serializing_if = "Option::is_none")]
    pub door_ty: Option<i32>,
    #[serde(rename = "noOvalShadow", skip_serializing_if = "Option::is_none")]
    pub no_oval_shadow: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Town5mHouse {
    pub tx: i32,
    pub ty: i32,
    pub bld: u8,
    pub door: u8,
    #[serde(rename = "isOuter")]
    pub is_outer: bool,
}

/// 保持插入順序之 5m 格點表（確保遍歷順序與 JS `Map` 100% 相同）。
#[derive(Debug, Clone, Default)]
pub struct OrderedTileMap {
    pub entries: Vec<((i32, i32), Town5mTile)>,
    index: HashMap<(i32, i32), usize>,
}

impl OrderedTileMap {
    pub fn get(&self, tx: i32, ty: i32) -> Option<&Town5mTile> {
        self.index.get(&(tx, ty)).map(|&i| &self.entries[i].1)
    }

    pub fn get_mut(&mut self, tx: i32, ty: i32) -> Option<&mut Town5mTile> {
        self.index.get(&(tx, ty)).map(|&i| &mut self.entries[i].1)
    }

    pub fn upsert(&mut self, tx: i32, ty: i32) -> &mut Town5mTile {
        if let Some(&idx) = self.index.get(&(tx, ty)) {
            &mut self.entries[idx].1
        } else {
            let idx = self.entries.len();
            self.entries.push(((tx, ty), Town5mTile::default()));
            self.index.insert((tx, ty), idx);
            &mut self.entries[idx].1
        }
    }
}

/// 保持插入順序之字串鍵表（供 `labels`、`houseSprites`、`landmarkSprites`、`permanentDoors`、`shopCoords`、`shopDoorsByKey` 使用）。
#[derive(Debug, Clone)]
pub struct OrderedStringMap<V> {
    pub entries: Vec<(String, V)>,
    index: HashMap<String, usize>,
}

impl<V> Default for OrderedStringMap<V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<V> OrderedStringMap<V> {
    pub fn insert(&mut self, key: String, val: V) {
        if let Some(&idx) = self.index.get(&key) {
            self.entries[idx].1 = val;
        } else {
            let idx = self.entries.len();
            self.index.insert(key.clone(), idx);
            self.entries.push((key, val));
        }
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }
}

#[derive(Debug, Clone)]
pub struct Town5mBlueprint {
    pub slug: String,
    pub name: String,
    pub cx: i32,
    pub cy: i32,
    pub is_forest_town: bool,
    pub min_tx: i32,
    pub max_tx: i32,
    pub min_ty: i32,
    pub max_ty: i32,
    pub tiles: OrderedTileMap,
    pub labels: OrderedStringMap<String>,
    pub permanent_doors: OrderedStringMap<Town5mDoor>,
    pub landmark_sprites: OrderedStringMap<Option<String>>,
    pub house_sprites: OrderedStringMap<String>,
    pub shop_coords: OrderedStringMap<[f64; 2]>,
    pub shop_doors_by_key: OrderedStringMap<Town5mDoor>,
    pub decor_props: Vec<Town5mDecor>,
    pub houses: Vec<Town5mHouse>,
}

/// 靜態 5m 世界底盤（含 LUT 與 34 座已編譯藍圖＋空間索引＋版本雜湊）。
pub struct CompiledTown5mWorld {
    pub world_tiles: i32,
    pub world_span_km: f64,
    pub bounds: World5mBoundsRaw,
    pub lut_size: usize,
    pub lut_rgb: Vec<u8>,
    pub prop_buckets: HashMap<(i32, i32), Vec<World5mPropColl>>,
    pub pass_buckets: HashMap<(i32, i32), Vec<PolySeg5m>>,
    pub river_buckets: HashMap<(i32, i32), Vec<PolySeg5m>>,
    pub special_sites: Vec<SpecialSite5m>,
    pub towns: Vec<World5mTownRaw>,
    pub town_by_slug: HashMap<String, usize>,
    pub town_by_cell_id: HashMap<i32, usize>,
    pub town_spatial: HashMap<(i32, i32), Vec<usize>>,
    pub blueprints: Vec<Town5mBlueprint>,
    pub blueprint_by_slug: HashMap<String, usize>,
    pub version_hash: String,
    pub payload_json: String,
}

static TOWN_5M_WORLD_CACHE: OnceLock<CompiledTown5mWorld> = OnceLock::new();

#[inline]
pub fn js_round(v: f64) -> i32 {
    (v + 0.5).floor() as i32
}

#[inline]
pub fn hash2(x: i32, y: i32, seed: i32) -> f64 {
    let s = if seed == 0 { 1337 } else { seed };
    let mut h = x
        .wrapping_mul(374_761_393)
        ^ y.wrapping_mul(668_265_263)
        ^ s.wrapping_mul(1_442_695_041);
    h ^= ((h as u32) >> 13) as i32;
    h = h.wrapping_mul(1_274_126_177);
    let u = (h as u32) ^ ((h as u32) >> 16);
    f64::from(u) / 4_294_967_296.0
}

#[inline]
pub fn smooth_noise(x: f64, y: f64, scale: f64, seed: i32) -> f64 {
    let sx = x / scale;
    let sy = y / scale;
    let ix = sx.floor() as i32;
    let iy = sy.floor() as i32;
    let fx = sx - f64::from(ix);
    let fy = sy - f64::from(iy);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1, iy, seed);
    let c = hash2(ix, iy + 1, seed);
    let d = hash2(ix + 1, iy + 1, seed);
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

/// 精簡標準 8-bit RGB/RGBA 非交錯 PNG 解碼器（零外部影像依賴、零 `unsafe`）。
fn decode_png_rgb(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if bytes.len() < 33 || bytes[0..8] != SIG {
        return Err("invalid PNG signature".to_string());
    }
    let mut pos = 8usize;
    let mut width = 0usize;
    let mut height = 0usize;
    let mut color_type = 0u8;
    let mut idat = Vec::new();
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]) as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(len);
        if data_end + 4 > bytes.len() {
            return Err("truncated PNG chunk".to_string());
        }
        let chunk = &bytes[data_start..data_end];
        if ctype == b"IHDR" && chunk.len() >= 13 {
            width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
            height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as usize;
            let bit_depth = chunk[8];
            color_type = chunk[9];
            let interlace = chunk[12];
            if bit_depth != 8 || interlace != 0 || (color_type != 2 && color_type != 6) {
                return Err(format!(
                    "unsupported PNG format: bit_depth={bit_depth} color_type={color_type} interlace={interlace}"
                ));
            }
        } else if ctype == b"IDAT" {
            idat.extend_from_slice(chunk);
        } else if ctype == b"IEND" {
            break;
        }
        pos = data_end + 4;
    }
    if width == 0 || height == 0 {
        return Err("missing PNG IHDR".to_string());
    }
    let bpp = if color_type == 6 { 4usize } else { 3usize };
    let stride = width * bpp;
    let mut decoder = ZlibDecoder::new(idat.as_slice());
    let mut raw = Vec::with_capacity(height * (stride + 1));
    decoder
        .read_to_end(&mut raw)
        .map_err(|e| format!("PNG zlib decode failed: {e}"))?;
    if raw.len() < height * (stride + 1) {
        return Err("PNG decompressed buffer too short".to_string());
    }
    let mut recon = vec![0u8; height * stride];
    for y in 0..height {
        let filter = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..y * (stride + 1) + 1 + stride];
        let row_start = y * stride;
        for x in 0..stride {
            let a = if x >= bpp {
                recon[row_start + x - bpp]
            } else {
                0
            };
            let b = if y > 0 {
                recon[(y - 1) * stride + x]
            } else {
                0
            };
            let c = if y > 0 && x >= bpp {
                recon[(y - 1) * stride + x - bpp]
            } else {
                0
            };
            let val = match filter {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => {
                    let avg = ((u16::from(a) + u16::from(b)) / 2) as u8;
                    src[x].wrapping_add(avg)
                }
                4 => {
                    let paeth = paeth_predictor(a, b, c);
                    src[x].wrapping_add(paeth)
                }
                f => return Err(format!("unsupported PNG filter {f}")),
            };
            recon[row_start + x] = val;
        }
    }
    if bpp == 3 {
        Ok((width, height, recon))
    } else {
        let mut rgb = Vec::with_capacity(width * height * 3);
        for px in recon.chunks_exact(4) {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        }
        Ok((width, height, rgb))
    }
}

#[inline]
fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let ai = i32::from(a);
    let bi = i32::from(b);
    let ci = i32::from(c);
    let p = ai + bi - ci;
    let pa = (p - ai).abs();
    let pb = (p - bi).abs();
    let pc = (p - ci).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

pub struct Terrain5mLut<'a> {
    pub world_tiles: i32,
    pub lut_size: usize,
    pub lut_rgb: &'a [u8],
    pub prop_buckets: &'a HashMap<(i32, i32), Vec<World5mPropColl>>,
}

impl<'a> Terrain5mLut<'a> {
    #[inline]
    pub fn sample_lut_raw(&self, lx: i32, ly: i32) -> LutSample {
        let max_i = (self.lut_size as i32) - 1;
        let cx = lx.clamp(0, max_i) as usize;
        let cy = ly.clamp(0, max_i) as usize;
        let idx = (cy * self.lut_size + cx) * 3;
        LutSample {
            cls: self.lut_rgb[idx],
            elev: self.lut_rgb[idx + 1],
            cell_idx: self.lut_rgb[idx + 2],
        }
    }

    #[inline]
    pub fn sample_terrain_at_tile(&self, tx: i32, ty: i32) -> LutSample {
        let fx = (f64::from(tx) + 0.5) / f64::from(self.world_tiles) * (self.lut_size as f64);
        let fy = (f64::from(ty) + 0.5) / f64::from(self.world_tiles) * (self.lut_size as f64);
        self.sample_lut_raw(fx.floor() as i32, fy.floor() as i32)
    }

    pub fn sample_lut_biome_weights(&self, tx: i32, ty: i32) -> BiomeWeights {
        let fx =
            (f64::from(tx) + 0.5) / f64::from(self.world_tiles) * (self.lut_size as f64) - 0.5;
        let fy =
            (f64::from(ty) + 0.5) / f64::from(self.world_tiles) * (self.lut_size as f64) - 0.5;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let mut ux = fx - f64::from(x0);
        let mut uy = fy - f64::from(y0);
        ux = ux * ux * (3.0 - 2.0 * ux);
        uy = uy * uy * (3.0 - 2.0 * uy);
        let c00 = self.sample_lut_raw(x0, y0).cls;
        let c10 = self.sample_lut_raw(x0 + 1, y0).cls;
        let c01 = self.sample_lut_raw(x0, y0 + 1).cls;
        let c11 = self.sample_lut_raw(x0 + 1, y0 + 1).cls;
        let w00 = (1.0 - ux) * (1.0 - uy);
        let w10 = ux * (1.0 - uy);
        let w01 = (1.0 - ux) * uy;
        let w11 = ux * uy;
        let deep_sea_w = (if c00 == LUT_DEEP_SEA { w00 } else { 0.0 })
            + (if c10 == LUT_DEEP_SEA { w10 } else { 0.0 })
            + (if c01 == LUT_DEEP_SEA { w01 } else { 0.0 })
            + (if c11 == LUT_DEEP_SEA { w11 } else { 0.0 });
        let mut shallow_w = (if c00 == LUT_SHALLOW_SEA { w00 } else { 0.0 })
            + (if c10 == LUT_SHALLOW_SEA { w10 } else { 0.0 })
            + (if c01 == LUT_SHALLOW_SEA { w01 } else { 0.0 })
            + (if c11 == LUT_SHALLOW_SEA { w11 } else { 0.0 });
        let mut sand_w = (if c00 == LUT_SAND { w00 } else { 0.0 })
            + (if c10 == LUT_SAND { w10 } else { 0.0 })
            + (if c01 == LUT_SAND { w01 } else { 0.0 })
            + (if c11 == LUT_SAND { w11 } else { 0.0 });
        let forest_w = (if c00 == LUT_FOREST { w00 } else { 0.0 })
            + (if c10 == LUT_FOREST { w10 } else { 0.0 })
            + (if c01 == LUT_FOREST { w01 } else { 0.0 })
            + (if c11 == LUT_FOREST { w11 } else { 0.0 });
        let mtn_w = (if c00 == LUT_MOUNTAIN {
            w00
        } else if c00 == LUT_HIGHLAND {
            w00 * 0.52
        } else {
            0.0
        }) + (if c10 == LUT_MOUNTAIN {
            w10
        } else if c10 == LUT_HIGHLAND {
            w10 * 0.52
        } else {
            0.0
        }) + (if c01 == LUT_MOUNTAIN {
            w01
        } else if c01 == LUT_HIGHLAND {
            w01 * 0.52
        } else {
            0.0
        }) + (if c11 == LUT_MOUNTAIN {
            w11
        } else if c11 == LUT_HIGHLAND {
            w11 * 0.52
        } else {
            0.0
        });
        let mut water_w = deep_sea_w + shallow_w;

        let wgh_dx = f64::from(tx - 28558);
        let wgh_dy = f64::from(ty - 18199);
        if wgh_dx > 9.0 && wgh_dx < 96.0 && wgh_dy.abs() < 92.0 {
            let wgh_sig_y = if wgh_dy <= 0.0 { 22.0 } else { 36.0 };
            let cove_y = (-(wgh_dy * wgh_dy) / (2.0 * wgh_sig_y * wgh_sig_y)).exp();
            let cove_x = ((wgh_dx - 11.2) / 5.5).clamp(0.0, 1.0);
            let cove_w = cove_y * cove_x * 0.94;
            if cove_w > shallow_w {
                shallow_w = cove_w.min(1.0);
                water_w = (deep_sea_w + shallow_w).min(1.0);
            }
        }

        let port_coves: [[f64; 5]; 3] = [
            [20226.0, 19625.0, 0.0, 1.0, 11.6],
            [6867.0, 10544.0, -1.0, 0.0, 13.6],
            [17749.0, 4165.0, 0.0, -1.0, 11.6],
        ];
        for pc in &port_coves {
            let pdx = f64::from(tx) - pc[0];
            let pdy = f64::from(ty) - pc[1];
            let fwd = pdx * pc[2] + pdy * pc[3];
            let lat = (pdx * pc[3] - pdy * pc[2]).abs();
            if fwd > pc[4] - 6.0 && fwd < 238.0 && lat < 110.0 {
                let sig = 16.5 + (fwd - pc[4]).max(0.0) * 0.24;
                let lat_g = (-(lat * lat) / (2.0 * sig * sig)).exp();
                let fwd_ramp = ((fwd - pc[4]) / 4.8).clamp(0.0, 1.0);
                let p_cove_w = lat_g * fwd_ramp * 0.95;
                if p_cove_w > shallow_w {
                    shallow_w = p_cove_w.min(1.0);
                    water_w = (deep_sea_w + shallow_w).min(1.0);
                }
                let sand_sig = sig * 1.48;
                let sand_apron = (-(lat * lat) / (2.0 * sand_sig * sand_sig)).exp()
                    * ((fwd - (pc[4] - 3.5)) / 5.5).clamp(0.0, 1.0)
                    * 0.85;
                if sand_apron > sand_w {
                    sand_w = sand_apron.min(1.0);
                }
            }
        }

        BiomeWeights {
            deep_sea_w,
            shallow_w,
            water_w,
            sand_w,
            forest_w,
            mtn_w,
        }
    }

    #[inline]
    pub fn sample_lut_elev(&self, tx: f64, ty: f64) -> f64 {
        let fx = (tx + 0.5) / f64::from(self.world_tiles) * (self.lut_size as f64) - 0.5;
        let fy = (ty + 0.5) / f64::from(self.world_tiles) * (self.lut_size as f64) - 0.5;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let mut ux = fx - f64::from(x0);
        let mut uy = fy - f64::from(y0);
        ux = ux * ux * (3.0 - 2.0 * ux);
        uy = uy * uy * (3.0 - 2.0 * uy);
        let e00 = f64::from(self.sample_lut_raw(x0, y0).elev);
        let e10 = f64::from(self.sample_lut_raw(x0 + 1, y0).elev);
        let e01 = f64::from(self.sample_lut_raw(x0, y0 + 1).elev);
        let e11 = f64::from(self.sample_lut_raw(x0 + 1, y0 + 1).elev);
        (e00 * (1.0 - ux) * (1.0 - uy)
            + e10 * ux * (1.0 - uy)
            + e01 * (1.0 - ux) * uy
            + e11 * ux * uy)
            / 255.0
    }

    #[inline]
    pub fn is_smooth_water_at(&self, tx: i32, ty: i32) -> bool {
        let bw = self.sample_lut_biome_weights(tx, ty);
        let cw = (smooth_noise(f64::from(tx), f64::from(ty), 42.0, 173) - 0.5) * 0.22
            + (smooth_noise(f64::from(tx), f64::from(ty), 15.0, 211) - 0.5) * 0.08;
        (bw.water_w + cw) > 0.50
    }

    pub fn has_world_prop_within(&self, htx: i32, hty: i32, radius: f64) -> bool {
        if self.prop_buckets.is_empty() {
            return false;
        }
        let min_tx = f64::from(htx) - 0.8;
        let min_ty = f64::from(hty) - 0.8;
        let max_tx = f64::from(htx) + 1.8;
        let max_ty = f64::from(hty) + 1.8;
        let min_bx = (min_tx / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
        let max_bx = (max_tx / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
        let min_by = (min_ty / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
        let max_by = (max_ty / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
        let cx = f64::from(htx) + 0.5;
        let cy = f64::from(hty) + 0.5;
        for by in min_by..=max_by {
            for bx in min_bx..=max_bx {
                if let Some(arr) = self.prop_buckets.get(&(bx, by)) {
                    for p in arr {
                        if p.tx >= min_tx
                            && p.tx <= max_tx
                            && p.ty >= min_ty
                            && p.ty <= max_ty
                            && (cx - p.tx).hypot(cy - p.ty) < radius
                        {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

fn resolve_asset_path(rel: &str) -> std::path::PathBuf {
    let direct = Path::new(rel);
    if direct.exists() {
        return direct.to_path_buf();
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    manifest
}

fn serialize_blueprint_json(bp: &Town5mBlueprint) -> Value {
    let tiles: Vec<Value> = bp
        .tiles
        .entries
        .iter()
        .map(|&((tx, ty), rec)| {
            json!([
                tx,
                ty,
                rec.g.map(i32::from).unwrap_or(-1),
                rec.ov,
                rec.bld,
                rec.door,
                if rec.outer { 1 } else { 0 }
            ])
        })
        .collect();
    let labels: Vec<Value> = bp
        .labels
        .entries
        .iter()
        .map(|(k, v)| json!([k, v]))
        .collect();
    let permanent_doors: Vec<Value> = bp
        .permanent_doors
        .entries
        .iter()
        .map(|(k, d)| json!([k, d]))
        .collect();
    let landmark_sprites: Vec<Value> = bp
        .landmark_sprites
        .entries
        .iter()
        .map(|(k, sp)| json!([k, sp]))
        .collect();
    let house_sprites: Vec<Value> = bp
        .house_sprites
        .entries
        .iter()
        .map(|(k, sp)| json!([k, sp]))
        .collect();
    let shop_coords: Vec<Value> = bp
        .shop_coords
        .entries
        .iter()
        .map(|(k, xy)| json!([k, xy]))
        .collect();
    let shop_doors_by_key: Vec<Value> = bp
        .shop_doors_by_key
        .entries
        .iter()
        .map(|(k, d)| json!([k, d]))
        .collect();

    json!({
        "slug": bp.slug,
        "name": bp.name,
        "cx": bp.cx,
        "cy": bp.cy,
        "isForestTown": bp.is_forest_town,
        "minTx": bp.min_tx,
        "maxTx": bp.max_tx,
        "minTy": bp.min_ty,
        "maxTy": bp.max_ty,
        "tiles": tiles,
        "labels": labels,
        "permanentDoors": permanent_doors,
        "landmarkSprites": landmark_sprites,
        "houseSprites": house_sprites,
        "shopCoords": shop_coords,
        "shopDoorsByKey": shop_doors_by_key,
        "decorProps": bp.decor_props,
        "houses": bp.houses,
    })
}

fn index_polyline_buckets(
    buckets: &mut HashMap<(i32, i32), Vec<PolySeg5m>>,
    pts: &[[f64; 2]],
    width_tiles: f64,
    bucket_size: f64,
    pad: f64,
) {
    if pts.len() < 2 {
        return;
    }
    for i in 0..(pts.len() - 1) {
        let [ax, ay] = pts[i];
        let [bx, by] = pts[i + 1];
        let min_bx = ((ax.min(bx) - pad) / bucket_size).floor() as i32;
        let max_bx = ((ax.max(bx) + pad) / bucket_size).floor() as i32;
        let min_by = ((ay.min(by) - pad) / bucket_size).floor() as i32;
        let max_by = ((ay.max(by) + pad) / bucket_size).floor() as i32;
        let seg = PolySeg5m {
            ax,
            ay,
            bx,
            by,
            width_tiles,
        };
        for byi in min_by..=max_by {
            for bxi in min_bx..=max_bx {
                buckets.entry((bxi, byi)).or_default().push(seg);
            }
        }
    }
}

fn compile_town_5m_world() -> CompiledTown5mWorld {
    let world_path = resolve_asset_path("web/data/island-5m-world.json");
    let lut_path = resolve_asset_path("web/maps/tiles5m/terrain_lut.png");

    let world_text = std::fs::read_to_string(&world_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", world_path.display()));
    let doc: World5mDocRaw = serde_json::from_str(&world_text)
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", world_path.display()));
    let lut_bytes = std::fs::read(&lut_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", lut_path.display()));
    let (lut_w, lut_h, lut_rgb) = decode_png_rgb(&lut_bytes)
        .unwrap_or_else(|e| panic!("failed to decode {}: {e}", lut_path.display()));
    assert_eq!(
        lut_w, doc.lut_size,
        "terrain_lut.png width mismatch with island-5m-world.json"
    );
    assert_eq!(
        lut_h, doc.lut_size,
        "terrain_lut.png height mismatch with island-5m-world.json"
    );

    let mut prop_buckets: HashMap<(i32, i32), Vec<World5mPropColl>> = HashMap::new();
    for p in &doc.props {
        let bx = (p.tx / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
        let by = (p.ty / f64::from(PROP_BUCKET_SIZE)).floor() as i32;
        prop_buckets.entry((bx, by)).or_default().push(World5mPropColl {
            tx: p.tx,
            ty: p.ty,
            collide_m: p.collide_m,
        });
    }

    let mut pass_buckets: HashMap<(i32, i32), Vec<PolySeg5m>> = HashMap::new();
    for hw in &doc.highways {
        index_polyline_buckets(&mut pass_buckets, &hw.points, 1.0, 128.0, 5.0);
    }

    let mut river_buckets: HashMap<(i32, i32), Vec<PolySeg5m>> = HashMap::new();
    for rv in &doc.rivers {
        let rw = rv.width_tiles.unwrap_or(3.0);
        index_polyline_buckets(&mut river_buckets, &rv.points, rw, 128.0, rw + 2.0);
    }

    let mut special_sites = Vec::new();
    for cell in &doc.cells {
        let Some([cx, cy]) = cell.center_tile else {
            continue;
        };
        if cell.cell_id == 4529 {
            special_sites.push(SpecialSite5m {
                kind: SpecialSiteKind5m::CoalPit,
                tx: cx,
                ty: cy,
                seed: 4529,
            });
        } else if cell.title.contains("封村") || cell.title.contains("舊址") {
            special_sites.push(SpecialSite5m {
                kind: SpecialSiteKind5m::Ruin,
                tx: cx,
                ty: cy,
                seed: cell.cell_id,
            });
        }
    }

    let lut_view = Terrain5mLut {
        world_tiles: doc.world_tiles,
        lut_size: doc.lut_size,
        lut_rgb: &lut_rgb,
        prop_buckets: &prop_buckets,
    };

    let mut blueprints = Vec::with_capacity(doc.towns.len());
    let mut blueprint_by_slug = HashMap::with_capacity(doc.towns.len());
    let mut town_by_slug = HashMap::with_capacity(doc.towns.len());
    let mut town_by_cell_id = HashMap::with_capacity(doc.towns.len());
    let mut town_spatial: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for town in &doc.towns {
        let bp = match town.slug.as_str() {
            "white_gull_harbor" => build_white_gull_harbor_blueprint(town),
            "gull_tail_port" => build_gull_tail_port_blueprint(town, &lut_view),
            "west_strait_ferry" => build_west_strait_ferry_blueprint(town, &lut_view),
            "greypine_post" => build_greypine_post_blueprint(town, &lut_view),
            "north_cape_beacon" => build_north_cape_beacon_blueprint(town, &lut_view),
            _ => build_rural_village_blueprint(town, &lut_view),
        };
        let idx = blueprints.len();
        blueprint_by_slug.insert(bp.slug.clone(), idx);
        town_by_slug.insert(town.slug.clone(), idx);
        town_by_cell_id.insert(town.cell_id, idx);
        let sbx = town.tile[0].div_euclid(1024);
        let sby = town.tile[1].div_euclid(1024);
        town_spatial.entry((sbx, sby)).or_default().push(idx);
        blueprints.push(bp);
    }

    let bp_values: Vec<Value> = blueprints.iter().map(serialize_blueprint_json).collect();
    let canonical_bytes = serde_json::to_vec(&bp_values).unwrap_or_default();
    let digest = Sha256::digest(&canonical_bytes);
    let version_hash = format!("{digest:x}");
    let short_ver = &version_hash[..16];

    let payload = json!({
        "ok": true,
        "version": short_ver,
        "sha256": version_hash,
        "town_count": blueprints.len(),
        "blueprints": bp_values,
    });
    let payload_json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());

    CompiledTown5mWorld {
        world_tiles: doc.world_tiles,
        world_span_km: doc.world_span_km,
        bounds: doc.bounds,
        lut_size: doc.lut_size,
        lut_rgb,
        prop_buckets,
        pass_buckets,
        river_buckets,
        special_sites,
        towns: doc.towns,
        town_by_slug,
        town_by_cell_id,
        town_spatial,
        blueprints,
        blueprint_by_slug,
        version_hash,
        payload_json,
    }
}

/// 取得全域單例之伺服器權威 5m 城鎮幾何與藍圖表（啟動或首查時一次編譯快取）。
pub fn compiled_town_5m_world() -> &'static CompiledTown5mWorld {
    TOWN_5M_WORLD_CACHE.get_or_init(compile_town_5m_world)
}

impl CompiledTown5mWorld {
    #[inline]
    pub fn lut_view(&self) -> Terrain5mLut<'_> {
        Terrain5mLut {
            world_tiles: self.world_tiles,
            lut_size: self.lut_size,
            lut_rgb: &self.lut_rgb,
            prop_buckets: &self.prop_buckets,
        }
    }

    #[inline]
    pub fn az_to_tile(&self, pos: [f64; 2]) -> [f64; 2] {
        let cx = (self.bounds.min_x + self.bounds.max_x) * 0.5;
        let cy = (self.bounds.min_y + self.bounds.max_y) * 0.5;
        let span = self.world_span_km;
        let u = (pos[0] - (cx - span * 0.5)) / span;
        let v = (pos[1] - (cy - span * 0.5)) / span;
        let max_t = f64::from(self.world_tiles - 10);
        [
            (u * f64::from(self.world_tiles)).clamp(10.0, max_t),
            (v * f64::from(self.world_tiles)).clamp(10.0, max_t),
        ]
    }

    /// 查詢指定 5m 座標是否落入任何聚落藍圖格（使用空間分桶 O(1) 查詢）。
    pub fn town_tile_at(&self, tx: i32, ty: i32) -> Option<Town5mTile> {
        let bx = tx.div_euclid(1024);
        let by = ty.div_euclid(1024);
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if let Some(indices) = self.town_spatial.get(&(bx + dx, by + dy)) {
                    for &idx in indices {
                        let bp = &self.blueprints[idx];
                        if tx >= bp.min_tx && tx <= bp.max_tx && ty >= bp.min_ty && ty <= bp.max_ty
                        {
                            if let Some(rec) = bp.tiles.get(tx, ty) {
                                return Some(*rec);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// 判斷指定 5m 格是否被聚落建築量體或石牆阻擋視線／通行。
    pub fn is_blocked_by_town_building_or_wall(&self, tx: i32, ty: i32) -> bool {
        self.town_tile_at(tx, ty)
            .is_some_and(|t| t.bld != BLD_NONE || (t.ov & OV_WALL) != 0)
    }
}
