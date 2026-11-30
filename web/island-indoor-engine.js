/* 《奇點世界・銀鷗島》1m×1m 逐格水彩室內地圖引擎
 * 與室外 5m×5m 引擎同源畫風、同源真實物理步速（走 1.4 m/s、跑 3.8 m/s）、
 * 同源 1m 圓形人物標記與零點擊瞬移契約（所有門戶、樓梯、人物、物件皆沿 1m 格實步尋路前往）。
 */
(function () {
  'use strict';

  var TILE_M = 1.0;
  var PERSON_DIAM_M = 0.78;
  var WALK_SPEED_MPS = 1.4;
  var RUN_SPEED_MPS = 3.8;
  var MIN_TILE_PX = 24;
  var MAX_TILE_PX = 96;

  // Floor tile IDs
  var FL_VOID = 0;
  var FL_PLANK = 1;
  var FL_PLANK_DUSTY = 2;
  var FL_STONE = 3;
  var FL_COBBLE = 4;
  var FL_DUNGEON = 5;
  var FL_RUG_RED = 6;
  var FL_RUG_SAGE = 7;
  var FL_RUG_OCHRE = 8;

  // Object / structure tile IDs (1m×1m exact grid footprint)
  var OBJ_NONE = 0;
  var OBJ_WALL_STONE = 1;
  var OBJ_WALL_WOOD = 2;
  var OBJ_WALL_ROCK = 3;
  var OBJ_WINDOW = 4;
  var OBJ_DOOR = 5;
  var OBJ_ARCH = 6;
  var OBJ_STAIRS_UP = 7;
  var OBJ_STAIRS_DN = 8;
  var OBJ_HEARTH = 9;
  var OBJ_HEARTH_COLD = 10;
  var OBJ_FORGE = 11;
  var OBJ_ANVIL = 12;
  var OBJ_TROUGH = 13;
  var OBJ_COUNTER = 14;
  var OBJ_TABLE = 15;
  var OBJ_STOOL = 16;
  var OBJ_BED_HEAD = 17;
  var OBJ_BED_FOOT = 18;
  var OBJ_CHEST = 19;
  var OBJ_BARREL = 20;
  var OBJ_CRATE = 21;
  var OBJ_SHELF = 22;
  var OBJ_PILLAR = 23;
  var OBJ_ALTAR = 24;
  var OBJ_STELE = 25;
  var OBJ_PUDDLE = 26;
  var OBJ_RUBBLE = 27;

  function isSolidObj(o) {
    return o === OBJ_WALL_STONE || o === OBJ_WALL_WOOD || o === OBJ_WALL_ROCK || o === OBJ_WINDOW ||
      o === OBJ_HEARTH || o === OBJ_HEARTH_COLD || o === OBJ_FORGE || o === OBJ_ANVIL ||
      o === OBJ_TROUGH || o === OBJ_COUNTER || o === OBJ_TABLE || o === OBJ_BED_HEAD ||
      o === OBJ_BED_FOOT || o === OBJ_CHEST || o === OBJ_BARREL || o === OBJ_CRATE ||
      o === OBJ_SHELF || o === OBJ_PILLAR || o === OBJ_ALTAR || o === OBJ_STELE || o === OBJ_RUBBLE;
  }

  function hashStr(s) {
    var h = 2166136261 >>> 0;
    s = String(s || '');
    for (var i = 0; i < s.length; i++) {
      h ^= s.charCodeAt(i);
      h = Math.imul(h, 16777619) >>> 0;
    }
    return h >>> 0;
  }

  function hash2(x, y, seed) {
    var n = Math.imul(x | 0, 374761393) + Math.imul(y | 0, 668265263) + Math.imul(seed | 0, 1442695041);
    n = (n ^ (n >>> 13)) >>> 0;
    n = Math.imul(n, 1274126177) >>> 0;
    return ((n ^ (n >>> 16)) >>> 0) / 4294967295;
  }

  function shortLabel(name) {
    var s = String(name || '').trim();
    if (s.indexOf('・') >= 0) s = s.split('・').pop();
    return s || '門戶';
  }

  // Optional shared outdoor cobble texture so indoor carriage/forge cobble matches 5m outdoor tiles
  var sharedCobbleImg = null;
  (function loadSharedTextures() {
    var img = new Image();
    img.onload = function () { sharedCobbleImg = img; };
    img.src = '/maps/tiles5m/cobble.webp';
  })();

  /* ═══ 1m×1m 建築藍圖產生器（覆蓋全島 398 個室內／坑道節點） ═══ */
  function createGrid(w, h, baseFloor, wallObj) {
    var fl = new Uint8Array(w * h);
    var ob = new Uint8Array(w * h);
    for (var y = 0; y < h; y++) {
      for (var x = 0; x < w; x++) {
        var idx = y * w + x;
        fl[idx] = baseFloor;
        if (x === 0 || y === 0 || x === w - 1 || y === h - 1) {
          ob[idx] = wallObj;
        }
      }
    }
    return {
      w: w,
      h: h,
      fl: fl,
      ob: ob,
      doors: [],     // { x, y, to, label, isMainExit, isStairs, dir }
      spawn: [Math.floor(w / 2) + 0.5, h - 2.5],
      npcSpots: [],  // [[x, y], ...]
      objSpots: [],  // [[x, y], ...]
      theme: 'warm', // 'warm' | 'stone' | 'dungeon'
      setFl: function (x, y, v) { if (x >= 0 && y >= 0 && x < w && y < h) fl[y * w + x] = v; },
      fillFl: function (x0, y0, x1, y1, v) {
        for (var yy = y0; yy <= y1; yy++) for (var xx = x0; xx <= x1; xx++) this.setFl(xx, yy, v);
      },
      setOb: function (x, y, v) { if (x >= 0 && y >= 0 && x < w && y < h) ob[y * w + x] = v; },
      fillOb: function (x0, y0, x1, y1, v) {
        for (var yy = y0; yy <= y1; yy++) for (var xx = x0; xx <= x1; xx++) this.setOb(xx, yy, v);
      },
      getFl: function (x, y) { return (x >= 0 && y >= 0 && x < w && y < h) ? fl[y * w + x] : FL_VOID; },
      getOb: function (x, y) { return (x >= 0 && y >= 0 && x < w && y < h) ? ob[y * w + x] : OBJ_WALL_STONE; }
    };
  }

  function classifyIndoorArchetype(sc) {
    var nid = String((sc && sc.node_id) || '');
    var kind = String((sc && sc.kind) || '');
    if (sc && sc.dungeon || kind === 'dungeon' || nid.indexOf('oi:dng_pit:') === 0) return 'dungeon';
    if (nid.indexOf(':rusty_anchor_tavern') >= 0 || nid.indexOf(':tavern') >= 0) return 'tavern_1f';
    if (nid.indexOf(':inn_upstairs') >= 0) return 'inn_upstairs';
    if (kind === 'inn_room' || nid.indexOf(':inn_room_') >= 0) return 'inn_room';
    if (nid.indexOf(':bal_forge') >= 0) return 'forge';
    if (nid.indexOf(':gale_carriage') >= 0) return 'carriage';
    if (nid.indexOf(':herb_hall') >= 0) return 'herb_hall';
    if (nid.indexOf(':workshop') >= 0) return 'workshop';
    if (kind === 'civic' || nid.indexOf(':civic_hall') >= 0) return 'civic_hall';
    if (kind === 'house_vacant') return 'house_vacant';
    return 'house';
  }

  function buildIndoorBlueprint(sc, player) {
    var nid = String((sc && sc.node_id) || 'indoor');
    var h = hashStr(nid);
    var arch = classifyIndoorArchetype(sc);
    var exits = Array.isArray(sc && sc.exits) ? sc.exits : [];
    var outdoorExits = exits.filter(function (e) { return e && e.to && !e.to_indoor; });
    var indoorExits = exits.filter(function (e) { return e && e.to && e.to_indoor; });
    var mainExit = outdoorExits[0] || exits[0] || null;
    var g;

    if (arch === 'tavern_1f') {
      g = createGrid(16, 13, FL_PLANK, OBJ_WALL_STONE);
      g.fillFl(1, 11, 14, 11, FL_STONE);
      g.fillFl(6, 2, 9, 3, FL_RUG_RED);
      // North hearth
      g.setOb(7, 1, OBJ_HEARTH); g.setOb(8, 1, OBJ_HEARTH);
      g.setOb(4, 0, OBJ_WINDOW); g.setOb(11, 0, OBJ_WINDOW);
      // West L-shaped oak bar counter + ale casks + stools
      g.fillOb(2, 4, 4, 4, OBJ_COUNTER);
      g.fillOb(4, 4, 4, 8, OBJ_COUNTER);
      g.fillOb(2, 8, 4, 8, OBJ_COUNTER);
      g.setOb(1, 5, OBJ_BARREL); g.setOb(1, 6, OBJ_BARREL); g.setOb(1, 7, OBJ_BARREL);
      g.setOb(1, 10, OBJ_BARREL); g.setOb(2, 10, OBJ_BARREL); g.setOb(1, 11, OBJ_CRATE);
      g.setOb(5, 5, OBJ_STOOL); g.setOb(5, 6, OBJ_STOOL); g.setOb(5, 7, OBJ_STOOL);
      // 4 wooden dining tables + benches/stools
      g.setOb(7, 5, OBJ_TABLE); g.setOb(8, 5, OBJ_TABLE);
      g.setOb(7, 6, OBJ_STOOL); g.setOb(8, 6, OBJ_STOOL);
      g.setOb(11, 5, OBJ_TABLE); g.setOb(12, 5, OBJ_TABLE);
      g.setOb(11, 6, OBJ_STOOL); g.setOb(12, 6, OBJ_STOOL);
      g.setOb(7, 8, OBJ_TABLE); g.setOb(8, 8, OBJ_TABLE);
      g.setOb(7, 9, OBJ_STOOL); g.setOb(8, 9, OBJ_STOOL);
      g.setOb(11, 8, OBJ_TABLE); g.setOb(12, 8, OBJ_TABLE);
      g.setOb(11, 9, OBJ_STOOL); g.setOb(12, 9, OBJ_STOOL);
      // Main street door on south wall
      g.setOb(7, 12, OBJ_DOOR); g.setOb(8, 12, OBJ_DOOR);
      if (mainExit) {
        g.doors.push({ x: 7, y: 12, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      // Upstairs staircase at NE corner
      g.setOb(13, 1, OBJ_STAIRS_UP); g.setOb(14, 1, OBJ_STAIRS_UP);
      g.setOb(14, 2, OBJ_STAIRS_UP);
      var upEx = indoorExits.find(function (e) { return e.to.indexOf('inn_upstairs') >= 0 || e.to_kind === 'inn_room'; }) || indoorExits[0];
      if (upEx) {
        g.doors.push({ x: 13, y: 2, w: 2, to: upEx.to, label: '上樓 · ' + shortLabel(upEx.to_name), isStairs: true, dir: 'N' });
      }
      g.spawn = [7.8, 10.6];
      g.npcSpots = [[2.8, 6.5], [6.5, 4.5], [9.5, 5.5], [10.5, 8.5], [6.5, 8.5], [13.2, 6.5], [9.5, 10.2], [5.5, 10.2]];
      g.objSpots = [[3.5, 5.5], [5.5, 2.5], [10.5, 2.5], [13.5, 10.5]];
    } else if (arch === 'inn_upstairs') {
      g = createGrid(16, 11, FL_PLANK, OBJ_WALL_STONE);
      // Central hallway carpet
      g.fillFl(2, 5, 12, 5, FL_RUG_RED);
      // North & south room partition walls with 6 doorway gaps!
      g.fillOb(1, 3, 14, 3, OBJ_WALL_WOOD);
      g.fillOb(1, 7, 14, 7, OBJ_WALL_WOOD);
      g.fillOb(5, 1, 5, 3, OBJ_WALL_WOOD); g.fillOb(10, 1, 10, 3, OBJ_WALL_WOOD);
      g.fillOb(5, 7, 5, 9, OBJ_WALL_WOOD); g.fillOb(10, 7, 10, 9, OBJ_WALL_WOOD);
      // Furnish each of the 6 visible upper guest rooms behind doors
      var roomCenters = [[3, 3, 2, 1], [8, 3, 7, 1], [12, 3, 12, 1], [3, 7, 2, 8], [8, 7, 7, 8], [12, 7, 12, 8]];
      var roomExits = exits.filter(function (e) { return e.to_kind === 'inn_room' || e.to.indexOf('inn_room_') >= 0; });
      roomExits.sort(function (a, b) { return String(a.to).localeCompare(String(b.to)); });
      for (var ri = 0; ri < 6; ri++) {
        var rc = roomCenters[ri];
        g.setOb(rc[0], rc[1], OBJ_DOOR);
        g.setOb(rc[2], rc[3], OBJ_BED_HEAD);
        g.setOb(rc[2] + 1, rc[3], OBJ_CHEST);
        if (roomExits[ri]) {
          g.doors.push({ x: rc[0], y: rc[1], w: 1, to: roomExits[ri].to, label: shortLabel(roomExits[ri].to_name), dir: ri < 3 ? 'N' : 'S' });
        }
      }
      // Stairs down at East end
      g.setOb(14, 5, OBJ_STAIRS_DN); g.setOb(14, 6, OBJ_STAIRS_DN);
      var downEx = exits.find(function (e) { return e.to.indexOf('tavern') >= 0 || !e.to_indoor; }) || mainExit;
      if (downEx) {
        g.doors.push({ x: 14, y: 5, w: 1, to: downEx.to, label: '下樓 · ' + shortLabel(downEx.to_name), isMainExit: true, isStairs: true, dir: 'E' });
      }
      g.spawn = [12.5, 5.5];
      g.npcSpots = [[9.5, 5.5], [6.5, 5.5], [4.5, 5.5], [11.5, 4.5]];
      g.objSpots = [[1.5, 5.5], [1.5, 4.5], [12.5, 4.5]];
    } else if (arch === 'inn_room') {
      g = createGrid(8, 7, FL_PLANK, OBJ_WALL_WOOD);
      g.fillFl(3, 2, 5, 4, FL_RUG_OCHRE);
      g.setOb(3, 0, OBJ_WINDOW); g.setOb(4, 0, OBJ_WINDOW);
      g.setOb(1, 1, OBJ_BED_HEAD); g.setOb(1, 2, OBJ_BED_FOOT);
      g.setOb(2, 1, OBJ_TABLE);
      g.setOb(6, 1, OBJ_CHEST); // 宿房木箱!
      g.setOb(6, 3, OBJ_TABLE); g.setOb(5, 3, OBJ_STOOL);
      g.setOb(1, 5, OBJ_SHELF);
      g.setOb(4, 6, OBJ_DOOR);
      if (mainExit) {
        g.doors.push({ x: 4, y: 6, w: 1, to: mainExit.to, label: '出房 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [4.5, 5.2];
      g.npcSpots = [[3.5, 3.5], [4.5, 2.5]];
      g.objSpots = [[5.5, 1.5], [2.5, 2.5], [5.5, 4.5]];
    } else if (arch === 'forge') {
      g = createGrid(14, 11, FL_COBBLE, OBJ_WALL_STONE);
      g.theme = 'stone';
      g.setOb(2, 1, OBJ_FORGE); g.setOb(3, 1, OBJ_FORGE); g.setOb(4, 1, OBJ_BARREL);
      g.setOb(5, 4, OBJ_ANVIL); g.setOb(5, 7, OBJ_ANVIL);
      g.setOb(1, 5, OBJ_TROUGH); g.setOb(1, 6, OBJ_TROUGH); g.setOb(1, 8, OBJ_TROUGH);
      g.setOb(2, 9, OBJ_CRATE); g.setOb(3, 9, OBJ_CRATE);
      // Partitioned artisan sleeping alcove NE
      g.fillOb(9, 1, 9, 5, OBJ_WALL_WOOD);
      g.fillOb(9, 5, 12, 5, OBJ_WALL_WOOD);
      g.setOb(10, 5, OBJ_DOOR);
      g.fillFl(10, 1, 12, 4, FL_PLANK);
      g.fillFl(11, 2, 11, 4, FL_RUG_RED);
      g.setOb(10, 1, OBJ_BED_HEAD); g.setOb(10, 2, OBJ_BED_FOOT);
      g.setOb(12, 1, OBJ_CHEST);
      // Weapon & tool display racks SE
      g.fillOb(10, 9, 12, 9, OBJ_COUNTER);
      g.fillOb(12, 7, 12, 9, OBJ_SHELF);
      g.setOb(7, 10, OBJ_DOOR);
      if (mainExit) {
        g.doors.push({ x: 7, y: 10, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [7.5, 9.2];
      g.npcSpots = [[6.5, 4.5], [6.5, 7.5], [9.5, 7.5], [3.5, 5.5]];
      g.objSpots = [[4.5, 3.5], [9.5, 8.5], [8.5, 8.5]];
    } else if (arch === 'carriage') {
      g = createGrid(14, 10, FL_COBBLE, OBJ_WALL_STONE);
      g.theme = 'stone';
      g.fillFl(1, 1, 6, 4, FL_PLANK);
      g.fillOb(2, 3, 5, 3, OBJ_COUNTER); // dispatch counter
      g.setOb(1, 1, OBJ_SHELF); g.setOb(2, 1, OBJ_SHELF); g.setOb(5, 1, OBJ_CHEST);
      g.setOb(10, 1, OBJ_CRATE); g.setOb(11, 1, OBJ_CRATE); g.setOb(12, 1, OBJ_BARREL);
      g.setOb(12, 2, OBJ_CRATE); g.setOb(12, 3, OBJ_BARREL);
      g.setOb(11, 6, OBJ_TABLE); g.setOb(12, 6, OBJ_STOOL);
      g.setOb(2, 7, OBJ_STOOL); g.setOb(3, 7, OBJ_STOOL); g.setOb(4, 7, OBJ_STOOL);
      g.setOb(6, 9, OBJ_DOOR); g.setOb(7, 9, OBJ_DOOR);
      if (mainExit) {
        g.doors.push({ x: 6, y: 9, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [6.8, 8.2];
      g.npcSpots = [[3.5, 2.2], [4.5, 4.5], [8.5, 4.5], [9.5, 6.5]];
      g.objSpots = [[5.5, 4.5], [9.5, 2.5], [10.5, 4.5]];
    } else if (arch === 'herb_hall' || arch === 'workshop') {
      g = createGrid(13, 10, FL_PLANK, OBJ_WALL_STONE);
      g.fillFl(4, 3, 8, 6, arch === 'herb_hall' ? FL_RUG_SAGE : FL_RUG_OCHRE);
      // Inner partition separating back workroom/storeroom
      g.fillOb(5, 1, 5, 3, OBJ_WALL_WOOD);
      g.fillOb(5, 6, 5, 8, OBJ_WALL_WOOD);
      g.setOb(1, 1, OBJ_SHELF); g.setOb(2, 1, OBJ_SHELF); g.setOb(3, 1, OBJ_SHELF);
      g.setOb(1, 4, OBJ_TABLE); g.setOb(2, 4, OBJ_TABLE);
      g.setOb(1, 8, OBJ_CRATE); g.setOb(2, 8, OBJ_BARREL);
      g.fillOb(7, 2, 10, 2, OBJ_COUNTER);
      g.setOb(11, 1, OBJ_SHELF); g.setOb(11, 4, OBJ_SHELF); g.setOb(11, 5, OBJ_SHELF);
      g.setOb(8, 7, OBJ_TABLE); g.setOb(9, 7, OBJ_STOOL);
      g.setOb(7, 9, OBJ_DOOR);
      if (mainExit) {
        g.doors.push({ x: 7, y: 9, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [7.5, 8.2];
      g.npcSpots = [[8.5, 1.5], [7.5, 4.5], [3.5, 5.5], [9.5, 5.5]];
      g.objSpots = [[7.5, 3.5], [3.5, 3.5], [10.5, 7.5]];
    } else if (arch === 'civic_hall') {
      g = createGrid(18, 14, FL_STONE, OBJ_WALL_STONE);
      g.theme = 'stone';
      g.fillFl(7, 2, 10, 12, FL_RUG_RED);
      // Twin colonnade pillars
      [4, 8, 11].forEach(function (py) {
        g.setOb(4, py, OBJ_PILLAR);
        g.setOb(13, py, OBJ_PILLAR);
      });
      // Treasury & registry counters on north side
      g.fillOb(5, 2, 12, 2, OBJ_COUNTER);
      g.setOb(2, 2, OBJ_SHELF); g.setOb(2, 3, OBJ_SHELF); g.setOb(15, 2, OBJ_CHEST); g.setOb(15, 3, OBJ_CHEST);
      g.setOb(2, 6, OBJ_TABLE); g.setOb(2, 7, OBJ_STOOL);
      g.setOb(15, 6, OBJ_TABLE); g.setOb(15, 7, OBJ_STOOL);
      g.setOb(8, 13, OBJ_DOOR); g.setOb(9, 13, OBJ_DOOR);
      if (mainExit) {
        g.doors.push({ x: 8, y: 13, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [8.8, 12.0];
      g.npcSpots = [[8.5, 1.5], [6.5, 4.5], [11.5, 4.5], [6.5, 8.5], [11.5, 8.5]];
      g.objSpots = [[8.5, 3.5], [3.5, 6.5], [14.5, 6.5]];
    } else if (arch === 'dungeon') {
      g = createGrid(16, 13, FL_DUNGEON, OBJ_WALL_ROCK);
      g.theme = 'dungeon';
      // Organic rock corners
      [[1,1],[14,1],[1,11],[14,11],[2,1],[13,1],[1,2],[14,2]].forEach(function (p) { g.setOb(p[0], p[1], OBJ_WALL_ROCK); });
      // Broken pillars, rubble, puddles
      g.setOb(4, 3, OBJ_PILLAR); g.setOb(11, 3, OBJ_PILLAR);
      g.setOb(4, 9, OBJ_PILLAR); g.setOb(11, 9, OBJ_PILLAR);
      g.setOb(3, 5, OBJ_PUDDLE); g.setOb(12, 7, OBJ_PUDDLE); g.setOb(6, 10, OBJ_PUDDLE);
      g.setOb(2, 8, OBJ_RUBBLE); g.setOb(13, 4, OBJ_RUBBLE);
      if (nid.indexOf(':altar') >= 0) {
        g.setOb(7, 6, OBJ_ALTAR); g.setOb(8, 6, OBJ_ALTAR);
      } else if (nid.indexOf(':stele') >= 0) {
        g.setOb(7, 5, OBJ_STELE); g.setOb(8, 5, OBJ_STELE);
      } else if (nid.indexOf(':side') >= 0) {
        g.setOb(6, 4, OBJ_CRATE); g.setOb(9, 4, OBJ_BARREL); g.setOb(7, 8, OBJ_CHEST);
      } else if (nid.indexOf(':lair') >= 0) {
        g.setOb(7, 6, OBJ_RUBBLE); g.setOb(8, 5, OBJ_RUBBLE);
      }
      // Map every dungeon exit onto a distinct N/S/E/W stone archway
      var wallSlots = [
        { dir: 'S', x: 7, y: 12, w: 2, sx: 7.8, sy: 10.8 },
        { dir: 'N', x: 7, y: 0, w: 2, sx: 7.8, sy: 2.0 },
        { dir: 'E', x: 15, y: 6, w: 1, sx: 13.5, sy: 6.5 },
        { dir: 'W', x: 0, y: 6, w: 1, sx: 2.0, sy: 6.5 }
      ];
      exits.forEach(function (ex, idx) {
        var dirHint = String(ex.dir || '');
        var slot = null;
        if (/北|上|入/.test(dirHint)) slot = wallSlots[1];
        else if (/東|右/.test(dirHint)) slot = wallSlots[2];
        else if (/西|左/.test(dirHint)) slot = wallSlots[3];
        else if (/南|出|回/.test(dirHint)) slot = wallSlots[0];
        if (!slot || g.doors.some(function (d) { return d.dir === slot.dir; })) {
          slot = wallSlots.find(function (s) { return !g.doors.some(function (d) { return d.dir === s.dir; }); }) || wallSlots[idx % 4];
        }
        var tileKind = !ex.to_indoor ? OBJ_STAIRS_UP : OBJ_ARCH;
        g.setOb(slot.x, slot.y, tileKind);
        if (slot.w === 2) g.setOb(slot.x + 1, slot.y, tileKind);
        g.doors.push({ x: slot.x, y: slot.y, w: slot.w, to: ex.to, label: shortLabel(ex.to_name), isMainExit: !ex.to_indoor || idx === 0, dir: slot.dir });
      });
      g.spawn = [7.8, 10.4];
      g.npcSpots = [[6.5, 6.5], [9.5, 6.5], [7.5, 4.5], [8.5, 8.5]];
      g.objSpots = [[7.5, 7.5], [6.5, 5.5], [9.5, 5.5], [5.5, 7.5]];
    } else if (arch === 'house_vacant') {
      g = createGrid(10, 8, FL_PLANK_DUSTY, OBJ_WALL_STONE);
      g.setOb(1, 1, OBJ_HEARTH_COLD);
      g.setOb(4, 0, OBJ_WINDOW); g.setOb(7, 0, OBJ_WINDOW);
      g.setOb(8, 1, OBJ_CRATE); g.setOb(8, 2, OBJ_CRATE); g.setOb(1, 5, OBJ_BARREL);
      g.setOb(5, 7, OBJ_DOOR);
      if (mainExit) {
        g.doors.push({ x: 5, y: 7, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [5.5, 6.2];
      g.npcSpots = [[4.5, 4.5], [6.5, 3.5]];
      g.objSpots = [[3.5, 3.5], [6.5, 5.5]];
    } else {
      // Occupied residential house (314 houses — deterministically varied 11×9 cozy artisan/fisher/merchant home!)
      var big = (h % 3 === 0);
      var rw = big ? 12 : 11;
      var rh = 9;
      g = createGrid(rw, rh, FL_PLANK, OBJ_WALL_STONE);
      var rugFl = (h % 3 === 0) ? FL_RUG_RED : ((h % 3 === 1) ? FL_RUG_OCHRE : FL_RUG_SAGE);
      g.fillFl(2, 3, 5, 5, rugFl);
      // Inner bedroom partition wall with walkable doorway gap
      var px = rw - 5;
      g.fillOb(px, 1, px, 3, OBJ_WALL_WOOD);
      g.fillOb(px, 6, px, rh - 2, OBJ_WALL_WOOD);
      // Windows
      g.setOb(3, 0, OBJ_WINDOW); g.setOb(rw - 3, 0, OBJ_WINDOW);
      // Warm stone hearth + dining table + barrels
      g.setOb(1, 1, OBJ_HEARTH);
      g.setOb(3, 4, OBJ_TABLE); g.setOb(4, 4, OBJ_TABLE);
      g.setOb(3, 3, OBJ_STOOL); g.setOb(4, 5, OBJ_STOOL);
      g.setOb(1, 6, OBJ_BARREL); g.setOb(1, 7, OBJ_CRATE);
      // Bedroom furniture
      g.setOb(rw - 2, 1, OBJ_BED_HEAD); g.setOb(rw - 2, 2, OBJ_BED_FOOT);
      if (big) {
        g.setOb(px + 1, 1, OBJ_BED_HEAD); g.setOb(px + 1, 2, OBJ_BED_FOOT);
      } else {
        g.setOb(px + 1, 1, OBJ_SHELF);
      }
      g.setOb(rw - 2, 5, OBJ_CHEST);
      g.setOb(rw - 2, 7, OBJ_TABLE);
      // Extra furnishings if player owns this house
      if (player && player.owned_house_node === nid && player.lifestyle && Array.isArray(player.lifestyle.furnishings) && player.lifestyle.furnishings.length > 0) {
        g.fillFl(px + 1, 3, rw - 3, 6, FL_RUG_SAGE);
        g.setOb(2, 1, OBJ_SHELF);
      }
      var doorX = Math.max(2, px - 2);
      g.setOb(doorX, rh - 1, OBJ_DOOR);
      if (mainExit) {
        g.doors.push({ x: doorX, y: rh - 1, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [doorX + 0.5, rh - 1.8];
      g.npcSpots = [[2.5, 4.5], [5.5, 4.5], [px + 1.5, 4.5], [3.5, 6.5]];
      g.objSpots = [[2.5, 2.5], [px + 1.5, 6.5], [4.5, 6.5]];
    }

    // Ensure every remaining exit not yet mapped gets a real doorway on the room perimeter!
    var mappedTo = {};
    g.doors.forEach(function (d) { mappedTo[d.to] = true; });
    exits.forEach(function (ex) {
      if (!ex || !ex.to || mappedTo[ex.to]) return;
      for (var dx = 2; dx < g.w - 2; dx++) {
        if (g.getOb(dx, g.h - 1) !== OBJ_DOOR && !isSolidObj(g.getOb(dx, g.h - 2))) {
          g.setOb(dx, g.h - 1, OBJ_DOOR);
          g.doors.push({ x: dx, y: g.h - 1, w: 1, to: ex.to, label: shortLabel(ex.to_name), dir: 'S' });
          mappedTo[ex.to] = true;
          break;
        }
      }
    });

    return g;
  }

  /* ═══ 1m×1m 逐格尋路與碰撞檢查（完全對齊實格） ═══ */
  function isTileWalkable(g, tx, ty) {
    if (!g || tx < 0 || ty < 0 || tx >= g.w || ty >= g.h) return false;
    if (g.getFl(tx, ty) === FL_VOID) return false;
    return !isSolidObj(g.getOb(tx, ty));
  }

  function canStandAt(g, x, y) {
    var r = PERSON_DIAM_M * 0.36;
    var pts = [
      [x - r, y - r], [x + r, y - r],
      [x - r, y + r], [x + r, y + r]
    ];
    for (var i = 0; i < pts.length; i++) {
      if (!isTileWalkable(g, Math.floor(pts[i][0]), Math.floor(pts[i][1]))) return false;
    }
    return true;
  }

  function findNearestWalkableTile(g, sx, sy) {
    var bx = Math.max(0, Math.min(g.w - 1, Math.floor(sx)));
    var by = Math.max(0, Math.min(g.h - 1, Math.floor(sy)));
    if (isTileWalkable(g, bx, by)) return [bx + 0.5, by + 0.5];
    for (var rad = 1; rad <= Math.max(g.w, g.h); rad++) {
      for (var dy = -rad; dy <= rad; dy++) {
        for (var dx = -rad; dx <= rad; dx++) {
          if (Math.abs(dx) !== rad && Math.abs(dy) !== rad) continue;
          if (isTileWalkable(g, bx + dx, by + dy)) return [bx + dx + 0.5, by + dy + 0.5];
        }
      }
    }
    return [g.w * 0.5, g.h * 0.5];
  }

  function findPathAStar(g, sx, sy, gx, gy) {
    var start = findNearestWalkableTile(g, sx, sy);
    var goal = findNearestWalkableTile(g, gx, gy);
    var stx = Math.floor(start[0]), sty = Math.floor(start[1]);
    var gtx = Math.floor(goal[0]), gty = Math.floor(goal[1]);
    if (stx === gtx && sty === gty) return [[gx, gy]];

    var W = g.w, H = g.h;
    var total = W * H;
    var gScore = new Float32Array(total);
    var fScore = new Float32Array(total);
    var came = new Int32Array(total);
    var closed = new Uint8Array(total);
    var inOpen = new Uint8Array(total);
    for (var i = 0; i < total; i++) { gScore[i] = 1e9; fScore[i] = 1e9; came[i] = -1; }

    var sIdx = sty * W + stx;
    var eIdx = gty * W + gtx;
    gScore[sIdx] = 0;
    fScore[sIdx] = Math.hypot(gtx - stx, gty - sty);
    var open = [sIdx];
    inOpen[sIdx] = 1;

    var dirs = [[1,0,1],[-1,0,1],[0,1,1],[0,-1,1],[1,1,1.414],[-1,1,1.414],[1,-1,1.414],[-1,-1,1.414]];
    while (open.length > 0) {
      var bestPos = 0, bestF = fScore[open[0]];
      for (var oi = 1; oi < open.length; oi++) {
        if (fScore[open[oi]] < bestF) { bestF = fScore[open[oi]]; bestPos = oi; }
      }
      var cur = open.splice(bestPos, 1)[0];
      inOpen[cur] = 0;
      if (cur === eIdx) break;
      closed[cur] = 1;
      var cx = cur % W, cy = (cur / W) | 0;
      for (var di = 0; di < dirs.length; di++) {
        var nx = cx + dirs[di][0], ny = cy + dirs[di][1];
        if (!isTileWalkable(g, nx, ny)) continue;
        // Prevent diagonal corner clipping
        if (di >= 4 && (!isTileWalkable(g, cx + dirs[di][0], cy) || !isTileWalkable(g, cx, cy + dirs[di][1]))) continue;
        var nIdx = ny * W + nx;
        if (closed[nIdx]) continue;
        var ng = gScore[cur] + dirs[di][2];
        if (ng < gScore[nIdx]) {
          came[nIdx] = cur;
          gScore[nIdx] = ng;
          fScore[nIdx] = ng + Math.hypot(gtx - nx, gty - ny);
          if (!inOpen[nIdx]) { open.push(nIdx); inOpen[nIdx] = 1; }
        }
      }
    }

    if (came[eIdx] < 0) return [];
    var rev = [];
    var node = eIdx;
    while (node !== sIdx && node >= 0) {
      rev.push([(node % W) + 0.5, ((node / W) | 0) + 0.5]);
      node = came[node];
    }
    rev.reverse();
    return rev;
  }

  /* ═══ 手繪水彩鋼筆逐格繪製器（自動連接同類牆／地毯／長桌／吧台，與室外 5m 引擎同源畫風） ═══ */
  function isWallLike(o) {
    return o === OBJ_WALL_STONE || o === OBJ_WALL_WOOD || o === OBJ_WALL_ROCK || o === OBJ_WINDOW;
  }

  function drawFloorTile(ctx, g, fl, px, py, s, tx, ty) {
    var h = hash2(tx, ty, 31);
    if (fl === FL_PLANK || fl === FL_PLANK_DUSTY) {
      var dusty = (fl === FL_PLANK_DUSTY);
      ctx.fillStyle = dusty
        ? (h > 0.5 ? '#9f8f79' : '#94846e')
        : (h > 0.65 ? '#c7975f' : (h > 0.3 ? '#be8d55' : '#b4824c'));
      ctx.fillRect(px, py, s + 0.6, s + 0.6);
      ctx.strokeStyle = dusty ? 'rgba(54,44,34,0.30)' : 'rgba(66,42,22,0.34)';
      ctx.lineWidth = Math.max(0.8, s * 0.02);
      for (var pi = 0; pi < 3; pi++) {
        var ly = py + (pi * s) / 3;
        ctx.beginPath();
        ctx.moveTo(px, ly);
        ctx.lineTo(px + s, ly);
        ctx.stroke();
        var jx = px + (((tx * 17 + ty * 7 + pi * 11) % 7) + 1) * (s / 8);
        ctx.beginPath();
        ctx.moveTo(jx, ly);
        ctx.lineTo(jx, ly + s / 3);
        ctx.stroke();
      }
      ctx.fillStyle = dusty ? 'rgba(225,216,200,0.07)' : 'rgba(255,232,190,0.08)';
      ctx.fillRect(px + s * 0.05, py + s * 0.08, s * 0.9, s * 0.18);
    } else if (fl === FL_STONE || fl === FL_DUNGEON) {
      var isDng = (fl === FL_DUNGEON);
      ctx.fillStyle = isDng
        ? (h > 0.6 ? '#545c5e' : (h > 0.3 ? '#4a5254' : '#41484a'))
        : (h > 0.6 ? '#cec5b4' : (h > 0.3 ? '#c4baa7' : '#bbb09c'));
      ctx.fillRect(px, py, s + 0.6, s + 0.6);
      ctx.strokeStyle = isDng ? 'rgba(20,24,26,0.52)' : 'rgba(72,62,48,0.30)';
      ctx.lineWidth = Math.max(0.9, s * 0.024);
      ctx.strokeRect(px + 0.5, py + 0.5, s - 1, s - 1);
      if (isDng && h > 0.72) {
        ctx.fillStyle = 'rgba(84, 108, 66, 0.35)';
        ctx.beginPath();
        ctx.arc(px + s * 0.22, py + s * 0.24, s * 0.16, 0, Math.PI * 2);
        ctx.fill();
      }
    } else if (fl === FL_COBBLE) {
      if (sharedCobbleImg) {
        ctx.drawImage(sharedCobbleImg, px, py, s + 0.6, s + 0.6);
        ctx.fillStyle = 'rgba(58, 48, 38, 0.16)';
        ctx.fillRect(px, py, s + 0.6, s + 0.6);
      } else {
        ctx.fillStyle = h > 0.5 ? '#9f9482' : '#948978';
        ctx.fillRect(px, py, s + 0.6, s + 0.6);
      }
    } else if (fl === FL_RUG_RED || fl === FL_RUG_SAGE || fl === FL_RUG_OCHRE) {
      drawFloorTile(ctx, g, FL_PLANK, px, py, s, tx, ty);
      var col = fl === FL_RUG_RED ? '#9c3e32' : (fl === FL_RUG_SAGE ? '#51735a' : '#b8823c');
      var trim = fl === FL_RUG_RED ? '#dfb062' : (fl === FL_RUG_SAGE ? '#cfc592' : '#7a4b22');
      var sameN = g.getFl(tx, ty - 1) === fl;
      var sameS = g.getFl(tx, ty + 1) === fl;
      var sameW = g.getFl(tx - 1, ty) === fl;
      var sameE = g.getFl(tx + 1, ty) === fl;
      var pad = s * 0.08;
      var rx0 = px + (sameW ? 0 : pad);
      var ry0 = py + (sameN ? 0 : pad);
      var rx1 = px + s - (sameE ? -0.6 : pad);
      var ry1 = py + s - (sameS ? -0.6 : pad);
      ctx.fillStyle = col;
      ctx.fillRect(rx0, ry0, rx1 - rx0, ry1 - ry0);
      // Continuous woven golden trim only on outer rug edges
      var inset = s * 0.14;
      ctx.strokeStyle = trim;
      ctx.lineWidth = Math.max(1.3, s * 0.042);
      ctx.beginPath();
      if (!sameN) { ctx.moveTo(sameW ? px : rx0 + inset * 0.5, ry0 + inset * 0.5); ctx.lineTo(sameE ? px + s : rx1 - inset * 0.5, ry0 + inset * 0.5); }
      if (!sameS) { ctx.moveTo(sameW ? px : rx0 + inset * 0.5, ry1 - inset * 0.5); ctx.lineTo(sameE ? px + s : rx1 - inset * 0.5, ry1 - inset * 0.5); }
      if (!sameW) { ctx.moveTo(rx0 + inset * 0.5, sameN ? py : ry0 + inset * 0.5); ctx.lineTo(rx0 + inset * 0.5, sameS ? py + s : ry1 - inset * 0.5); }
      if (!sameE) { ctx.moveTo(rx1 - inset * 0.5, sameN ? py : ry0 + inset * 0.5); ctx.lineTo(rx1 - inset * 0.5, sameS ? py + s : ry1 - inset * 0.5); }
      ctx.stroke();
    }

    // Soft ambient floor shadow cast from stone/wood walls immediately to North or West
    if (!isWallLike(g.getOb(tx, ty))) {
      var wallN = isWallLike(g.getOb(tx, ty - 1));
      var wallW = isWallLike(g.getOb(tx - 1, ty));
      if (wallN) {
        ctx.fillStyle = 'rgba(18, 12, 8, 0.22)';
        ctx.fillRect(px, py, s + 0.5, s * 0.22);
      }
      if (wallW) {
        ctx.fillStyle = 'rgba(18, 12, 8, 0.16)';
        ctx.fillRect(px, py, s * 0.18, s + 0.5);
      }
    }
  }

  function drawObjTile(ctx, g, ob, px, py, s, tx, ty, now) {
    if (ob === OBJ_NONE) return;
    ctx.save();
    if (ob === OBJ_WALL_STONE || ob === OBJ_WALL_ROCK) {
      var isRock = (ob === OBJ_WALL_ROCK);
      var wN = isWallLike(g.getOb(tx, ty - 1)), wS = isWallLike(g.getOb(tx, ty + 1));
      var wW = isWallLike(g.getOb(tx - 1, ty)), wE = isWallLike(g.getOb(tx + 1, ty));
      ctx.fillStyle = isRock ? '#2f3436' : '#6c6459';
      ctx.fillRect(px, py, s + 0.6, s + 0.6);
      ctx.fillStyle = isRock ? '#424a4d' : '#8a8174';
      var b = s * 0.08;
      ctx.fillRect(px + (wW ? 0 : b), py + (wN ? 0 : b), s - (wW ? 0 : b) - (wE ? -0.6 : b), s - (wN ? 0 : b) - (wS ? -0.6 : b));
      // Subtle masonry brick seams
      ctx.strokeStyle = isRock ? 'rgba(18,22,24,0.65)' : 'rgba(52,44,36,0.45)';
      ctx.lineWidth = Math.max(1, s * 0.025);
      ctx.beginPath();
      ctx.moveTo(px, py + s * 0.5); ctx.lineTo(px + s, py + s * 0.5);
      ctx.moveTo(px + s * 0.5, py); ctx.lineTo(px + s * 0.5, py + s * 0.5);
      ctx.stroke();
      // Crisp hand-inked outer wall edges only on exposed sides
      ctx.strokeStyle = isRock ? '#141718' : '#2d261e';
      ctx.lineWidth = Math.max(1.5, s * 0.045);
      ctx.beginPath();
      if (!wN) { ctx.moveTo(px, py + 0.6); ctx.lineTo(px + s, py + 0.6); }
      if (!wS) { ctx.moveTo(px, py + s - 0.6); ctx.lineTo(px + s, py + s - 0.6); }
      if (!wW) { ctx.moveTo(px + 0.6, py); ctx.lineTo(px + 0.6, py + s); }
      if (!wE) { ctx.moveTo(px + s - 0.6, py); ctx.lineTo(px + s - 0.6, py + s); }
      ctx.stroke();
    } else if (ob === OBJ_WALL_WOOD) {
      // Seamless connected interior timber partition beam
      var pN = isWallLike(g.getOb(tx, ty - 1)) || g.getOb(tx, ty - 1) === OBJ_DOOR;
      var pS = isWallLike(g.getOb(tx, ty + 1)) || g.getOb(tx, ty + 1) === OBJ_DOOR;
      var pW = isWallLike(g.getOb(tx - 1, ty)) || g.getOb(tx - 1, ty) === OBJ_DOOR;
      var pE = isWallLike(g.getOb(tx + 1, ty)) || g.getOb(tx + 1, ty) === OBJ_DOOR;
      var thick = s * 0.44;
      var off = (s - thick) * 0.5;
      ctx.fillStyle = '#6b4728';
      ctx.strokeStyle = '#2d1a0b';
      ctx.lineWidth = Math.max(1.3, s * 0.04);
      // Center post
      ctx.fillRect(px + off, py + off, thick, thick);
      if (pN) ctx.fillRect(px + off, py, thick, off + 1);
      if (pS) ctx.fillRect(px + off, py + off + thick - 1, thick, off + 1.5);
      if (pW) ctx.fillRect(px, py + off, off + 1, thick);
      if (pE) ctx.fillRect(px + off + thick - 1, py + off, off + 1.5, thick);
      // Inner lighter timber bevel
      var inOff = off + s * 0.08, inTh = thick - s * 0.16;
      ctx.fillStyle = '#875c37';
      ctx.fillRect(px + inOff, py + inOff, inTh, inTh);
      if (pN) ctx.fillRect(px + inOff, py, inTh, inOff + 1);
      if (pS) ctx.fillRect(px + inOff, py + inOff + inTh - 1, inTh, s - (inOff + inTh) + 1.5);
      if (pW) ctx.fillRect(px, py + inOff, inOff + 1, inTh);
      if (pE) ctx.fillRect(px + inOff + inTh - 1, py + inOff, s - (inOff + inTh) + 1.5, inTh);
      // Ink edges on non-connected sides
      ctx.beginPath();
      if (!pN) { ctx.moveTo(px + (pW ? 0 : off), py + off); ctx.lineTo(px + (pE ? s : off + thick), py + off); }
      if (!pS) { ctx.moveTo(px + (pW ? 0 : off), py + off + thick); ctx.lineTo(px + (pE ? s : off + thick), py + off + thick); }
      if (!pW) { ctx.moveTo(px + off, py + (pN ? 0 : off)); ctx.lineTo(px + off, py + (pS ? s : off + thick)); }
      if (!pE) { ctx.moveTo(px + off + thick, py + (pN ? 0 : off)); ctx.lineTo(px + off + thick, py + (pS ? s : off + thick)); }
      ctx.stroke();
    } else if (ob === OBJ_WINDOW) {
      drawObjTile(ctx, g, OBJ_WALL_STONE, px, py, s, tx, ty, now);
      ctx.fillStyle = '#d9e7ee';
      ctx.fillRect(px + s * 0.18, py + s * 0.28, s * 0.64, s * 0.44);
      ctx.strokeStyle = '#5a3a1e';
      ctx.lineWidth = Math.max(1.4, s * 0.05);
      ctx.strokeRect(px + s * 0.18, py + s * 0.28, s * 0.64, s * 0.44);
      ctx.beginPath();
      ctx.moveTo(px + s * 0.5, py + s * 0.28);
      ctx.lineTo(px + s * 0.5, py + s * 0.72);
      ctx.stroke();
    } else if (ob === OBJ_DOOR || ob === OBJ_ARCH) {
      ctx.fillStyle = ob === OBJ_ARCH ? 'rgba(130, 152, 148, 0.35)' : 'rgba(232, 178, 92, 0.28)';
      ctx.fillRect(px + s * 0.08, py + s * 0.08, s * 0.84, s * 0.84);
      ctx.strokeStyle = ob === OBJ_ARCH ? '#3c4a4c' : '#5b381a';
      ctx.lineWidth = Math.max(2.2, s * 0.085);
      ctx.beginPath();
      ctx.moveTo(px + s * 0.16, py + s * 0.5);
      ctx.lineTo(px + s * 0.78, py + s * 0.26);
      ctx.stroke();
      ctx.strokeStyle = ob === OBJ_ARCH ? 'rgba(190,224,216,0.72)' : 'rgba(240,192,110,0.75)';
      ctx.lineWidth = 1.2;
      ctx.strokeRect(px + s * 0.1, py + s * 0.1, s * 0.8, s * 0.8);
    } else if (ob === OBJ_STAIRS_UP || ob === OBJ_STAIRS_DN) {
      ctx.fillStyle = '#8b623b';
      ctx.fillRect(px + s * 0.05, py + s * 0.05, s * 0.9, s * 0.9);
      ctx.strokeStyle = '#332011';
      ctx.lineWidth = Math.max(1.2, s * 0.04);
      for (var si = 1; si <= 4; si++) {
        var sy = py + (si * s) / 5;
        ctx.beginPath();
        ctx.moveTo(px + s * 0.08, sy);
        ctx.lineTo(px + s * 0.92, sy);
        ctx.stroke();
      }
      ctx.strokeRect(px + s * 0.05, py + s * 0.05, s * 0.9, s * 0.9);
    } else if (ob === OBJ_HEARTH || ob === OBJ_HEARTH_COLD || ob === OBJ_FORGE) {
      ctx.fillStyle = '#5c554d';
      ctx.fillRect(px + s * 0.04, py + s * 0.04, s * 0.92, s * 0.92);
      ctx.strokeStyle = '#26201a';
      ctx.lineWidth = Math.max(1.4, s * 0.045);
      ctx.strokeRect(px + s * 0.04, py + s * 0.04, s * 0.92, s * 0.92);
      if (ob !== OBJ_HEARTH_COLD) {
        var pulse = 0.88 + 0.12 * Math.sin(now * 0.008 + tx * 2.1);
        var grd = ctx.createRadialGradient(px + s * 0.5, py + s * 0.55, s * 0.05, px + s * 0.5, py + s * 0.55, s * 1.05);
        grd.addColorStop(0, 'rgba(255, 224, 120, ' + (0.95 * pulse) + ')');
        grd.addColorStop(0.45, 'rgba(232, 108, 36, ' + (0.70 * pulse) + ')');
        grd.addColorStop(1, 'rgba(232, 108, 36, 0)');
        ctx.fillStyle = grd;
        ctx.beginPath();
        ctx.arc(px + s * 0.5, py + s * 0.55, s * 1.05, 0, Math.PI * 2);
        ctx.fill();
      } else {
        ctx.fillStyle = '#2d2823';
        ctx.fillRect(px + s * 0.22, py + s * 0.25, s * 0.56, s * 0.5);
      }
    } else if (ob === OBJ_COUNTER || ob === OBJ_TABLE) {
      // Seamless connected oak bar counters & 2m×1m dining tables
      var cN = g.getOb(tx, ty - 1) === ob, cS = g.getOb(tx, ty + 1) === ob;
      var cW = g.getOb(tx - 1, ty) === ob, cE = g.getOb(tx + 1, ty) === ob;
      var mp = s * 0.08;
      var x0 = px + (cW ? 0 : mp), y0 = py + (cN ? 0 : mp);
      var x1 = px + s - (cE ? -0.6 : mp), y1 = py + s - (cS ? -0.6 : mp);
      ctx.fillStyle = 'rgba(20,14,8,0.24)';
      ctx.fillRect(x0 + s * 0.05, y0 + s * 0.07, x1 - x0, y1 - y0);
      ctx.fillStyle = ob === OBJ_COUNTER ? '#7d4d27' : '#9c6738';
      ctx.fillRect(x0, y0, x1 - x0, y1 - y0);
      ctx.strokeStyle = '#331d0d';
      ctx.lineWidth = Math.max(1.3, s * 0.04);
      ctx.beginPath();
      if (!cN) { ctx.moveTo(x0, y0); ctx.lineTo(x1, y0); }
      if (!cS) { ctx.moveTo(x0, y1); ctx.lineTo(x1, y1); }
      if (!cW) { ctx.moveTo(x0, y0); ctx.lineTo(x0, y1); }
      if (!cE) { ctx.moveTo(x1, y0); ctx.lineTo(x1, y1); }
      ctx.stroke();
      if (ob === OBJ_TABLE) {
        ctx.fillStyle = '#e7ddc8';
        ctx.beginPath();
        ctx.arc(px + s * 0.42, py + s * 0.46, s * 0.13, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = '#6c5a44';
        ctx.lineWidth = 0.8;
        ctx.stroke();
      } else if (ob === OBJ_COUNTER && ((tx + ty) % 2 === 0)) {
        // Pewter mug on bar counter
        ctx.fillStyle = '#c4c7c9';
        ctx.beginPath();
        ctx.arc(px + s * 0.65, py + s * 0.5, s * 0.11, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = '#3c4044'; ctx.lineWidth = 0.9; ctx.stroke();
      }
    } else if (ob === OBJ_STOOL) {
      ctx.fillStyle = 'rgba(20,14,8,0.22)';
      ctx.beginPath(); ctx.arc(px + s * 0.54, py + s * 0.56, s * 0.22, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = '#9c6838';
      ctx.beginPath(); ctx.arc(px + s * 0.5, py + s * 0.5, s * 0.22, 0, Math.PI * 2); ctx.fill();
      ctx.strokeStyle = '#38210f'; ctx.lineWidth = Math.max(1, s * 0.035); ctx.stroke();
    } else if (ob === OBJ_BED_HEAD || ob === OBJ_BED_FOOT) {
      ctx.fillStyle = '#6d4423';
      ctx.fillRect(px + s * 0.08, py + s * 0.05, s * 0.84, s * 0.9);
      ctx.fillStyle = ob === OBJ_BED_HEAD ? '#efe6d4' : '#c9b392';
      ctx.fillRect(px + s * 0.14, py + s * 0.1, s * 0.72, s * 0.8);
      if (ob === OBJ_BED_HEAD) {
        // Pillow
        ctx.fillStyle = '#fbf7ee';
        ctx.fillRect(px + s * 0.2, py + s * 0.16, s * 0.6, s * 0.28);
        ctx.strokeStyle = '#7e6f5c'; ctx.lineWidth = 0.9;
        ctx.strokeRect(px + s * 0.2, py + s * 0.16, s * 0.6, s * 0.28);
      }
      ctx.strokeStyle = '#351e0d';
      ctx.lineWidth = Math.max(1.2, s * 0.04);
      ctx.strokeRect(px + s * 0.08, py + s * 0.05, s * 0.84, s * 0.9);
    } else if (ob === OBJ_CHEST) {
      ctx.fillStyle = '#7c4c24';
      ctx.fillRect(px + s * 0.14, py + s * 0.2, s * 0.72, s * 0.6);
      ctx.strokeStyle = '#2d1a0b'; ctx.lineWidth = Math.max(1.2, s * 0.04);
      ctx.strokeRect(px + s * 0.14, py + s * 0.2, s * 0.72, s * 0.6);
      // Iron bands & brass clasp
      ctx.fillStyle = '#4a4e52';
      ctx.fillRect(px + s * 0.26, py + s * 0.2, s * 0.09, s * 0.6);
      ctx.fillRect(px + s * 0.65, py + s * 0.2, s * 0.09, s * 0.6);
      ctx.fillStyle = '#d9a443';
      ctx.fillRect(px + s * 0.45, py + s * 0.44, s * 0.1, s * 0.14);
    } else if (ob === OBJ_BARREL) {
      ctx.fillStyle = '#8b582c';
      ctx.beginPath(); ctx.arc(px + s * 0.5, py + s * 0.5, s * 0.34, 0, Math.PI * 2); ctx.fill();
      ctx.strokeStyle = '#2f1c0d'; ctx.lineWidth = Math.max(1.3, s * 0.04); ctx.stroke();
      ctx.strokeStyle = '#4c4f52'; ctx.lineWidth = Math.max(1, s * 0.03);
      ctx.beginPath(); ctx.arc(px + s * 0.5, py + s * 0.5, s * 0.26, 0, Math.PI * 2); ctx.stroke();
    } else if (ob === OBJ_CRATE) {
      ctx.fillStyle = '#a27242';
      ctx.fillRect(px + s * 0.14, py + s * 0.14, s * 0.72, s * 0.72);
      ctx.strokeStyle = '#3b2410'; ctx.lineWidth = Math.max(1.2, s * 0.04);
      ctx.strokeRect(px + s * 0.14, py + s * 0.14, s * 0.72, s * 0.72);
      ctx.beginPath();
      ctx.moveTo(px + s * 0.14, py + s * 0.14); ctx.lineTo(px + s * 0.86, py + s * 0.86);
      ctx.stroke();
    } else if (ob === OBJ_SHELF) {
      ctx.fillStyle = '#6c4524';
      ctx.fillRect(px + s * 0.1, py + s * 0.12, s * 0.8, s * 0.76);
      ctx.fillStyle = '#a44835'; ctx.fillRect(px + s * 0.18, py + s * 0.22, s * 0.16, s * 0.5);
      ctx.fillStyle = '#4f7a58'; ctx.fillRect(px + s * 0.4, py + s * 0.2, s * 0.16, s * 0.54);
      ctx.fillStyle = '#c49642'; ctx.fillRect(px + s * 0.62, py + s * 0.24, s * 0.18, s * 0.48);
      ctx.strokeStyle = '#2d1a0b'; ctx.lineWidth = Math.max(1.1, s * 0.04);
      ctx.strokeRect(px + s * 0.1, py + s * 0.12, s * 0.8, s * 0.76);
    } else if (ob === OBJ_ANVIL) {
      ctx.fillStyle = '#7e5531';
      ctx.beginPath(); ctx.arc(px + s * 0.5, py + s * 0.52, s * 0.36, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = '#494e54';
      ctx.fillRect(px + s * 0.22, py + s * 0.34, s * 0.56, s * 0.32);
      ctx.strokeStyle = '#1b1d20'; ctx.lineWidth = Math.max(1.2, s * 0.04);
      ctx.strokeRect(px + s * 0.22, py + s * 0.34, s * 0.56, s * 0.32);
    } else if (ob === OBJ_TROUGH) {
      ctx.fillStyle = '#5e452e';
      ctx.fillRect(px + s * 0.12, py + s * 0.08, s * 0.76, s * 0.84);
      ctx.fillStyle = '#6d98a8';
      ctx.fillRect(px + s * 0.2, py + s * 0.16, s * 0.6, s * 0.68);
      ctx.strokeStyle = '#281d12'; ctx.lineWidth = 1.2;
      ctx.strokeRect(px + s * 0.12, py + s * 0.08, s * 0.76, s * 0.84);
    } else if (ob === OBJ_PILLAR) {
      ctx.fillStyle = 'rgba(18,16,14,0.32)';
      ctx.beginPath(); ctx.arc(px + s * 0.55, py + s * 0.56, s * 0.36, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = '#a39b8e';
      ctx.beginPath(); ctx.arc(px + s * 0.5, py + s * 0.5, s * 0.35, 0, Math.PI * 2); ctx.fill();
      ctx.strokeStyle = '#332e28'; ctx.lineWidth = Math.max(1.4, s * 0.045); ctx.stroke();
    } else if (ob === OBJ_ALTAR || ob === OBJ_STELE) {
      var glow = 0.72 + 0.28 * Math.sin(now * 0.004);
      ctx.fillStyle = '#546468';
      ctx.fillRect(px + s * 0.12, py + s * 0.12, s * 0.76, s * 0.76);
      ctx.strokeStyle = 'rgba(144, 232, 212, ' + glow + ')';
      ctx.lineWidth = Math.max(1.6, s * 0.055);
      ctx.strokeRect(px + s * 0.2, py + s * 0.2, s * 0.6, s * 0.6);
    } else if (ob === OBJ_PUDDLE) {
      ctx.fillStyle = 'rgba(84, 128, 146, 0.42)';
      ctx.beginPath();
      ctx.ellipse(px + s * 0.5, py + s * 0.52, s * 0.34, s * 0.24, 0.3, 0, Math.PI * 2);
      ctx.fill();
    } else if (ob === OBJ_RUBBLE) {
      ctx.fillStyle = '#606466';
      ctx.beginPath(); ctx.arc(px + s * 0.38, py + s * 0.48, s * 0.24, 0, Math.PI * 2); ctx.fill();
      ctx.beginPath(); ctx.arc(px + s * 0.64, py + s * 0.58, s * 0.2, 0, Math.PI * 2); ctx.fill();
      ctx.strokeStyle = '#242728'; ctx.lineWidth = 1.1; ctx.stroke();
    }
    ctx.restore();
  }

  function drawHumanoidCircle(ctx, sx, sy, s, glyph, isPlayer, walkPhase) {
    var r = Math.max(10, (PERSON_DIAM_M * 0.5 / TILE_M) * s);
    var bob = Math.sin(walkPhase || 0) * Math.min(2.0, r * 0.08);
    ctx.save();
    ctx.fillStyle = 'rgba(18, 14, 10, 0.34)';
    ctx.beginPath();
    ctx.ellipse(sx + r * 0.16, sy + r * 0.22, r * 1.02, r * 0.88, 0, 0, Math.PI * 2);
    ctx.fill();

    ctx.fillStyle = isPlayer ? '#b53f24' : '#2a4a6b';
    ctx.strokeStyle = '#fbf4e6';
    ctx.lineWidth = Math.max(1.8, r * 0.13);
    ctx.beginPath();
    ctx.arc(sx, sy + bob, r, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();

    ctx.fillStyle = '#fff9ee';
    ctx.font = '700 ' + Math.round(r * 1.12) + 'px "Noto Sans TC", serif';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(glyph || (isPlayer ? '我' : '人'), sx, sy + bob + 0.5);
    ctx.restore();
  }

  function drawPill(ctx, cx, cy, text, bg, border, fg) {
    ctx.save();
    ctx.font = '700 11.5px "Noto Sans TC", sans-serif';
    var tw = ctx.measureText(text).width;
    var pw = tw + 14, ph = 22;
    var x0 = cx - pw * 0.5, y0 = cy - ph * 0.5;
    ctx.fillStyle = bg;
    ctx.strokeStyle = border;
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    ctx.roundRect(x0, y0, pw, ph, 999);
    ctx.fill();
    ctx.stroke();
    ctx.fillStyle = fg;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(text, cx, cy + 0.5);
    ctx.restore();
    return { x0: x0, y0: y0, x1: x0 + pw, y1: y0 + ph };
  }

  /* ═══ 掛載 1m×1m 室內地圖實例 ═══ */
  function mount(container, opts) {
    opts = opts || {};
    var onMoveNode = opts.onMoveNode || function () {};
    var onTalkPerson = opts.onTalkPerson || function () {};
    var onInspectObject = opts.onInspectObject || function () {};

    container.innerHTML =
      '<div class="in1m-root">' +
        '<canvas class="m5-canvas"></canvas>' +
        '<div class="in1m-top-controls">' +
          '<button type="button" class="m5-pill in1m-btn-exit" title="步行至出口離室" aria-label="步行至出口離室">🚪</button>' +
          '<button type="button" class="m5-pill in1m-btn-center active" title="回到目前位置" aria-label="回到目前位置">📍</button>' +
        '</div>' +
        '<button type="button" class="m5-door-prompt" hidden><span class="m5-door-text">推門出街</span><span class="m5-door-key">E</span></button>' +
        '<div class="m5-scale"><span class="m5-scale-bar"></span><span class="m5-scale-txt">1 m</span></div>' +
      '</div>';

    var root = container.querySelector('.in1m-root');
    var canvas = container.querySelector('.m5-canvas');
    var ctx = canvas.getContext('2d', { alpha: false });
    var btnExit = container.querySelector('.in1m-btn-exit');
    var btnCenter = container.querySelector('.in1m-btn-center');
    var doorPrompt = container.querySelector('.m5-door-prompt');
    var doorText = container.querySelector('.m5-door-text');
    var scaleBar = container.querySelector('.m5-scale-bar');
    var scaleTxt = container.querySelector('.m5-scale-txt');

    var viewW = 400, viewH = 300, dpr = 1;
    var destroyed = false, frozen = false, rafId = 0;
    var viewportInset = { right: 0, bottom: 0 };
    var keys = new Set();
    var pointers = new Map();
    var dragging = false, dragMoved = false, dragStartX = 0, dragStartY = 0, dragCamX = 0, dragCamY = 0;
    var pinchDist0 = 0, pinchZoom0 = 48;
    var lastTapTime = 0, lastTapX = 0, lastTapY = 0;

    var state = {
      nodeId: null,
      grid: null,
      x: 5.5,
      y: 5.5,
      playerChar: '我',
      walkPhase: 0,
      path: [],
      runFast: false,
      pendingDoor: null,
      pendingTalkId: null,
      pendingObjectId: null,
      activeDoor: null,
      npcs: [],       // { id, name, glyph, x, y }
      objects: [],    // { id, name, x, y }
      drawnDoors: [],
      drawnObjects: []
    };

    var cam = { x: 5.5, y: 5.5, tilePx: 48, follow: true };

    function centerX() { return Math.max(60, (viewW - viewportInset.right) * 0.5); }
    function centerY() { return Math.max(60, (viewH - viewportInset.bottom) * 0.5); }
    function w2s(wx, wy) { return [(wx - cam.x) * cam.tilePx + centerX(), (wy - cam.y) * cam.tilePx + centerY()]; }
    function s2w(sx, sy) { return [(sx - centerX()) / cam.tilePx + cam.x, (sy - centerY()) / cam.tilePx + cam.y]; }

    function fitRoomZoom() {
      if (!state.grid) return 48;
      var availW = Math.max(180, viewW - viewportInset.right - 36);
      var availH = Math.max(180, viewH - viewportInset.bottom - 110);
      var fit = Math.min(availW / state.grid.w, availH / state.grid.h);
      return Math.max(MIN_TILE_PX, Math.min(68, fit));
    }

    function resize() {
      var rect = root.getBoundingClientRect();
      if (rect.width < 10 || rect.height < 10) return;
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      viewW = rect.width;
      viewH = rect.height;
      canvas.width = Math.round(viewW * dpr);
      canvas.height = Math.round(viewH * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }

    function syncFromView(v) {
      if (!v || !v.scene) return;
      var sc = v.scene;
      var me = v.player || {};
      var pName = String(me.display_name || me.name || '我').trim();
      state.playerChar = pName ? pName.charAt(0) : '我';

      var nodeChanged = sc.node_id !== state.nodeId;
      if (nodeChanged) {
        state.nodeId = sc.node_id;
        state.grid = buildIndoorBlueprint(sc, me);
        var sp = findNearestWalkableTile(state.grid, state.grid.spawn[0], state.grid.spawn[1]);
        state.x = sp[0];
        state.y = sp[1];
        state.path = [];
        state.pendingDoor = null;
        state.pendingTalkId = null;
        state.pendingObjectId = null;
        state.activeDoor = null;
        resize();
        cam.tilePx = fitRoomZoom();
        cam.x = state.grid.w * 0.5;
        cam.y = state.grid.h * 0.5;
        cam.follow = true;
      }

      // Sync indoor NPCs onto stable walkable 1m tiles (never overlapping walls/furniture)
      var rawNpcs = (Array.isArray(sc.npcs) ? sc.npcs : []).slice(0, 14);
      var spots = state.grid ? state.grid.npcSpots : [];
      var used = new Set();
      state.npcs = rawNpcs.map(function (n, idx) {
        var spot = spots[idx % Math.max(1, spots.length)] || [state.grid.w * 0.5, state.grid.h * 0.5];
        var ox = idx >= spots.length ? ((idx % 3) - 1) * 1.1 : 0;
        var oy = idx >= spots.length ? (Math.floor(idx / 3) * 0.9) : 0;
        var pos = findNearestWalkableTile(state.grid, spot[0] + ox, spot[1] + oy);
        var key = Math.floor(pos[0]) + ',' + Math.floor(pos[1]);
        if (used.has(key)) {
          pos = findNearestWalkableTile(state.grid, pos[0] + 1, pos[1]);
        }
        used.add(Math.floor(pos[0]) + ',' + Math.floor(pos[1]));
        var nm = String(n.name || '旅人').trim();
        return {
          id: n.id,
          name: nm,
          glyph: nm.replace(/^陌生的/, '').charAt(0) || '人',
          x: pos[0],
          y: pos[1]
        };
      });

      // Sync indoor objects onto walkable interaction tiles
      var rawObjs = Array.isArray(sc.objects) ? sc.objects : [];
      var oSpots = state.grid ? state.grid.objSpots : [];
      state.objects = rawObjs.slice(0, 6).map(function (ob, idx) {
        var sp2 = oSpots[idx % Math.max(1, oSpots.length)] || [state.grid.w * 0.5, state.grid.h * 0.5];
        var p2 = findNearestWalkableTile(state.grid, sp2[0], sp2[1]);
        return {
          id: ob.object_id,
          name: shortLabel(ob.name || '物件'),
          x: p2[0],
          y: p2[1]
        };
      });
    }

    function walkToDoor(door, runFast) {
      if (!state.grid || !door) return { ok: false };
      var gx = door.x + (door.w === 2 ? 1.0 : 0.5);
      var gy = door.y + 0.5;
      var p = findPathAStar(state.grid, state.x, state.y, gx, gy);
      state.path = p.length ? p : [[gx, gy]];
      state.runFast = !!runFast;
      state.pendingDoor = door;
      state.pendingTalkId = null;
      state.pendingObjectId = null;
      cam.follow = true;
      btnCenter.classList.add('active');
      return { ok: true, label: door.label };
    }

    btnExit.addEventListener('click', function (e) {
      e.stopPropagation();
      if (!state.grid || !state.grid.doors.length) return;
      var mainD = state.grid.doors.find(function (d) { return d.isMainExit; }) || state.grid.doors[0];
      walkToDoor(mainD, false);
    });
    btnCenter.addEventListener('click', function (e) {
      e.stopPropagation();
      cam.follow = true;
      cam.tilePx = fitRoomZoom();
      cam.x = state.x;
      cam.y = state.y;
      btnCenter.classList.add('active');
    });
    doorPrompt.addEventListener('click', function (e) {
      e.stopPropagation();
      if (state.activeDoor && state.activeDoor.to) {
        onMoveNode(state.activeDoor.to);
      }
    });

    canvas.addEventListener('pointerdown', function (e) {
      if (frozen) return;
      var rect = canvas.getBoundingClientRect();
      var sx = e.clientX - rect.left, sy = e.clientY - rect.top;
      try { canvas.setPointerCapture(e.pointerId); } catch (_) {}
      pointers.set(e.pointerId, { x: sx, y: sy });
      if (pointers.size === 1) {
        dragging = true; dragMoved = false;
        dragStartX = sx; dragStartY = sy;
        dragCamX = cam.x; dragCamY = cam.y;
      } else if (pointers.size === 2) {
        dragging = false;
        var pts = Array.from(pointers.values());
        pinchDist0 = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
        pinchZoom0 = cam.tilePx;
      }
    });

    canvas.addEventListener('pointermove', function (e) {
      if (frozen) return;
      var rect = canvas.getBoundingClientRect();
      var sx = e.clientX - rect.left, sy = e.clientY - rect.top;
      if (pointers.has(e.pointerId)) pointers.set(e.pointerId, { x: sx, y: sy });
      if (pointers.size === 2 && pinchDist0 > 10) {
        var pts = Array.from(pointers.values());
        var dist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
        cam.follow = false;
        cam.tilePx = Math.max(MIN_TILE_PX, Math.min(MAX_TILE_PX, pinchZoom0 * (dist / pinchDist0)));
        btnCenter.classList.remove('active');
        return;
      }
      if (dragging && pointers.size === 1) {
        var dx = sx - dragStartX, dy = sy - dragStartY;
        if (Math.hypot(dx, dy) > 8) {
          dragMoved = true;
          cam.follow = false;
          cam.x = dragCamX - dx / cam.tilePx;
          cam.y = dragCamY - dy / cam.tilePx;
          btnCenter.classList.remove('active');
        }
      }
    });

    function onPtrEnd(e) {
      pointers.delete(e.pointerId);
      if (pointers.size > 0) return;
      var wasDrag = dragMoved;
      dragging = false; dragMoved = false;
      if (frozen || wasDrag || !state.grid) return;

      var rect = canvas.getBoundingClientRect();
      var sx = e.clientX - rect.left, sy = e.clientY - rect.top;
      var now = performance.now();
      var isDouble = (now - lastTapTime < 340) && Math.hypot(sx - lastTapX, sy - lastTapY) < 28;
      lastTapTime = now; lastTapX = sx; lastTapY = sy;

      // 1. Tap door pill -> walk physically to doorway & transition!
      for (var di = 0; di < state.drawnDoors.length; di++) {
        var dd = state.drawnDoors[di];
        if (sx >= dd.x0 - 6 && sx <= dd.x1 + 6 && sy >= dd.y0 - 6 && sy <= dd.y1 + 6) {
          walkToDoor(dd.door, isDouble);
          return;
        }
      }

      // 2. Tap NPC 1m circle -> walk up beside them & open talk!
      for (var ni = 0; ni < state.npcs.length; ni++) {
        var npc = state.npcs[ni];
        var nsp = w2s(npc.x, npc.y);
        if (Math.hypot(sx - nsp[0], sy - nsp[1]) <= Math.max(20, cam.tilePx * 0.48)) {
          if (Math.hypot(state.x - npc.x, state.y - npc.y) <= 1.9) {
            state.path = [];
            onTalkPerson(npc.id);
          } else {
            state.path = findPathAStar(state.grid, state.x, state.y, npc.x, npc.y);
            state.runFast = isDouble;
            state.pendingTalkId = npc.id;
            state.pendingDoor = null;
            state.pendingObjectId = null;
          }
          return;
        }
      }

      // 3. Tap indoor object badge -> walk up beside it & inspect!
      for (var oi = 0; oi < state.drawnObjects.length; oi++) {
        var dob = state.drawnObjects[oi];
        if (sx >= dob.x0 - 5 && sx <= dob.x1 + 5 && sy >= dob.y0 - 5 && sy <= dob.y1 + 5) {
          if (Math.hypot(state.x - dob.obj.x, state.y - dob.obj.y) <= 1.9) {
            state.path = [];
            onInspectObject(dob.obj.id);
          } else {
            state.path = findPathAStar(state.grid, state.x, state.y, dob.obj.x, dob.obj.y);
            state.runFast = isDouble;
            state.pendingObjectId = dob.obj.id;
            state.pendingDoor = null;
            state.pendingTalkId = null;
          }
          return;
        }
      }

      // 4. Tap floor / doorway tile -> A* walk along 1m grid!
      var wp = s2w(sx, sy);
      var tx = Math.floor(wp[0]), ty = Math.floor(wp[1]);
      var tappedDoor = state.grid.doors.find(function (d) {
        return ty === d.y && tx >= d.x && tx < d.x + (d.w || 1);
      });
      if (tappedDoor) {
        walkToDoor(tappedDoor, isDouble);
        return;
      }
      state.path = findPathAStar(state.grid, state.x, state.y, wp[0], wp[1]);
      state.runFast = isDouble;
      state.pendingDoor = null;
      state.pendingTalkId = null;
      state.pendingObjectId = null;
      cam.follow = true;
      btnCenter.classList.add('active');
    }
    canvas.addEventListener('pointerup', onPtrEnd);
    canvas.addEventListener('pointercancel', onPtrEnd);

    canvas.addEventListener('wheel', function (e) {
      if (frozen) return;
      e.preventDefault();
      var factor = e.deltaY < 0 ? 1.15 : (1 / 1.15);
      cam.tilePx = Math.max(MIN_TILE_PX, Math.min(MAX_TILE_PX, cam.tilePx * factor));
    }, { passive: false });

    function onKeyDown(e) {
      if (destroyed || frozen) return;
      var tag = e.target && e.target.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      var k = e.key.toLowerCase();
      if ((k === 'e' || k === 'enter') && state.activeDoor && state.activeDoor.to) {
        e.preventDefault();
        onMoveNode(state.activeDoor.to);
        return;
      }
      if (['w', 'a', 's', 'd', 'arrowup', 'arrowdown', 'arrowleft', 'arrowright', 'shift'].indexOf(k) >= 0) {
        keys.add(k);
      }
    }
    function onKeyUp(e) { keys.delete(e.key.toLowerCase()); }
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('keyup', onKeyUp);

    var ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(resize) : null;
    if (ro) ro.observe(root);

    function render(now) {
      if (!state.grid) return;
      var g = state.grid;
      var isNight = document.documentElement.classList.contains('sw-night');
      ctx.fillStyle = g.theme === 'dungeon' ? '#141718' : (isNight ? '#1b1612' : '#ded4c2');
      ctx.fillRect(0, 0, viewW, viewH);

      var s = cam.tilePx;
      // Floor pass
      for (var y = 0; y < g.h; y++) {
        for (var x = 0; x < g.w; x++) {
          var p = w2s(x, y);
          if (p[0] + s < -8 || p[1] + s < -8 || p[0] > viewW + 8 || p[1] > viewH + 8) continue;
          drawFloorTile(ctx, g, g.getFl(x, y), p[0], p[1], s, x, y);
        }
      }

      // Subtle 1m metric grid hairlines so players can feel the 1m×1m tile craft
      ctx.save();
      ctx.strokeStyle = g.theme === 'dungeon' ? 'rgba(255,255,255,0.04)' : 'rgba(54,38,22,0.06)';
      ctx.lineWidth = 1;
      for (var gx = 0; gx <= g.w; gx++) {
        var gp = w2s(gx, 0), gp2 = w2s(gx, g.h);
        ctx.beginPath(); ctx.moveTo(gp[0], gp[1]); ctx.lineTo(gp2[0], gp2[1]); ctx.stroke();
      }
      for (var gy = 0; gy <= g.h; gy++) {
        var hp = w2s(0, gy), hp2 = w2s(g.w, gy);
        ctx.beginPath(); ctx.moveTo(hp[0], hp[1]); ctx.lineTo(hp2[0], hp2[1]); ctx.stroke();
      }
      ctx.restore();

      // Walls & furniture pass
      for (var oy = 0; oy < g.h; oy++) {
        for (var ox = 0; ox < g.w; ox++) {
          var ob = g.getOb(ox, oy);
          if (ob === OBJ_NONE) continue;
          var op = w2s(ox, oy);
          if (op[0] + s < -8 || op[1] + s < -8 || op[0] > viewW + 8 || op[1] > viewH + 8) continue;
          drawObjTile(ctx, g, ob, op[0], op[1], s, ox, oy, now);
        }
      }

      // Active path dotted footprints
      if (state.path.length > 0) {
        ctx.save();
        ctx.strokeStyle = 'rgba(181, 63, 36, 0.55)';
        ctx.lineWidth = 2.2;
        ctx.setLineDash([4, 5]);
        ctx.beginPath();
        var p0 = w2s(state.x, state.y);
        ctx.moveTo(p0[0], p0[1]);
        for (var pi = 0; pi < state.path.length; pi++) {
          var pp = w2s(state.path[pi][0], state.path[pi][1]);
          ctx.lineTo(pp[0], pp[1]);
        }
        ctx.stroke();
        ctx.restore();
      }

      // Indoor interactive object badges
      state.drawnObjects = [];
      for (var bi = 0; bi < state.objects.length; bi++) {
        var obj = state.objects[bi];
        var osp = w2s(obj.x, obj.y);
        var oBox = drawPill(ctx, osp[0], osp[1], obj.name, 'rgba(34, 26, 18, 0.84)', 'rgba(222, 184, 118, 0.78)', '#fdf4e2');
        oBox.obj = obj;
        state.drawnObjects.push(oBox);
      }

      // Doorway & staircase labels
      state.drawnDoors = [];
      for (var di = 0; di < g.doors.length; di++) {
        var d = g.doors[di];
        var dcx = d.x + (d.w === 2 ? 1.0 : 0.5);
        var dcy = d.y + 0.5;
        var dsp = w2s(dcx, dcy);
        var dBox = drawPill(ctx, dsp[0], dsp[1], d.label, 'rgba(24, 19, 14, 0.90)', 'rgba(240, 188, 102, 0.88)', '#fff5e0');
        dBox.door = d;
        state.drawnDoors.push(dBox);
      }

      // NPC 1m circles
      for (var ni = 0; ni < state.npcs.length; ni++) {
        var npc = state.npcs[ni];
        var nsp = w2s(npc.x, npc.y);
        drawHumanoidCircle(ctx, nsp[0], nsp[1], s, npc.glyph, false, now * 0.002 + ni);
        ctx.save();
        ctx.font = '700 10.5px "Noto Sans TC", sans-serif';
        ctx.textAlign = 'center';
        ctx.fillStyle = 'rgba(20,16,12,0.78)';
        var nw = ctx.measureText(npc.name).width + 8;
        ctx.beginPath();
        ctx.roundRect(nsp[0] - nw * 0.5, nsp[1] + s * 0.44, nw, 15, 6);
        ctx.fill();
        ctx.fillStyle = '#f8f0e2';
        ctx.fillText(npc.name, nsp[0], nsp[1] + s * 0.44 + 11);
        ctx.restore();
      }

      // Player 1m circle
      var psp = w2s(state.x, state.y);
      drawHumanoidCircle(ctx, psp[0], psp[1], s, state.playerChar, true, state.walkPhase);

      // Night warm candle/hearth atmosphere tint
      if (isNight && g.theme !== 'dungeon') {
        ctx.fillStyle = 'rgba(24, 15, 8, 0.24)';
        ctx.fillRect(0, 0, viewW, viewH);
      }

      // Update metric scale bar (1 m / 2 m)
      var scaleM = s >= 42 ? 1 : 2;
      scaleBar.style.width = Math.round(scaleM * s) + 'px';
      scaleTxt.textContent = scaleM + ' m';
    }

    var lastT = performance.now();
    function loop(now) {
      if (destroyed) return;
      var dt = Math.min(0.05, (now - lastT) / 1000);
      lastT = now;

      if (!frozen && state.grid && viewW > 10 && viewH > 10) {
        var kx = (keys.has('d') || keys.has('arrowright') ? 1 : 0) - (keys.has('a') || keys.has('arrowleft') ? 1 : 0);
        var ky = (keys.has('s') || keys.has('arrowdown') ? 1 : 0) - (keys.has('w') || keys.has('arrowup') ? 1 : 0);
        var moving = false;

        if (kx !== 0 || ky !== 0) {
          state.path = [];
          state.pendingDoor = null;
          state.pendingTalkId = null;
          state.pendingObjectId = null;
          var kl = Math.hypot(kx, ky);
          var spd = (keys.has('shift') ? RUN_SPEED_MPS : WALK_SPEED_MPS) / TILE_M;
          var nx = state.x + (kx / kl) * spd * dt;
          var ny = state.y + (ky / kl) * spd * dt;
          if (canStandAt(state.grid, nx, state.y)) { state.x = nx; moving = true; }
          if (canStandAt(state.grid, state.x, ny)) { state.y = ny; moving = true; }
        } else if (state.path.length > 0) {
          var wp = state.path[0];
          var dx = wp[0] - state.x, dy = wp[1] - state.y;
          var dist = Math.hypot(dx, dy);
          var step = ((state.runFast ? RUN_SPEED_MPS : WALK_SPEED_MPS) / TILE_M) * dt;
          if (dist <= step + 0.08) {
            state.x = wp[0];
            state.y = wp[1];
            state.path.shift();
          } else {
            state.x += (dx / dist) * step;
            state.y += (dy / dist) * step;
          }
          moving = true;

          // Arrival hooks for NPC talk / Object inspect / Door transition
          if (state.pendingTalkId) {
            var tNpc = state.npcs.find(function (n) { return n.id === state.pendingTalkId; });
            if (tNpc && Math.hypot(state.x - tNpc.x, state.y - tNpc.y) <= 1.8) {
              var tid = state.pendingTalkId;
              state.pendingTalkId = null;
              state.path = [];
              onTalkPerson(tid);
            }
          }
          if (state.pendingObjectId) {
            var tObj = state.objects.find(function (o) { return o.id === state.pendingObjectId; });
            if (tObj && Math.hypot(state.x - tObj.x, state.y - tObj.y) <= 1.8) {
              var oid = state.pendingObjectId;
              state.pendingObjectId = null;
              state.path = [];
              onInspectObject(oid);
            }
          }
          if (state.pendingDoor) {
            var dcx = state.pendingDoor.x + (state.pendingDoor.w === 2 ? 1.0 : 0.5);
            var dcy = state.pendingDoor.y + 0.5;
            if (Math.hypot(state.x - dcx, state.y - dcy) <= 1.15 || state.path.length === 0) {
              var goTo = state.pendingDoor.to;
              state.pendingDoor = null;
              state.path = [];
              onMoveNode(goTo);
            }
          }
        }

        if (moving) state.walkPhase += dt * (state.runFast || keys.has('shift') ? 13 : 8);

        // Proximity doorway prompt
        var nearDoor = null, nearD = 1.45;
        for (var di = 0; di < state.grid.doors.length; di++) {
          var dd = state.grid.doors[di];
          var ddist = Math.hypot(state.x - (dd.x + (dd.w === 2 ? 1.0 : 0.5)), state.y - (dd.y + 0.5));
          if (ddist < nearD) { nearD = ddist; nearDoor = dd; }
        }
        state.activeDoor = nearDoor;
        if (nearDoor) {
          doorText.textContent = nearDoor.label;
          doorPrompt.hidden = false;
        } else {
          doorPrompt.hidden = true;
        }

        if (cam.follow) {
          var targetCamX = (state.grid.w * cam.tilePx < viewW - viewportInset.right - 20) ? state.grid.w * 0.5 : state.x;
          var targetCamY = (state.grid.h * cam.tilePx < viewH - viewportInset.bottom - 80) ? state.grid.h * 0.5 : state.y;
          cam.x += (targetCamX - cam.x) * Math.min(1, dt * 8);
          cam.y += (targetCamY - cam.y) * Math.min(1, dt * 8);
        }

        render(now);
      }
      rafId = requestAnimationFrame(loop);
    }

    resize();
    if (opts.initialView) syncFromView(opts.initialView);
    rafId = requestAnimationFrame(loop);

    return {
      updateView: syncFromView,
      setFrozen: function (on) {
        frozen = !!on;
        if (frozen) {
          keys.clear();
          pointers.clear();
          dragging = false;
          state.path = [];
          state.pendingDoor = null;
          state.pendingTalkId = null;
          state.pendingObjectId = null;
          if (doorPrompt) doorPrompt.hidden = true;
        } else {
          resize();
        }
      },
      setViewportInset: function (inset) {
        viewportInset.right = Math.max(0, Number(inset && inset.right) || 0);
        viewportInset.bottom = Math.max(0, Number(inset && inset.bottom) || 0);
      },
      walkToExit: function (nodeId, runFast) {
        if (!state.grid) return { ok: false };
        var found = state.grid.doors.find(function (d) { return d.to === nodeId; });
        if (!found) return { ok: false };
        return walkToDoor(found, runFast);
      },
      _debugState: function () {
        return {
          nodeId: state.nodeId,
          gridW: state.grid ? state.grid.w : 0,
          gridH: state.grid ? state.grid.h : 0,
          x: state.x,
          y: state.y,
          tilePx: cam.tilePx,
          doors: state.grid ? state.grid.doors.length : 0,
          npcs: state.npcs.length,
          objects: state.objects.length,
          pathLen: state.path.length
        };
      },
      destroy: function () {
        destroyed = true;
        cancelAnimationFrame(rafId);
        if (ro) ro.disconnect();
        window.removeEventListener('keydown', onKeyDown);
        window.removeEventListener('keyup', onKeyUp);
      }
    };
  }

  window.IslandIndoorEngine = {
    mount: mount
  };
})();
