//! 銀鷗島 1m×1m 室內空間原型群（工坊、公會、地城、雙門燈塔／烽火台與民宅）。

use super::indoor_1m_layout::{
    FL_COBBLE, FL_DUNGEON, FL_PLANK, FL_PLANK_DUSTY, FL_STONE, IndoorDoorSpec,
    IndoorExitInfo, IndoorRoomLayout, ST_ARCH, ST_DOOR, ST_WALL_ROCK, ST_WALL_STONE,
    ST_WALL_WOOD, ST_WINDOW, push_main_door, short_indoor_label,
};
use super::types::UnifiedMindBody;

pub(super) fn build_forge(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "forge", 14, 11, FL_COBBLE, ST_WALL_STONE);
    g.theme = "stone";
    g.add_prop("forge", 2.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_unit_prop("barrel", 4, 1, true);
    g.add_unit_prop("anvil", 5, 4, true);
    g.add_unit_prop("anvil", 5, 7, true);
    g.add_prop("trough", 1.0, 5.0, 1.0, 2.0, "S", None, true);
    g.add_unit_prop("crate", 1, 9, true);
    g.add_unit_prop("crate", 2, 9, true);
    g.fill_st(9, 1, 9, 5, ST_WALL_WOOD);
    g.fill_st(9, 5, 12, 5, ST_WALL_WOOD);
    g.set_st(10, 5, ST_DOOR);
    g.fill_fl(10, 1, 12, 4, FL_PLANK);
    g.add_prop("rug", 11.0, 2.0, 1.0, 3.0, "S", Some("red"), false);
    g.add_prop("bed", 10.0, 1.0, 1.0, 2.0, "S", None, true);
    g.add_prop("cabinet", 12.0, 1.0, 1.0, 2.0, "W", None, true);
    g.add_prop("counter", 9.0, 8.0, 2.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 12.0, 7.0, 1.0, 2.0, "W", None, true);
    g.set_st(7, 10, ST_DOOR);
    push_main_door(&mut g, 7, 10, 1, "出門", "S", main_exit);
    g.spawn = [7.5, 9.2];
    g.npc_spots = vec![[6.5, 4.5], [6.5, 7.5], [9.5, 7.5], [3.5, 5.5]];
    g.obj_spots = vec![[4.5, 3.5], [9.5, 7.2], [8.5, 8.5]];
    g
}

pub(super) fn build_carriage(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "carriage", 14, 10, FL_COBBLE, ST_WALL_STONE);
    g.theme = "stone";
    g.fill_fl(1, 1, 6, 4, FL_PLANK);
    g.add_prop("counter", 2.0, 3.0, 4.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 1.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("chest", 4.0, 1.0, 2.0, 1.0, "S", None, true);
    for &(x, y) in &[(10, 1), (11, 1), (12, 2)] {
        g.add_unit_prop("crate", x, y, true);
    }
    g.add_unit_prop("barrel", 12, 1, true);
    g.add_unit_prop("barrel", 12, 3, true);
    g.add_prop("table", 10.0, 6.0, 2.0, 1.0, "S", None, true);
    for &(x, y) in &[(2, 7), (3, 7), (4, 7)] {
        g.add_unit_prop("stool", x, y, false);
    }
    g.set_st(6, 9, ST_DOOR);
    g.set_st(7, 9, ST_DOOR);
    push_main_door(&mut g, 6, 9, 2, "出門", "S", main_exit);
    g.spawn = [6.8, 8.2];
    g.npc_spots = vec![[3.5, 2.2], [4.5, 4.5], [8.5, 4.5], [9.5, 6.5]];
    g.obj_spots = vec![[5.5, 4.5], [9.5, 2.5], [10.5, 4.5]];
    g
}

