//! 銀鷗島 1m×1m 室內空間權威幾何生成器（原前端 `island-indoor-engine.js` 15 種建築原型 1:1 收歸 Rust）：
//! - 地板層（`fl`）、牆門窗結構層（`st`）、逐格實體碰撞遮罩（`solid`）、地上家具／道具列表（`props`）、門戶／樓梯（`doors`）皆由伺服器單一生成；
//! - 雙門穿行塔樓（白鷗港北燈塔／南烽火台）直接依據伺服器紀錄之 `enter_side` 決定出生在西門內側或東門內側，徹底消滅前端全域變數偷渡；
//! - 家具物件綁定與可達地板洪泛（不穿透關閉的客房隔間門）由伺服器算完隨快照下發，前端純粹負責繪製與遙控。

use std::collections::{HashSet, VecDeque};

use serde::Serialize;

use super::indoor_1m_archetypes::{
    build_beacon_tower, build_carriage, build_civic_hall, build_dungeon, build_forge,
    build_herb_hall, build_house, build_house_vacant, build_lighthouse, build_tally_house,
    build_workshop,
};
use super::types::{SpatialNodeDef, UnifiedMindBody, WorldStaticDoc};

pub const FL_VOID: u8 = 0;
pub const FL_PLANK: u8 = 1;
pub const FL_PLANK_DUSTY: u8 = 2;
pub const FL_STONE: u8 = 3;
pub const FL_COBBLE: u8 = 4;
pub const FL_DUNGEON: u8 = 5;

pub const ST_NONE: u8 = 0;
pub const ST_WALL_STONE: u8 = 1;
pub const ST_WALL_WOOD: u8 = 2;
pub const ST_WALL_ROCK: u8 = 3;
pub const ST_WINDOW: u8 = 4;
pub const ST_DOOR: u8 = 5;
pub const ST_ARCH: u8 = 6;

pub fn is_wall_struct(st: u8) -> bool {
    matches!(st, ST_WALL_STONE | ST_WALL_WOOD | ST_WALL_ROCK | ST_WINDOW)
}

fn fnv1a_32(s: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for b in s.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16_777_619);
    }
    h
}

