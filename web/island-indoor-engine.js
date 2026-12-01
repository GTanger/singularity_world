/* 《奇點世界・銀鷗島》1m×1m 逐格水彩室內地圖引擎
 * 架構與室外 5m×5m 引擎完全同源：
 *   1) 地板層：嚴格 1m×1m 逐格（木板／石磚／鵝卵石／坑道石板）＋ 外牆與門窗
 *   2) 地上物層（props）：床（佔 2 格）、櫃子／木箱（佔 2 格）、長桌、吧台、織毯、壁爐、鍛爐、
 *      鐵砧、酒桶、木箱、樓梯等皆為完整跨格手繪地上物件，附自然落地陰影與精準逐格碰撞。
 *   3) 零點擊瞬移：點擊地板、人物、地上物件或門戶／樓梯，一律沿 1m 格 A* 實步走過去（1.4 / 3.8 m/s）。
 */
(function () {
  'use strict';

  var TILE_M = 1.0;
  var PERSON_DIAM_M = 0.78;
  var WALK_SPEED_MPS = 1.4;
  var RUN_SPEED_MPS = 3.8;
  var MIN_TILE_PX = 24;
  var MAX_TILE_PX = 96;

  // 1m×1m 地板格類型（地板層）
  var FL_VOID = 0;
  var FL_PLANK = 1;
  var FL_PLANK_DUSTY = 2;
  var FL_STONE = 3;
  var FL_COBBLE = 4;
  var FL_DUNGEON = 5;

  // 結構格類型（僅牆體與門窗開口）
  var ST_NONE = 0;
  var ST_WALL_STONE = 1;
  var ST_WALL_WOOD = 2;
  var ST_WALL_ROCK = 3;
  var ST_WINDOW = 4;
  var ST_DOOR = 5;
  var ST_ARCH = 6;

  function isWallStruct(st) {
    return st === ST_WALL_STONE || st === ST_WALL_WOOD || st === ST_WALL_ROCK || st === ST_WINDOW;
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

  var sharedCobbleImg = null;
  var PROP_SPRITES = {};
  (function loadSharedTextures() {
    var img = new Image();
    img.onload = function () { sharedCobbleImg = img; };
    img.src = '/maps/tiles5m/cobble.webp';

    var names = [
      'bed', 'cabinet', 'chest', 'rug_red', 'table', 'hearth',
      'stool', 'barrel', 'crate', 'stairs', 'forge', 'anvil',
      'trough', 'pillar', 'altar'
    ];
    names.forEach(function (nm) {
      var sp = new Image();
      sp.onload = function () { PROP_SPRITES[nm] = sp; };
      sp.src = '/maps/indoor_props/' + nm + '.webp?v=20261130r47';
    });
  })();

  function drawSpriteBox(ctx, img, px, py, pw, ph, rotRad, padPx, withShadow) {
    var cx = px + pw * 0.5, cy = py + ph * 0.5;
    var rotated90 = Math.abs(Math.abs(rotRad) - Math.PI * 0.5) < 0.05;
    var dw = Math.max(4, (rotated90 ? ph : pw) - padPx * 2);
    var dh = Math.max(4, (rotated90 ? pw : ph) - padPx * 2);
    ctx.save();
    ctx.translate(cx, cy);
    if (rotRad) ctx.rotate(rotRad);
    if (withShadow) {
      // Soft flat ground contact shadow (ZERO per-frame ctx.shadowBlur GPU/CPU tax!)
      ctx.fillStyle = 'rgba(20, 12, 6, 0.22)';
      ctx.beginPath();
      ctx.roundRect(-dw * 0.46 + Math.max(2, dw * 0.04), -dh * 0.44 + Math.max(3, dh * 0.06), dw * 0.94, dh * 0.92, Math.max(3, Math.min(dw, dh) * 0.14));
      ctx.fill();
    }
    ctx.drawImage(img, -dw * 0.5, -dh * 0.5, dw, dh);
    ctx.restore();
  }

  /* ═══ 1m×1m 室內空間建構器：地板格 ＋ 牆門結構 ＋ 地上物件列表（props） ═══ */
  function createRoom(w, h, baseFloor, wallKind) {
    var fl = new Uint8Array(w * h);
    var st = new Uint8Array(w * h);
    var solid = new Uint8Array(w * h);
    for (var y = 0; y < h; y++) {
      for (var x = 0; x < w; x++) {
        var idx = y * w + x;
        fl[idx] = baseFloor;
        if (x === 0 || y === 0 || x === w - 1 || y === h - 1) {
          st[idx] = wallKind;
          solid[idx] = 1;
        }
      }
    }
    return {
      w: w,
      h: h,
      fl: fl,
      st: st,
      solid: solid,
      props: [],     // 地上物：{ kind, x, y, w, h, dir, color, solid, boundObjectId }
      doors: [],     // 門戶／樓梯：{ x, y, w, to, label, isMainExit, isStairs, dir }
      spawn: [Math.floor(w / 2) + 0.5, h - 2.5],
      npcSpots: [],
      objSpots: [],
      theme: 'warm',
      setFl: function (x, y, v) { if (x >= 0 && y >= 0 && x < w && y < h) fl[y * w + x] = v; },
      fillFl: function (x0, y0, x1, y1, v) {
        for (var yy = y0; yy <= y1; yy++) for (var xx = x0; xx <= x1; xx++) this.setFl(xx, yy, v);
      },
      setSt: function (x, y, v) {
        if (x < 0 || y < 0 || x >= w || y >= h) return;
        st[y * w + x] = v;
        solid[y * w + x] = isWallStruct(v) ? 1 : 0;
      },
      fillSt: function (x0, y0, x1, y1, v) {
        for (var yy = y0; yy <= y1; yy++) for (var xx = x0; xx <= x1; xx++) this.setSt(xx, yy, v);
      },
      addProp: function (p) {
        var prop = {
          kind: p.kind,
          x: p.x,
          y: p.y,
          w: p.w || 1,
          h: p.h || 1,
          dir: p.dir || 'S',
          color: p.color || null,
          solid: p.solid !== false,
          boundObjectId: null
        };
        this.props.push(prop);
        if (prop.solid) {
          for (var yy = Math.floor(prop.y); yy < Math.ceil(prop.y + prop.h); yy++) {
            for (var xx = Math.floor(prop.x); xx < Math.ceil(prop.x + prop.w); xx++) {
              if (xx >= 0 && yy >= 0 && xx < w && yy < h) solid[yy * w + xx] = 1;
            }
          }
        }
        return prop;
      },
      getFl: function (x, y) { return (x >= 0 && y >= 0 && x < w && y < h) ? fl[y * w + x] : FL_VOID; },
      getSt: function (x, y) { return (x >= 0 && y >= 0 && x < w && y < h) ? st[y * w + x] : ST_WALL_STONE; },
      isSolid: function (x, y) { return (x < 0 || y < 0 || x >= w || y >= h) ? true : solid[y * w + x] !== 0; }
    };
  }

  function classifyIndoorArchetype(sc) {
    var nid = String((sc && sc.node_id) || '');
    var kind = String((sc && sc.kind) || '');
    if ((sc && sc.dungeon) || kind === 'dungeon' || nid.indexOf('oi:dng_pit:') === 0) return 'dungeon';
    if (nid.indexOf(':saltwave_shack') >= 0) return 'saltwave_shack';
    if (nid.indexOf(':grain_market_hall') >= 0) return 'grain_market_hall';
    if (nid.indexOf(':tidewatch_teahouse') >= 0) return 'tidewatch_teahouse';
    if (nid.indexOf(':rusty_anchor_tavern') >= 0 || nid.indexOf(':tavern') >= 0) return 'tavern_1f';
    if (nid.indexOf(':inn_upstairs') >= 0) return 'inn_upstairs';
    if (kind === 'inn_room' || nid.indexOf(':inn_room_') >= 0) return 'inn_room';
    if (nid.indexOf(':bal_forge') >= 0) return 'forge';
    if (nid.indexOf(':gale_carriage') >= 0) return 'carriage';
    if (nid.indexOf(':tally_house') >= 0) return 'tally_house';
    if (nid.indexOf(':herb_hall') >= 0) return 'herb_hall';
    if (nid.indexOf(':workshop') >= 0) return 'workshop';
    if (kind === 'lighthouse' || nid.indexOf(':north_lighthouse') >= 0 || nid.indexOf(':lighthouse') >= 0) return 'lighthouse';
    if (kind === 'beacon_tower' || nid.indexOf(':south_beacon') >= 0 || nid.indexOf(':watchtower') >= 0) return 'beacon_tower';
    if (kind === 'civic' || nid.indexOf(':civic_hall') >= 0) return 'civic_hall';
    if (kind === 'house_vacant') return 'house_vacant';
    return 'house';
  }

  function buildIndoorRoom(sc, player) {
    var nid = String((sc && sc.node_id) || 'indoor');
    var h = hashStr(nid);
    var arch = classifyIndoorArchetype(sc);
    var exits = Array.isArray(sc && sc.exits) ? sc.exits : [];
    var outdoorExits = exits.filter(function (e) { return e && e.to && !e.to_indoor; });
    var indoorExits = exits.filter(function (e) { return e && e.to && e.to_indoor; });
    var mainExit = outdoorExits[0] || exits[0] || null;
    var g;

    if (arch === 'tavern_1f') {
      g = createRoom(16, 13, FL_PLANK, ST_WALL_STONE);
      g.fillFl(1, 11, 14, 11, FL_STONE);
      g.setSt(4, 0, ST_WINDOW); g.setSt(11, 0, ST_WINDOW);
      // 地上物：壁爐前紅絨織毯（4×2）、北牆石壁爐（2×1）、公櫃掛牌實木大櫃（2×1）
      g.addProp({ kind: 'rug', x: 6, y: 2.1, w: 4, h: 2, color: 'red', solid: false });
      g.addProp({ kind: 'hearth', x: 7, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'cabinet', x: 3, y: 1, w: 2, h: 1, dir: 'S' });
      // 西側一體成型 L 型橡木吧台（單一多邊形無接縫，南端 (2,8) 留酒保出入豁口）＋ 酒桶與圓凳
      g.addProp({ kind: 'bar_l', x: 2, y: 4, w: 3, h: 5, solid: false });
      for (var bx = 2; bx <= 4; bx++) { g.solid[4 * g.w + bx] = 1; }
      g.solid[8 * g.w + 3] = 1; g.solid[8 * g.w + 4] = 1;
      for (var by = 5; by <= 7; by++) { g.solid[by * g.w + 4] = 1; }
      g.addProp({ kind: 'barrel', x: 1, y: 5 }); g.addProp({ kind: 'barrel', x: 1, y: 6 }); g.addProp({ kind: 'barrel', x: 1, y: 7 });
      g.addProp({ kind: 'barrel', x: 1, y: 10 }); g.addProp({ kind: 'barrel', x: 2, y: 10 }); g.addProp({ kind: 'crate', x: 1, y: 11 });
      g.addProp({ kind: 'stool', x: 5, y: 5, solid: false }); g.addProp({ kind: 'stool', x: 5, y: 6, solid: false }); g.addProp({ kind: 'stool', x: 5, y: 7, solid: false });
      // 四張 2×1 實木長餐桌＋圓凳
      [[7, 5], [11, 5], [7, 8], [11, 8]].forEach(function (tp) {
        g.addProp({ kind: 'table', x: tp[0], y: tp[1], w: 2, h: 1 });
        g.addProp({ kind: 'stool', x: tp[0], y: tp[1] + 1, solid: false });
        g.addProp({ kind: 'stool', x: tp[0] + 1, y: tp[1] + 1, solid: false });
      });
      // 東北角上二樓木梯（2×2 地上物，可走上）
      g.addProp({ kind: 'stairs_up', x: 13, y: 1, w: 2, h: 2, solid: false });
      var upEx = indoorExits.find(function (e) { return e.to.indexOf('inn_upstairs') >= 0 || e.to_kind === 'inn_room'; }) || indoorExits[0];
      if (upEx) {
        g.doors.push({ x: 13, y: 2, w: 2, to: upEx.to, label: '上樓 · ' + shortLabel(upEx.to_name), isStairs: true, dir: 'N' });
      }
      // 南牆大門
      g.setSt(7, 12, ST_DOOR); g.setSt(8, 12, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 7, y: 12, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [7.8, 10.6];
      g.npcSpots = [[2.6, 6.5], [6.5, 4.3], [9.5, 5.5], [10.5, 8.5], [6.5, 8.5], [13.5, 6.5], [9.5, 10.3], [5.5, 10.3]];
      g.objSpots = [[3.5, 5.5], [5.5, 2.5], [10.5, 2.5], [13.5, 10.5]];
    } else if (arch === 'saltwave_shack') {
      // 碼頭熱湯酒寮／北岬避風暖湯灶房（15×12：大鍋湯灶、長桌翻桌客座；白鷗港開西門、外鎮開南雙門對齊大地圖門向）
      var isSouthDoorShack = nid.indexOf(':white_gull_harbor:') < 0;
      g = createRoom(15, 12, FL_PLANK, ST_WALL_STONE);
      g.fillFl(1, 1, 13, 3, FL_STONE);
      g.setSt(4, 0, ST_WINDOW); g.setSt(10, 0, ST_WINDOW);
      g.setSt(14, 3, ST_WINDOW); g.setSt(14, 8, ST_WINDOW);
      g.addProp({ kind: 'hearth', x: 6, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'counter', x: 4, y: 3, w: 6, h: 1 });
      g.addProp({ kind: 'barrel', x: 1, y: 1 }); g.addProp({ kind: 'barrel', x: 2, y: 1 });
      g.addProp({ kind: 'barrel', x: 12, y: 1 }); g.addProp({ kind: 'barrel', x: 13, y: 1 });
      g.addProp({ kind: 'crate', x: 13, y: 2 });
      g.addProp({ kind: 'barrel', x: 1, y: 10 }); g.addProp({ kind: 'crate', x: 2, y: 10 });
      g.addProp({ kind: 'crate', x: 13, y: 10 });
      [[3, 6], [8, 6], [3, 9], [8, 9]].forEach(function (tp) {
        g.addProp({ kind: 'table', x: tp[0], y: tp[1], w: 2, h: 1 });
        g.addProp({ kind: 'stool', x: tp[0], y: tp[1] - 1, solid: false });
        g.addProp({ kind: 'stool', x: tp[0] + 1, y: tp[1] - 1, solid: false });
        g.addProp({ kind: 'stool', x: tp[0], y: tp[1] + 1, solid: false });
        g.addProp({ kind: 'stool', x: tp[0] + 1, y: tp[1] + 1, solid: false });
      });
      if (isSouthDoorShack) {
        g.setSt(6, 11, ST_DOOR); g.setSt(7, 11, ST_DOOR);
        if (mainExit) {
          g.doors.push({ x: 6, y: 11, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
        }
        g.spawn = [6.8, 9.8];
      } else {
        g.setSt(0, 6, ST_DOOR);
        if (mainExit) {
          g.doors.push({ x: 0, y: 6, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'W' });
        }
        g.spawn = [1.8, 6.5];
      }
      g.npcSpots = [
        [6.5, 2.2], [4.5, 4.4], [8.5, 4.4],
        [3.5, 5.4], [4.5, 7.4], [8.5, 5.4], [9.5, 7.4],
        [3.5, 8.4], [4.5, 10.4], [8.5, 8.4], [9.5, 10.4],
        [11.5, 6.5], [11.5, 9.5], [6.5, 7.5],
      ];
      g.objSpots = [[6.5, 4.4], [1.8, 8.4], [10.5, 4.4]];
    } else if (arch === 'grain_market_hall') {
      // 市集糧行／漁市鹽糧行／西峽渡頭茶糧棧（14×11：官核平價糧倉與秤米櫃台，西峽複合茶糧棧另附兩席茶座）
      var isTeaGrainCombo = nid.indexOf(':west_strait_ferry:') >= 0;
      g = createRoom(14, 11, FL_STONE, ST_WALL_STONE);
      g.theme = 'stone';
      g.setSt(4, 0, ST_WINDOW); g.setSt(9, 0, ST_WINDOW);
      g.addProp({ kind: 'cabinet', x: 5, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'chest', x: 8, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'counter', x: 4, y: 4, w: 6, h: 1 });
      [[1, 1], [2, 1], [1, 2], [1, 4], [1, 5], [1, 7], [1, 8], [12, 1], [11, 1], [12, 2], [12, 4], [12, 5], [12, 7], [12, 8]].forEach(function (cp, idx) {
        g.addProp({ kind: idx % 3 === 0 ? 'barrel' : 'crate', x: cp[0], y: cp[1] });
      });
      if (isTeaGrainCombo) {
        g.addProp({ kind: 'hearth', x: 2, y: 1, w: 2, h: 1, dir: 'S' });
        [[3, 7], [9, 7]].forEach(function (tp) {
          g.addProp({ kind: 'table', x: tp[0], y: tp[1], w: 2, h: 1 });
          g.addProp({ kind: 'stool', x: tp[0], y: tp[1] + 1, solid: false });
          g.addProp({ kind: 'stool', x: tp[0] + 1, y: tp[1] + 1, solid: false });
        });
      } else {
        g.addProp({ kind: 'barrel', x: 2, y: 9 });
        g.addProp({ kind: 'crate', x: 11, y: 9 });
      }
      g.setSt(6, 10, ST_DOOR); g.setSt(7, 10, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 6, y: 10, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [6.8, 8.8];
      g.npcSpots = [
        [6.5, 2.8], [5.5, 5.5], [7.5, 5.5], [9.0, 5.5],
        [4.5, 7.2], [8.8, 7.2], [3.5, 6.2], [10.2, 6.2],
      ];
      g.objSpots = [[6.5, 5.5], [4.5, 5.5], [9.5, 5.5]];
    } else if (arch === 'tidewatch_teahouse') {
      // 望潮茶酒樓／灰松林驛・松香茶寮糧棧（15×12：紅絨／松木茶座、銅壺茶灶；白鷗港開東門、灰松林驛開西門對齊大地圖）
      var isWestDoorTea = nid.indexOf(':greypine_post:') >= 0;
      g = createRoom(15, 12, FL_PLANK, isWestDoorTea ? ST_WALL_WOOD : ST_WALL_STONE);
      g.setSt(4, 0, ST_WINDOW); g.setSt(10, 0, ST_WINDOW);
      g.setSt(14, 3, ST_WINDOW); g.setSt(14, 9, ST_WINDOW);
      g.addProp({ kind: 'rug', x: 3, y: 4.5, w: 8, h: 5, color: isWestDoorTea ? 'ochre' : 'red', solid: false });
      g.addProp({ kind: 'rug', x: 11, y: 5.5, w: 2.5, h: 2, color: 'ochre', solid: false });
      g.addProp({ kind: 'counter', x: 2, y: 2, w: 5, h: 1 });
      g.addProp({ kind: 'hearth', x: 8, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'cabinet', x: 11, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'chest', x: 1, y: 10, w: 2, h: 1, dir: 'N' });
      if (isWestDoorTea) {
        g.addProp({ kind: 'crate', x: 12, y: 10 });
        g.addProp({ kind: 'barrel', x: 13, y: 10 });
      }
      g.addProp({ kind: 'pillar', x: 6, y: 4 }); g.addProp({ kind: 'pillar', x: 6, y: 10 });
      [[2, 5], [8, 5], [2, 8], [8, 8]].forEach(function (tp) {
        g.addProp({ kind: 'table', x: tp[0], y: tp[1], w: 2, h: 1 });
        g.addProp({ kind: 'stool', x: tp[0], y: tp[1] + 1, solid: false });
        g.addProp({ kind: 'stool', x: tp[0] + 1, y: tp[1] + 1, solid: false });
        g.addProp({ kind: 'stool', x: tp[0], y: tp[1] - 1, solid: false });
      });
      if (isWestDoorTea) {
        g.setSt(6, 11, ST_DOOR); g.setSt(7, 11, ST_DOOR);
        if (mainExit) {
          g.doors.push({ x: 6, y: 11, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
        }
        g.spawn = [6.8, 9.8];
      } else {
        g.setSt(14, 6, ST_DOOR);
        if (mainExit) {
          g.doors.push({ x: 14, y: 6, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'E' });
        }
        g.spawn = [12.4, 6.5];
      }
      g.npcSpots = [
        [4.5, 1.4], [4.5, 3.5], [2.5, 6.4], [3.5, 6.4],
        [8.5, 6.4], [9.5, 6.4], [2.5, 9.4], [3.5, 9.4],
        [8.5, 9.4], [9.5, 9.4], [11.5, 4.5], [11.5, 8.5],
      ];
      g.objSpots = [[4.5, 3.5], [9.5, 6.4], [8.5, 3.5]];
    } else if (arch === 'inn_upstairs') {
      g = createRoom(16, 13, FL_PLANK, ST_WALL_STONE);
      // 走廊長條紅絨地毯（10×1 地上物）＋ 西牆 1×2 實木衣被長櫃
      g.addProp({ kind: 'rug', x: 3, y: 6, w: 10, h: 1, color: 'red', solid: false });
      g.addProp({ kind: 'cabinet', x: 1, y: 5, w: 1, h: 2, dir: 'E' });
      // 北側（y=1..3，隔間牆 y=4）與南側（y=9..11，隔間牆 y=8）六間客房
      g.fillSt(1, 4, 14, 4, ST_WALL_WOOD);
      g.fillSt(1, 8, 14, 8, ST_WALL_WOOD);
      g.fillSt(5, 1, 5, 4, ST_WALL_WOOD); g.fillSt(10, 1, 10, 4, ST_WALL_WOOD);
      g.fillSt(5, 8, 5, 11, ST_WALL_WOOD); g.fillSt(10, 8, 10, 11, ST_WALL_WOOD);
      // 每間客房皆擺放 1 張「佔 2 格的實木床（1×2）」＋ 1 座「佔 2 格的實木衣櫃／木箱（2×1）」
      var roomSpecs = [
        { door: [3, 4], bed: [1, 1, 1, 2, 'S'], cab: [3, 1, 2, 1, 'S'], dir: 'N' },
        { door: [8, 4], bed: [6, 1, 1, 2, 'S'], cab: [8, 1, 2, 1, 'S'], dir: 'N' },
        { door: [12, 4], bed: [11, 1, 1, 2, 'S'], cab: [13, 1, 2, 1, 'S'], dir: 'N' },
        { door: [3, 8], bed: [1, 10, 1, 2, 'N'], cab: [3, 11, 2, 1, 'N'], dir: 'S' },
        { door: [8, 8], bed: [6, 10, 1, 2, 'N'], cab: [8, 11, 2, 1, 'N'], dir: 'S' },
        { door: [12, 8], bed: [11, 10, 1, 2, 'N'], cab: [13, 11, 2, 1, 'N'], dir: 'S' }
      ];
      var roomExits = exits.filter(function (e) { return e.to_kind === 'inn_room' || e.to.indexOf('inn_room_') >= 0; });
      roomExits.sort(function (a, b) { return String(a.to).localeCompare(String(b.to)); });
      for (var ri = 0; ri < 6; ri++) {
        var rs = roomSpecs[ri];
        g.setSt(rs.door[0], rs.door[1], ST_DOOR);
        g.addProp({ kind: 'bed', x: rs.bed[0], y: rs.bed[1], w: rs.bed[2], h: rs.bed[3], dir: rs.bed[4] });
        g.addProp({ kind: 'cabinet', x: rs.cab[0], y: rs.cab[1], w: rs.cab[2], h: rs.cab[3], dir: rs.cab[4] });
        if (roomExits[ri]) {
          g.doors.push({ x: rs.door[0], y: rs.door[1], w: 1, to: roomExits[ri].to, label: shortLabel(roomExits[ri].to_name), dir: rs.dir });
        }
      }
      // 東端下樓木梯（1×2 地上物）
      g.addProp({ kind: 'stairs_dn', x: 14, y: 6, w: 1, h: 2, solid: false });
      var downEx = exits.find(function (e) { return e.to.indexOf('tavern') >= 0 || !e.to_indoor; }) || mainExit;
      if (downEx) {
        g.doors.push({ x: 14, y: 6, w: 1, to: downEx.to, label: '下樓 · ' + shortLabel(downEx.to_name), isMainExit: true, isStairs: true, dir: 'E' });
      }
      g.spawn = [12.5, 6.5];
      g.npcSpots = [[9.5, 6.5], [6.5, 6.5], [4.5, 6.5], [11.5, 5.5]];
      g.objSpots = [[2.5, 5.5], [2.5, 7.5], [12.5, 5.5]];
    } else if (arch === 'inn_room') {
      g = createRoom(9, 8, FL_PLANK, ST_WALL_STONE);
      g.setSt(3, 0, ST_WINDOW); g.setSt(5, 0, ST_WINDOW);
      g.addProp({ kind: 'rug', x: 3, y: 2, w: 3, h: 4, color: 'ochre', solid: false });
      // 佔 2 格的乾燥木床（1×2）＋ 佔 2 格的宿房厚木箱櫃（2×1）＋ 佔 2 格的衣櫥櫃（2×1）
      g.addProp({ kind: 'bed', x: 1, y: 1, w: 1, h: 2, dir: 'S' });
      g.addProp({ kind: 'chest', x: 6, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'cabinet', x: 1, y: 6, w: 2, h: 1, dir: 'N' });
      g.addProp({ kind: 'table', x: 6, y: 4, w: 2, h: 1 });
      g.addProp({ kind: 'stool', x: 6, y: 5, solid: false });
      g.setSt(4, 7, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 4, y: 7, w: 1, to: mainExit.to, label: '出房 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [4.5, 6.2];
      g.npcSpots = [[3.5, 3.5], [4.5, 2.5]];
      g.objSpots = [[5.5, 2.5], [2.5, 2.5], [5.5, 5.5]];
    } else if (arch === 'forge') {
      g = createRoom(14, 11, FL_COBBLE, ST_WALL_STONE);
      g.theme = 'stone';
      g.addProp({ kind: 'forge', x: 2, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'barrel', x: 4, y: 1 });
      g.addProp({ kind: 'anvil', x: 5, y: 4 }); g.addProp({ kind: 'anvil', x: 5, y: 7 });
      g.addProp({ kind: 'trough', x: 1, y: 5, w: 1, h: 2 });
      g.addProp({ kind: 'crate', x: 1, y: 9 }); g.addProp({ kind: 'crate', x: 2, y: 9 });
      // 東北工匠臥室隔間：佔 2 格實木床（1×2）＋ 佔 2 格儲物木櫃（1×2）
      g.fillSt(9, 1, 9, 5, ST_WALL_WOOD);
      g.fillSt(9, 5, 12, 5, ST_WALL_WOOD);
      g.setSt(10, 5, ST_DOOR);
      g.fillFl(10, 1, 12, 4, FL_PLANK);
      g.addProp({ kind: 'rug', x: 11, y: 2, w: 1, h: 3, color: 'red', solid: false });
      g.addProp({ kind: 'bed', x: 10, y: 1, w: 1, h: 2, dir: 'S' });
      g.addProp({ kind: 'cabinet', x: 12, y: 1, w: 1, h: 2, dir: 'W' });
      // 東南兵器展櫃（2×1 櫃台離南牆留走道 ＋ 1×2 武器架櫃）
      g.addProp({ kind: 'counter', x: 9, y: 8, w: 2, h: 1 });
      g.addProp({ kind: 'cabinet', x: 12, y: 7, w: 1, h: 2, dir: 'W' });
      g.setSt(7, 10, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 7, y: 10, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [7.5, 9.2];
      g.npcSpots = [[6.5, 4.5], [6.5, 7.5], [9.5, 7.5], [3.5, 5.5]];
      g.objSpots = [[4.5, 3.5], [9.5, 7.2], [8.5, 8.5]];
    } else if (arch === 'carriage') {
      g = createRoom(14, 10, FL_COBBLE, ST_WALL_STONE);
      g.theme = 'stone';
      g.fillFl(1, 1, 6, 4, FL_PLANK);
      g.addProp({ kind: 'counter', x: 2, y: 3, w: 4, h: 1 });
      g.addProp({ kind: 'cabinet', x: 1, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'chest', x: 4, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'crate', x: 10, y: 1 }); g.addProp({ kind: 'crate', x: 11, y: 1 }); g.addProp({ kind: 'barrel', x: 12, y: 1 });
      g.addProp({ kind: 'crate', x: 12, y: 2 }); g.addProp({ kind: 'barrel', x: 12, y: 3 });
      g.addProp({ kind: 'table', x: 10, y: 6, w: 2, h: 1 });
      g.addProp({ kind: 'stool', x: 2, y: 7, solid: false }); g.addProp({ kind: 'stool', x: 3, y: 7, solid: false }); g.addProp({ kind: 'stool', x: 4, y: 7, solid: false });
      g.setSt(6, 9, ST_DOOR); g.setSt(7, 9, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 6, y: 9, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [6.8, 8.2];
      g.npcSpots = [[3.5, 2.2], [4.5, 4.5], [8.5, 4.5], [9.5, 6.5]];
      g.objSpots = [[5.5, 4.5], [9.5, 2.5], [10.5, 4.5]];
    } else if (arch === 'tally_house') {
      // 港務記籌寮屋：石磚貨坪、驗貨記籌長櫃、海港貨箱酒桶與鐵箍帳箱
      g = createRoom(13, 10, FL_COBBLE, ST_WALL_STONE);
      g.theme = 'stone';
      g.fillFl(1, 1, 5, 4, FL_PLANK);
      g.setSt(4, 0, ST_WINDOW); g.setSt(9, 0, ST_WINDOW);
      g.addProp({ kind: 'counter', x: 2, y: 3, w: 4, h: 1 });
      g.addProp({ kind: 'cabinet', x: 1, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'chest', x: 4, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'crate', x: 9, y: 1 }); g.addProp({ kind: 'crate', x: 10, y: 1 }); g.addProp({ kind: 'crate', x: 11, y: 1 });
      g.addProp({ kind: 'barrel', x: 11, y: 2 }); g.addProp({ kind: 'barrel', x: 11, y: 3 });
      g.addProp({ kind: 'crate', x: 1, y: 7 }); g.addProp({ kind: 'barrel', x: 1, y: 8 });
      g.addProp({ kind: 'table', x: 9, y: 6, w: 2, h: 1 });
      g.addProp({ kind: 'stool', x: 9, y: 7, solid: false });
      g.setSt(6, 9, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 6, y: 9, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [6.5, 8.2];
      g.npcSpots = [[3.5, 2.2], [5.5, 5.5], [8.5, 4.5], [7.5, 6.5]];
      g.objSpots = [[4.5, 4.5], [8.5, 2.5], [10.5, 5.5]];
    } else if (arch === 'herb_hall') {
      g = createRoom(13, 10, FL_PLANK, ST_WALL_STONE);
      g.setSt(3, 0, ST_WINDOW); g.setSt(9, 0, ST_WINDOW);
      g.addProp({ kind: 'rug', x: 6, y: 4, w: 4, h: 3, color: 'sage', solid: false });
      g.fillSt(5, 1, 5, 3, ST_WALL_WOOD);
      g.fillSt(5, 6, 5, 8, ST_WALL_WOOD);
      g.addProp({ kind: 'cabinet', x: 1, y: 1, w: 2, h: 1, dir: 'S' });
      g.addProp({ kind: 'table', x: 1, y: 4, w: 2, h: 1 });
      g.addProp({ kind: 'crate', x: 1, y: 8 }); g.addProp({ kind: 'barrel', x: 2, y: 8 });
      g.addProp({ kind: 'counter', x: 7, y: 2, w: 4, h: 1 });
      g.addProp({ kind: 'cabinet', x: 11, y: 4, w: 1, h: 2, dir: 'W' });
      g.addProp({ kind: 'chest', x: 11, y: 7, w: 1, h: 2, dir: 'W' });
      g.addProp({ kind: 'table', x: 8, y: 7, w: 2, h: 1 });
      g.setSt(7, 9, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 7, y: 9, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [7.5, 8.2];
      g.npcSpots = [[8.5, 1.5], [7.5, 4.5], [3.5, 5.5], [9.5, 5.5]];
      g.objSpots = [[7.5, 3.5], [3.5, 3.5], [10.5, 7.5]];
    } else if (arch === 'workshop') {
      // 百工農具集坊：左半石磚鍛修工位（鐵砧、冷卻水槽、木箱木桶）、右半實木交貨櫃檯與工具貨架
      g = createRoom(13, 10, FL_COBBLE, ST_WALL_STONE);
      g.theme = 'stone';
      g.fillFl(6, 1, 11, 8, FL_PLANK);
      g.setSt(3, 0, ST_WINDOW); g.setSt(9, 0, ST_WINDOW);
      g.fillSt(5, 1, 5, 2, ST_WALL_WOOD);
      g.fillSt(5, 7, 5, 8, ST_WALL_WOOD);
      g.addProp({ kind: 'anvil', x: 2, y: 3 });
      g.addProp({ kind: 'trough', x: 1, y: 1, w: 2, h: 1 });
      g.addProp({ kind: 'crate', x: 1, y: 6 }); g.addProp({ kind: 'crate', x: 1, y: 7 });
      g.addProp({ kind: 'barrel', x: 2, y: 8 }); g.addProp({ kind: 'barrel', x: 3, y: 8 });
      g.addProp({ kind: 'counter', x: 7, y: 2, w: 4, h: 1 });
      g.addProp({ kind: 'cabinet', x: 11, y: 4, w: 1, h: 2, dir: 'W' });
      g.addProp({ kind: 'chest', x: 11, y: 7, w: 1, h: 2, dir: 'W' });
      g.addProp({ kind: 'crate', x: 10, y: 1 });
      g.addProp({ kind: 'stool', x: 8, y: 4, solid: false });
      g.setSt(7, 9, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 7, y: 9, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [7.5, 8.2];
      g.npcSpots = [[8.5, 1.5], [3.5, 3.5], [7.5, 5.5], [9.5, 5.5]];
      g.objSpots = [[3.5, 2.5], [7.5, 3.5], [10.5, 7.5]];
    } else if (arch === 'civic_hall') {
      g = createRoom(18, 14, FL_STONE, ST_WALL_STONE);
      g.theme = 'stone';
      g.addProp({ kind: 'rug', x: 7, y: 3, w: 4, h: 9, color: 'red', solid: false });
      [4, 8, 11].forEach(function (py) {
        g.addProp({ kind: 'pillar', x: 4, y: py });
        g.addProp({ kind: 'pillar', x: 13, y: py });
      });
      g.addProp({ kind: 'counter', x: 5, y: 2, w: 8, h: 1 });
      g.addProp({ kind: 'cabinet', x: 2, y: 2, w: 1, h: 2, dir: 'E' });
      g.addProp({ kind: 'chest', x: 15, y: 2, w: 1, h: 2, dir: 'W' });
      g.addProp({ kind: 'table', x: 2, y: 6, w: 1, h: 2 });
      g.addProp({ kind: 'table', x: 15, y: 6, w: 1, h: 2 });
      g.setSt(8, 13, ST_DOOR); g.setSt(9, 13, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 8, y: 13, w: 2, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [8.8, 12.0];
      g.npcSpots = [[8.5, 1.5], [6.5, 4.5], [11.5, 4.5], [6.5, 8.5], [11.5, 8.5]];
      g.objSpots = [[8.5, 3.5], [3.5, 6.5], [14.5, 6.5]];
    } else if (arch === 'dungeon') {
      g = createRoom(16, 13, FL_DUNGEON, ST_WALL_ROCK);
      g.theme = 'dungeon';
      [[1,1],[14,1],[1,11],[14,11],[2,1],[13,1],[1,2],[14,2]].forEach(function (p) { g.setSt(p[0], p[1], ST_WALL_ROCK); });
      g.addProp({ kind: 'pillar', x: 4, y: 3 }); g.addProp({ kind: 'pillar', x: 11, y: 3 });
      g.addProp({ kind: 'pillar', x: 4, y: 9 }); g.addProp({ kind: 'pillar', x: 11, y: 9 });
      g.addProp({ kind: 'puddle', x: 3, y: 5, solid: false }); g.addProp({ kind: 'puddle', x: 12, y: 7, solid: false }); g.addProp({ kind: 'puddle', x: 6, y: 10, solid: false });
      g.addProp({ kind: 'rubble', x: 2, y: 8 }); g.addProp({ kind: 'rubble', x: 13, y: 4 });
      if (nid.indexOf(':altar') >= 0) {
        g.addProp({ kind: 'altar', x: 7, y: 6, w: 2, h: 1 });
      } else if (nid.indexOf(':stele') >= 0) {
        g.addProp({ kind: 'stele', x: 7, y: 5, w: 2, h: 1 });
      } else if (nid.indexOf(':side') >= 0) {
        g.addProp({ kind: 'crate', x: 6, y: 4 }); g.addProp({ kind: 'barrel', x: 9, y: 4 }); g.addProp({ kind: 'chest', x: 7, y: 8, w: 2, h: 1 });
      } else if (nid.indexOf(':lair') >= 0) {
        g.addProp({ kind: 'rubble', x: 7, y: 6 }); g.addProp({ kind: 'rubble', x: 8, y: 5 });
      }
      var wallSlots = [
        { dir: 'S', x: 7, y: 12, w: 2 },
        { dir: 'N', x: 7, y: 0, w: 2 },
        { dir: 'E', x: 15, y: 6, w: 1 },
        { dir: 'W', x: 0, y: 6, w: 1 }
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
        g.setSt(slot.x, slot.y, ST_ARCH);
        if (slot.w === 2) g.setSt(slot.x + 1, slot.y, ST_ARCH);
        if (!ex.to_indoor) {
          g.addProp({ kind: 'stairs_up', x: slot.x, y: slot.y, w: slot.w, h: 1, solid: false });
        }
        g.doors.push({ x: slot.x, y: slot.y, w: slot.w, to: ex.to, label: shortLabel(ex.to_name), isMainExit: !ex.to_indoor || idx === 0, dir: slot.dir });
      });
      g.spawn = [7.8, 10.4];
      g.npcSpots = [[6.5, 6.5], [9.5, 6.5], [7.5, 4.5], [8.5, 8.5]];
      g.objSpots = [[7.5, 7.5], [6.5, 5.5], [9.5, 5.5], [5.5, 7.5]];
    } else if (arch === 'lighthouse') {
      // 長明燈塔塔室（11×11 八角切角厚石圓塔底層；白鷗港北燈塔為東西雙門穿行港關塔樓：西通城內港坪、東出北木棧碼頭）
      var isWghNorthTower = (nid === 'oi:white_gull_harbor:north_lighthouse');
      g = createRoom(11, 11, FL_STONE, ST_WALL_STONE);
      // 四角切角厚石垛（形塑八角形石燈塔內壁）
      g.setSt(1, 1, ST_WALL_STONE); g.setSt(9, 1, ST_WALL_STONE);
      g.setSt(1, 9, ST_WALL_STONE); g.setSt(9, 9, ST_WALL_STONE);
      if (isWghNorthTower) {
        g.setSt(5, 0, ST_WINDOW); g.setSt(5, 10, ST_WINDOW);
        g.addProp({ kind: 'rug', x: 2.5, y: 4.5, w: 6, h: 2, color: 'red', solid: false });
        g.addProp({ kind: 'hearth', x: 2, y: 1, w: 2, h: 1, dir: 'S' });
        g.addProp({ kind: 'stairs_up', x: 5, y: 1, w: 2, h: 2, solid: false });
        g.addProp({ kind: 'barrel', x: 1, y: 3 }); g.addProp({ kind: 'barrel', x: 2, y: 3 });
        g.addProp({ kind: 'barrel', x: 1, y: 7 }); g.addProp({ kind: 'crate', x: 2, y: 7 });
        g.addProp({ kind: 'table', x: 7, y: 3, w: 2, h: 1 });
        g.addProp({ kind: 'stool', x: 7, y: 4, solid: false });
        g.addProp({ kind: 'cabinet', x: 7, y: 8, w: 2, h: 1, dir: 'N' });
        g.addProp({ kind: 'chest', x: 3, y: 8, w: 2, h: 1, dir: 'N' });
        g.setSt(0, 5, ST_DOOR); g.setSt(10, 5, ST_DOOR);
        if (mainExit) {
          g.doors.push({ x: 0, y: 5, w: 1, to: mainExit.to, label: '西門 · 城內港坪', isMainExit: true, dir: 'W' });
          g.doors.push({ x: 10, y: 5, w: 1, to: mainExit.to, label: '東門 · 北木棧碼頭', isMainExit: false, dir: 'E' });
        }
        g.spawn = (window.__OI_LAST_ENTER_SIDE === 'E') ? [8.8, 5.5] : [2.2, 5.5];
        g.npcSpots = [[5.5, 4.5], [4.5, 6.5], [6.5, 6.5]];
        g.objSpots = [[3.5, 6.5], [7.5, 6.5], [4.5, 3.5]];
      } else {
        g.setSt(5, 0, ST_WINDOW); g.setSt(0, 5, ST_WINDOW); g.setSt(10, 5, ST_WINDOW);
        g.addProp({ kind: 'rug', x: 3.5, y: 4.5, w: 3, h: 2, color: 'red', solid: false });
        g.addProp({ kind: 'hearth', x: 2, y: 1, w: 2, h: 1, dir: 'S' });
        g.addProp({ kind: 'stairs_up', x: 5, y: 1, w: 2, h: 2, solid: false });
        g.addProp({ kind: 'barrel', x: 1, y: 3 }); g.addProp({ kind: 'barrel', x: 1, y: 4 });
        g.addProp({ kind: 'barrel', x: 1, y: 6 }); g.addProp({ kind: 'crate', x: 1, y: 7 });
        g.addProp({ kind: 'table', x: 7, y: 4, w: 2, h: 1 });
        g.addProp({ kind: 'stool', x: 7, y: 5, solid: false });
        g.addProp({ kind: 'cabinet', x: 7, y: 7, w: 2, h: 1, dir: 'N' });
        g.addProp({ kind: 'chest', x: 2, y: 8, w: 2, h: 1, dir: 'N' });
        g.setSt(5, 10, ST_DOOR);
        if (mainExit) {
          g.doors.push({ x: 5, y: 10, w: 1, to: mainExit.to, label: '出塔 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
        }
        g.spawn = [5.5, 8.6];
        g.npcSpots = [[5.5, 5.5], [3.5, 4.5], [6.5, 6.5]];
        g.objSpots = [[3.5, 6.5], [7.5, 3.5], [4.5, 3.5]];
      }
    } else if (arch === 'beacon_tower') {
      // 引航烽火台／烽火望樓室（11×10 方石要塞哨室；白鷗港南烽火台為東西雙門穿行港關塔樓：西通城內港坪、東出南木棧碼頭）
      var isWghSouthTower = (nid === 'oi:white_gull_harbor:south_beacon');
      g = createRoom(11, 10, FL_STONE, ST_WALL_STONE);
      if (isWghSouthTower) {
        g.setSt(3, 0, ST_WINDOW); g.setSt(7, 0, ST_WINDOW);
        g.setSt(5, 9, ST_WINDOW);
        g.addProp({ kind: 'rug', x: 2.5, y: 3.5, w: 6, h: 2, color: 'red', solid: false });
        g.addProp({ kind: 'hearth', x: 4, y: 1, w: 2, h: 1, dir: 'S' });
        g.addProp({ kind: 'stairs_up', x: 8, y: 1, w: 2, h: 2, solid: false });
        g.addProp({ kind: 'barrel', x: 1, y: 1 }); g.addProp({ kind: 'barrel', x: 2, y: 1 }); g.addProp({ kind: 'barrel', x: 1, y: 2 });
        g.addProp({ kind: 'crate', x: 1, y: 7 }); g.addProp({ kind: 'crate', x: 2, y: 7 });
        g.addProp({ kind: 'table', x: 4, y: 6, w: 2, h: 1 });
        g.addProp({ kind: 'stool', x: 4, y: 7, solid: false });
        g.addProp({ kind: 'bed', x: 9, y: 6, w: 1, h: 2, dir: 'W' });
        g.addProp({ kind: 'cabinet', x: 6, y: 8, w: 2, h: 1, dir: 'N' });
        g.setSt(0, 4, ST_DOOR); g.setSt(10, 4, ST_DOOR);
        if (mainExit) {
          g.doors.push({ x: 0, y: 4, w: 1, to: mainExit.to, label: '西門 · 城內港坪', isMainExit: true, dir: 'W' });
          g.doors.push({ x: 10, y: 4, w: 1, to: mainExit.to, label: '東門 · 南木棧碼頭', isMainExit: false, dir: 'E' });
        }
        g.spawn = (window.__OI_LAST_ENTER_SIDE === 'E') ? [8.8, 4.5] : [2.2, 4.5];
        g.npcSpots = [[5.5, 4.5], [6.5, 3.5], [3.5, 5.5]];
        g.objSpots = [[3.5, 3.5], [7.5, 5.5], [3.5, 7.5]];
      } else {
        g.setSt(3, 0, ST_WINDOW); g.setSt(7, 0, ST_WINDOW);
        g.setSt(0, 4, ST_WINDOW); g.setSt(10, 4, ST_WINDOW);
        g.addProp({ kind: 'rug', x: 3, y: 3, w: 4, h: 2, color: 'red', solid: false });
        g.addProp({ kind: 'hearth', x: 4, y: 1, w: 2, h: 1, dir: 'S' });
        g.addProp({ kind: 'stairs_up', x: 8, y: 1, w: 2, h: 2, solid: false });
        g.addProp({ kind: 'barrel', x: 1, y: 1 }); g.addProp({ kind: 'barrel', x: 2, y: 1 }); g.addProp({ kind: 'barrel', x: 1, y: 2 });
        g.addProp({ kind: 'crate', x: 1, y: 6 }); g.addProp({ kind: 'crate', x: 1, y: 7 });
        g.addProp({ kind: 'table', x: 3, y: 5, w: 2, h: 1 });
        g.addProp({ kind: 'stool', x: 3, y: 6, solid: false });
        g.addProp({ kind: 'bed', x: 9, y: 5, w: 1, h: 2, dir: 'W' });
        g.addProp({ kind: 'cabinet', x: 7, y: 8, w: 2, h: 1, dir: 'N' });
        g.setSt(5, 9, ST_DOOR);
        if (mainExit) {
          g.doors.push({ x: 5, y: 9, w: 1, to: mainExit.to, label: '出塔 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
        }
        g.spawn = [5.5, 7.8];
        g.npcSpots = [[5.5, 5.5], [6.5, 3.5], [2.5, 4.5]];
        g.objSpots = [[3.5, 3.5], [7.5, 4.5], [2.5, 7.5]];
      }
    } else if (arch === 'house_vacant') {
      g = createRoom(10, 8, FL_PLANK_DUSTY, ST_WALL_STONE);
      g.setSt(4, 0, ST_WINDOW); g.setSt(7, 0, ST_WINDOW);
      g.addProp({ kind: 'hearth_cold', x: 1, y: 1, w: 2, h: 1 });
      g.addProp({ kind: 'crate', x: 8, y: 1 }); g.addProp({ kind: 'crate', x: 8, y: 2 }); g.addProp({ kind: 'barrel', x: 1, y: 5 });
      g.setSt(5, 7, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: 5, y: 7, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [5.5, 6.2];
      g.npcSpots = [[4.5, 4.5], [6.5, 3.5]];
      g.objSpots = [[3.5, 3.5], [6.5, 5.5]];
    } else {
      // 民宅（314 戶）：地板 1m×1m，臥室佔 2 格實木床（1×2）＋ 佔 2 格木櫃／衣櫥（2×1 或 1×2）＋ 客廳壁爐與長桌
      var big = (h % 3 === 0);
      var rw = big ? 12 : 11;
      var rh = 9;
      g = createRoom(rw, rh, FL_PLANK, ST_WALL_STONE);
      var rugColor = (h % 3 === 0) ? 'red' : ((h % 3 === 1) ? 'ochre' : 'sage');
      g.addProp({ kind: 'rug', x: 2, y: 3, w: 4, h: 3, color: rugColor, solid: false });
      var px = rw - 5;
      g.fillSt(px, 1, px, 3, ST_WALL_WOOD);
      g.fillSt(px, 6, px, rh - 2, ST_WALL_WOOD);
      g.setSt(3, 0, ST_WINDOW); g.setSt(rw - 3, 0, ST_WINDOW);
      g.addProp({ kind: 'hearth', x: 1, y: 1, w: 2, h: 1 });
      g.addProp({ kind: 'table', x: 3, y: 4, w: 2, h: 1 });
      g.addProp({ kind: 'stool', x: 3, y: 3, solid: false }); g.addProp({ kind: 'stool', x: 4, y: 5, solid: false });
      g.addProp({ kind: 'barrel', x: 1, y: 6 }); g.addProp({ kind: 'crate', x: 1, y: 7 });
      // 臥室地上物：1×2 實木床 ＋ 1×2 儲物大櫃（大戶再配第 2 張 1×2 床，小戶配 2×1 衣櫥）
      g.addProp({ kind: 'bed', x: rw - 2, y: 1, w: 1, h: 2, dir: 'S' });
      if (big) {
        g.addProp({ kind: 'bed', x: px + 1, y: 1, w: 1, h: 2, dir: 'S' });
      } else {
        g.addProp({ kind: 'cabinet', x: px + 1, y: 1, w: 2, h: 1, dir: 'S' });
      }
      g.addProp({ kind: 'chest', x: rw - 2, y: 5, w: 1, h: 2, dir: 'W' });
      if (player && player.owned_house_node === nid && player.lifestyle && Array.isArray(player.lifestyle.furnishings) && player.lifestyle.furnishings.length > 0) {
        g.addProp({ kind: 'rug', x: px + 1, y: 3, w: 2, h: 4, color: 'sage', solid: false });
        g.addProp({ kind: 'cabinet', x: 3, y: 1, w: 2, h: 1, dir: 'S' });
      }
      var doorX = Math.max(2, px - 2);
      g.setSt(doorX, rh - 1, ST_DOOR);
      if (mainExit) {
        g.doors.push({ x: doorX, y: rh - 1, w: 1, to: mainExit.to, label: '出門 · ' + shortLabel(mainExit.to_name), isMainExit: true, dir: 'S' });
      }
      g.spawn = [doorX + 0.5, rh - 1.8];
      g.npcSpots = [[2.5, 4.5], [5.5, 4.5], [px + 1.5, 4.5], [3.5, 6.5]];
      g.objSpots = [[2.5, 2.5], [px + 1.5, 6.5], [4.5, 6.5]];
    }

    // 補齊未映射出口
    var mappedTo = {};
    g.doors.forEach(function (d) { mappedTo[d.to] = true; });
    exits.forEach(function (ex) {
      if (!ex || !ex.to || mappedTo[ex.to]) return;
      for (var dx = 2; dx < g.w - 2; dx++) {
        if (g.getSt(dx, g.h - 1) !== ST_DOOR && !g.isSolid(dx, g.h - 2)) {
          g.setSt(dx, g.h - 1, ST_DOOR);
          g.doors.push({ x: dx, y: g.h - 1, w: 1, to: ex.to, label: shortLabel(ex.to_name), dir: 'S' });
          mappedTo[ex.to] = true;
          break;
        }
      }
    });

    return g;
  }

  /* ═══ 1m×1m 逐格尋路與碰撞檢查 ═══ */
  function isTileWalkable(g, tx, ty) {
    if (!g || tx < 0 || ty < 0 || tx >= g.w || ty >= g.h) return false;
    if (g.getFl(tx, ty) === FL_VOID) return false;
    return !g.isSolid(tx, ty);
  }

  function canStandAt(g, x, y) {
    var r = PERSON_DIAM_M * 0.36;
    var pts = [[x - r, y - r], [x + r, y - r], [x - r, y + r], [x + r, y + r]];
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
    if (stx === gtx && sty === gty) return [[goal[0], goal[1]]];

    var W = g.w, H = g.h, total = W * H;
    var gScore = new Float32Array(total);
    var fScore = new Float32Array(total);
    var came = new Int32Array(total);
    var closed = new Uint8Array(total);
    var inOpen = new Uint8Array(total);
    for (var i = 0; i < total; i++) { gScore[i] = 1e9; fScore[i] = 1e9; came[i] = -1; }

    var sIdx = sty * W + stx, eIdx = gty * W + gtx;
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

  /* ═══ 1) 地板層逐格繪製（1m×1m 格子） ═══ */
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
        ctx.beginPath(); ctx.moveTo(px, ly); ctx.lineTo(px + s, ly); ctx.stroke();
        var jx = px + (((tx * 17 + ty * 7 + pi * 11) % 7) + 1) * (s / 8);
        ctx.beginPath(); ctx.moveTo(jx, ly); ctx.lineTo(jx, ly + s / 3); ctx.stroke();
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
        ctx.beginPath(); ctx.arc(px + s * 0.22, py + s * 0.24, s * 0.16, 0, Math.PI * 2); ctx.fill();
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
    }
    // 牆邊自然柔影
    if (!isWallStruct(g.getSt(tx, ty))) {
      if (isWallStruct(g.getSt(tx, ty - 1))) {
        ctx.fillStyle = 'rgba(18, 12, 8, 0.22)';
        ctx.fillRect(px, py, s + 0.5, s * 0.22);
      }
      if (isWallStruct(g.getSt(tx - 1, ty))) {
        ctx.fillStyle = 'rgba(18, 12, 8, 0.16)';
        ctx.fillRect(px, py, s * 0.18, s + 0.5);
      }
    }
  }

  /* ═══ 2) 牆體與門窗繪製 ═══ */
  function drawStructTile(ctx, g, st, px, py, s, tx, ty) {
    if (st === ST_NONE) return;
    ctx.save();
    if (st === ST_WALL_STONE || st === ST_WALL_ROCK) {
      var isRock = (st === ST_WALL_ROCK);
      var wN = isWallStruct(g.getSt(tx, ty - 1)), wS = isWallStruct(g.getSt(tx, ty + 1));
      var wW = isWallStruct(g.getSt(tx - 1, ty)), wE = isWallStruct(g.getSt(tx + 1, ty));
      ctx.fillStyle = isRock ? '#2f3436' : '#6c6459';
      ctx.fillRect(px, py, s + 0.6, s + 0.6);
      ctx.fillStyle = isRock ? '#424a4d' : '#8a8174';
      var b = s * 0.08;
      ctx.fillRect(px + (wW ? 0 : b), py + (wN ? 0 : b), s - (wW ? 0 : b) - (wE ? -0.6 : b), s - (wN ? 0 : b) - (wS ? -0.6 : b));
      ctx.strokeStyle = isRock ? 'rgba(18,22,24,0.65)' : 'rgba(52,44,36,0.45)';
      ctx.lineWidth = Math.max(1, s * 0.025);
      ctx.beginPath();
      ctx.moveTo(px, py + s * 0.5); ctx.lineTo(px + s, py + s * 0.5);
      ctx.moveTo(px + s * 0.5, py); ctx.lineTo(px + s * 0.5, py + s * 0.5);
      ctx.stroke();
      ctx.strokeStyle = isRock ? '#141718' : '#2d261e';
      ctx.lineWidth = Math.max(1.5, s * 0.045);
      ctx.beginPath();
      if (!wN) { ctx.moveTo(px, py + 0.6); ctx.lineTo(px + s, py + 0.6); }
      if (!wS) { ctx.moveTo(px, py + s - 0.6); ctx.lineTo(px + s, py + s - 0.6); }
      if (!wW) { ctx.moveTo(px + 0.6, py); ctx.lineTo(px + 0.6, py + s); }
      if (!wE) { ctx.moveTo(px + s - 0.6, py); ctx.lineTo(px + s - 0.6, py + s); }
      ctx.stroke();
    } else if (st === ST_WALL_WOOD) {
      var pN = isWallStruct(g.getSt(tx, ty - 1)) || g.getSt(tx, ty - 1) === ST_DOOR;
      var pS = isWallStruct(g.getSt(tx, ty + 1)) || g.getSt(tx, ty + 1) === ST_DOOR;
      var pW = isWallStruct(g.getSt(tx - 1, ty)) || g.getSt(tx - 1, ty) === ST_DOOR;
      var pE = isWallStruct(g.getSt(tx + 1, ty)) || g.getSt(tx + 1, ty) === ST_DOOR;
      var thick = s * 0.42, off = (s - thick) * 0.5;
      ctx.fillStyle = '#6b4728';
      ctx.fillRect(px + off, py + off, thick, thick);
      if (pN) ctx.fillRect(px + off, py, thick, off + 1);
      if (pS) ctx.fillRect(px + off, py + off + thick - 1, thick, off + 1.5);
      if (pW) ctx.fillRect(px, py + off, off + 1, thick);
      if (pE) ctx.fillRect(px + off + thick - 1, py + off, off + 1.5, thick);
      var inOff = off + s * 0.08, inTh = thick - s * 0.16;
      ctx.fillStyle = '#875c37';
      ctx.fillRect(px + inOff, py + inOff, inTh, inTh);
      if (pN) ctx.fillRect(px + inOff, py, inTh, inOff + 1);
      if (pS) ctx.fillRect(px + inOff, py + inOff + inTh - 1, inTh, s - (inOff + inTh) + 1.5);
      if (pW) ctx.fillRect(px, py + inOff, inOff + 1, inTh);
      if (pE) ctx.fillRect(px + inOff + inTh - 1, py + inOff, s - (inOff + inTh) + 1.5, inTh);
      ctx.strokeStyle = '#2d1a0b'; ctx.lineWidth = Math.max(1.3, s * 0.04);
      ctx.beginPath();
      if (!pN) { ctx.moveTo(px + (pW ? 0 : off), py + off); ctx.lineTo(px + (pE ? s : off + thick), py + off); }
      if (!pS) { ctx.moveTo(px + (pW ? 0 : off), py + off + thick); ctx.lineTo(px + (pE ? s : off + thick), py + off + thick); }
      if (!pW) { ctx.moveTo(px + off, py + (pN ? 0 : off)); ctx.lineTo(px + off, py + (pS ? s : off + thick)); }
      if (!pE) { ctx.moveTo(px + off + thick, py + (pN ? 0 : off)); ctx.lineTo(px + off + thick, py + (pS ? s : off + thick)); }
      ctx.stroke();
    } else if (st === ST_WINDOW) {
      drawStructTile(ctx, g, ST_WALL_STONE, px, py, s, tx, ty);
      ctx.fillStyle = '#d9e7ee';
      ctx.fillRect(px + s * 0.18, py + s * 0.28, s * 0.64, s * 0.44);
      ctx.strokeStyle = '#5a3a1e'; ctx.lineWidth = Math.max(1.4, s * 0.05);
      ctx.strokeRect(px + s * 0.18, py + s * 0.28, s * 0.64, s * 0.44);
      ctx.beginPath(); ctx.moveTo(px + s * 0.5, py + s * 0.28); ctx.lineTo(px + s * 0.5, py + s * 0.72); ctx.stroke();
    } else if (st === ST_DOOR || st === ST_ARCH) {
      // Seamless timber doorway threshold & jambs (double doors join cleanly without ugly diagonal slashes!)
      var dLeft = g.getSt(tx - 1, ty) === st;
      var dRight = g.getSt(tx + 1, ty) === st;
      var dUp = g.getSt(tx, ty - 1) === st;
      var dDown = g.getSt(tx, ty + 1) === st;
      var isHoriz = isWallStruct(g.getSt(tx - 1, ty)) || isWallStruct(g.getSt(tx + 1, ty)) || dLeft || dRight;
      ctx.fillStyle = st === ST_ARCH ? 'rgba(130, 152, 148, 0.34)' : 'rgba(196, 152, 92, 0.42)';
      ctx.fillRect(px, py, s + 0.5, s + 0.5);
      ctx.fillStyle = st === ST_ARCH ? '#546164' : '#7a4d26';
      ctx.strokeStyle = st === ST_ARCH ? '#262e30' : '#331d0d';
      ctx.lineWidth = Math.max(1.2, s * 0.036);
      if (isHoriz) {
        var sillH = s * 0.28, sillY = py + (s - sillH) * 0.5;
        ctx.fillRect(px + (dLeft ? 0 : s * 0.06), sillY, s - (dLeft ? 0 : s * 0.06) - (dRight ? 0 : s * 0.06), sillH);
        ctx.strokeRect(px + (dLeft ? -1 : s * 0.06), sillY, s + (dLeft ? 1 : -s * 0.06) + (dRight ? 1 : -s * 0.06), sillH);
      } else {
        var sillW = s * 0.28, sillX = px + (s - sillW) * 0.5;
        ctx.fillRect(sillX, py + (dUp ? 0 : s * 0.06), sillW, s - (dUp ? 0 : s * 0.06) - (dDown ? 0 : s * 0.06));
        ctx.strokeRect(sillX, py + (dUp ? -1 : s * 0.06), sillW, s + (dUp ? 1 : -s * 0.06) + (dDown ? 1 : -s * 0.06));
      }
    }
    ctx.restore();
  }

  /* ═══ 3) 地上物件層（手繪水彩 RGBA 地上物精靈，附方向旋轉與柔和落地陰影） ═══ */
  function drawFloorProp(ctx, prop, w2s, s, now) {
    var tl = w2s(prop.x, prop.y);
    var px = tl[0], py = tl[1];
    var pw = prop.w * s, ph = prop.h * s;
    var k = prop.kind;
    ctx.save();

    if (k === 'rug') {
      var rugImg = PROP_SPRITES.rug_red;
      var rugRatio = Math.max(pw / Math.max(1, ph), ph / Math.max(1, pw));
      if (rugImg && prop.color === 'red' && rugRatio <= 2.2) {
        var rRot = ph > pw * 1.15 ? (Math.PI * 0.5) : 0;
        drawSpriteBox(ctx, rugImg, px, py, pw, ph, rRot, s * 0.02, false);
        ctx.restore();
        return;
      }
      var pad = s * 0.08;
      var rx = px + pad, ry = py + pad, rw = pw - pad * 2, rh = ph - pad * 2;
      var col = prop.color === 'red' ? '#9c3e32' : (prop.color === 'sage' ? '#51735a' : '#b8823c');
      var trim = prop.color === 'red' ? '#e3b86b' : (prop.color === 'sage' ? '#d4ca96' : '#7a4b22');
      ctx.strokeStyle = '#d9ccb2';
      ctx.lineWidth = Math.max(1, s * 0.03);
      if (rw >= rh) {
        for (var fy = ry + 3; fy <= ry + rh - 3; fy += Math.max(4, s * 0.12)) {
          ctx.beginPath();
          ctx.moveTo(rx - s * 0.07, fy); ctx.lineTo(rx, fy);
          ctx.moveTo(rx + rw, fy); ctx.lineTo(rx + rw + s * 0.07, fy);
          ctx.stroke();
        }
      } else {
        for (var fx = rx + 3; fx <= rx + rw - 3; fx += Math.max(4, s * 0.12)) {
          ctx.beginPath();
          ctx.moveTo(fx, ry - s * 0.07); ctx.lineTo(fx, ry);
          ctx.moveTo(fx, ry + rh); ctx.lineTo(fx, ry + rh + s * 0.07);
          ctx.stroke();
        }
      }
      ctx.fillStyle = col;
      ctx.fillRect(rx, ry, rw, rh);
      // Subtle woven fabric cross-grain & corner/center tapestry motif (no flat solid rectangle!)
      ctx.fillStyle = 'rgba(255, 245, 224, 0.06)';
      for (var wyR = ry + 3; wyR < ry + rh - 2; wyR += Math.max(4, s * 0.14)) {
        ctx.fillRect(rx + 2, wyR, rw - 4, 1);
      }
      var inPad = s * 0.11;
      ctx.strokeStyle = trim;
      ctx.lineWidth = Math.max(1.4, s * 0.042);
      ctx.strokeRect(rx + inPad, ry + inPad, rw - inPad * 2, rh - inPad * 2);
      if (rw > s * 1.4 && rh > s * 1.4) {
        var inPad2 = s * 0.22;
        ctx.strokeStyle = 'rgba(255, 242, 210, 0.26)';
        ctx.lineWidth = Math.max(1, s * 0.024);
        ctx.strokeRect(rx + inPad2, ry + inPad2, rw - inPad2 * 2, rh - inPad2 * 2);
        var rcx = rx + rw * 0.5, rcy = ry + rh * 0.5;
        var dRx = Math.min(rw * 0.24, s * 0.85), dRy = Math.min(rh * 0.24, s * 0.85);
        ctx.beginPath();
        ctx.moveTo(rcx, rcy - dRy); ctx.lineTo(rcx + dRx, rcy);
        ctx.lineTo(rcx, rcy + dRy); ctx.lineTo(rcx - dRx, rcy);
        ctx.closePath();
        ctx.fillStyle = 'rgba(255, 238, 198, 0.14)';
        ctx.fill();
        ctx.strokeStyle = trim;
        ctx.lineWidth = Math.max(1.1, s * 0.03);
        ctx.stroke();
      }
      ctx.strokeStyle = 'rgba(42, 24, 14, 0.45)';
      ctx.lineWidth = 1;
      ctx.strokeRect(rx, ry, rw, rh);
    } else if (k === 'bed') {
      var bedImg = PROP_SPRITES.bed;
      if (bedImg) {
        var bedRot = prop.dir === 'N' ? Math.PI : (prop.dir === 'E' ? -Math.PI * 0.5 : (prop.dir === 'W' ? Math.PI * 0.5 : 0));
        drawSpriteBox(ctx, bedImg, px, py, pw, ph, bedRot, s * 0.03, true);
        ctx.restore();
        return;
      }
      var padX = s * 0.09, padY = s * 0.06;
      var bx = px + padX, by = py + padY, bw = pw - padX * 2, bh = ph - padY * 2;
      ctx.fillStyle = 'rgba(18, 12, 6, 0.30)';
      ctx.beginPath(); ctx.roundRect(bx + s * 0.07, by + s * 0.08, bw, bh, Math.max(3, s * 0.08)); ctx.fill();
      ctx.fillStyle = '#6f4522';
      ctx.beginPath(); ctx.roundRect(bx, by, bw, bh, Math.max(3, s * 0.07)); ctx.fill();
    } else if (k === 'cabinet' || k === 'chest') {
      var cImg = k === 'chest' ? PROP_SPRITES.chest : PROP_SPRITES.cabinet;
      if (cImg) {
        var cRot = 0;
        if (ph > pw * 1.1) {
          cRot = prop.dir === 'E' ? -Math.PI * 0.5 : Math.PI * 0.5;
        } else if (prop.dir === 'N') {
          cRot = Math.PI;
        }
        drawSpriteBox(ctx, cImg, px, py, pw, ph, cRot, s * 0.04, true);
        ctx.restore();
        return;
      }
      var cPad = s * 0.10;
      ctx.fillStyle = '#7b4b24';
      ctx.fillRect(px + cPad, py + cPad, pw - cPad * 2, ph - cPad * 2);
    } else if (k === 'bar_l') {
      // 完整一體成型 ㄇ 型橡木大吧台（手繪木紋＋正確多邊形外框＋高光導角＋錫杯）
      var bp = s * 0.06, barT = s - bp * 2;
      function traceBarLPath() {
        ctx.beginPath();
        ctx.moveTo(px + bp, py + bp);
        ctx.lineTo(px + pw - bp, py + bp);
        ctx.lineTo(px + pw - bp, py + ph - bp);
        ctx.lineTo(px + bp, py + ph - bp);
        ctx.lineTo(px + bp, py + ph - bp - barT);
        ctx.lineTo(px + pw - bp - barT, py + ph - bp - barT);
        ctx.lineTo(px + pw - bp - barT, py + bp + barT);
        ctx.lineTo(px + bp, py + bp + barT);
        ctx.closePath();
      }
      ctx.save();
      ctx.save();
      ctx.translate(s * 0.06, s * 0.08);
      traceBarLPath();
      ctx.fillStyle = 'rgba(18, 12, 6, 0.30)';
      ctx.fill();
      ctx.restore();
      traceBarLPath();
      var barGrad = ctx.createLinearGradient(px, py, px + pw, py + ph);
      barGrad.addColorStop(0, '#9a6537');
      barGrad.addColorStop(0.5, '#855229');
      barGrad.addColorStop(1, '#734520');
      ctx.fillStyle = barGrad;
      ctx.fill();
      ctx.save();
      traceBarLPath();
      ctx.clip();
      ctx.strokeStyle = 'rgba(54, 28, 12, 0.26)';
      ctx.lineWidth = Math.max(0.9, s * 0.022);
      for (var wy = py + bp + s * 0.22; wy < py + ph; wy += s * 0.28) {
        ctx.beginPath(); ctx.moveTo(px, wy); ctx.lineTo(px + pw, wy); ctx.stroke();
      }
      ctx.restore();
      // Rebuild full polygon path before stroking the crisp outer ink outline!
      traceBarLPath();
      ctx.strokeStyle = '#331d0d';
      ctx.lineWidth = Math.max(1.6, s * 0.042);
      ctx.lineJoin = 'round';
      ctx.stroke();
      [[0.5, 0.5], [1.5, 0.5], [2.5, 1.5], [2.5, 2.5], [2.5, 3.5], [1.5, 4.5]].forEach(function (mp) {
        ctx.fillStyle = 'rgba(24, 14, 6, 0.28)';
        ctx.beginPath(); ctx.arc(px + mp[0] * s + 1.5, py + mp[1] * s + 2, s * 0.11, 0, Math.PI * 2); ctx.fill();
        ctx.fillStyle = '#c9cfd2';
        ctx.beginPath(); ctx.arc(px + mp[0] * s, py + mp[1] * s, s * 0.105, 0, Math.PI * 2); ctx.fill();
        ctx.strokeStyle = '#3c4044'; ctx.lineWidth = 1.0; ctx.stroke();
        ctx.fillStyle = '#a46126';
        ctx.beginPath(); ctx.arc(px + mp[0] * s, py + mp[1] * s, s * 0.068, 0, Math.PI * 2); ctx.fill();
      });
      ctx.restore();
    } else if (k === 'table') {
      var tblImg = PROP_SPRITES.table;
      if (tblImg) {
        var tRot = ph > pw * 1.1 ? (Math.PI * 0.5) : 0;
        drawSpriteBox(ctx, tblImg, px, py, pw, ph, tRot, s * 0.04, true);
        ctx.restore();
        return;
      }
      var tp = s * 0.09;
      ctx.fillStyle = '#9c6738';
      ctx.fillRect(px + tp, py + tp, pw - tp * 2, ph - tp * 2);
    } else if (k === 'counter') {
      var tp2 = s * 0.06;
      var tx0 = px + tp2, ty0 = py + tp2, tw = pw - tp2 * 2, th = ph - tp2 * 2;
      ctx.fillStyle = 'rgba(18, 12, 6, 0.28)';
      ctx.fillRect(tx0 + s * 0.06, ty0 + s * 0.08, tw, th);
      ctx.fillStyle = '#86532a';
      ctx.fillRect(tx0, ty0, tw, th);
      ctx.strokeStyle = 'rgba(54, 28, 12, 0.30)'; ctx.lineWidth = 1;
      for (var cy2 = ty0 + th * 0.33; cy2 < ty0 + th - 2; cy2 += th * 0.33) {
        ctx.beginPath(); ctx.moveTo(tx0, cy2); ctx.lineTo(tx0 + tw, cy2); ctx.stroke();
      }
      ctx.strokeStyle = '#331d0d'; ctx.lineWidth = Math.max(1.5, s * 0.04);
      ctx.strokeRect(tx0, ty0, tw, th);
    } else if (k === 'hearth' || k === 'hearth_cold' || k === 'forge') {
      var hImg = k === 'forge' ? PROP_SPRITES.forge : PROP_SPRITES.hearth;
      if (hImg) {
        drawSpriteBox(ctx, hImg, px, py, pw, ph, 0, s * 0.01, true);
      } else {
        ctx.fillStyle = '#5c554d';
        ctx.fillRect(px + s * 0.04, py + s * 0.04, pw - s * 0.08, ph - s * 0.08);
      }
      if (k !== 'hearth_cold') {
        var pulse = 0.85 + 0.15 * Math.sin(now * 0.008 + prop.x * 2.1);
        var fcx = px + pw * 0.5, fcy = py + ph * 0.56;
        var grd = ctx.createRadialGradient(fcx, fcy, s * 0.06, fcx, fcy, Math.max(pw, ph) * 0.88);
        grd.addColorStop(0, 'rgba(255, 218, 108, ' + (0.42 * pulse) + ')');
        grd.addColorStop(0.5, 'rgba(232, 108, 36, ' + (0.24 * pulse) + ')');
        grd.addColorStop(1, 'rgba(232, 108, 36, 0)');
        ctx.fillStyle = grd;
        ctx.beginPath(); ctx.arc(fcx, fcy, Math.max(pw, ph) * 0.88, 0, Math.PI * 2); ctx.fill();
      } else if (hImg) {
        // Dim cold hearth
        ctx.fillStyle = 'rgba(28, 25, 22, 0.58)';
        ctx.fillRect(px + pw * 0.16, py + ph * 0.20, pw * 0.68, ph * 0.60);
      }
    } else if (k === 'stairs_up' || k === 'stairs_dn') {
      var stImg = PROP_SPRITES.stairs;
      if (stImg) {
        drawSpriteBox(ctx, stImg, px, py, pw, ph, k === 'stairs_dn' ? Math.PI : 0, s * 0.02, false);
        ctx.restore();
        return;
      }
      ctx.fillStyle = '#8b623b';
      ctx.fillRect(px + s * 0.04, py + s * 0.04, pw - s * 0.08, ph - s * 0.08);
    } else if (k === 'stool') {
      var stoImg = PROP_SPRITES.stool;
      if (stoImg) {
        drawSpriteBox(ctx, stoImg, px, py, pw, ph, 0, s * 0.22, true);
        ctx.restore();
        return;
      }
      ctx.fillStyle = '#9c6838';
      ctx.beginPath(); ctx.arc(px + s * 0.5, py + s * 0.5, s * 0.22, 0, Math.PI * 2); ctx.fill();
    } else if (k === 'barrel') {
      var barImg = PROP_SPRITES.barrel;
      if (barImg) {
        drawSpriteBox(ctx, barImg, px, py, pw, ph, 0, s * 0.12, true);
        ctx.restore();
        return;
      }
      ctx.fillStyle = '#8b582c';
      ctx.beginPath(); ctx.arc(px + s * 0.5, py + s * 0.5, s * 0.34, 0, Math.PI * 2); ctx.fill();
    } else if (k === 'crate') {
      var crImg = PROP_SPRITES.crate;
      if (crImg) {
        drawSpriteBox(ctx, crImg, px, py, pw, ph, 0, s * 0.10, true);
        ctx.restore();
        return;
      }
      ctx.fillStyle = '#a27242';
      ctx.fillRect(px + s * 0.14, py + s * 0.14, s * 0.72, s * 0.72);
    } else if (k === 'anvil') {
      var anImg = PROP_SPRITES.anvil;
      if (anImg) {
        drawSpriteBox(ctx, anImg, px, py, pw, ph, 0, s * 0.06, true);
        ctx.restore();
        return;
      }
      ctx.fillStyle = '#494e54';
      ctx.fillRect(px + s * 0.22, py + s * 0.34, s * 0.56, s * 0.32);
    } else if (k === 'trough') {
      var trImg = PROP_SPRITES.trough;
      if (trImg) {
        drawSpriteBox(ctx, trImg, px, py, pw, ph, 0, s * 0.05, true);
        ctx.restore();
        return;
      }
      ctx.fillStyle = '#6d98a8';
      ctx.fillRect(px + s * 0.16, py + s * 0.12, pw - s * 0.32, ph - s * 0.24);
    } else if (k === 'pillar') {
      var pilImg = PROP_SPRITES.pillar;
      if (pilImg) {
        drawSpriteBox(ctx, pilImg, px, py, pw, ph, 0, s * 0.08, true);
        ctx.restore();
        return;
      }
      ctx.fillStyle = '#a39b8e';
      ctx.beginPath(); ctx.arc(px + s * 0.5, py + s * 0.5, s * 0.35, 0, Math.PI * 2); ctx.fill();
    } else if (k === 'altar' || k === 'stele') {
      var alImg = PROP_SPRITES.altar;
      if (alImg) {
        drawSpriteBox(ctx, alImg, px, py, pw, ph, 0, s * 0.04, true);
      }
      var glow = 0.28 + 0.18 * Math.sin(now * 0.004);
      var grdA = ctx.createRadialGradient(px + pw * 0.5, py + ph * 0.5, s * 0.08, px + pw * 0.5, py + ph * 0.5, pw * 0.6);
      grdA.addColorStop(0, 'rgba(130, 236, 214, ' + glow + ')');
      grdA.addColorStop(1, 'rgba(130, 236, 214, 0)');
      ctx.fillStyle = grdA;
      ctx.beginPath(); ctx.arc(px + pw * 0.5, py + ph * 0.5, pw * 0.6, 0, Math.PI * 2); ctx.fill();
    } else if (k === 'puddle') {
      ctx.fillStyle = 'rgba(84, 128, 146, 0.42)';
      ctx.beginPath(); ctx.ellipse(px + s * 0.5, py + s * 0.52, s * 0.34, s * 0.24, 0.3, 0, Math.PI * 2); ctx.fill();
    } else if (k === 'rubble') {
      ctx.fillStyle = '#606466';
      ctx.beginPath(); ctx.arc(px + s * 0.38, py + s * 0.48, s * 0.24, 0, Math.PI * 2); ctx.fill();
      ctx.beginPath(); ctx.arc(px + s * 0.64, py + s * 0.58, s * 0.20, 0, Math.PI * 2); ctx.fill();
      ctx.strokeStyle = '#242728'; ctx.lineWidth = 1.1; ctx.stroke();
    }

    ctx.restore();
  }

  function drawHumanoidCircle(ctx, sx, sy, s, glyph, isPlayer, walkPhase) {
    var r = Math.max(10, (PERSON_DIAM_M * 0.5 / TILE_M) * s);
    var bob = Math.sin(walkPhase || 0) * Math.min(2.0, r * 0.08);
    ctx.save();
    ctx.fillStyle = 'rgba(18, 14, 10, 0.34)';
    ctx.beginPath(); ctx.ellipse(sx + r * 0.16, sy + r * 0.22, r * 1.02, r * 0.88, 0, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = isPlayer ? '#b53f24' : '#2a4a6b';
    ctx.strokeStyle = '#fbf4e6';
    ctx.lineWidth = Math.max(1.8, r * 0.13);
    ctx.beginPath(); ctx.arc(sx, sy + bob, r, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
    ctx.fillStyle = '#fff9ee';
    ctx.font = '700 ' + Math.round(r * 1.12) + 'px "Noto Sans TC", serif';
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    ctx.fillText(glyph || (isPlayer ? '我' : '人'), sx, sy + bob + 0.5);
    ctx.restore();
  }

  // Hand-inked antique parchment cartographic label (unified with outdoor 5m map!)
  function drawPill(ctx, cx, cy, text, isDoor, isDarkRoom) {
    ctx.save();
    ctx.font = (isDoor ? '700 11.5px' : '600 11px') + ' "Noto Serif TC", "Songti TC", Georgia, serif';
    var tw = ctx.measureText(text).width;
    var pw = Math.ceil(tw + (isDoor ? 18 : 14));
    var ph = isDoor ? 21 : 19;
    var x0 = Math.round(cx - pw * 0.5), y0 = Math.round(cy - ph * 0.5);
    // Warm sepia paper cast shadow
    ctx.fillStyle = isDarkRoom ? 'rgba(0, 0, 0, 0.42)' : 'rgba(38, 25, 14, 0.26)';
    ctx.beginPath(); ctx.roundRect(x0 + 1.5, y0 + 2, pw, ph, 3); ctx.fill();
    // Parchment body
    ctx.fillStyle = isDarkRoom
      ? (isDoor ? 'rgba(46, 38, 30, 0.92)' : 'rgba(38, 32, 26, 0.88)')
      : (isDoor ? 'rgba(248, 238, 212, 0.95)' : 'rgba(245, 235, 212, 0.91)');
    ctx.strokeStyle = isDarkRoom
      ? (isDoor ? 'rgba(214, 176, 112, 0.78)' : 'rgba(176, 148, 102, 0.62)')
      : (isDoor ? 'rgba(104, 62, 26, 0.88)' : 'rgba(108, 76, 44, 0.72)');
    ctx.lineWidth = isDoor ? 1.3 : 1.0;
    ctx.beginPath(); ctx.roundRect(x0, y0, pw, ph, 3); ctx.fill(); ctx.stroke();
    if (isDoor) {
      ctx.strokeStyle = isDarkRoom ? 'rgba(222, 184, 118, 0.34)' : 'rgba(148, 102, 54, 0.35)';
      ctx.lineWidth = 0.8;
      ctx.strokeRect(x0 + 2, y0 + 2, pw - 4, ph - 4);
    }
    ctx.fillStyle = isDarkRoom ? '#f6ebd6' : (isDoor ? '#3c1e0c' : '#322112');
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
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
      x: 5.5, y: 5.5,
      playerChar: '我',
      walkPhase: 0,
      path: [],
      runFast: false,
      pendingDoor: null,
      pendingTalkId: null,
      pendingObjectId: null,
      activeDoor: null,
      npcs: [],
      objects: [],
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
      viewW = rect.width; viewH = rect.height;
      canvas.width = Math.round(viewW * dpr);
      canvas.height = Math.round(viewH * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }

    function collectReachableFloor(g) {
      var reach = new Set();
      if (!g) return reach;
      var sp = findNearestWalkableTile(g, g.spawn[0], g.spawn[1]);
      var sx = Math.floor(sp[0]), sy = Math.floor(sp[1]);
      var q = [[sx, sy]];
      reach.add(sx + ',' + sy);
      var dirs = [[1, 0], [-1, 0], [0, 1], [0, -1]];
      while (q.length) {
        var cur = q.shift();
        for (var i = 0; i < 4; i++) {
          var nx = cur[0] + dirs[i][0], ny = cur[1] + dirs[i][1];
          var nk = nx + ',' + ny;
          if (reach.has(nk) || !isTileWalkable(g, nx, ny)) continue;
          // Do not flood through closed partition doors (e.g. guestroom doors in inn_upstairs)
          if (g.getSt(nx, ny) === ST_DOOR) continue;
          reach.add(nk);
          q.push([nx, ny]);
        }
      }
      return reach;
    }

    function isPropReachable(g, pr, reach) {
      if (!reach || !reach.size) return true;
      var x0 = Math.floor(pr.x), y0 = Math.floor(pr.y);
      var x1 = Math.ceil(pr.x + (pr.w || 1)) - 1, y1 = Math.ceil(pr.y + (pr.h || 1)) - 1;
      for (var yy = y0 - 1; yy <= y1 + 1; yy++) {
        for (var xx = x0 - 1; xx <= x1 + 1; xx++) {
          var inside = (xx >= x0 && xx <= x1 && yy >= y0 && yy <= y1);
          var orthAdj = (xx >= x0 && xx <= x1 && (yy === y0 - 1 || yy === y1 + 1)) ||
                        (yy >= y0 && yy <= y1 && (xx === x0 - 1 || xx === x1 + 1));
          if ((inside || orthAdj) && reach.has(xx + ',' + yy)) return true;
        }
      }
      return false;
    }

    function bindPropForObject(g, obName, reach) {
      if (!g) return null;
      var nm = String(obName || '');
      var kinds = null;
      if (/床|臥|歇/.test(nm)) kinds = ['bed'];
      else if (/砧/.test(nm)) kinds = ['anvil'];
      else if (/櫃台|茶櫃/.test(nm)) kinds = ['counter', 'cabinet', 'table'];
      else if (/木箱|公櫃|櫃|櫥|架|藥|藏/.test(nm)) kinds = ['chest', 'cabinet'];
      else if (/灶|爐|火|鍛|鍋|浴/.test(nm)) kinds = ['hearth', 'forge', 'trough'];
      else if (/牌/.test(nm)) kinds = ['cabinet', 'counter', 'table'];
      else if (/桌|案|帳|抄本|木欄|茶席/.test(nm)) kinds = ['table', 'counter', 'cabinet'];
      else if (/長椅|木凳/.test(nm)) kinds = ['stool', 'table'];
      else if (/碑|壇|祭/.test(nm)) kinds = ['stele', 'altar'];
      if (!kinds) return null;

      var cands = g.props.filter(function (pr) {
        return !pr.boundObjectId && kinds.indexOf(pr.kind) >= 0 && isPropReachable(g, pr, reach);
      });
      if (!cands.length) return null;
      cands.sort(function (a, b) {
        var pa = kinds.indexOf(a.kind), pb = kinds.indexOf(b.kind);
        if (pa !== pb) return pa - pb;
        var da = Math.hypot((a.x + a.w * 0.5) - g.spawn[0], (a.y + a.h * 0.5) - g.spawn[1]);
        var db = Math.hypot((b.x + b.w * 0.5) - g.spawn[0], (b.y + b.h * 0.5) - g.spawn[1]);
        return da - db;
      });
      return cands[0];
    }

    function syncFromView(v) {
      if (!v || !v.scene) return;
      var sc = v.scene;
      var me = v.player || {};
      var pName = String(me.display_name || me.name || '我').trim();
      state.playerChar = pName ? pName.charAt(0) : '我';

      if (sc.node_id !== state.nodeId) {
        state.nodeId = sc.node_id;
        state.grid = buildIndoorRoom(sc, me);
        var sp = findNearestWalkableTile(state.grid, state.grid.spawn[0], state.grid.spawn[1]);
        state.x = sp[0]; state.y = sp[1];
        state.path = [];
        state.pendingDoor = null; state.pendingTalkId = null; state.pendingObjectId = null; state.activeDoor = null;
        resize();
        cam.tilePx = fitRoomZoom();
        cam.x = state.grid.w * 0.5; cam.y = state.grid.h * 0.5;
        cam.follow = true;
      }

      // Sync NPCs onto walkable 1m tiles
      var rawNpcs = (Array.isArray(sc.npcs) ? sc.npcs : []).slice(0, 14);
      var spots = state.grid ? state.grid.npcSpots : [];
      var used = new Set();
      state.npcs = rawNpcs.map(function (n, idx) {
        var spot = spots[idx % Math.max(1, spots.length)] || [state.grid.w * 0.5, state.grid.h * 0.5];
        var ox = idx >= spots.length ? ((idx % 3) - 1) * 1.1 : 0;
        var oy = idx >= spots.length ? (Math.floor(idx / 3) * 0.9) : 0;
        var pos = findNearestWalkableTile(state.grid, spot[0] + ox, spot[1] + oy);
        var key = Math.floor(pos[0]) + ',' + Math.floor(pos[1]);
        if (used.has(key)) pos = findNearestWalkableTile(state.grid, pos[0] + 1, pos[1]);
        used.add(Math.floor(pos[0]) + ',' + Math.floor(pos[1]));
        var nm = String(n.name || '旅人').trim();
        return { id: n.id, name: nm, glyph: nm.replace(/^陌生的/, '').charAt(0) || '人', x: pos[0], y: pos[1] };
      });

      // Reset prop bindings and bind live scene.objects directly onto reachable physical floor props!
      if (state.grid) state.grid.props.forEach(function (pr) { pr.boundObjectId = null; });
      var rawObjs = Array.isArray(sc.objects) ? sc.objects : [];
      var oSpots = state.grid ? state.grid.objSpots : [];
      var reachFloor = collectReachableFloor(state.grid);
      state.objects = rawObjs.slice(0, 6).map(function (ob, idx) {
        var matchedProp = bindPropForObject(state.grid, ob.name, reachFloor);
        if (matchedProp) {
          matchedProp.boundObjectId = ob.object_id;
          var cx = matchedProp.x + matchedProp.w * 0.5;
          var cy = matchedProp.y + matchedProp.h * 0.5;
          var stand = findNearestWalkableTile(state.grid, cx, cy);
          return { id: ob.object_id, name: shortLabel(ob.name || '物件'), x: cx, y: cy, standX: stand[0], standY: stand[1], prop: matchedProp };
        }
        var sp2 = oSpots[idx % Math.max(1, oSpots.length)] || [state.grid.w * 0.5, state.grid.h * 0.5];
        var p2 = findNearestWalkableTile(state.grid, sp2[0], sp2[1]);
        return { id: ob.object_id, name: shortLabel(ob.name || '物件'), x: p2[0], y: p2[1], standX: p2[0], standY: p2[1], prop: null };
      });
    }

    function walkToDoor(door, runFast) {
      if (!state.grid || !door) return { ok: false };
      var gx = door.x + (door.w === 2 ? 1.0 : 0.5), gy = door.y + 0.5;
      var p = findPathAStar(state.grid, state.x, state.y, gx, gy);
      state.path = p.length ? p : [[gx, gy]];
      state.runFast = !!runFast;
      state.pendingDoor = door; state.pendingTalkId = null; state.pendingObjectId = null;
      cam.follow = true;
      btnCenter.classList.add('active');
      return { ok: true, label: door.label };
    }

    function walkToObject(obj, runFast) {
      var sx2 = typeof obj.standX === 'number' ? obj.standX : obj.x;
      var sy2 = typeof obj.standY === 'number' ? obj.standY : obj.y;
      if (Math.hypot(state.x - sx2, state.y - sy2) <= 1.5 || Math.hypot(state.x - obj.x, state.y - obj.y) <= 1.9) {
        state.path = [];
        onInspectObject(obj.id);
      } else {
        state.path = findPathAStar(state.grid, state.x, state.y, sx2, sy2);
        state.runFast = !!runFast;
        state.pendingObjectId = obj.id; state.pendingDoor = null; state.pendingTalkId = null;
      }
    }

    btnExit.addEventListener('click', function (e) {
      e.stopPropagation();
      if (!state.grid || !state.grid.doors.length) return;
      var mainD = state.grid.doors.find(function (d) { return d.isMainExit; }) || state.grid.doors[0];
      walkToDoor(mainD, false);
    });
    btnCenter.addEventListener('click', function (e) {
      e.stopPropagation();
      cam.follow = true; cam.tilePx = fitRoomZoom(); cam.x = state.x; cam.y = state.y;
      btnCenter.classList.add('active');
    });
    doorPrompt.addEventListener('click', function (e) {
      e.stopPropagation();
      if (state.activeDoor && state.activeDoor.to) {
        window.__OI_LAST_EXIT_DIR = state.activeDoor.dir || null;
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
        dragStartX = sx; dragStartY = sy; dragCamX = cam.x; dragCamY = cam.y;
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
          dragMoved = true; cam.follow = false;
          cam.x = dragCamX - dx / cam.tilePx; cam.y = dragCamY - dy / cam.tilePx;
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

      // 1. 點門戶標籤 -> 實步走到門前切換
      for (var di = 0; di < state.drawnDoors.length; di++) {
        var dd = state.drawnDoors[di];
        if (sx >= dd.x0 - 6 && sx <= dd.x1 + 6 && sy >= dd.y0 - 6 && sy <= dd.y1 + 6) {
          walkToDoor(dd.door, isDouble);
          return;
        }
      }

      // 2. 點 NPC 圓牌 -> 走到身旁交談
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
            state.pendingTalkId = npc.id; state.pendingDoor = null; state.pendingObjectId = null;
          }
          return;
        }
      }

      // 3. 點地上物件標籤 -> 走到旁邊檢視
      for (var oi = 0; oi < state.drawnObjects.length; oi++) {
        var dob = state.drawnObjects[oi];
        if (sx >= dob.x0 - 5 && sx <= dob.x1 + 5 && sy >= dob.y0 - 5 && sy <= dob.y1 + 5) {
          walkToObject(dob.obj, isDouble);
          return;
        }
      }

      // 4. 直接點擊 2 格床、2 格櫃子等實體地上物件本體 -> 走到旁邊檢視
      var wp = s2w(sx, sy);
      var wx = wp[0], wy = wp[1];
      for (var foi = 0; foi < state.objects.length; foi++) {
        var fobj = state.objects[foi];
        if (fobj.prop && wx >= fobj.prop.x && wx <= fobj.prop.x + fobj.prop.w && wy >= fobj.prop.y && wy <= fobj.prop.y + fobj.prop.h) {
          walkToObject(fobj, isDouble);
          return;
        }
      }

      // 5. 點門格或地板 -> A* 實步沿 1m 格前往
      var tx = Math.floor(wx), ty = Math.floor(wy);
      var tappedDoor = state.grid.doors.find(function (d) { return ty === d.y && tx >= d.x && tx < d.x + (d.w || 1); });
      if (tappedDoor) { walkToDoor(tappedDoor, isDouble); return; }
      state.path = findPathAStar(state.grid, state.x, state.y, wx, wy);
      state.runFast = isDouble;
      state.pendingDoor = null; state.pendingTalkId = null; state.pendingObjectId = null;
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
        window.__OI_LAST_EXIT_DIR = state.activeDoor.dir || null;
        onMoveNode(state.activeDoor.to);
        return;
      }
      if (['w', 'a', 's', 'd', 'arrowup', 'arrowdown', 'arrowleft', 'arrowright', 'shift'].indexOf(k) >= 0) keys.add(k);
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
      // Pass 1: 1m×1m 地板格子
      for (var y = 0; y < g.h; y++) {
        for (var x = 0; x < g.w; x++) {
          var p = w2s(x, y);
          if (p[0] + s < -8 || p[1] + s < -8 || p[0] > viewW + 8 || p[1] > viewH + 8) continue;
          drawFloorTile(ctx, g, g.getFl(x, y), p[0], p[1], s, x, y);
        }
      }
      // 微細 1m 格線
      ctx.save();
      ctx.strokeStyle = g.theme === 'dungeon' ? 'rgba(255,255,255,0.04)' : 'rgba(54,38,22,0.065)';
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

      // Pass 2: 平鋪地上物（織毯、水窪、樓梯）
      for (var pi0 = 0; pi0 < g.props.length; pi0++) {
        if (!g.props[pi0].solid && g.props[pi0].kind !== 'bar_l') drawFloorProp(ctx, g.props[pi0], w2s, s, now);
      }

      // Pass 3: 牆體與門窗
      for (var oy = 0; oy < g.h; oy++) {
        for (var ox = 0; ox < g.w; ox++) {
          var stv = g.getSt(ox, oy);
          if (stv === ST_NONE) continue;
          var op = w2s(ox, oy);
          if (op[0] + s < -8 || op[1] + s < -8 || op[0] > viewW + 8 || op[1] > viewH + 8) continue;
          drawStructTile(ctx, g, stv, op[0], op[1], s, ox, oy);
        }
      }

      // Pass 4: 實體地上物件（2 格床、2 格櫃子／木箱、ㄇ型吧台、餐桌、壁爐、鍛爐、鐵砧、酒桶等）
      for (var pi1 = 0; pi1 < g.props.length; pi1++) {
        if (g.props[pi1].solid || g.props[pi1].kind === 'bar_l') drawFloorProp(ctx, g.props[pi1], w2s, s, now);
      }

      // 步行路徑虛線
      if (state.path.length > 0) {
        ctx.save();
        ctx.strokeStyle = 'rgba(181, 63, 36, 0.58)';
        ctx.lineWidth = 2.2; ctx.setLineDash([4, 5]);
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

      // 實體地上物件互動標籤（統一古羊皮紙風格）
      var isDarkLbl = (g.theme === 'dungeon' || isNight);
      state.drawnObjects = [];
      for (var bi = 0; bi < state.objects.length; bi++) {
        var obj = state.objects[bi];
        var osp = w2s(obj.x, obj.y);
        var oBox = drawPill(ctx, osp[0], osp[1], obj.name, false, isDarkLbl);
        oBox.obj = obj;
        state.drawnObjects.push(oBox);
      }

      // 門戶與樓梯標籤（統一古羊皮紙門牌風格；若底部 [E] 互動膠囊已接管此門則免重複疊字，且邊緣門牌不衝出外牆）
      state.drawnDoors = [];
      var roomL = w2s(0, 0)[0], roomR = w2s(g.w, 0)[0];
      for (var di = 0; di < g.doors.length; di++) {
        var d = g.doors[di];
        var dsp = w2s(d.x + (d.w === 2 ? 1.0 : 0.5), d.y + 0.5);
        ctx.save();
        ctx.font = '700 11.5px "Noto Serif TC", "Songti TC", Georgia, serif';
        var estHalfW = Math.ceil(ctx.measureText(d.label).width + 18) * 0.5;
        ctx.restore();
        var drawX = Math.max(roomL + estHalfW + 4, Math.min(roomR - estHalfW - 4, dsp[0]));
        var promptCovers = !!(state.activeDoor === d && doorPrompt && !doorPrompt.hidden);
        var dBox;
        if (promptCovers) {
          dBox = { x0: drawX - estHalfW, y0: dsp[1] - 11, x1: drawX + estHalfW, y1: dsp[1] + 11 };
        } else {
          dBox = drawPill(ctx, drawX, dsp[1], d.label, true, isDarkLbl);
        }
        dBox.door = d;
        state.drawnDoors.push(dBox);
      }

      // NPC 圓牌
      for (var ni = 0; ni < state.npcs.length; ni++) {
        var npc = state.npcs[ni];
        var nsp = w2s(npc.x, npc.y);
        drawHumanoidCircle(ctx, nsp[0], nsp[1], s, npc.glyph, false, now * 0.002 + ni);
        drawPill(ctx, nsp[0], nsp[1] + s * 0.44 + 10, npc.name, false, isDarkLbl);
      }

      // 玩家 1m 圓牌
      var psp = w2s(state.x, state.y);
      drawHumanoidCircle(ctx, psp[0], psp[1], s, state.playerChar, true, state.walkPhase);

      if (isNight && g.theme !== 'dungeon') {
        ctx.fillStyle = 'rgba(24, 15, 8, 0.22)';
        ctx.fillRect(0, 0, viewW, viewH);
      }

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
          state.path = []; state.pendingDoor = null; state.pendingTalkId = null; state.pendingObjectId = null;
          var kl = Math.hypot(kx, ky);
          var spd = (keys.has('shift') ? RUN_SPEED_MPS : WALK_SPEED_MPS) / TILE_M;
          var nx = state.x + (kx / kl) * spd * dt, ny = state.y + (ky / kl) * spd * dt;
          if (canStandAt(state.grid, nx, state.y)) { state.x = nx; moving = true; }
          if (canStandAt(state.grid, state.x, ny)) { state.y = ny; moving = true; }
        } else if (state.path.length > 0) {
          var wp = state.path[0];
          var dx = wp[0] - state.x, dy = wp[1] - state.y;
          var dist = Math.hypot(dx, dy);
          var step = ((state.runFast ? RUN_SPEED_MPS : WALK_SPEED_MPS) / TILE_M) * dt;
          if (dist <= step + 0.08) {
            state.x = wp[0]; state.y = wp[1]; state.path.shift();
          } else {
            state.x += (dx / dist) * step; state.y += (dy / dist) * step;
          }
          moving = true;

          if (state.pendingTalkId) {
            var tNpc = state.npcs.find(function (n) { return n.id === state.pendingTalkId; });
            if (tNpc && Math.hypot(state.x - tNpc.x, state.y - tNpc.y) <= 1.8) {
              var tid = state.pendingTalkId; state.pendingTalkId = null; state.path = [];
              onTalkPerson(tid);
            }
          }
          if (state.pendingObjectId) {
            var tObj = state.objects.find(function (o) { return o.id === state.pendingObjectId; });
            if (tObj && (Math.hypot(state.x - (tObj.standX || tObj.x), state.y - (tObj.standY || tObj.y)) <= 1.2 || Math.hypot(state.x - tObj.x, state.y - tObj.y) <= 1.9 || state.path.length === 0)) {
              var oid = state.pendingObjectId; state.pendingObjectId = null; state.path = [];
              onInspectObject(oid);
            }
          }
          if (state.pendingDoor) {
            var dcx = state.pendingDoor.x + (state.pendingDoor.w === 2 ? 1.0 : 0.5);
            var dcy = state.pendingDoor.y + 0.5;
            if (Math.hypot(state.x - dcx, state.y - dcy) <= 1.15 || state.path.length === 0) {
              var goTo = state.pendingDoor.to;
              window.__OI_LAST_EXIT_DIR = state.pendingDoor.dir || null;
              state.pendingDoor = null; state.path = [];
              onMoveNode(goTo);
            }
          }
        }

        if (moving) state.walkPhase += dt * (state.runFast || keys.has('shift') ? 13 : 8);

        var nearDoor = null, nearD = 1.45;
        for (var di = 0; di < state.grid.doors.length; di++) {
          var dd = state.grid.doors[di];
          var ddist = Math.hypot(state.x - (dd.x + (dd.w === 2 ? 1.0 : 0.5)), state.y - (dd.y + 0.5));
          if (ddist < nearD) { nearD = ddist; nearDoor = dd; }
        }
        state.activeDoor = nearDoor;
        if (nearDoor) { doorText.textContent = nearDoor.label; doorPrompt.hidden = false; }
        else { doorPrompt.hidden = true; }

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
          keys.clear(); pointers.clear(); dragging = false;
          state.path = []; state.pendingDoor = null; state.pendingTalkId = null; state.pendingObjectId = null;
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
          x: state.x, y: state.y,
          tilePx: cam.tilePx,
          props: state.grid ? state.grid.props.length : 0,
          doors: state.grid ? state.grid.doors.length : 0,
          npcs: state.npcs.length,
          objects: state.objects.length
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

  window.IslandIndoorEngine = { mount: mount };
})();