pub(super) fn build_tally_house(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "tally_house", 13, 10, FL_COBBLE, ST_WALL_STONE);
    g.theme = "stone";
    g.fill_fl(1, 1, 5, 4, FL_PLANK);
    g.set_st(4, 0, ST_WINDOW);
    g.set_st(9, 0, ST_WINDOW);
    g.add_prop("counter", 2.0, 3.0, 4.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 1.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("chest", 4.0, 1.0, 2.0, 1.0, "S", None, true);
    for &(x, y) in &[(9, 1), (10, 1), (11, 1), (1, 7)] {
        g.add_unit_prop("crate", x, y, true);
    }
    for &(x, y) in &[(11, 2), (11, 3), (1, 8)] {
        g.add_unit_prop("barrel", x, y, true);
    }
    g.add_prop("table", 9.0, 6.0, 2.0, 1.0, "S", None, true);
    g.add_unit_prop("stool", 9, 7, false);
    g.set_st(6, 9, ST_DOOR);
    push_main_door(&mut g, 6, 9, 1, "出門", "S", main_exit);
    g.spawn = [6.5, 8.2];
    g.npc_spots = vec![[3.5, 2.2], [5.5, 5.5], [8.5, 4.5], [7.5, 6.5]];
    g.obj_spots = vec![[4.5, 4.5], [8.5, 2.5], [10.5, 5.5]];
    g
}

pub(super) fn build_herb_hall(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "herb_hall", 13, 10, FL_PLANK, ST_WALL_STONE);
    g.set_st(3, 0, ST_WINDOW);
    g.set_st(9, 0, ST_WINDOW);
    g.add_prop("rug", 6.0, 4.0, 4.0, 3.0, "S", Some("sage"), false);
    g.fill_st(5, 1, 5, 3, ST_WALL_WOOD);
    g.fill_st(5, 6, 5, 8, ST_WALL_WOOD);
    g.add_prop("cabinet", 1.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("table", 1.0, 4.0, 2.0, 1.0, "S", None, true);
    g.add_unit_prop("crate", 1, 8, true);
    g.add_unit_prop("barrel", 2, 8, true);
    g.add_prop("counter", 7.0, 2.0, 4.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 11.0, 4.0, 1.0, 2.0, "W", None, true);
    g.add_prop("chest", 11.0, 7.0, 1.0, 2.0, "W", None, true);
    g.add_prop("table", 8.0, 7.0, 2.0, 1.0, "S", None, true);
    g.set_st(7, 9, ST_DOOR);
    push_main_door(&mut g, 7, 9, 1, "出門", "S", main_exit);
    g.spawn = [7.5, 8.2];
    g.npc_spots = vec![[8.5, 1.5], [7.5, 4.5], [3.5, 5.5], [9.5, 5.5]];
    g.obj_spots = vec![[7.5, 3.5], [3.5, 3.5], [10.5, 7.5]];
    g
}

pub(super) fn build_workshop(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "workshop", 13, 10, FL_COBBLE, ST_WALL_STONE);
    g.theme = "stone";
    g.fill_fl(6, 1, 11, 8, FL_PLANK);
    g.set_st(3, 0, ST_WINDOW);
    g.set_st(9, 0, ST_WINDOW);
    g.fill_st(5, 1, 5, 2, ST_WALL_WOOD);
    g.fill_st(5, 7, 5, 8, ST_WALL_WOOD);
    g.add_unit_prop("anvil", 2, 3, true);
    g.add_prop("trough", 1.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_unit_prop("crate", 1, 6, true);
    g.add_unit_prop("crate", 1, 7, true);
    g.add_unit_prop("barrel", 2, 8, true);
    g.add_unit_prop("barrel", 3, 8, true);
    g.add_prop("counter", 7.0, 2.0, 4.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 11.0, 4.0, 1.0, 2.0, "W", None, true);
    g.add_prop("chest", 11.0, 7.0, 1.0, 2.0, "W", None, true);
    g.add_unit_prop("crate", 10, 1, true);
    g.add_unit_prop("stool", 8, 4, false);
    g.set_st(7, 9, ST_DOOR);
    push_main_door(&mut g, 7, 9, 1, "出門", "S", main_exit);
    g.spawn = [7.5, 8.2];
    g.npc_spots = vec![[8.5, 1.5], [3.5, 3.5], [7.5, 5.5], [9.5, 5.5]];
    g.obj_spots = vec![[3.5, 2.5], [7.5, 3.5], [10.5, 7.5]];
    g
}