pub fn short_indoor_label(name: &str) -> String {
    let trimmed = name.trim();
    if let Some((_, tail)) = trimmed.rsplit_once('・')
        && !tail.trim().is_empty()
    {
        return tail.trim().to_string();
    }
    if trimmed.is_empty() {
        "門戶".to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct IndoorPropSpec {
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub solid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bound_object_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndoorDoorSpec {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub to: String,
    pub label: String,
    pub is_main_exit: bool,
    pub is_stairs: bool,
    pub dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndoorObjectPlacement {
    pub id: String,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub stand_x: f32,
    pub stand_y: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prop_idx: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct IndoorRoomLayout {
    pub node_id: String,
    pub archetype: &'static str,
    pub theme: &'static str,
    pub w: i32,
    pub h: i32,
    pub fl: Vec<u8>,
    pub st: Vec<u8>,
    pub solid: Vec<u8>,
    pub props: Vec<IndoorPropSpec>,
    pub doors: Vec<IndoorDoorSpec>,
    pub spawn: [f32; 2],
    pub npc_spots: Vec<[f32; 2]>,
    pub obj_spots: Vec<[f32; 2]>,
}

#[derive(Debug, Clone)]
pub(super) struct IndoorExitInfo {
    pub(super) to: String,
    pub(super) to_name: String,
    pub(super) to_indoor: bool,
    pub(super) to_kind: String,
    pub(super) dir: String,
}

impl IndoorRoomLayout {
    pub(super) fn create(node_id: &str, archetype: &'static str, w: i32, h: i32, base_floor: u8, wall_kind: u8) -> Self {
        let total = (w * h) as usize;
        let mut fl = vec![base_floor; total];
        let mut st = vec![ST_NONE; total];
        let mut solid = vec![0_u8; total];
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                fl[idx] = base_floor;
                if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                    st[idx] = wall_kind;
                    solid[idx] = 1;
                }
            }
        }
        Self {
            node_id: node_id.to_string(),
            archetype,
            theme: "warm",
            w,
            h,
            fl,
            st,
            solid,
            props: Vec::new(),
            doors: Vec::new(),
            spawn: [(w / 2) as f32 + 0.5, (h as f32) - 2.5],
            npc_spots: Vec::new(),
            obj_spots: Vec::new(),
        }
    }

    pub(super) fn set_fl(&mut self, x: i32, y: i32, v: u8) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.fl[(y * self.w + x) as usize] = v;
        }
    }

    pub(super) fn fill_fl(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, v: u8) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set_fl(x, y, v);
            }
        }
    }

    pub(super) fn set_st(&mut self, x: i32, y: i32, v: u8) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let idx = (y * self.w + x) as usize;
            self.st[idx] = v;
            self.solid[idx] = u8::from(is_wall_struct(v));
        }
    }

    pub(super) fn fill_st(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, v: u8) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set_st(x, y, v);
            }
        }
    }

    pub(super) fn mark_solid(&mut self, x: i32, y: i32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.solid[(y * self.w + x) as usize] = 1;
        }
    }

    pub(super) fn add_prop(
        &mut self,
        kind: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        dir: &str,
        color: Option<&str>,
        solid: bool,
    ) {
        if solid {
            let x0 = x.floor() as i32;
            let y0 = y.floor() as i32;
            let x1 = (x + w).ceil() as i32;
            let y1 = (y + h).ceil() as i32;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    self.mark_solid(xx, yy);
                }
            }
        }
        self.props.push(IndoorPropSpec {
            kind: kind.to_string(),
            x,
            y,
            w,
            h,
            dir: dir.to_string(),
            color: color.map(ToString::to_string),
            solid,
            bound_object_id: None,
        });
    }

    pub(super) fn add_unit_prop(&mut self, kind: &str, x: i32, y: i32, solid: bool) {
        self.add_prop(kind, x as f32, y as f32, 1.0, 1.0, "S", None, solid);
    }

    pub fn get_fl(&self, x: i32, y: i32) -> u8 {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.fl[(y * self.w + x) as usize]
        } else {
            FL_VOID
        }
    }

    pub fn get_st(&self, x: i32, y: i32) -> u8 {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.st[(y * self.w + x) as usize]
        } else {
            ST_WALL_STONE
        }
    }

    pub fn is_solid(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            true
        } else {
            self.solid[(y * self.w + x) as usize] != 0
        }
    }

    pub fn is_tile_walkable(&self, tx: i32, ty: i32) -> bool {
        if tx < 0 || ty < 0 || tx >= self.w || ty >= self.h {
            return false;
        }
        if self.get_fl(tx, ty) == FL_VOID || self.get_st(tx, ty) == ST_DOOR {
            return false;
        }
        !self.is_solid(tx, ty)
    }

    pub fn find_nearest_walkable(&self, sx: f32, sy: f32) -> [f32; 2] {
        let bx = (sx.floor() as i32).clamp(0, self.w - 1);
        let by = (sy.floor() as i32).clamp(0, self.h - 1);
        if self.is_tile_walkable(bx, by) {
            return [bx as f32 + 0.5, by as f32 + 0.5];
        }
        let max_rad = self.w.max(self.h);
        for rad in 1..=max_rad {
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    if dx.abs() != rad && dy.abs() != rad {
                        continue;
                    }
                    if self.is_tile_walkable(bx + dx, by + dy) {
                        return [(bx + dx) as f32 + 0.5, (by + dy) as f32 + 0.5];
                    }
                }
            }
        }
        [self.w as f32 * 0.5, self.h as f32 * 0.5]
    }
}

pub fn classify_indoor_archetype(node: &SpatialNodeDef) -> &'static str {
    let nid = node.id.as_str();
    let kind = node.kind.as_str();
    if node.dungeon || kind == "dungeon" || nid.starts_with("oi:dng_pit:") {
        return "dungeon";
    }
    if nid.contains(":saltwave_shack") {
        return "saltwave_shack";
    }
    if nid.contains(":grain_market_hall") {
        return "grain_market_hall";
    }
    if nid.contains(":tidewatch_teahouse") {
        return "tidewatch_teahouse";
    }
    if nid.contains(":rusty_anchor_tavern") || nid.contains(":tavern") {
        return "tavern_1f";
    }
    if nid.contains(":inn_upstairs") {
        return "inn_upstairs";
    }
    if kind == "inn_room" || nid.contains(":inn_room_") {
        return "inn_room";
    }
    if nid.contains(":bal_forge") {
        return "forge";
    }
    if nid.contains(":gale_carriage") {
        return "carriage";
    }
    if nid.contains(":tally_house") {
        return "tally_house";
    }
    if nid.contains(":herb_hall") {
        return "herb_hall";
    }
    if nid.contains(":workshop") {
        return "workshop";
    }
    if kind == "lighthouse" || nid.contains(":north_lighthouse") || nid.contains(":lighthouse") {
        return "lighthouse";
    }
    if kind == "beacon_tower" || nid.contains(":south_beacon") || nid.contains(":watchtower") {
        return "beacon_tower";
    }
    if kind == "civic" || nid.contains(":civic_hall") {
        return "civic_hall";
    }
    if kind == "house_vacant" {
        return "house_vacant";
    }
    "house"
}

