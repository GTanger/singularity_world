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
  var sharedWsConnected = false;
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


  /* ═══ 純伺服器權威 1m×1m 室內顯示與遙控引擎（零前端幾何生成／零前端碰撞與尋路／零全域門向變數） ═══ */
  function wrapServerGrid(in1m) {
    if (!in1m || typeof in1m.w !== 'number' || typeof in1m.h !== 'number') return null;
    var w = in1m.w | 0;
    var h = in1m.h | 0;
    var fl = Array.isArray(in1m.fl) ? in1m.fl : [];
    var st = Array.isArray(in1m.st) ? in1m.st : [];
    var props = Array.isArray(in1m.props) ? in1m.props : [];
    var doors = Array.isArray(in1m.doors) ? in1m.doors : [];
    return {
      nodeId: String(in1m.node_id || ''),
      archetype: String(in1m.archetype || 'house'),
      theme: String(in1m.theme || 'warm'),
      w: w,
      h: h,
      fl: fl,
      st: st,
      props: props,
      doors: doors,
      getFl: function (x, y) { return (x >= 0 && y >= 0 && x < w && y < h) ? (fl[y * w + x] || 0) : FL_VOID; },
      getSt: function (x, y) { return (x >= 0 && y >= 0 && x < w && y < h) ? (st[y * w + x] || 0) : ST_WALL_STONE; }
    };
  }

  function mount(container, opts) {
    opts = opts || {};
    var onMoveNode = opts.onMoveNode || function () {};
    var onMoveIntent1m = typeof opts.onMoveIntent1m === 'function' ? opts.onMoveIntent1m : null;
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
      serverX: 5.5, serverY: 5.5,
      serverAngle: 0,
      serverMoving: false,
      serverGoal: null,
      serverIntentInFlight: false,
      serverLastReqTs: 0,
      serverPendingIntent: null,
      wasdActive: false,
      lastVelKey: '',
      playerChar: '我',
      walkPhase: 0,
      runFast: false,
      pendingTalkId: null,
      pendingObjectId: null,
      activeDoor: null,
      npcMap: new Map(),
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

    function syncVisibleActors(list) {
      var raw = Array.isArray(list) ? list : [];
      var seen = new Set();
      for (var i = 0; i < raw.length; i++) {
        var a = raw[i];
        if (!a) continue;
        var pid = String(a.id || a.actor_id || '');
        if (!pid || !Number.isFinite(a.x) || !Number.isFinite(a.y)) continue;
        seen.add(pid);
        var nm = String(a.name || a.role || '旅人').trim();
        var gl = a.glyph || nm.replace(/^陌生的/, '').charAt(0) || '人';
        var ex = state.npcMap.get(pid);
        if (ex) {
          ex.name = nm;
          ex.glyph = gl;
          ex.role = a.role || ex.role || '';
          ex.race = a.race || ex.race || '';
          ex.is_player = !!a.is_player;
          ex.node_id = a.node_id || ex.node_id || '';
          ex.serverX = a.x;
          ex.serverY = a.y;
          ex.serverMoving = !!a.moving;
          ex.leaving = false;
          ex.targetAlpha = 1.0;
        } else {
          state.npcMap.set(pid, {
            id: pid,
            actorId: a.actor_id || pid,
            name: nm,
            glyph: gl,
            role: a.role || '',
            race: a.race || '',
            is_player: !!a.is_player,
            node_id: a.node_id || '',
            x: a.x,
            y: a.y,
            serverX: a.x,
            serverY: a.y,
            serverMoving: !!a.moving,
            alpha: 0.15,
            targetAlpha: 1.0,
            leaving: false
          });
        }
      }
      state.npcMap.forEach(function (npc, pid) {
        if (!seen.has(pid)) {
          npc.leaving = true;
          npc.targetAlpha = 0;
          npc.serverMoving = false;
        }
      });
      state.npcs = Array.from(state.npcMap.values());
    }

    function applyActorsDelta(delta) {
      if (!delta || typeof delta !== 'object') return;
      var changed = false;
      var sp = Array.isArray(delta.spawn) ? delta.spawn : [];
      for (var i = 0; i < sp.length; i++) {
        var a = sp[i];
        if (!a) continue;
        var pid = String(a.id || a.actor_id || '');
        if (!pid || !Number.isFinite(a.x) || !Number.isFinite(a.y)) continue;
        var nm = String(a.name || a.role || '旅人').trim();
        var gl = a.glyph || nm.replace(/^陌生的/, '').charAt(0) || '人';
        var ex = state.npcMap.get(pid);
        if (ex) {
          ex.name = nm; ex.glyph = gl;
          ex.role = a.role || ex.role || '';
          ex.race = a.race || ex.race || '';
          ex.is_player = !!a.is_player;
          ex.node_id = a.node_id || ex.node_id || '';
          ex.serverX = a.x; ex.serverY = a.y;
          ex.serverMoving = !!a.moving;
          ex.leaving = false; ex.targetAlpha = 1.0;
        } else {
          state.npcMap.set(pid, {
            id: pid, actorId: a.actor_id || pid, name: nm, glyph: gl,
            role: a.role || '', race: a.race || '', is_player: !!a.is_player, node_id: a.node_id || '',
            x: a.x, y: a.y, serverX: a.x, serverY: a.y,
            serverMoving: !!a.moving, alpha: 0.15, targetAlpha: 1.0, leaving: false
          });
        }
        changed = true;
      }
      var mv = Array.isArray(delta.move) ? delta.move : [];
      for (var j = 0; j < mv.length; j++) {
        var m = mv[j];
        if (!m || !m.id) continue;
        var mEx = state.npcMap.get(String(m.id));
        if (!mEx) continue;
        if (Number.isFinite(m.x)) mEx.serverX = m.x;
        if (Number.isFinite(m.y)) mEx.serverY = m.y;
        mEx.serverMoving = !!m.moving;
        mEx.leaving = false; mEx.targetAlpha = 1.0;
        changed = true;
      }
      var ds = Array.isArray(delta.despawn) ? delta.despawn : [];
      for (var k = 0; k < ds.length; k++) {
        var dEx = state.npcMap.get(String(ds[k]));
        if (!dEx) continue;
        dEx.leaving = true; dEx.targetAlpha = 0; dEx.serverMoving = false;
        changed = true;
      }
      if (changed) state.npcs = Array.from(state.npcMap.values());
    }

    function checkPendingArrival() {
      var inGrace = performance.now() < (state.pendingIntentGraceUntil || 0);
      if (state.pendingTalkId) {
        var tNpc = state.npcMap.get(state.pendingTalkId);
        var talkDist = tNpc ? Math.hypot(state.serverX - tNpc.serverX, state.serverY - tNpc.serverY) : Infinity;
        if (tNpc && (talkDist <= 3.0 || (!state.serverMoving && !inGrace && talkDist <= 3.6))) {
          var tid = state.pendingTalkId;
          state.pendingTalkId = null;
          sendIntentNow('stop_1m', null, null, false, '', '');
          onTalkPerson(tid);
        } else if (!state.serverMoving && !inGrace) {
          state.pendingTalkId = null;
        }
      }
      if (state.pendingObjectId) {
        var tObj = state.objects.find(function (o) { return o.id === state.pendingObjectId; });
        if (tObj && (Math.hypot(state.serverX - tObj.standX, state.serverY - tObj.standY) <= 1.35 || Math.hypot(state.serverX - tObj.x, state.serverY - tObj.y) <= 2.15)) {
          var oid = state.pendingObjectId;
          state.pendingObjectId = null;
          sendIntentNow('stop_1m', null, null, false, '', '');
          onInspectObject(oid);
        } else if (!state.serverMoving && !inGrace) {
          state.pendingObjectId = null;
        }
      }
    }

    function applyServerPos1m(res) {
      if (!res || !res.ok || !res.pos_1m) return;
      var ps = res.pos_1m;
      if (typeof ps.x === 'number' && isFinite(ps.x) && typeof ps.y === 'number' && isFinite(ps.y)) {
        state.serverX = ps.x;
        state.serverY = ps.y;
      }
      if (typeof ps.angle === 'number' && isFinite(ps.angle)) {
        state.serverAngle = ps.angle;
      }
      state.serverMoving = !!ps.moving;
      state.serverGoal = (Array.isArray(ps.goal) && ps.goal.length >= 2) ? [ps.goal[0], ps.goal[1]] : null;
      if (Object.prototype.hasOwnProperty.call(ps, 'active_door')) {
        state.activeDoor = ps.active_door || null;
      } else if (Object.prototype.hasOwnProperty.call(res, 'active_door')) {
        state.activeDoor = res.active_door || null;
      }
      if (Array.isArray(ps.visible_actors)) {
        syncVisibleActors(ps.visible_actors);
      }
      if (res.actors && typeof res.actors === 'object') {
        applyActorsDelta(res.actors);
      }
      if (ps.transitioned) {
        state.serverMoving = false;
        state.serverGoal = null;
        state.pendingTalkId = null;
        state.pendingObjectId = null;
        state.activeDoor = null;
        return;
      }
      checkPendingArrival();
    }

    function sendIntentNow(mode, gx, gy, run, toNode, doorDir) {
      if (!onMoveIntent1m) {
        if (mode === 'door_1m' && toNode) onMoveNode(toNode);
        return;
      }
      if (sharedWsConnected) {
        state.serverLastReqTs = performance.now();
        state.serverIntentInFlight = false;
        state.serverPendingIntent = null;
        Promise.resolve(onMoveIntent1m(mode, gx, gy, !!run, toNode || '', doorDir || '')).then(function (res) {
          if (res && res.via_ws) return;
          if (res) applyServerPos1m(res);
        }).catch(function () {});
        return;
      }
      if (state.serverIntentInFlight) {
        if (mode === 'intent_1m' || mode === 'stop_1m' || mode === 'door_1m') {
          state.serverPendingIntent = { mode: mode, gx: gx, gy: gy, run: !!run, toNode: toNode || '', doorDir: doorDir || '' };
        }
        return;
      }
      state.serverIntentInFlight = true;
      state.serverLastReqTs = performance.now();
      Promise.resolve(onMoveIntent1m(mode, gx, gy, !!run, toNode || '', doorDir || '')).then(function (res) {
        state.serverIntentInFlight = false;
        if (res && res.via_ws) return;
        applyServerPos1m(res);
        if (state.serverPendingIntent) {
          var nxt = state.serverPendingIntent;
          state.serverPendingIntent = null;
          sendIntentNow(nxt.mode, nxt.gx, nxt.gy, nxt.run, nxt.toNode, nxt.doorDir);
        }
      }).catch(function () {
        state.serverIntentInFlight = false;
      });
    }

    function syncFromView(v) {
      if (!v || !v.scene || !v.scene.indoor_1m) return;
      var sc = v.scene;
      var in1m = sc.indoor_1m;
      var me = v.player || {};
      var pName = String(me.display_name || me.name || '我').trim();
      state.playerChar = pName ? pName.charAt(0) : '我';

      var roomChanged = (sc.node_id !== state.nodeId) || !state.grid;
      state.grid = wrapServerGrid(in1m);
      var pl = in1m.player || {};
      if (roomChanged) {
        state.nodeId = sc.node_id;
        state.npcMap.clear();
        state.npcs = [];
        var px = Number.isFinite(pl.x) ? pl.x : (state.grid.w * 0.5);
        var py = Number.isFinite(pl.y) ? pl.y : (state.grid.h * 0.5);
        state.x = px; state.y = py;
        state.serverX = px; state.serverY = py;
        state.serverAngle = Number.isFinite(pl.angle) ? pl.angle : 0;
        state.serverMoving = !!pl.moving;
        state.serverGoal = Array.isArray(pl.goal) ? pl.goal : null;
        state.pendingTalkId = null;
        state.pendingObjectId = null;
        resize();
        cam.tilePx = fitRoomZoom();
        cam.x = state.grid.w * 0.5;
        cam.y = state.grid.h * 0.5;
        cam.follow = true;
      } else if (!state.wasdActive && !state.serverIntentInFlight) {
        if (!pl.moving) {
          state.serverMoving = false;
          state.serverGoal = null;
        }
        if (!state.serverMoving && Number.isFinite(pl.x) && Number.isFinite(pl.y)) {
          state.serverX = pl.x;
          state.serverY = pl.y;
        }
      }

      state.activeDoor = in1m.active_door || null;
      syncVisibleActors(in1m.visible_actors);

      var rawObjs = Array.isArray(in1m.objects) ? in1m.objects : [];
      state.objects = rawObjs.map(function (ob) {
        var pr = (typeof ob.prop_idx === 'number' && state.grid && state.grid.props[ob.prop_idx])
          ? state.grid.props[ob.prop_idx]
          : null;
        return {
          id: ob.id,
          name: ob.name || '物件',
          x: ob.x,
          y: ob.y,
          standX: Number.isFinite(ob.stand_x) ? ob.stand_x : ob.x,
          standY: Number.isFinite(ob.stand_y) ? ob.stand_y : ob.y,
          prop: pr
        };
      });
    }

    function dockDoorNow(door, runFast) {
      if (!state.grid || !door || !door.to) return { ok: false };
      state.runFast = !!runFast;
      state.pendingTalkId = null;
      state.pendingObjectId = null;
      cam.follow = true;
      btnCenter.classList.add('active');
      sendIntentNow('door_1m', null, null, !!runFast, door.to, door.dir || '');
      return { ok: true, label: door.label };
    }

    function walkToObject(obj, runFast) {
      if (!obj) return;
      var sx2 = Number.isFinite(obj.standX) ? obj.standX : obj.x;
      var sy2 = Number.isFinite(obj.standY) ? obj.standY : obj.y;
      if (Math.hypot(state.serverX - sx2, state.serverY - sy2) <= 1.5 || Math.hypot(state.serverX - obj.x, state.serverY - obj.y) <= 1.9) {
        state.pendingObjectId = null;
        onInspectObject(obj.id);
      } else {
        state.runFast = !!runFast;
        state.pendingObjectId = obj.id;
        state.pendingTalkId = null;
        state.pendingIntentGraceUntil = performance.now() + 650;
        sendIntentNow('intent_1m', sx2, sy2, !!runFast, '', '');
      }
    }

    btnExit.addEventListener('click', function (e) {
      e.stopPropagation();
      if (!state.grid || !state.grid.doors.length) return;
      var mainD = state.grid.doors.find(function (d) { return d.is_main_exit; }) || state.grid.doors[0];
      dockDoorNow(mainD, false);
    });
    btnCenter.addEventListener('click', function (e) {
      e.stopPropagation();
      cam.follow = true; cam.tilePx = fitRoomZoom(); cam.x = state.x; cam.y = state.y;
      btnCenter.classList.add('active');
    });
    doorPrompt.addEventListener('click', function (e) {
      e.stopPropagation();
      if (state.activeDoor && state.activeDoor.to) {
        dockDoorNow(state.activeDoor, false);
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
        dragMoved = true;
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
        dragMoved = true;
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
      } else {
        var hoverHit = false;
        var hRad = Math.max(24, cam.tilePx * 0.52);
        for (var hni = 0; hni < state.npcs.length; hni++) {
          var hnpc = state.npcs[hni];
          if (hnpc.leaving) continue;
          var hnsp = w2s(hnpc.x, hnpc.y);
          if (Math.hypot(sx - hnsp[0], sy - hnsp[1]) <= hRad) { hoverHit = true; break; }
        }
        canvas.style.cursor = hoverHit ? 'pointer' : '';
      }
    });

    function onPtrCancel(e) {
      pointers.delete(e.pointerId);
      if (pointers.size === 0) {
        dragging = false;
        dragMoved = false;
      }
    }

    function onPtrEnd(e) {
      var wasSingleTap = pointers.size === 1 && dragging && !dragMoved;
      pointers.delete(e.pointerId);
      if (pointers.size > 0) return;
      dragging = false; dragMoved = false;
      if (frozen || !wasSingleTap || !state.grid) return;

      var rect = canvas.getBoundingClientRect();
      var sx = e.clientX - rect.left, sy = e.clientY - rect.top;
      var now = performance.now();
      var isDouble = (now - lastTapTime < 340) && Math.hypot(sx - lastTapX, sy - lastTapY) < 28;
      lastTapTime = now; lastTapX = sx; lastTapY = sy;

      // 1. 點門戶標籤 -> 送 door_1m 給伺服器裁決步行＋過門
      for (var di = 0; di < state.drawnDoors.length; di++) {
        var dd = state.drawnDoors[di];
        if (sx >= dd.x0 - 6 && sx <= dd.x1 + 6 && sy >= dd.y0 - 6 && sy <= dd.y1 + 6) {
          dockDoorNow(dd.door, isDouble);
          return;
        }
      }

      // 2. 點 NPC 圓牌 -> 近身直接開啟對話視窗，較遠則先步行靠近並自動開啟（含櫃台對面）
      var hitNpc = null;
      var hitNpcDist = Math.max(24, cam.tilePx * 0.52);
      for (var ni = 0; ni < state.npcs.length; ni++) {
        var npc = state.npcs[ni];
        if (npc.leaving) continue;
        var nsp = w2s(npc.x, npc.y);
        var nd = Math.hypot(sx - nsp[0], sy - nsp[1]);
        if (nd <= hitNpcDist) {
          hitNpcDist = nd;
          hitNpc = npc;
        }
      }
      if (hitNpc) {
        if (Math.hypot(state.serverX - hitNpc.serverX, state.serverY - hitNpc.serverY) <= 2.6) {
          state.pendingTalkId = null;
          sendIntentNow('stop_1m', null, null, false, '', '');
          onTalkPerson(hitNpc.id);
        } else {
          state.runFast = isDouble;
          state.pendingTalkId = hitNpc.id;
          state.pendingObjectId = null;
          state.pendingIntentGraceUntil = performance.now() + 650;
          sendIntentNow('intent_1m', hitNpc.serverX, hitNpc.serverY, isDouble, '', '');
        }
        return;
      }

      // 3. 點地上物件標籤 -> 走到旁邊檢視
      for (var oi = 0; oi < state.drawnObjects.length; oi++) {
        var dob = state.drawnObjects[oi];
        if (sx >= dob.x0 - 5 && sx <= dob.x1 + 5 && sy >= dob.y0 - 5 && sy <= dob.y1 + 5) {
          walkToObject(dob.obj, isDouble);
          return;
        }
      }

      // 4. 點實體家具本體 -> 走到旁邊檢視
      var wp = s2w(sx, sy);
      var wx = wp[0], wy = wp[1];
      for (var foi = 0; foi < state.objects.length; foi++) {
        var fobj = state.objects[foi];
        if (fobj.prop && wx >= fobj.prop.x && wx <= fobj.prop.x + fobj.prop.w && wy >= fobj.prop.y && wy <= fobj.prop.y + fobj.prop.h) {
          walkToObject(fobj, isDouble);
          return;
        }
      }

      // 5. 點門格或地板 -> 送純遙控意圖給 Rust 伺服器
      var tx = Math.floor(wx), ty = Math.floor(wy);
      var tappedDoor = state.grid.doors.find(function (d) { return ty === d.y && tx >= d.x && tx < d.x + (d.w || 1); });
      if (tappedDoor) { dockDoorNow(tappedDoor, isDouble); return; }
      state.runFast = isDouble;
      state.pendingTalkId = null;
      state.pendingObjectId = null;
      cam.follow = true;
      btnCenter.classList.add('active');
      sendIntentNow('intent_1m', wx, wy, isDouble, '', '');
    }
    canvas.addEventListener('pointerup', onPtrEnd);
    canvas.addEventListener('pointercancel', onPtrCancel);

    canvas.addEventListener('wheel', function (e) {
      if (frozen) return;
      e.preventDefault();
      var factor = e.deltaY < 0 ? 1.15 : (1 / 1.15);
      cam.tilePx = Math.max(MIN_TILE_PX, Math.min(MAX_TILE_PX, cam.tilePx * factor));
    }, { passive: false });

    var OPPOSITE_KEYS = {
      w: ['s', 'arrowdown'], arrowup: ['s', 'arrowdown'],
      s: ['w', 'arrowup'], arrowdown: ['w', 'arrowup'],
      a: ['d', 'arrowright'], arrowleft: ['d', 'arrowright'],
      d: ['a', 'arrowleft'], arrowright: ['a', 'arrowleft']
    };
    function clearMoveKeys() {
      ['w', 'a', 's', 'd', 'arrowup', 'arrowdown', 'arrowleft', 'arrowright'].forEach(function (k) {
        keys.delete(k);
      });
    }
    function onWinBlur() { clearMoveKeys(); }
    function onVisChange() { if (document.hidden) clearMoveKeys(); }

    function onKeyDown(e) {
      if (destroyed || frozen) return;
      var tag = e.target && e.target.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      var k = e.key.toLowerCase();
      if ((k === 'e' || k === 'enter') && state.activeDoor && state.activeDoor.to) {
        e.preventDefault();
        dockDoorNow(state.activeDoor, false);
        return;
      }
      if (['w', 'a', 's', 'd', 'arrowup', 'arrowdown', 'arrowleft', 'arrowright', 'shift'].indexOf(k) >= 0) {
        if (OPPOSITE_KEYS[k]) {
          OPPOSITE_KEYS[k].forEach(function (opp) { keys.delete(opp); });
          if (k.indexOf('arrow') === 0) e.preventDefault();
        }
        keys.add(k);
      }
    }
    function onKeyUp(e) { keys.delete(e.key.toLowerCase()); }
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('keyup', onKeyUp);
    window.addEventListener('blur', onWinBlur);
    document.addEventListener('visibilitychange', onVisChange);

    var ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(resize) : null;
    if (ro) ro.observe(root);

    function render(now) {
      if (!state.grid) return;
      var g = state.grid;
      var isNight = document.documentElement.classList.contains('sw-night');
      ctx.fillStyle = g.theme === 'dungeon' ? '#141718' : (isNight ? '#1b1612' : '#ded4c2');
      ctx.fillRect(0, 0, viewW, viewH);

      var s = cam.tilePx;
      for (var y = 0; y < g.h; y++) {
        for (var x = 0; x < g.w; x++) {
          var p = w2s(x, y);
          if (p[0] + s < -8 || p[1] + s < -8 || p[0] > viewW + 8 || p[1] > viewH + 8) continue;
          drawFloorTile(ctx, g, g.getFl(x, y), p[0], p[1], s, x, y);
        }
      }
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

      for (var pi0 = 0; pi0 < g.props.length; pi0++) {
        if (!g.props[pi0].solid && g.props[pi0].kind !== 'bar_l') drawFloorProp(ctx, g.props[pi0], w2s, s, now);
      }

      for (var oy = 0; oy < g.h; oy++) {
        for (var ox = 0; ox < g.w; ox++) {
          var stv = g.getSt(ox, oy);
          if (stv === ST_NONE) continue;
          var op = w2s(ox, oy);
          if (op[0] + s < -8 || op[1] + s < -8 || op[0] > viewW + 8 || op[1] > viewH + 8) continue;
          drawStructTile(ctx, g, stv, op[0], op[1], s, ox, oy);
        }
      }

      for (var pi1 = 0; pi1 < g.props.length; pi1++) {
        if (g.props[pi1].solid || g.props[pi1].kind === 'bar_l') drawFloorProp(ctx, g.props[pi1], w2s, s, now);
      }

      if (state.serverGoal && state.serverMoving) {
        ctx.save();
        ctx.strokeStyle = 'rgba(181, 63, 36, 0.55)';
        ctx.lineWidth = 2.0; ctx.setLineDash([4, 5]);
        var p0 = w2s(state.x, state.y);
        var pg = w2s(state.serverGoal[0], state.serverGoal[1]);
        ctx.beginPath(); ctx.moveTo(p0[0], p0[1]); ctx.lineTo(pg[0], pg[1]); ctx.stroke();
        ctx.restore();
      }

      var isDarkLbl = (g.theme === 'dungeon' || isNight);
      state.drawnObjects = [];
      for (var bi = 0; bi < state.objects.length; bi++) {
        var obj = state.objects[bi];
        var osp = w2s(obj.x, obj.y);
        var oBox = drawPill(ctx, osp[0], osp[1], obj.name, false, isDarkLbl);
        oBox.obj = obj;
        state.drawnObjects.push(oBox);
      }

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
        var isActive = !!(state.activeDoor && state.activeDoor.to === d.to && state.activeDoor.dir === d.dir);
        var promptCovers = isActive && doorPrompt && !doorPrompt.hidden;
        var dBox = promptCovers
          ? { x0: drawX - estHalfW, y0: dsp[1] - 11, x1: drawX + estHalfW, y1: dsp[1] + 11 }
          : drawPill(ctx, drawX, dsp[1], d.label, true, isDarkLbl);
        dBox.door = d;
        state.drawnDoors.push(dBox);
      }

      for (var ni = 0; ni < state.npcs.length; ni++) {
        var npc = state.npcs[ni];
        if (npc.alpha <= 0.02) continue;
        var nsp = w2s(npc.x, npc.y);
        ctx.save();
        ctx.globalAlpha = Math.max(0, Math.min(1, npc.alpha));
        drawHumanoidCircle(ctx, nsp[0], nsp[1], s, npc.glyph, false, now * 0.002 + ni);
        drawPill(ctx, nsp[0], nsp[1] + s * 0.44 + 10, npc.name, false, isDarkLbl);
        ctx.restore();
      }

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
      try {
        var dt = Math.min(0.05, (now - lastT) / 1000);
        lastT = now;

        if (!frozen && state.grid && viewW > 10 && viewH > 10) {
        // 1. 純遙控器方向發送（零前端碰撞／尋路！）
        var kx = (keys.has('d') || keys.has('arrowright') ? 1 : 0) - (keys.has('a') || keys.has('arrowleft') ? 1 : 0);
        var ky = (keys.has('s') || keys.has('arrowdown') ? 1 : 0) - (keys.has('w') || keys.has('arrowup') ? 1 : 0);
        if (kx !== 0 || ky !== 0) {
          state.pendingTalkId = null;
          state.pendingObjectId = null;
          var kl = Math.hypot(kx, ky);
          var ux = kx / kl, uy = ky / kl;
          var runHeld = keys.has('shift');
          var wasdFirst = !state.wasdActive;
          var velKey = ux.toFixed(2) + ',' + uy.toFixed(2) + ',' + (runHeld ? '1' : '0');
          var velChanged = velKey !== state.lastVelKey;
          state.wasdActive = true;
          if (sharedWsConnected) {
            if (wasdFirst || velChanged || (now - state.serverLastReqTs >= 300)) {
              state.lastVelKey = velKey;
              sendIntentNow('vel_1m', ux, uy, runHeld, '', '');
            }
          } else if (wasdFirst || (!state.serverIntentInFlight && now - state.serverLastReqTs >= 95)) {
            state.lastVelKey = velKey;
            sendIntentNow('vel_1m', ux, uy, runHeld, '', '');
          }
        } else if (state.wasdActive) {
          state.wasdActive = false;
          state.lastVelKey = '';
          sendIntentNow('stop_1m', null, null, false, '', '');
        } else if (!sharedWsConnected && state.serverMoving && !state.serverIntentInFlight && now - state.serverLastReqTs >= 105) {
          sendIntentNow('step_1m', null, null, state.runFast, '', '');
        }

        // 2. 電視機 60fps 純視覺插值（玩家 + 可見 NPC）
        var ix = state.serverX - state.x, iy = state.serverY - state.y;
        var idist = Math.hypot(ix, iy);
        if (idist > 4.0) {
          state.x = state.serverX; state.y = state.serverY;
        } else if (idist > 0.005) {
          var lerpA = 1 - Math.exp(-15 * dt);
          state.x += ix * lerpA; state.y += iy * lerpA;
          state.walkPhase += dt * ((state.runFast || keys.has('shift')) ? 13 : 8);
        }

        var deadIds = [];
        state.npcMap.forEach(function (npc, pid) {
          var ndx = npc.serverX - npc.x, ndy = npc.serverY - npc.y;
          if (Math.hypot(ndx, ndy) > 4.0) {
            npc.x = npc.serverX; npc.y = npc.serverY;
          } else {
            var nLerp = 1 - Math.exp(-12 * dt);
            npc.x += ndx * nLerp; npc.y += ndy * nLerp;
          }
          var aStep = 1 - Math.exp(-9 * dt);
          npc.alpha += (npc.targetAlpha - npc.alpha) * aStep;
          if (npc.leaving && npc.alpha < 0.03) deadIds.push(pid);
        });
        if (deadIds.length > 0) {
          for (var di2 = 0; di2 < deadIds.length; di2++) state.npcMap.delete(deadIds[di2]);
          state.npcs = Array.from(state.npcMap.values());
        }

        if (state.activeDoor && state.activeDoor.label) {
          doorText.textContent = state.activeDoor.label;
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
      } catch (err) {
        if (typeof console !== 'undefined' && console.warn) {
          console.warn('[Indoor1mEngine] frame error recovered:', err);
        }
      } finally {
        if (!destroyed) rafId = requestAnimationFrame(loop);
      }
    }

    resize();
    if (opts.initialView) syncFromView(opts.initialView);
    rafId = requestAnimationFrame(loop);

    return {
      updateView: syncFromView,
      findVisibleActorById: function (pid) {
        return state.npcMap.get(String(pid)) || null;
      },
      clearGoalOnReject: function () {
        state.serverMoving = false;
        state.serverGoal = null;
        state.pendingTalkId = null;
        state.pendingObjectId = null;
      },
      applyWsIndoorDelta: function (frame) {
        if (!frame || !frame.pos_1m) return;
        applyServerPos1m({
          ok: true,
          pos_1m: frame.pos_1m,
          active_door: frame.active_door,
          actors: frame.actors
        });
      },
      setFrozen: function (on) {
        frozen = !!on;
        if (frozen) {
          keys.clear(); pointers.clear(); dragging = false;
          state.wasdActive = false; state.lastVelKey = '';
          state.pendingTalkId = null; state.pendingObjectId = null;
          if (doorPrompt) doorPrompt.hidden = true;
        } else {
          resize();
        }
      },
      setViewportInset: function (inset) {
        viewportInset.right = Math.max(0, Number(inset && inset.right) || 0);
        viewportInset.bottom = Math.max(0, Number(inset && inset.bottom) || 0);
      },
      findVisibleActorById: function (pid) {
        return state.npcMap.get(String(pid)) || null;
      },
      walkToExit: function (nodeId, runFast) {
        if (!state.grid) return { ok: false };
        var found = state.grid.doors.find(function (d) { return d.to === nodeId; });
        if (!found) return { ok: false };
        return dockDoorNow(found, runFast);
      },
      _debugState: function () {
        return {
          nodeId: state.nodeId,
          gridW: state.grid ? state.grid.w : 0,
          gridH: state.grid ? state.grid.h : 0,
          x: state.x, y: state.y,
          serverX: state.serverX, serverY: state.serverY,
          activeDoor: state.activeDoor,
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
        window.removeEventListener('blur', onWinBlur);
        document.removeEventListener('visibilitychange', onVisChange);
      }
    };
  }

  window.IslandIndoorEngine = {
    mount: mount,
    setWsConnected: function (ok) { sharedWsConnected = !!ok; }
  };
})();