pub(super) fn build_civic_hall(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "civic_hall", 18, 14, FL_STONE, ST_WALL_STONE);
    g.theme = "stone";
    g.add_prop("rug", 7.0, 3.0, 4.0, 9.0, "S", Some("red"), false);
    for py in [4, 8, 11] {
        g.add_unit_prop("pillar", 4, py, true);
        g.add_unit_prop("pillar", 13, py, true);
    }
    g.add_prop("counter", 5.0, 2.0, 8.0, 1.0, "S", None, true);
    g.add_prop("cabinet", 2.0, 2.0, 1.0, 2.0, "E", None, true);
    g.add_prop("chest", 15.0, 2.0, 1.0, 2.0, "W", None, true);
    g.add_prop("table", 2.0, 6.0, 1.0, 2.0, "S", None, true);
    g.add_prop("table", 15.0, 6.0, 1.0, 2.0, "S", None, true);
    g.set_st(8, 13, ST_DOOR);
    g.set_st(9, 13, ST_DOOR);
    push_main_door(&mut g, 8, 13, 2, "出門", "S", main_exit);
    g.spawn = [8.8, 12.0];
    g.npc_spots = vec![[8.5, 1.5], [6.5, 4.5], [11.5, 4.5], [6.5, 8.5], [11.5, 8.5]];
    g.obj_spots = vec![[8.5, 3.5], [3.5, 6.5], [14.5, 6.5]];
    g
}

pub(super) fn build_dungeon(nid: &str, exits: &[IndoorExitInfo]) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "dungeon", 16, 13, FL_DUNGEON, ST_WALL_ROCK);
    g.theme = "dungeon";
    for &(x, y) in &[(1, 1), (14, 1), (1, 11), (14, 11), (2, 1), (13, 1), (1, 2), (14, 2)] {
        g.set_st(x, y, ST_WALL_ROCK);
    }
    for &(x, y) in &[(4, 3), (11, 3), (4, 9), (11, 9)] {
        g.add_unit_prop("pillar", x, y, true);
    }
    for &(x, y) in &[(3, 5), (12, 7), (6, 10)] {
        g.add_unit_prop("puddle", x, y, false);
    }
    g.add_unit_prop("rubble", 2, 8, true);
    g.add_unit_prop("rubble", 13, 4, true);
    if nid.contains(":altar") {
        g.add_prop("altar", 7.0, 6.0, 2.0, 1.0, "S", None, true);
    } else if nid.contains(":stele") {
        g.add_prop("stele", 7.0, 5.0, 2.0, 1.0, "S", None, true);
    } else if nid.contains(":side") {
        g.add_unit_prop("crate", 6, 4, true);
        g.add_unit_prop("barrel", 9, 4, true);
        g.add_prop("chest", 7.0, 8.0, 2.0, 1.0, "S", None, true);
    } else if nid.contains(":lair") {
        g.add_unit_prop("rubble", 7, 6, true);
        g.add_unit_prop("rubble", 8, 5, true);
    }
    let wall_slots: &[(&str, i32, i32, i32)] = &[
        ("S", 7, 12, 2),
        ("N", 7, 0, 2),
        ("E", 15, 6, 1),
        ("W", 0, 6, 1),
    ];
    for (idx, ex) in exits.iter().enumerate() {
        let hint = ex.dir.as_str();
        let mut slot = if hint.contains('北') || hint.contains('上') || hint.contains('入') {
            Some(wall_slots[1])
        } else if hint.contains('東') || hint.contains('右') {
            Some(wall_slots[2])
        } else if hint.contains('西') || hint.contains('左') {
            Some(wall_slots[3])
        } else if hint.contains('南') || hint.contains('出') || hint.contains('回') {
            Some(wall_slots[0])
        } else {
            None
        };
        if slot.is_none_or(|s| g.doors.iter().any(|d| d.dir == s.0)) {
            slot = wall_slots
                .iter()
                .copied()
                .find(|s| !g.doors.iter().any(|d| d.dir == s.0))
                .or(Some(wall_slots[idx % 4]));
        }
        let (dir, sx, sy, sw) = slot.unwrap_or(wall_slots[0]);
        g.set_st(sx, sy, ST_ARCH);
        if sw == 2 {
            g.set_st(sx + 1, sy, ST_ARCH);
        }
        if !ex.to_indoor {
            g.add_prop("stairs_up", sx as f32, sy as f32, sw as f32, 1.0, "S", None, false);
        }
        g.doors.push(IndoorDoorSpec {
            x: sx,
            y: sy,
            w: sw,
            to: ex.to.clone(),
            label: short_indoor_label(&ex.to_name),
            is_main_exit: !ex.to_indoor || idx == 0,
            is_stairs: !ex.to_indoor,
            dir: dir.to_string(),
        });
    }
    g.spawn = [7.8, 10.4];
    g.npc_spots = vec![[6.5, 6.5], [9.5, 6.5], [7.5, 4.5], [8.5, 8.5]];
    g.obj_spots = vec![[7.5, 7.5], [6.5, 5.5], [9.5, 5.5], [5.5, 7.5]];
    g
}