fn collect_node_exits(
    doc: &WorldStaticDoc,
    node: &SpatialNodeDef,
    viewer: Option<&UnifiedMindBody>,
) -> Vec<IndoorExitInfo> {
    let mut exits = Vec::new();
    for ex in &node.exits {
        let dst = doc.nodes.get(&ex.to);
        exits.push(IndoorExitInfo {
            to: ex.to.clone(),
            to_name: dst
                .map(|d| d.name.clone())
                .unwrap_or_else(|| ex.to.clone()),
            to_indoor: dst.is_some_and(|d| d.indoor || d.dungeon),
            to_kind: dst.map(|d| d.kind.clone()).unwrap_or_default(),
            dir: ex.dir.clone(),
        });
    }
    if let Some(v) = viewer
        && let Some(hid) = doc.hidden_entrances.get(&node.id)
        && v.unlocked_secrets.contains(&node.id)
    {
        let dst = doc.nodes.get(&hid.target);
        exits.push(IndoorExitInfo {
            to: hid.target.clone(),
            to_name: hid.to_name.clone(),
            to_indoor: dst.is_some_and(|d| d.indoor || d.dungeon),
            to_kind: dst.map(|d| d.kind.clone()).unwrap_or_default(),
            dir: hid.dir.clone(),
        });
    }
    exits
}

/// 依節點、玩家家俱與進門方位生成 1m×1m 權威室內格局（15 種原型 1:1 對齊）。
pub fn build_indoor_room_layout(
    doc: &WorldStaticDoc,
    node: &SpatialNodeDef,
    viewer: Option<&UnifiedMindBody>,
    enter_side: Option<&str>,
) -> IndoorRoomLayout {
    let nid = node.id.as_str();
    let h = fnv1a_32(nid);
    let arch = classify_indoor_archetype(node);
    let exits = collect_node_exits(doc, node, viewer);
    let outdoor_exits: Vec<&IndoorExitInfo> = exits.iter().filter(|e| !e.to_indoor).collect();
    let indoor_exits: Vec<&IndoorExitInfo> = exits.iter().filter(|e| e.to_indoor).collect();
    let main_exit = outdoor_exits.first().copied().or_else(|| exits.first());

    let mut g = match arch {
        "tavern_1f" => build_tavern_1f(nid, main_exit, &indoor_exits),
        "saltwave_shack" => build_saltwave_shack(nid, main_exit),
        "grain_market_hall" => build_grain_market_hall(nid, main_exit),
        "tidewatch_teahouse" => build_tidewatch_teahouse(nid, main_exit),
        "inn_upstairs" => build_inn_upstairs(nid, main_exit, &exits),
        "inn_room" => build_inn_room(nid, main_exit),
        "forge" => build_forge(nid, main_exit),
        "carriage" => build_carriage(nid, main_exit),
        "tally_house" => build_tally_house(nid, main_exit),
        "herb_hall" => build_herb_hall(nid, main_exit),
        "workshop" => build_workshop(nid, main_exit),
        "civic_hall" => build_civic_hall(nid, main_exit),
        "dungeon" => build_dungeon(nid, &exits),
        "lighthouse" => build_lighthouse(nid, main_exit, enter_side),
        "beacon_tower" => build_beacon_tower(nid, main_exit, enter_side),
        "house_vacant" => build_house_vacant(nid, main_exit),
        _ => build_house(nid, h, main_exit, viewer),
    };

    // 補齊未映射出口
    let mut mapped_to: HashSet<String> = g.doors.iter().map(|d| d.to.clone()).collect();
    for ex in &exits {
        if mapped_to.contains(&ex.to) {
            continue;
        }
        for dx in 2..(g.w - 2) {
            if g.get_st(dx, g.h - 1) != ST_DOOR && !g.is_solid(dx, g.h - 2) {
                g.set_st(dx, g.h - 1, ST_DOOR);
                g.doors.push(IndoorDoorSpec {
                    x: dx,
                    y: g.h - 1,
                    w: 1,
                    to: ex.to.clone(),
                    label: short_indoor_label(&ex.to_name),
                    is_main_exit: false,
                    is_stairs: false,
                    dir: "S".to_string(),
                });
                mapped_to.insert(ex.to.clone());
                break;
            }
        }
    }

    g
}

pub(super) fn push_main_door(
    g: &mut IndoorRoomLayout,
    x: i32,
    y: i32,
    w: i32,
    prefix: &str,
    dir: &str,
    main_exit: Option<&IndoorExitInfo>,
) {
    if let Some(ex) = main_exit {
        g.doors.push(IndoorDoorSpec {
            x,
            y,
            w,
            to: ex.to.clone(),
            label: format!("{prefix} · {}", short_indoor_label(&ex.to_name)),
            is_main_exit: true,
            is_stairs: false,
            dir: dir.to_string(),
        });
    }
}

fn build_tavern_1f(
    nid: &str,
    main_exit: Option<&IndoorExitInfo>,
    indoor_exits: &[&IndoorExitInfo],
) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "tavern_1f", 16, 13, FL_PLANK, ST_WALL_STONE);
    g.fill_fl(1, 11, 14, 11, FL_STONE);
    g.set_st(4, 0, ST_WINDOW);
    g.set_st(11, 0, ST_WINDOW);
    g.add_prop("rug", 6.0, 2.1, 4.0, 2.0, "S", Some("red"), false);
    g.add_prop("hearth", 7.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 3.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("bar_l", 2.0, 4.0, 3.0, 5.0, "S", None, false);
    for bx in 2..=4 {
        g.mark_solid(bx, 4);
    }
    g.mark_solid(3, 8);
    g.mark_solid(4, 8);
    for by in 5..=7 {
        g.mark_solid(4, by);
    }
    for &(x, y) in &[(1, 5), (1, 6), (1, 7), (1, 10), (2, 10)] {
        g.add_unit_prop("barrel", x, y, true);
    }
    g.add_unit_prop("crate", 1, 11, true);
    for &(x, y) in &[(5, 5), (5, 6), (5, 7)] {
        g.add_unit_prop("stool", x, y, false);
    }
    for &(tx, ty) in &[(7, 5), (11, 5), (7, 8), (11, 8)] {
        g.add_prop("table", tx as f32, ty as f32, 2.0, 1.0, "S", None, true);
        g.add_unit_prop("stool", tx, ty + 1, false);
        g.add_unit_prop("stool", tx + 1, ty + 1, false);
    }
    g.add_prop("stairs_up", 13.0, 1.0, 2.0, 2.0, "S", None, false);
    let up_ex = indoor_exits
        .iter()
        .copied()
        .find(|e| e.to.contains("inn_upstairs") || e.to_kind == "inn_room")
        .or_else(|| indoor_exits.first().copied());
    if let Some(ex) = up_ex {
        g.doors.push(IndoorDoorSpec {
            x: 13,
            y: 2,
            w: 2,
            to: ex.to.clone(),
            label: format!("上樓 · {}", short_indoor_label(&ex.to_name)),
            is_main_exit: false,
            is_stairs: true,
            dir: "N".to_string(),
        });
    }
    g.set_st(7, 12, ST_DOOR);
    g.set_st(8, 12, ST_DOOR);
    push_main_door(&mut g, 7, 12, 2, "出門", "S", main_exit);
    g.spawn = [7.8, 10.6];
    g.npc_spots = vec![
        [2.6, 6.5],
        [6.5, 4.3],
        [9.5, 5.5],
        [10.5, 8.5],
        [6.5, 8.5],
        [13.5, 6.5],
        [9.5, 10.3],
        [5.5, 10.3],
    ];
    g.obj_spots = vec![[3.5, 5.5], [5.5, 2.5], [10.5, 2.5], [13.5, 10.5]];
    g
}