pub(super) fn build_lighthouse(
    nid: &str,
    main_exit: Option<&IndoorExitInfo>,
    enter_side: Option<&str>,
) -> IndoorRoomLayout {
    let is_wgh_north = nid == "oi:white_gull_harbor:north_lighthouse";
    let mut g = IndoorRoomLayout::create(nid, "lighthouse", 11, 11, FL_STONE, ST_WALL_STONE);
    for &(x, y) in &[(1, 1), (9, 1), (1, 9), (9, 9)] {
        g.set_st(x, y, ST_WALL_STONE);
    }
    if is_wgh_north {
        g.set_st(5, 0, ST_WINDOW);
        g.set_st(5, 10, ST_WINDOW);
        g.add_prop("rug", 2.5, 4.5, 6.0, 2.0, "S", Some("red"), false);
        g.add_prop("hearth", 2.0, 1.0, 2.0, 1.0, "S", None, true);
        g.add_prop("stairs_up", 5.0, 1.0, 2.0, 2.0, "S", None, false);
        for &(x, y) in &[(1, 3), (2, 3), (1, 7)] {
            g.add_unit_prop("barrel", x, y, true);
        }
        g.add_unit_prop("crate", 2, 7, true);
        g.add_prop("table", 7.0, 3.0, 2.0, 1.0, "S", None, true);
        g.add_unit_prop("stool", 7, 4, false);
        g.add_prop("cabinet", 7.0, 8.0, 2.0, 1.0, "N", None, true);
        g.add_prop("chest", 3.0, 8.0, 2.0, 1.0, "N", None, true);
        g.set_st(0, 5, ST_DOOR);
        g.set_st(10, 5, ST_DOOR);
        if let Some(ex) = main_exit {
            g.doors.push(IndoorDoorSpec {
                x: 0,
                y: 5,
                w: 1,
                to: ex.to.clone(),
                label: "西門 · 城內港坪".to_string(),
                is_main_exit: true,
                is_stairs: false,
                dir: "W".to_string(),
            });
            g.doors.push(IndoorDoorSpec {
                x: 10,
                y: 5,
                w: 1,
                to: ex.to.clone(),
                label: "東門 · 北木棧碼頭".to_string(),
                is_main_exit: false,
                is_stairs: false,
                dir: "E".to_string(),
            });
        }
        g.spawn = if enter_side == Some("E") {
            [8.8, 5.5]
        } else {
            [2.2, 5.5]
        };
        g.npc_spots = vec![[5.5, 4.5], [4.5, 6.5], [6.5, 6.5]];
        g.obj_spots = vec![[3.5, 6.5], [7.5, 6.5], [4.5, 3.5]];
    } else {
        g.set_st(5, 0, ST_WINDOW);
        g.set_st(0, 5, ST_WINDOW);
        g.set_st(10, 5, ST_WINDOW);
        g.add_prop("rug", 3.5, 4.5, 3.0, 2.0, "S", Some("red"), false);
        g.add_prop("hearth", 2.0, 1.0, 2.0, 1.0, "S", None, true);
        g.add_prop("stairs_up", 5.0, 1.0, 2.0, 2.0, "S", None, false);
        for &(x, y) in &[(1, 3), (1, 4), (1, 6)] {
            g.add_unit_prop("barrel", x, y, true);
        }
        g.add_unit_prop("crate", 1, 7, true);
        g.add_prop("table", 7.0, 4.0, 2.0, 1.0, "S", None, true);
        g.add_unit_prop("stool", 7, 5, false);
        g.add_prop("cabinet", 7.0, 7.0, 2.0, 1.0, "N", None, true);
        g.add_prop("chest", 2.0, 8.0, 2.0, 1.0, "N", None, true);
        g.set_st(5, 10, ST_DOOR);
        push_main_door(&mut g, 5, 10, 1, "出塔", "S", main_exit);
        g.spawn = [5.5, 8.6];
        g.npc_spots = vec![[5.5, 5.5], [3.5, 4.5], [6.5, 6.5]];
        g.obj_spots = vec![[3.5, 6.5], [7.5, 3.5], [4.5, 3.5]];
    }
    g
}