fn build_saltwave_shack(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let is_south_door = !nid.contains(":white_gull_harbor:");
    let mut g = IndoorRoomLayout::create(nid, "saltwave_shack", 15, 12, FL_PLANK, ST_WALL_STONE);
    g.fill_fl(1, 1, 13, 3, FL_STONE);
    g.set_st(4, 0, ST_WINDOW);
    g.set_st(10, 0, ST_WINDOW);
    g.set_st(14, 3, ST_WINDOW);
    g.set_st(14, 8, ST_WINDOW);
    g.add_prop("hearth", 6.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("counter", 4.0, 3.0, 6.0, 1.0, "S", None, true);
    for &(x, y) in &[(1, 1), (2, 1), (12, 1), (13, 1), (1, 10)] {
        g.add_unit_prop("barrel", x, y, true);
    }
    for &(x, y) in &[(13, 2), (2, 10), (13, 10)] {
        g.add_unit_prop("crate", x, y, true);
    }
    for &(tx, ty) in &[(3, 6), (8, 6), (3, 9), (8, 9)] {
        g.add_prop("table", tx as f32, ty as f32, 2.0, 1.0, "S", None, true);
        g.add_unit_prop("stool", tx, ty - 1, false);
        g.add_unit_prop("stool", tx + 1, ty - 1, false);
        g.add_unit_prop("stool", tx, ty + 1, false);
        g.add_unit_prop("stool", tx + 1, ty + 1, false);
    }
    if is_south_door {
        g.set_st(6, 11, ST_DOOR);
        g.set_st(7, 11, ST_DOOR);
        push_main_door(&mut g, 6, 11, 2, "出門", "S", main_exit);
        g.spawn = [6.8, 9.8];
    } else {
        g.set_st(0, 6, ST_DOOR);
        push_main_door(&mut g, 0, 6, 1, "出門", "W", main_exit);
        g.spawn = [1.8, 6.5];
    }
    g.npc_spots = vec![
        [6.5, 2.2],
        [4.5, 4.4],
        [8.5, 4.4],
        [3.5, 5.4],
        [4.5, 7.4],
        [8.5, 5.4],
        [9.5, 7.4],
        [3.5, 8.4],
        [4.5, 10.4],
        [8.5, 8.4],
        [9.5, 10.4],
        [11.5, 6.5],
        [11.5, 9.5],
        [6.5, 7.5],
    ];
    g.obj_spots = vec![[6.5, 4.4], [1.8, 8.4], [10.5, 4.4]];
    g
}

fn build_grain_market_hall(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let is_tea_grain = nid.contains(":west_strait_ferry:");
    let mut g = IndoorRoomLayout::create(nid, "grain_market_hall", 14, 11, FL_STONE, ST_WALL_STONE);
    g.theme = "stone";
    g.set_st(4, 0, ST_WINDOW);
    g.set_st(9, 0, ST_WINDOW);
    g.add_prop("cabinet", 5.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("chest", 8.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("counter", 4.0, 4.0, 6.0, 1.0, "S", None, true);
    let crates = [
        (1, 1),
        (2, 1),
        (1, 2),
        (1, 4),
        (1, 5),
        (1, 7),
        (1, 8),
        (12, 1),
        (11, 1),
        (12, 2),
        (12, 4),
        (12, 5),
        (12, 7),
        (12, 8),
    ];
    for (idx, &(cx, cy)) in crates.iter().enumerate() {
        g.add_unit_prop(if idx % 3 == 0 { "barrel" } else { "crate" }, cx, cy, true);
    }
    if is_tea_grain {
        g.add_prop("hearth", 2.0, 1.0, 2.0, 1.0, "S", None, true);
        for &(tx, ty) in &[(3, 7), (9, 7)] {
            g.add_prop("table", tx as f32, ty as f32, 2.0, 1.0, "S", None, true);
            g.add_unit_prop("stool", tx, ty + 1, false);
            g.add_unit_prop("stool", tx + 1, ty + 1, false);
        }
    } else {
        g.add_unit_prop("barrel", 2, 9, true);
        g.add_unit_prop("crate", 11, 9, true);
    }
    g.set_st(6, 10, ST_DOOR);
    g.set_st(7, 10, ST_DOOR);
    push_main_door(&mut g, 6, 10, 2, "出門", "S", main_exit);
    g.spawn = [6.8, 8.8];
    g.npc_spots = vec![
        [6.5, 2.8],
        [5.5, 5.5],
        [7.5, 5.5],
        [9.0, 5.5],
        [4.5, 7.2],
        [8.8, 7.2],
        [3.5, 6.2],
        [10.2, 6.2],
    ];
    g.obj_spots = vec![[6.5, 5.5], [4.5, 5.5], [9.5, 5.5]];
    g
}

fn build_tidewatch_teahouse(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let is_west_tea = nid.contains(":greypine_post:");
    let wall = if is_west_tea {
        ST_WALL_WOOD
    } else {
        ST_WALL_STONE
    };
    let mut g = IndoorRoomLayout::create(nid, "tidewatch_teahouse", 15, 12, FL_PLANK, wall);
    g.set_st(4, 0, ST_WINDOW);
    g.set_st(10, 0, ST_WINDOW);
    g.set_st(14, 3, ST_WINDOW);
    g.set_st(14, 9, ST_WINDOW);
    g.add_prop(
        "rug",
        3.0,
        4.5,
        8.0,
        5.0,
        "S",
        Some(if is_west_tea { "ochre" } else { "red" }),
        false,
    );
    g.add_prop("rug", 11.0, 5.5, 2.5, 2.0, "S", Some("ochre"), false);
    g.add_prop("counter", 2.0, 2.0, 5.0, 1.0, "S", None, true);
    g.add_prop("hearth", 8.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 11.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("chest", 1.0, 10.0, 2.0, 1.0, "N", None, true);
    if is_west_tea {
        g.add_unit_prop("crate", 12, 10, true);
        g.add_unit_prop("barrel", 13, 10, true);
    }
    g.add_unit_prop("pillar", 6, 4, true);
    g.add_unit_prop("pillar", 6, 10, true);
    for &(tx, ty) in &[(2, 5), (8, 5), (2, 8), (8, 8)] {
        g.add_prop("table", tx as f32, ty as f32, 2.0, 1.0, "S", None, true);
        g.add_unit_prop("stool", tx, ty + 1, false);
        g.add_unit_prop("stool", tx + 1, ty + 1, false);
        g.add_unit_prop("stool", tx, ty - 1, false);
    }
    if is_west_tea {
        g.set_st(6, 11, ST_DOOR);
        g.set_st(7, 11, ST_DOOR);
        push_main_door(&mut g, 6, 11, 2, "出門", "S", main_exit);
        g.spawn = [6.8, 9.8];
    } else {
        g.set_st(14, 6, ST_DOOR);
        push_main_door(&mut g, 14, 6, 1, "出門", "E", main_exit);
        g.spawn = [12.4, 6.5];
    }
    g.npc_spots = vec![
        [4.5, 1.4],
        [4.5, 3.5],
        [2.5, 6.4],
        [3.5, 6.4],
        [8.5, 6.4],
        [9.5, 6.4],
        [2.5, 9.4],
        [3.5, 9.4],
        [8.5, 9.4],
        [9.5, 9.4],
        [11.5, 4.5],
        [11.5, 8.5],
    ];
    g.obj_spots = vec![[4.5, 3.5], [9.5, 6.4], [8.5, 3.5]];
    g
}

fn build_inn_upstairs(
    nid: &str,
    main_exit: Option<&IndoorExitInfo>,
    exits: &[IndoorExitInfo],
) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "inn_upstairs", 16, 13, FL_PLANK, ST_WALL_STONE);
    g.add_prop("rug", 3.0, 6.0, 10.0, 1.0, "S", Some("red"), false);
    g.add_prop("cabinet", 1.0, 5.0, 1.0, 2.0, "E", None, true);
    g.fill_st(1, 4, 14, 4, ST_WALL_WOOD);
    g.fill_st(1, 8, 14, 8, ST_WALL_WOOD);
    g.fill_st(5, 1, 5, 4, ST_WALL_WOOD);
    g.fill_st(10, 1, 10, 4, ST_WALL_WOOD);
    g.fill_st(5, 8, 5, 11, ST_WALL_WOOD);
    g.fill_st(10, 8, 10, 11, ST_WALL_WOOD);

    let specs: &[((i32, i32), (f32, f32, f32, f32, &str), (f32, f32, f32, f32, &str), &str)] = &[
        ((3, 4), (1.0, 1.0, 1.0, 2.0, "S"), (3.0, 1.0, 2.0, 1.0, "S"), "N"),
        ((8, 4), (6.0, 1.0, 1.0, 2.0, "S"), (8.0, 1.0, 2.0, 1.0, "S"), "N"),
        ((12, 4), (11.0, 1.0, 1.0, 2.0, "S"), (13.0, 1.0, 2.0, 1.0, "S"), "N"),
        ((3, 8), (1.0, 10.0, 1.0, 2.0, "N"), (3.0, 11.0, 2.0, 1.0, "N"), "S"),
        ((8, 8), (6.0, 10.0, 1.0, 2.0, "N"), (8.0, 11.0, 2.0, 1.0, "N"), "S"),
        ((12, 8), (11.0, 10.0, 1.0, 2.0, "N"), (13.0, 11.0, 2.0, 1.0, "N"), "S"),
    ];
    let mut room_exits: Vec<&IndoorExitInfo> = exits
        .iter()
        .filter(|e| e.to_kind == "inn_room" || e.to.contains("inn_room_"))
        .collect();
    room_exits.sort_by(|a, b| a.to.cmp(&b.to));
    for (ri, &(door_xy, bed, cab, dir)) in specs.iter().enumerate() {
        g.set_st(door_xy.0, door_xy.1, ST_DOOR);
        g.add_prop("bed", bed.0, bed.1, bed.2, bed.3, bed.4, None, true);
        g.add_prop("cabinet", cab.0, cab.1, cab.2, cab.3, cab.4, None, true);
        if let Some(ex) = room_exits.get(ri) {
            g.doors.push(IndoorDoorSpec {
                x: door_xy.0,
                y: door_xy.1,
                w: 1,
                to: ex.to.clone(),
                label: short_indoor_label(&ex.to_name),
                is_main_exit: false,
                is_stairs: false,
                dir: dir.to_string(),
            });
        }
    }
    g.add_prop("stairs_dn", 14.0, 6.0, 1.0, 2.0, "S", None, false);
    let down_ex = exits
        .iter()
        .find(|e| e.to.contains("tavern") || !e.to_indoor)
        .or(main_exit);
    if let Some(ex) = down_ex {
        g.doors.push(IndoorDoorSpec {
            x: 14,
            y: 6,
            w: 1,
            to: ex.to.clone(),
            label: format!("下樓 · {}", short_indoor_label(&ex.to_name)),
            is_main_exit: true,
            is_stairs: true,
            dir: "E".to_string(),
        });
    }
    g.spawn = [12.5, 6.5];
    g.npc_spots = vec![[9.5, 6.5], [6.5, 6.5], [4.5, 6.5], [11.5, 5.5]];
    g.obj_spots = vec![[2.5, 5.5], [2.5, 7.5], [12.5, 5.5]];
    g
}

fn build_inn_room(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "inn_room", 9, 8, FL_PLANK, ST_WALL_STONE);
    g.set_st(3, 0, ST_WINDOW);
    g.set_st(5, 0, ST_WINDOW);
    g.add_prop("rug", 3.0, 2.0, 3.0, 4.0, "S", Some("ochre"), false);
    g.add_prop("bed", 1.0, 1.0, 1.0, 2.0, "S", None, true);
    g.add_prop("chest", 6.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 1.0, 6.0, 2.0, 1.0, "N", None, true);
    g.add_prop("table", 6.0, 4.0, 2.0, 1.0, "S", None, true);
    g.add_unit_prop("stool", 6, 5, false);
    g.set_st(4, 7, ST_DOOR);
    push_main_door(&mut g, 4, 7, 1, "出房", "S", main_exit);
    g.spawn = [4.5, 6.2];
    g.npc_spots = vec![[3.5, 3.5], [4.5, 2.5]];
    g.obj_spots = vec![[5.5, 2.5], [2.5, 2.5], [5.5, 5.5]];
    g
}

fn collect_reachable_floor(g: &IndoorRoomLayout) -> HashSet<(i32, i32)> {
    let mut reach = HashSet::new();
    let sp = g.find_nearest_walkable(g.spawn[0], g.spawn[1]);
    let sx = sp[0].floor() as i32;
    let sy = sp[1].floor() as i32;
    let mut q = VecDeque::new();
    reach.insert((sx, sy));
    q.push_back((sx, sy));
    while let Some((cx, cy)) = q.pop_front() {
        for &(dx, dy) in &[(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let nx = cx + dx;
            let ny = cy + dy;
            if reach.contains(&(nx, ny)) || !g.is_tile_walkable(nx, ny) {
                continue;
            }
            if g.get_st(nx, ny) == ST_DOOR {
                continue;
            }
            reach.insert((nx, ny));
            q.push_back((nx, ny));
        }
    }
    reach
}

fn is_prop_reachable(pr: &IndoorPropSpec, reach: &HashSet<(i32, i32)>) -> bool {
    if reach.is_empty() {
        return true;
    }
    let x0 = pr.x.floor() as i32;
    let y0 = pr.y.floor() as i32;
    let x1 = (pr.x + pr.w).ceil() as i32 - 1;
    let y1 = (pr.y + pr.h).ceil() as i32 - 1;
    for yy in (y0 - 1)..=(y1 + 1) {
        for xx in (x0 - 1)..=(x1 + 1) {
            let inside = xx >= x0 && xx <= x1 && yy >= y0 && yy <= y1;
            let orth_adj = (xx >= x0 && xx <= x1 && (yy == y0 - 1 || yy == y1 + 1))
                || (yy >= y0 && yy <= y1 && (xx == x0 - 1 || xx == x1 + 1));
            if (inside || orth_adj) && reach.contains(&(xx, yy)) {
                return true;
            }
        }
    }
    false
}

fn prop_kinds_for_object_name(name: &str) -> Option<&'static [&'static str]> {
    if name.contains('床') || name.contains('臥') || name.contains('歇') {
        Some(&["bed"])
    } else if name.contains('砧') {
        Some(&["anvil"])
    } else if name.contains("櫃台") || name.contains("茶櫃") {
        Some(&["counter", "cabinet", "table"])
    } else if name.contains("木箱")
        || name.contains("公櫃")
        || name.contains('櫃')
        || name.contains('櫥')
        || name.contains('架')
        || name.contains('藥')
        || name.contains('藏')
    {
        Some(&["chest", "cabinet"])
    } else if name.contains('灶')
        || name.contains('爐')
        || name.contains('火')
        || name.contains('鍛')
        || name.contains('鍋')
        || name.contains('浴')
    {
        Some(&["hearth", "forge", "trough"])
    } else if name.contains('牌') {
        Some(&["cabinet", "counter", "table"])
    } else if name.contains('桌')
        || name.contains('案')
        || name.contains('帳')
        || name.contains("抄本")
        || name.contains("木欄")
        || name.contains("茶席")
    {
        Some(&["table", "counter", "cabinet"])
    } else if name.contains("長椅") || name.contains("木凳") {
        Some(&["stool", "table"])
    } else if name.contains('碑') || name.contains('壇') || name.contains('祭') {
        Some(&["stele", "altar"])
    } else {
        None
    }
}

/// 伺服器端將場景互動清單（`scene.objects`）1:1 綁定至可達之物理地上家具並回傳站立檢視點。
pub fn bind_indoor_objects(
    g: &mut IndoorRoomLayout,
    raw_objects: &[(String, String)],
) -> Vec<IndoorObjectPlacement> {
    for pr in &mut g.props {
        pr.bound_object_id = None;
    }
    let reach = collect_reachable_floor(g);
    let mut out = Vec::new();
    for (idx, (oid, oname)) in raw_objects.iter().take(6).enumerate() {
        let matched_idx = prop_kinds_for_object_name(oname).and_then(|kinds| {
            let mut cands: Vec<(usize, usize, f32)> = g
                .props
                .iter()
                .enumerate()
                .filter_map(|(pi, pr)| {
                    if pr.bound_object_id.is_some() || !is_prop_reachable(pr, &reach) {
                        return None;
                    }
                    let pri = kinds.iter().position(|&k| k == pr.kind)?;
                    let cx = pr.x + pr.w * 0.5;
                    let cy = pr.y + pr.h * 0.5;
                    let dist = (cx - g.spawn[0]).hypot(cy - g.spawn[1]);
                    Some((pi, pri, dist))
                })
                .collect();
            cands.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)));
            cands.first().map(|c| c.0)
        });

        if let Some(pi) = matched_idx {
            g.props[pi].bound_object_id = Some(oid.clone());
            let cx = g.props[pi].x + g.props[pi].w * 0.5;
            let cy = g.props[pi].y + g.props[pi].h * 0.5;
            let stand = g.find_nearest_walkable(cx, cy);
            out.push(IndoorObjectPlacement {
                id: oid.clone(),
                name: short_indoor_label(oname),
                x: cx,
                y: cy,
                stand_x: stand[0],
                stand_y: stand[1],
                prop_idx: Some(pi),
            });
        } else {
            let sp = g
                .obj_spots
                .get(idx % g.obj_spots.len().max(1))
                .copied()
                .unwrap_or([g.w as f32 * 0.5, g.h as f32 * 0.5]);
            let stand = g.find_nearest_walkable(sp[0], sp[1]);
            out.push(IndoorObjectPlacement {
                id: oid.clone(),
                name: short_indoor_label(oname),
                x: stand[0],
                y: stand[1],
                stand_x: stand[0],
                stand_y: stand[1],
                prop_idx: None,
            });
        }
    }
    out
}

pub const INDOOR_PERSON_DIAM_M: f32 = 0.78;

pub fn can_stand_at_1m(g: &IndoorRoomLayout, x: f32, y: f32) -> bool {
    let r = INDOOR_PERSON_DIAM_M * 0.36;
    for &(px, py) in &[
        (x - r, y - r),
        (x + r, y - r),
        (x - r, y + r),
        (x + r, y + r),
    ] {
        if !g.is_tile_walkable(px.floor() as i32, py.floor() as i32) {
            return false;
        }
    }
    true
}

pub fn door_center(d: &IndoorDoorSpec) -> [f32; 2] {
    [
        d.x as f32 + if d.w == 2 { 1.0 } else { 0.5 },
        d.y as f32 + 0.5,
    ]
}

/// 室內 1m 隔牆視線（LOS）檢查：實心石牆／木隔間牆／岩壁／關閉隔間門皆阻擋視線。
pub fn has_indoor_sight_line(g: &IndoorRoomLayout, ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    has_indoor_sight_line_inner(g, ax, ay, bx, by, None)
}

pub fn has_indoor_sight_line_to_door(
    g: &IndoorRoomLayout,
    ax: f32,
    ay: f32,
    door: &IndoorDoorSpec,
) -> bool {
    let [dx, dy] = door_center(door);
    has_indoor_sight_line_inner(g, ax, ay, dx, dy, Some((door.x, door.x + door.w, door.y)))
}