pub(super) fn build_beacon_tower(
    nid: &str,
    main_exit: Option<&IndoorExitInfo>,
    enter_side: Option<&str>,
) -> IndoorRoomLayout {
    let is_wgh_south = nid == "oi:white_gull_harbor:south_beacon";
    let mut g = IndoorRoomLayout::create(nid, "beacon_tower", 11, 10, FL_STONE, ST_WALL_STONE);
    g.set_st(3, 0, ST_WINDOW);
    g.set_st(7, 0, ST_WINDOW);
    if is_wgh_south {
        g.set_st(5, 9, ST_WINDOW);
        g.add_prop("rug", 2.5, 3.5, 6.0, 2.0, "S", Some("red"), false);
        g.add_prop("hearth", 4.0, 1.0, 2.0, 1.0, "S", None, true);
        g.add_prop("stairs_up", 8.0, 1.0, 2.0, 2.0, "S", None, false);
        for &(x, y) in &[(1, 1), (2, 1), (1, 2)] {
            g.add_unit_prop("barrel", x, y, true);
        }
        g.add_unit_prop("crate", 1, 7, true);
        g.add_unit_prop("crate", 2, 7, true);
        g.add_prop("table", 4.0, 6.0, 2.0, 1.0, "S", None, true);
        g.add_unit_prop("stool", 4, 7, false);
        g.add_prop("bed", 9.0, 6.0, 1.0, 2.0, "W", None, true);
        g.add_prop("cabinet", 6.0, 8.0, 2.0, 1.0, "N", None, true);
        g.set_st(0, 4, ST_DOOR);
        g.set_st(10, 4, ST_DOOR);
        if let Some(ex) = main_exit {
            g.doors.push(IndoorDoorSpec {
                x: 0,
                y: 4,
                w: 1,
                to: ex.to.clone(),
                label: "西門 · 城內港坪".to_string(),
                is_main_exit: true,
                is_stairs: false,
                dir: "W".to_string(),
            });
            g.doors.push(IndoorDoorSpec {
                x: 10,
                y: 4,
                w: 1,
                to: ex.to.clone(),
                label: "東門 · 南木棧碼頭".to_string(),
                is_main_exit: false,
                is_stairs: false,
                dir: "E".to_string(),
            });
        }
        g.spawn = if enter_side == Some("E") {
            [8.8, 4.5]
        } else {
            [2.2, 4.5]
        };
        g.npc_spots = vec![[5.5, 4.5], [6.5, 3.5], [3.5, 5.5]];
        g.obj_spots = vec![[3.5, 3.5], [7.5, 5.5], [3.5, 7.5]];
    } else {
        g.set_st(0, 4, ST_WINDOW);
        g.set_st(10, 4, ST_WINDOW);
        g.add_prop("rug", 3.0, 3.0, 4.0, 2.0, "S", Some("red"), false);
        g.add_prop("hearth", 4.0, 1.0, 2.0, 1.0, "S", None, true);
        g.add_prop("stairs_up", 8.0, 1.0, 2.0, 2.0, "S", None, false);
        for &(x, y) in &[(1, 1), (2, 1), (1, 2)] {
            g.add_unit_prop("barrel", x, y, true);
        }
        g.add_unit_prop("crate", 1, 6, true);
        g.add_unit_prop("crate", 1, 7, true);
        g.add_prop("table", 3.0, 5.0, 2.0, 1.0, "S", None, true);
        g.add_unit_prop("stool", 3, 6, false);
        g.add_prop("bed", 9.0, 5.0, 1.0, 2.0, "W", None, true);
        g.add_prop("cabinet", 7.0, 8.0, 2.0, 1.0, "N", None, true);
        g.set_st(5, 9, ST_DOOR);
        push_main_door(&mut g, 5, 9, 1, "出塔", "S", main_exit);
        g.spawn = [5.5, 7.8];
        g.npc_spots = vec![[5.5, 5.5], [6.5, 3.5], [2.5, 4.5]];
        g.obj_spots = vec![[3.5, 3.5], [7.5, 4.5], [2.5, 7.5]];
    }
    g
}