fn has_indoor_sight_line_inner(
    g: &IndoorRoomLayout,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    door_span: Option<(i32, i32, i32)>,
) -> bool {
    let dx = bx - ax;
    let dy = by - ay;
    let dist = dx.hypot(dy);
    if dist <= 0.65 {
        return true;
    }
    let steps = ((dist / 0.22).ceil() as usize).clamp(2, 96);
    let a_tx = ax.floor() as i32;
    let a_ty = ay.floor() as i32;
    let b_tx = bx.floor() as i32;
    let b_ty = by.floor() as i32;
    let mut prev_tx = a_tx;
    let mut prev_ty = a_ty;

    for i in 1..steps {
        let f = (i as f32) / (steps as f32);
        let tx = (ax + dx * f).floor() as i32;
        let ty = (ay + dy * f).floor() as i32;
        if tx == prev_tx && ty == prev_ty {
            continue;
        }
        if (tx == a_tx && ty == a_ty) || (tx == b_tx && ty == b_ty) {
            continue;
        }
        if let Some((x0, x1, dy_door)) = door_span
            && ty == dy_door
            && tx >= x0
            && tx < x1
        {
            continue;
        }
        prev_tx = tx;
        prev_ty = ty;
        let st = g.get_st(tx, ty);
        if matches!(st, ST_WALL_STONE | ST_WALL_WOOD | ST_WALL_ROCK | ST_DOOR) {
            return false;
        }
    }
    true
}

pub fn door_approach_tile_1m(
    g: &IndoorRoomLayout,
    d: &IndoorDoorSpec,
    cur_x: f32,
    cur_y: f32,
) -> [f32; 2] {
    let [dcx, dcy] = door_center(d);
    if g.is_tile_walkable(d.x, d.y) {
        return [dcx, dcy];
    }
    let mut best: Option<(f32, [f32; 2])> = None;
    for lx in d.x..(d.x + d.w.max(1)) {
        for &(ox, oy) in &[(0, -1), (0, 1), (-1, 0), (1, 0)] {
            let nx = lx + ox;
            let ny = d.y + oy;
            if g.is_tile_walkable(nx, ny) {
                let px = nx as f32 + 0.5;
                let py = ny as f32 + 0.5;
                let dist = (px - cur_x).hypot(py - cur_y);
                if best.is_none_or(|(bd, _)| dist < bd) {
                    best = Some((dist, [px, py]));
                }
            }
        }
    }
    best.map_or_else(|| g.find_nearest_walkable(dcx, dcy), |(_, p)| p)
}