pub(super) fn build_house_vacant(nid: &str, main_exit: Option<&IndoorExitInfo>) -> IndoorRoomLayout {
    let mut g = IndoorRoomLayout::create(nid, "house_vacant", 10, 8, FL_PLANK_DUSTY, ST_WALL_STONE);
    g.set_st(4, 0, ST_WINDOW);
    g.set_st(7, 0, ST_WINDOW);
    g.add_prop("hearth_cold", 1.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_unit_prop("crate", 8, 1, true);
    g.add_unit_prop("crate", 8, 2, true);
    g.add_unit_prop("barrel", 1, 5, true);
    g.set_st(5, 7, ST_DOOR);
    push_main_door(&mut g, 5, 7, 1, "出門", "S", main_exit);
    g.spawn = [5.5, 6.2];
    g.npc_spots = vec![[4.5, 4.5], [6.5, 3.5]];
    g.obj_spots = vec![[3.5, 3.5], [6.5, 5.5]];
    g
}

pub(super) fn build_house(
    nid: &str,
    h: u32,
    main_exit: Option<&IndoorExitInfo>,
    viewer: Option<&UnifiedMindBody>,
) -> IndoorRoomLayout {
    let big = h.is_multiple_of(3);
    let rw = if big { 12 } else { 11 };
    let rh = 9;
    let mut g = IndoorRoomLayout::create(nid, "house", rw, rh, FL_PLANK, ST_WALL_STONE);
    let rug_color = match h % 3 {
        0 => "red",
        1 => "ochre",
        _ => "sage",
    };
    g.add_prop("rug", 2.0, 3.0, 4.0, 3.0, "S", Some(rug_color), false);
    let px = rw - 5;
    g.fill_st(px, 1, px, 3, ST_WALL_WOOD);
    g.fill_st(px, 6, px, rh - 2, ST_WALL_WOOD);
    g.set_st(3, 0, ST_WINDOW);
    g.set_st(rw - 3, 0, ST_WINDOW);
    g.add_prop("hearth", 1.0, 1.0, 2.0, 1.0, "S", None, true);
    g.add_prop("table", 3.0, 4.0, 2.0, 1.0, "S", None, true);
    g.add_unit_prop("stool", 3, 3, false);
    g.add_unit_prop("stool", 4, 5, false);
    g.add_unit_prop("barrel", 1, 6, true);
    g.add_unit_prop("crate", 1, 7, true);
    g.add_prop("bed", (rw - 2) as f32, 1.0, 1.0, 2.0, "S", None, true);
    if big {
        g.add_prop("bed", (px + 1) as f32, 1.0, 1.0, 2.0, "S", None, true);
    } else {
        g.add_prop("cabinet", (px + 1) as f32, 1.0, 2.0, 1.0, "S", None, true);
    }
    g.add_prop("chest", (rw - 2) as f32, 5.0, 1.0, 2.0, "W", None, true);
    if let Some(v) = viewer
        && v.owned_house_node.as_deref() == Some(nid)
        && !v.lifestyle.home_furnishings.is_empty()
    {
        g.add_prop("rug", (px + 1) as f32, 3.0, 2.0, 4.0, "S", Some("sage"), false);
        g.add_prop("cabinet", 3.0, 1.0, 2.0, 1.0, "S", None, true);
    }
    let door_x = (px - 2).max(2);
    g.set_st(door_x, rh - 1, ST_DOOR);
    push_main_door(&mut g, door_x, rh - 1, 1, "出門", "S", main_exit);
    g.spawn = [door_x as f32 + 0.5, rh as f32 - 1.8];
    g.npc_spots = vec![
        [2.5, 4.5],
        [5.5, 4.5],
        [px as f32 + 1.5, 4.5],
        [3.5, 6.5],
    ];
    g.obj_spots = vec![[2.5, 2.5], [px as f32 + 1.5, 6.5], [4.5, 6.5]];
    g
}

