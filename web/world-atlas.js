/* 奇點世界｜銀鷗島實況全開大地圖・共用 5m 實尺引擎活態總控台（v20261129r15） */
(function () {
  'use strict';

  var urlToken = new URLSearchParams(location.search).get('token') || '';

  var state = {
    snap: null,
    scale: 'island', // 'island' | 'town:<slug>' | 'cell:<cid>' | 'band:<cid>' | 'dungeon' | 'dngroom:<nid>'
    leftTab: 'residents',
    mobilePane: 'map',
    resTown: 'all',
    resAct: 'all',
    resQuery: '',
    showUnbuilt: true,
    showOcc: true,
    autoPoll: true,
    selectedNodeId: 'oi:white_gull_harbor:dock',
    selectedCellId: 4616,
    selectedActorId: '',
    nodeDetail: null,
    svgCam: { cx: 450, cy: 450, w: 940, h: 940 },
    defaultSvgCam: { cx: 450, cy: 450, w: 940, h: 940 },
    drag: { active: false, moved: false, sx: 0, sy: 0, scx: 0, scy: 0 },
    overlayHits: [],
    lastLegendClose: null
  };

  var atlas5m = null;

  function byId(id) { return document.getElementById(id); }

  function esc(s) {
    return String(s == null ? '' : s)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function apiFetch(path) {
    var headers = {};
    if (urlToken) headers['x-creator-token'] = urlToken;
    return fetch(path, { headers: headers, credentials: 'same-origin' }).then(function (r) {
      return r.json();
    });
  }

  function isDungeonScale(sc) {
    return sc === 'dungeon' || sc.indexOf('dngroom:') === 0;
  }

  function setMobilePane(pane) {
    state.mobilePane = pane;
    var ws = byId('waWorkspace');
    if (ws) ws.setAttribute('data-mobile-pane', pane);
    Array.prototype.forEach.call(document.querySelectorAll('#waMobileTabs button'), function (b) {
      b.classList.toggle('active', b.getAttribute('data-mpane') === pane);
    });
    if (pane === 'map') {
      requestAnimationFrame(function () {
        if (atlas5m && !isDungeonScale(state.scale)) atlas5m.resize();
        renderMapStage();
      });
    }
  }

  function townSlugForCell(cid) {
    if (!state.snap || !state.snap.map) return null;
    var towns = state.snap.map.town_micro_maps || {};
    var found = null;
    Object.keys(towns).forEach(function (slug) {
      if (towns[slug].cell_id === cid) found = slug;
    });
    return found;
  }

  function dngRoomForId(nid) {
    var rooms = (state.snap && state.snap.map && state.snap.map.dungeon_rooms) || [];
    for (var i = 0; i < rooms.length; i++) {
      if (rooms[i].id === nid && rooms[i].tile && rooms[i].tile.room_url) return rooms[i];
    }
    return null;
  }

  function subGridToAz(gx, gy, sub) {
    return [sub.wx0 + gx / sub.scale, sub.wy0 + gy / sub.scale];
  }

  function subGridTo5mTile(gx, gy, sub) {
    if (!window.Island5mEngine || !sub) return null;
    return window.Island5mEngine.azToTile(subGridToAz(gx, gy, sub));
  }

  function cellTo5mTile(cid, sub) {
    if (!window.Island5mEngine || !sub || !sub.cell_grid_centers) return null;
    var pt = sub.cell_grid_centers[String(cid)];
    return pt ? subGridTo5mTile(pt[0], pt[1], sub) : null;
  }

  var townHouseBindingCache = {};

  function getTownHouseBinding(slug, sub) {
    if (townHouseBindingCache[slug]) return townHouseBindingCache[slug];
    var map = {};
    if (!window.Island5mEngine || !window.Island5mEngine.getTownBlueprint || !sub || !sub.node_anchors) {
      return map;
    }
    var bp = window.Island5mEngine.getTownBlueprint(slug);
    var houses = (bp && Array.isArray(bp.houses)) ? bp.houses.slice() : [];
    if (!houses.length) return map;

    var prefix = 'oi:' + slug + ':';
    var houseNids = Object.keys(sub.node_anchors).filter(function (nid) {
      if (nid.indexOf(prefix) !== 0) return false;
      var parts = nid.split(':');
      return parts.length >= 4 && /^h\d+$/.test(parts[3]);
    }).sort();

    var used = new Uint8Array(houses.length);
    var tCenter = townTileFromEngine(slug);
    var plazaAnc = sub.node_anchors['oi:' + slug + ':plaza'] || sub.node_anchors['oi:' + slug + ':yard'];

    houseNids.forEach(function (nid) {
      var parts = nid.split(':');
      var laneNid = parts.slice(0, 3).join(':');
      var target = null;
      if (slug === 'white_gull_harbor') {
        target = window.Island5mEngine.resolveNodeAnchor(laneNid, null);
      } else if (tCenter) {
        var lanc = sub.node_anchors[laneNid] || sub.node_anchors[nid];
        if (lanc && plazaAnc) {
          target = [
            tCenter[0] + Math.max(-11, Math.min(11, (lanc[0] - plazaAnc[0]) * 0.55)),
            tCenter[1] + Math.max(-9, Math.min(9, (lanc[1] - plazaAnc[1]) * 0.55))
          ];
        } else {
          target = tCenter;
        }
      }
      if (!target) return;
      var bestIdx = -1, bestD = Infinity;
      for (var i = 0; i < houses.length; i++) {
        if (used[i]) continue;
        var h = houses[i];
        var d = Math.hypot((h.tx + 0.5) - target[0], (h.ty + 0.5) - target[1]);
        if (d < bestD) { bestD = d; bestIdx = i; }
      }
      if (bestIdx >= 0) {
        used[bestIdx] = 1;
        map[nid] = [houses[bestIdx].tx + 0.5, houses[bestIdx].ty + 0.5];
      }
    });

    townHouseBindingCache[slug] = map;
    return map;
  }

  function nodeTo5mTile(nid, sub) {
    if (!window.Island5mEngine || !nid) return null;
    var pt = sub && sub.node_anchors && sub.node_anchors[nid];
    var az = pt ? subGridToAz(pt[0], pt[1], sub) : null;

    // 1. 白鷗港所有街巷、商鋪與 :h1..h10 民宅 1 對 1 精準綁定真實屋頂座標（零空地漂浮、零紅點重疊！）
    if (nid.indexOf('oi:white_gull_harbor:') === 0) {
      var partsW = nid.split(':');
      if (partsW.length >= 4 && /^h\d+$/.test(partsW[3])) {
        var hMapW = getTownHouseBinding('white_gull_harbor', sub);
        if (hMapW[nid]) return hMapW[nid];
      }
      return window.Island5mEngine.resolveNodeAnchor(nid, az);
    }

    // 2. 其他四大城鎮：市集廣場直接對齊 5m 十字路口，:hN 民宅 1 對 1 綁定真實屋頂座標
    var townMatch = /^oi:(gull_tail_port|west_strait_ferry|greypine_post|north_cape_beacon):(.+)$/.exec(nid);
    if (townMatch) {
      var tSlug = townMatch[1];
      var subKey = townMatch[2];
      var partsT = nid.split(':');
      if (partsT.length >= 4 && /^h\d+$/.test(partsT[3])) {
        var hMapT = getTownHouseBinding(tSlug, sub);
        if (hMapT[nid]) return hMapT[nid];
      }
      var tCenter = townTileFromEngine(tSlug);
      if (tCenter) {
        var bpT = window.Island5mEngine.getTownBlueprint && window.Island5mEngine.getTownBlueprint(tSlug);
        if (bpT && bpT.shopCoords && bpT.shopCoords.has(subKey)) {
          return bpT.shopCoords.get(subKey);
        }
        if (subKey === 'plaza' || subKey === 'yard') return tCenter;
        var plazaAnc = sub && sub.node_anchors && (sub.node_anchors['oi:' + tSlug + ':plaza'] || sub.node_anchors['oi:' + tSlug + ':yard']);
        if (pt && plazaAnc) {
          var dgx = pt[0] - plazaAnc[0];
          var dgy = pt[1] - plazaAnc[1];
          var ox = Math.max(-11, Math.min(11, dgx * 0.55));
          var oy = Math.max(-9, Math.min(9, dgy * 0.55));
          return [tCenter[0] + ox, tCenter[1] + oy];
        }
        return tCenter;
      }
    }

    // 3. 29 座鄉野聚落中心與民宅直接對齊 5m 引擎真實村心與屋頂（避免紅圈偏移至角落！）
    var ruralMatch = /^oi:(burg_\d+):(.+)$/.exec(nid);
    if (ruralMatch) {
      var rSlug = ruralMatch[1];
      var rSub = ruralMatch[2];
      var rCenter = townTileFromEngine(rSlug);
      if (rCenter) {
        if (rSub === 'yard' || rSub === 'plaza' || rSub === 'center' || rSub === '0') return rCenter;
        var rParts = nid.split(':');
        if (rParts.length >= 4 && /^h\d+$/.test(rParts[3])) {
          var rhMap = getTownHouseBinding(rSlug, sub);
          if (rhMap[nid]) return rhMap[nid];
        }
        if (rSub === 'gate' || rSub === 'skirt_a' || rSub === 'skirt_b') return [rCenter[0], rCenter[1] + 5.5];
      }
    }

    if (az) return window.Island5mEngine.azToTile(az);
    return null;
  }

  function townTileFromEngine(slug) {
    var world = window.Island5mEngine && window.Island5mEngine.getWorld && window.Island5mEngine.getWorld();
    if (!world || !Array.isArray(world.towns)) return null;
    for (var i = 0; i < world.towns.length; i++) {
      if (world.towns[i].slug === slug && Array.isArray(world.towns[i].tile)) {
        return [world.towns[i].tile[0] + 0.5, world.towns[i].tile[1] + 0.5];
      }
    }
    return null;
  }

  function updateLegend(isClose) {
    var leg = byId('mapLegend');
    if (!leg || isDungeonScale(state.scale)) return;
    if (state.lastLegendClose === isClose) return;
    state.lastLegendClose = isClose;
    leg.innerHTML = isClose
      ? '<span>🔴 巷弄／商鋪節點（數字＝在場人數）</span><span>🟡 待售空屋</span><span>🟢 新起宅邸</span><span>🟣 流寇佔屋</span><span>🪨 傾頹</span>'
      : '<span>🗺️ 5m 實尺銀鷗島（共用主遊戲即時引擎）</span><span>⛺ 紅框＝灰耳營寨</span><span>⛩ 封村遺址</span><span>🐎/⛵ 11 具即時車船</span>';
  }

  function drawAtlas5mOverlays(ctx, viewW, viewH, cam, h) {
    if (!state.snap || !state.snap.map || !state.snap.map.substrate) return;
    var sub = state.snap.map.substrate;
    if (window.Island5mEngine && window.Island5mEngine.setTreadTraces && Array.isArray(sub.tread_traces) && state._lastTreadRef !== sub.tread_traces) {
      state._lastTreadRef = sub.tread_traces;
      window.Island5mEngine.setTreadTraces(sub.tread_traces);
    }
    var m = state.snap.map || {};
    var ns = state.snap.node_summary || {};
    var lw = (state.snap.autonomy_pulse && state.snap.autonomy_pulse.live_world) || {};
    var liveBands = (lw.wilds && lw.wilds.bands) || [];
    if (window.Island5mEngine && window.Island5mEngine.setSpecialSites && state._lastBandsRef !== liveBands) {
      state._lastBandsRef = liveBands;
      var campSites = [];
      for (var bi = 0; bi < liveBands.length; bi++) {
        var bd0 = liveBands[bi];
        var bt0 = nodeTo5mTile('oi:cell' + bd0.cell_id + ':camp', sub) || cellTo5mTile(bd0.cell_id, sub);
        if (bt0) campSites.push({ kind: 'camp', tx: bt0[0], ty: bt0[1], seed: bd0.cell_id });
      }
      window.Island5mEngine.setSpecialSites(campSites);
    }
    var isNight = document.body.classList.contains('night');
    var hits = [];
    var tilePx = cam.tilePx;
    var isClose = tilePx >= 24.0;
    var isMidZoom = tilePx >= 3.0 && !isClose;

    updateLegend(isClose || isMidZoom);

    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';

    // 1. 選中節點或地塊的即時紅圈定標光環（若該點有人在場，同步標出人數）
    var selTile = nodeTo5mTile(state.selectedNodeId, sub) || cellTo5mTile(state.selectedCellId, sub);
    var selInfo = state.selectedNodeId ? ns[state.selectedNodeId] : null;
    if (selTile) {
      var sp = h.w2s(selTile[0], selTile[1]);
      if (sp[0] >= -40 && sp[0] <= viewW + 40 && sp[1] >= -40 && sp[1] <= viewH + 40) {
        var pulse = 0.5 + 0.5 * Math.sin(performance.now() * 0.006);
        var selOcc = (selInfo && selInfo.occupant_count) || 0;
        var coreR = selOcc > 0 ? 10.0 : 6.0;
        ctx.save();
        ctx.beginPath();
        ctx.arc(sp[0], sp[1], coreR + 7 + pulse * 5, 0, Math.PI * 2);
        ctx.fillStyle = 'rgba(201, 56, 36, 0.22)';
        ctx.fill();
        ctx.strokeStyle = 'rgba(255, 210, 120, 0.94)';
        ctx.lineWidth = 2.2;
        ctx.stroke();
        ctx.beginPath();
        ctx.arc(sp[0], sp[1], coreR, 0, Math.PI * 2);
        ctx.fillStyle = '#c93824';
        ctx.fill();
        ctx.strokeStyle = '#ffffff';
        ctx.lineWidth = 1.9;
        ctx.stroke();
        if (selOcc > 0) {
          ctx.font = '700 10px sans-serif';
          ctx.fillStyle = '#fffaf2';
          ctx.fillText(String(selOcc), sp[0], sp[1] + 0.5);
        }
        ctx.restore();
      }
    }

    // 預先保留五大城鎮名稱標籤區（避免全島鳥瞰人數徽記與車船圖標遮住白鷗港／鷗尾漁港／西峽渡口／灰松林驛／北岬燈塔！）
    var majorLabelBoxes = [];
    if (!isClose && !isMidZoom && window.Island5mEngine && window.Island5mEngine.getWorld) {
      var wData = window.Island5mEngine.getWorld();
      ((wData && wData.towns) || []).forEach(function (tw) {
        if (!tw.major || !Array.isArray(tw.tile)) return;
        var tp = h.w2s(tw.tile[0], tw.tile[1]);
        if (tp[0] < -80 || tp[0] > viewW + 80 || tp[1] < -30 || tp[1] > viewH + 30) return;
        majorLabelBoxes.push([tp[0] - 8, tp[1] - 12, tp[0] + 74, tp[1] + 12]);
      });
    }

    // 2a. 中景縮放（3px–24px）：把 :h1..h10 民宅彙總到所屬街巷，並以 24px 空間聚類徹底消除「紅點糖葫蘆」重疊！
    if (state.showOcc && isMidZoom && sub.node_anchors) {
      var anchorsMid = sub.node_anchors;
      var rolled = {};
      Object.keys(anchorsMid).forEach(function (nid) {
        if (nid.indexOf('oi:dng_') === 0) return;
        var info = ns[nid];
        if (!info) return;
        var isSel = state.selectedNodeId === nid;
        var occ = info.occupant_count || 0;
        if (occ <= 0 && !isSel) return;
        // Roll up :hN house nodes onto their parent lane so mid-zoom stays super clean & readable!
        var keyNid = nid;
        var parts = nid.split(':');
        if (parts.length >= 4 && /^h\d+$/.test(parts[3]) && !isSel) {
          keyNid = parts.slice(0, 3).join(':');
        }
        var nt = nodeTo5mTile(keyNid, sub) || nodeTo5mTile(nid, sub);
        if (!nt) return;
        var sc = h.w2s(nt[0], nt[1]);
        if (sc[0] < -24 || sc[0] > viewW + 24 || sc[1] < -24 || sc[1] > viewH + 24) return;
        if (!rolled[keyNid]) {
          rolled[keyNid] = {
            nid: keyNid,
            cellId: info.cell_id || 0,
            x: sc[0],
            y: sc[1],
            occ: 0,
            isSel: false,
            hasSquatter: false,
            isShop: info.kind === 'shop'
          };
        }
        rolled[keyNid].occ += occ;
        if (isSel) rolled[keyNid].isSel = true;
        if (info.has_squatter) rolled[keyNid].hasSquatter = true;
      });

      // Greedy 24px screen-space clustering + pairwise/beacon repulsion so NO two pills EVER touch or crowd the selected beacon!
      var items = Object.keys(rolled).map(function (k) { return rolled[k]; });
      items.sort(function (a, b) { return (b.isSel ? 1 : 0) - (a.isSel ? 1 : 0) || b.occ - a.occ; });
      var clusters = [];
      var selPt = null;
      items.forEach(function (it) {
        if (it.isSel) {
          selPt = { x: it.x, y: it.y };
          clusters.push(it);
          return;
        }
        var merged = false;
        for (var ci = 0; ci < clusters.length; ci++) {
          var cl = clusters[ci];
          if (!cl.isSel && Math.hypot(cl.x - it.x, cl.y - it.y) < 25) {
            var tot = cl.occ + it.occ;
            if (tot > 0) {
              cl.x = (cl.x * cl.occ + it.x * it.occ) / tot;
              cl.y = (cl.y * cl.occ + it.y * it.occ) / tot;
            }
            cl.occ = tot;
            if (it.hasSquatter) cl.hasSquatter = true;
            merged = true;
            break;
          }
        }
        if (!merged) clusters.push(it);
      });

      // 3-pass gentle repulsion keeping every pill >= 31px clear of the pulsing selected beacon & >= 24px clear of neighbor pills
      for (var rep = 0; rep < 3; rep++) {
        for (var ai = 0; ai < clusters.length; ai++) {
          var a = clusters[ai];
          if (a.isSel) continue;
          if (selPt) {
            var sdx = a.x - selPt.x, sdy = a.y - selPt.y;
            var sd = Math.hypot(sdx, sdy);
            if (sd < 31) {
              var ang = sd > 0.5 ? Math.atan2(sdy, sdx) : (ai * 1.15 - 0.6);
              a.x = selPt.x + Math.cos(ang) * 31;
              a.y = selPt.y + Math.sin(ang) * 31;
            }
          }
          for (var bi = ai + 1; bi < clusters.length; bi++) {
            var b = clusters[bi];
            if (b.isSel) continue;
            var pdx = b.x - a.x, pdy = b.y - a.y;
            var pd = Math.hypot(pdx, pdy);
            if (pd < 24) {
              var pang = pd > 0.5 ? Math.atan2(pdy, pdx) : ((ai + bi) * 0.9);
              var push = (24 - pd) * 0.55;
              a.x -= Math.cos(pang) * push;
              a.y -= Math.sin(pang) * push;
              b.x += Math.cos(pang) * push;
              b.y += Math.sin(pang) * push;
            }
          }
        }
      }

      var drawnMidBoxes = [];
      if (selPt) drawnMidBoxes.push([selPt.x - 18, selPt.y - 18, selPt.x + 18, selPt.y + 18]);

      clusters.forEach(function (cl) {
        if (cl.occ <= 0 && !cl.isSel) return;
        var txt = String(cl.occ);
        var bw = Math.max(18, txt.length * 6.8 + 9);
        var bh = 16;
        // Selected node is already drawn as the prominent pulsing beacon above — skip duplicate pill box
        if (!cl.isSel) {
          ctx.fillStyle = cl.hasSquatter ? '#7a3b6e'
            : (cl.isShop ? '#9e4725' : '#8b3a1e');
          ctx.strokeStyle = '#fdf8ee';
          ctx.lineWidth = 1.3;
          ctx.beginPath();
          if (ctx.roundRect) ctx.roundRect(cl.x - bw * 0.5, cl.y - bh * 0.5, bw, bh, 8);
          else ctx.rect(cl.x - bw * 0.5, cl.y - bh * 0.5, bw, bh);
          ctx.fill();
          ctx.stroke();
          if (cl.occ > 0) {
            ctx.font = '700 9.5px sans-serif';
            ctx.fillStyle = '#fffaf2';
            ctx.fillText(txt, cl.x, cl.y + 0.5);
          }
          drawnMidBoxes.push([cl.x - bw * 0.5 - 2, cl.y - bh * 0.5 - 2, cl.x + bw * 0.5 + 2, cl.y + bh * 0.5 + 2]);
        }
        hits.push({ x0: cl.x - bw * 0.5 - 3, y0: cl.y - bh * 0.5 - 3, x1: cl.x + bw * 0.5 + 3, y1: cl.y + bh * 0.5 + 3, nodeId: cl.nid, cellId: cl.cellId });
      });
      state._drawnMidBoxes = drawnMidBoxes;
    } else if (state.showOcc && isClose && sub.node_anchors) {
      // 2b. 放大街廓視角（>= 24px）：展開每一條街巷、商鋪與 :h1..h10 獨立屋宅狀態點
      var anchors = sub.node_anchors;
      Object.keys(anchors).forEach(function (nid) {
        if (nid.indexOf('oi:dng_') === 0) return;
        var info = ns[nid];
        if (!info) return;
        var isSel = state.selectedNodeId === nid;
        // Skip empty indoor upstairs inn rooms on outdoor 5m street view (prevents 6-dot beaded clutter on town streets)
        if (info.kind === 'inn_room' && !isSel && !(info.occupant_count > 0)) return;
        var nt = nodeTo5mTile(nid, sub);
        if (!nt) return;
        var s = h.w2s(nt[0], nt[1]);
        if (s[0] < -24 || s[0] > viewW + 24 || s[1] < -24 || s[1] > viewH + 24) return;

        var isHouse = nid.indexOf(':h') > 0 || info.kind === 'homestead';
        var r = isSel ? 10.0 : (info.occupant_count >= 10 ? 9.5 : (info.occupant_count > 0 ? 8.0 : (isHouse ? 5.8 : (info.kind === 'shop' ? 6.2 : 5.0))));
        var fill = info.has_squatter ? '#7a3b6e'
          : info.ruined_house ? '#6e655f'
          : info.vacant_for_sale ? '#e0ab38'
          : info.built_homestead ? '#2d8a6b'
          : isSel ? '#c93824'
          : info.kind === 'shop' ? '#9e4725'
          : isHouse ? '#b85335'
          : '#584b3c';

        var drawX = s[0], drawY = s[1];
        // Offset shop occupant badge cleanly above-right of roof so dark shop signboards stay 100% unobstructed
        if (info.kind === 'shop' && !isSel) {
          drawX += 18;
          drawY -= 22;
        }
        ctx.fillStyle = fill;
        ctx.strokeStyle = isSel ? '#ffffff' : (isNight ? '#10151f' : '#fdf8ee');
        ctx.lineWidth = isSel ? 2.4 : 1.4;
        ctx.beginPath();
        ctx.arc(drawX, drawY, r, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();

        if (info.occupant_count > 0) {
          ctx.font = '700 9.5px sans-serif';
          ctx.fillStyle = '#fffaf2';
          ctx.fillText(String(info.occupant_count), drawX, drawY + 0.5);
        }
        var hitR = Math.max(12, r + 4);
        hits.push({ x0: drawX - hitR, y0: drawY - hitR, x1: drawX + hitR, y1: drawY + hitR, nodeId: nid, cellId: info.cell_id || 0 });
      });
    } else if (!isClose && !isMidZoom && sub.cell_grid_centers) {
      // 3. 鳥瞰／中景視角：地塊聚落、營寨、封村與即時人數徽記
      var boxHits = majorLabelBoxes.slice();
      var boxOverlaps = function (x0, y0, x1, y1) {
        for (var bi = 0; bi < boxHits.length; bi++) {
          var b = boxHits[bi];
          if (x0 < b[2] && x1 > b[0] && y0 < b[3] && y1 > b[1]) return true;
        }
        return false;
      };

      // 先繪製鄉野聚落／封村／灰耳營寨圖標（showUnbuilt）
      if (state.showUnbuilt) {
        (m.cells || []).forEach(function (c) {
          if (c.kind !== 'rural_settlement' && c.kind !== 'plague_ruin') return;
          var ct = cellTo5mTile(c.cell_id, sub);
          if (!ct) return;
          var sc = h.w2s(ct[0], ct[1]);
          if (sc[0] < -24 || sc[0] > viewW + 24 || sc[1] < -24 || sc[1] > viewH + 24) return;
          var isRuin = c.kind === 'plague_ruin';
          ctx.fillStyle = isRuin ? 'rgba(92, 42, 42, 0.88)' : 'rgba(54, 44, 32, 0.82)';
          ctx.strokeStyle = isRuin ? '#f2a699' : '#e8d5b0';
          ctx.lineWidth = 1.1;
          ctx.beginPath();
          ctx.arc(sc[0], sc[1], 6.5, 0, Math.PI * 2);
          ctx.fill();
          ctx.stroke();
          ctx.font = '10px sans-serif';
          ctx.fillStyle = '#fffaf0';
          ctx.fillText(isRuin ? '⛩' : '🏘', sc[0], sc[1] + 0.5);
          hits.push({ x0: sc[0] - 9, y0: sc[1] - 9, x1: sc[0] + 9, y1: sc[1] + 9, cellId: c.cell_id });
        });

        var bands = (lw.wilds && lw.wilds.bands) || [];
        bands.forEach(function (bd) {
          var bt = nodeTo5mTile('oi:cell' + bd.cell_id + ':camp', sub) || cellTo5mTile(bd.cell_id, sub);
          if (!bt) return;
          var sc = h.w2s(bt[0], bt[1]);
          if (sc[0] < -24 || sc[0] > viewW + 24 || sc[1] < -24 || sc[1] > viewH + 24) return;
          var bSlots = [[0, 0], [0, -18], [0, 18], [-18, 0], [18, 0], [0, -32], [0, 32]];
          for (var bsi = 0; bsi < bSlots.length; bsi++) {
            var bxC = sc[0] + bSlots[bsi][0], byC = sc[1] + bSlots[bsi][1];
            if (!boxOverlaps(bxC - 9, byC - 9, bxC + 9, byC + 9)) {
              sc = [bxC, byC];
              break;
            }
          }
          ctx.fillStyle = 'rgba(138, 37, 27, 0.90)';
          ctx.strokeStyle = '#ffd27d';
          ctx.lineWidth = 1.3;
          ctx.beginPath();
          if (ctx.roundRect) ctx.roundRect(sc[0] - 8, sc[1] - 8, 16, 16, 4);
          else ctx.rect(sc[0] - 8, sc[1] - 8, 16, 16);
          ctx.fill();
          ctx.stroke();
          ctx.font = '10px sans-serif';
          ctx.fillStyle = '#fffaf0';
          ctx.fillText('⛺', sc[0], sc[1] + 0.5);
          boxHits.push([sc[0] - 9, sc[1] - 9, sc[0] + 9, sc[1] + 9]);
          hits.push({ x0: sc[0] - 10, y0: sc[1] - 10, x1: sc[0] + 10, y1: sc[1] + 10, nodeId: 'oi:cell' + bd.cell_id + ':camp', cellId: bd.cell_id });
        });
      }

      // 全島在場人數徽記（showOcc）
      if (state.showOcc) {
        (m.cells || []).forEach(function (c) {
          if (!c.resident_count || c.resident_count <= 0) return;
          var ct = cellTo5mTile(c.cell_id, sub);
          if (!ct) return;
          var sc = h.w2s(ct[0], ct[1]);
          var txt = String(c.resident_count);
          var bw = Math.max(17, txt.length * 6.8 + 8);
          var bh = 15;
          var pillSlots = [[0, -18], [0, 18], [-22, -16], [-22, 16], [0, -32], [0, 32], [-28, 0]];
          var sx = sc[0], sy = sc[1] - 18;
          for (var psi = 0; psi < pillSlots.length; psi++) {
            var cxP = sc[0] + pillSlots[psi][0], cyP = sc[1] + pillSlots[psi][1];
            if (!boxOverlaps(cxP - bw / 2, cyP - bh / 2, cxP + bw / 2, cyP + bh / 2)) {
              sx = cxP; sy = cyP;
              break;
            }
          }
          if (sx < 8 || sx > viewW - 8 || sy < 8 || sy > viewH - 8) return;
          ctx.fillStyle = c.kind === 'settlement' ? '#8b3a1e' : 'rgba(92, 54, 30, 0.92)';
          ctx.strokeStyle = '#fdf8ee';
          ctx.lineWidth = 1.2;
          ctx.beginPath();
          if (ctx.roundRect) ctx.roundRect(sx - bw / 2, sy - bh / 2, bw, bh, 7.5);
          else ctx.rect(sx - bw / 2, sy - bh / 2, bw, bh);
          ctx.fill();
          ctx.stroke();
          ctx.font = '700 9.5px sans-serif';
          ctx.fillStyle = '#fffaf2';
          ctx.fillText(txt, sx, sy + 0.5);
          boxHits.push([sx - bw / 2, sy - bh / 2, sx + bw / 2, sy + bh / 2]);
          hits.push({ x0: sx - bw / 2 - 2, y0: sy - bh / 2 - 2, x1: sx + bw / 2 + 2, y1: sy + bh / 2 + 2, cellId: c.cell_id });
        });
      }
    }

    // 4. 實體車船（11 具）與動態危機標記（斷橋／佔屋／異變首領）
    if (state.showUnbuilt) {
      var vehBoxes = majorLabelBoxes.slice();
      (m.transit_vehicles || []).forEach(function (v, vi) {
        var vt = (Array.isArray(v.pos) && v.pos.length >= 2)
          ? (window.Island5mEngine.resolveVehicleAnchor
              ? window.Island5mEngine.resolveVehicleAnchor(v.mode, v.node_id, v.pos)
              : window.Island5mEngine.azToTile(v.pos))
          : (v.gx != null && v.gy != null ? subGridTo5mTile(v.gx, v.gy, sub) : null);
        if (!vt) return;
        var baseS = h.w2s(vt[0], vt[1]);
        var s = [baseS[0], baseS[1]];
        var vSlots = [
          [0, 0], [-18, 0], [18, 0], [0, -18], [0, 18], [-20, -18], [20, -18], [-20, 18], [20, 18], [0, -34], [0, 34]
        ];
        for (var vsi = 0; vsi < vSlots.length; vsi++) {
          var candX = s[0] + vSlots[vsi][0], candY = s[1] + vSlots[vsi][1];
          var hit = false;
          for (var bi = 0; bi < vehBoxes.length; bi++) {
            var b = vehBoxes[bi];
            if (candX + 11 > b[0] && candX - 11 < b[2] && candY + 11 > b[1] && candY - 11 < b[3]) {
              hit = true;
              break;
            }
          }
          if (!hit) { s = [candX, candY]; break; }
        }
        if (s[0] < -18 || s[0] > viewW + 18 || s[1] < -18 || s[1] > viewH + 18) return;
        ctx.fillStyle = isNight ? 'rgba(24, 28, 36, 0.94)' : 'rgba(255, 250, 240, 0.95)';
        ctx.strokeStyle = v.mode === 'barge' ? '#2c6f9e' : '#9c421a';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.arc(s[0], s[1], 10, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
        ctx.font = '11px sans-serif';
        ctx.fillStyle = '#24180d';
        ctx.fillText(v.mode === 'barge' ? '⛵' : '🐎', s[0], s[1] + 0.5);
        vehBoxes.push([s[0] - 11, s[1] - 11, s[0] + 11, s[1] + 11]);
        hits.push({ x0: s[0] - 12, y0: s[1] - 12, x1: s[0] + 12, y1: s[1] + 12, nodeId: v.node_id, cellId: v.cell_id });
      });

      var hy = lw.hydrology || {};
      var wd = lw.wilds || {};
      var badgeBoxes = (state._drawnMidBoxes || []).concat(vehBoxes);
      var drawBadge = function (tilePt, label, bg, fg, target) {
        if (!tilePt) return;
        var s = h.w2s(tilePt[0], tilePt[1]);
        if (s[0] < 10 || s[0] > viewW - 10 || s[1] < 10 || s[1] > viewH - 10) return;
        ctx.font = '700 10.5px "Noto Sans TC", sans-serif';
        var bw = ctx.measureText(label).width + 10;
        var bh = 18;
        var slots = [[0, 14], [0, -32], [32, 0], [-32, 0], [0, 34], [0, -52], [44, 18], [-44, 18]];
        var bx = s[0] - bw / 2, by = s[1] + 14;
        for (var si = 0; si < slots.length; si++) {
          var cx0 = s[0] + slots[si][0] - bw / 2;
          var cy0 = s[1] + slots[si][1];
          var cx1 = cx0 + bw, cy1 = cy0 + bh;
          var hit = false;
          for (var bi = 0; bi < badgeBoxes.length; bi++) {
            var bb = badgeBoxes[bi];
            if (cx0 - 2 < bb[2] && cx1 + 2 > bb[0] && cy0 - 2 < bb[3] && cy1 + 2 > bb[1]) {
              hit = true;
              break;
            }
          }
          if (!hit) { bx = cx0; by = cy0; break; }
        }
        bx = Math.max(6, Math.min(viewW - bw - 6, bx));
        by = Math.max(6, Math.min(viewH - bh - 6, by));
        ctx.fillStyle = bg;
        ctx.strokeStyle = fg;
        ctx.lineWidth = 1.1;
        ctx.beginPath();
        if (ctx.roundRect) ctx.roundRect(bx, by, bw, bh, 4);
        else ctx.rect(bx, by, bw, bh);
        ctx.fill();
        ctx.stroke();
        ctx.fillStyle = fg;
        ctx.fillText(label, bx + bw / 2, by + bh / 2 + 0.5);
        badgeBoxes.push([bx, by, bx + bw, by + bh]);
        target.x0 = bx;
        target.y0 = by;
        target.x1 = bx + bw;
        target.y1 = by + bh;
        hits.push(target);
      };
      state._drawnMidBoxes = [];

      (hy.washed_out_bridges || []).forEach(function (b) {
        drawBadge(cellTo5mTile(b.cell_id, sub), '🌊斷橋', 'rgba(227,242,253,0.92)', '#1565c0', { cellId: b.cell_id });
      });
      (wd.squatters || []).forEach(function (sq) {
        drawBadge(nodeTo5mTile(sq.node_id, sub) || cellTo5mTile(sq.cell_id, sub), '⚠️佔屋', 'rgba(249,230,226,0.94)', '#8a251b', { nodeId: sq.node_id, cellId: sq.cell_id });
      });
      (wd.mutated_bosses || []).forEach(function (mb) {
        drawBadge(
          nodeTo5mTile(mb.node_id, sub) || nodeTo5mTile('oi:cell4529:0', sub) || cellTo5mTile(mb.cell_id, sub),
          '🔮異變', 'rgba(243,229,245,0.94)', '#6a1b9a', { nodeId: mb.node_id, cellId: mb.cell_id }
        );
      });
    }

    state.overlayHits = hits;
  }

  function pointInPolygon(px, py, poly) {
    if (!poly || poly.length < 3) return false;
    var inside = false;
    for (var i = 0, j = poly.length - 1; i < poly.length; j = i++) {
      var xi = poly[i][0], yi = poly[i][1];
      var xj = poly[j][0], yj = poly[j][1];
      if (((yi > py) !== (yj > py)) && (px < ((xj - xi) * (py - yi)) / ((yj - yi) || 1e-12) + xi)) {
        inside = !inside;
      }
    }
    return inside;
  }

  function handleAtlas5mClick(wxTile, wyTile, sx, sy, tilePx) {
    // 1. 優先命中上層實況徽記／車船／節點圓點
    for (var i = state.overlayHits.length - 1; i >= 0; i--) {
      var h = state.overlayHits[i];
      if (sx >= h.x0 && sx <= h.x1 && sy >= h.y0 && sy <= h.y1) {
        state.selectedActorId = '';
        if (h.nodeId) loadNodeInspector(h.nodeId, '');
        else if (h.cellId) loadNodeInspector('cell:' + h.cellId, '');
        return;
      }
    }

    var sub = state.snap && state.snap.map && state.snap.map.substrate;
    if (!sub || !window.Island5mEngine) return;

    // 2. 中近景時吸附最近空間節點錨點
    if (tilePx >= 3.0 && sub.node_anchors) {
      var bestNid = '';
      var bestD = Math.max(1.8, 22 / tilePx);
      Object.keys(sub.node_anchors).forEach(function (nid) {
        if (nid.indexOf('oi:dng_') === 0) return;
        var nt = nodeTo5mTile(nid, sub);
        if (!nt) return;
        var d = Math.hypot(nt[0] - wxTile, nt[1] - wyTile);
        if (d < bestD) {
          bestD = d;
          bestNid = nid;
        }
      });
      if (bestNid) {
        state.selectedActorId = '';
        loadNodeInspector(bestNid, '');
        return;
      }
    }

    // 3. 檢查是否點中五大城鎮（鳥瞰視角）
    var world = window.Island5mEngine.getWorld && window.Island5mEngine.getWorld();
    if (tilePx < 10 && world && Array.isArray(world.towns)) {
      var hitDistTiles = Math.max(120, 26 / Math.max(0.01, tilePx));
      for (var ti = 0; ti < world.towns.length; ti++) {
        var tw = world.towns[ti];
        if (tw.major && Math.hypot(tw.tile[0] - wxTile, tw.tile[1] - wyTile) <= hitDistTiles) {
          state.selectedActorId = '';
          loadNodeInspector('town:' + tw.slug, '');
          return;
        }
      }
    }

    // 4. 反推所屬 Voronoi 地塊
    var az = window.Island5mEngine.tileToAz(wxTile, wyTile);
    var cells = (state.snap.map && state.snap.map.cells) || [];
    for (var ci = 0; ci < cells.length; ci++) {
      if (pointInPolygon(az[0], az[1], cells[ci].polygon)) {
        state.selectedActorId = '';
        state.selectedCellId = cells[ci].cell_id;
        loadNodeInspector('cell:' + cells[ci].cell_id, '');
        return;
      }
    }
  }

  function ensureAtlas5mMounted() {
    if (atlas5m || !window.Island5mEngine) return atlas5m;
    var host = byId('wa5mHost');
    if (!host) return null;
    atlas5m = window.Island5mEngine.mount(host, {
      atlasMode: true,
      startOverview: true,
      hideBuiltInControls: true,
      onRenderOverlay: drawAtlas5mOverlays,
      onMapClick: handleAtlas5mClick
    });
    return atlas5m;
  }

  function resetCameraForScale(scaleKey) {
    var sub = state.snap && state.snap.map && state.snap.map.substrate;
    if (isDungeonScale(scaleKey)) {
      if (scaleKey.indexOf('dngroom:') === 0) {
        state.defaultSvgCam = { cx: 450, cy: 450, w: 920, h: 920 };
      } else {
        state.defaultSvgCam = { cx: 450, cy: 450, w: 940, h: 940 };
      }
      state.svgCam = {
        cx: state.defaultSvgCam.cx,
        cy: state.defaultSvgCam.cy,
        w: state.defaultSvgCam.w,
        h: state.defaultSvgCam.h
      };
      return;
    }

    var eng = ensureAtlas5mMounted();
    if (!eng) return;

    if (scaleKey === 'island') {
      window.Island5mEngine.ensureLoaded().then(function () {
        eng.setOverview(true);
      });
    } else if (scaleKey.indexOf('town:') === 0) {
      var slug = scaleKey.slice(5);
      window.Island5mEngine.ensureLoaded().then(function () {
        var tPt = townTileFromEngine(slug) ||
          nodeTo5mTile('oi:' + slug + ':plaza', sub) ||
          nodeTo5mTile('oi:' + slug + ':yard', sub);
        if (tPt) eng.setCamera(tPt[0], tPt[1], slug === 'white_gull_harbor' ? 42 : 48);
      });
    } else if (scaleKey.indexOf('cell:') === 0 && sub) {
      var cid = scaleKey.slice(5);
      window.Island5mEngine.ensureLoaded().then(function () {
        var cpt = cellTo5mTile(cid, sub);
        if (cpt) eng.setCamera(cpt[0], cpt[1], 46);
      });
    } else if (scaleKey.indexOf('band:') === 0 && sub) {
      var bcid = scaleKey.slice(5);
      var bnid = 'oi:cell' + bcid + ':camp';
      window.Island5mEngine.ensureLoaded().then(function () {
        var bpt = nodeTo5mTile(bnid, sub) || cellTo5mTile(bcid, sub);
        if (bpt) eng.setCamera(bpt[0], bpt[1], 52);
      });
    }
  }

  function switchScale(scaleKey, keepCamera) {
    state.scale = scaleKey;
    Array.prototype.forEach.call(document.querySelectorAll('#scaleBar button'), function (btn) {
      btn.classList.toggle('active', btn.getAttribute('data-scale') === scaleKey);
    });
    var cellSel = byId('waCellMapSelect');
    if (cellSel) {
      var selVal = '';
      if (scaleKey.indexOf('cell:') === 0 || scaleKey.indexOf('band:') === 0) selVal = scaleKey;
      else if (scaleKey.indexOf('town:burg_') === 0) selVal = 'cell:' + scaleKey.slice(10);
      cellSel.value = selVal;
      cellSel.classList.toggle('active', !!selVal);
    }
    if (!keepCamera) resetCameraForScale(scaleKey);
    renderMapStage();
  }

  function buildDungeonSvg() {
    var rooms = (state.snap.map && state.snap.map.dungeon_rooms) || [];
    var tiledRooms = rooms.filter(function (r) { return r && r.tile && r.tile.url && r.tile.box; });
    var vb = (state.svgCam.cx - state.svgCam.w / 2).toFixed(1) + ' ' +
             (state.svgCam.cy - state.svgCam.h / 2).toFixed(1) + ' ' +
             state.svgCam.w.toFixed(1) + ' ' + state.svgCam.h.toFixed(1);
    var parts = [
      '<svg viewBox="' + vb + '" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="試煉坑地底石窟手繪全開輿圖">',
      '<rect x="-800" y="-800" width="2600" height="2600" fill="#11100e" />'
    ];
    if (tiledRooms.length) {
      tiledRooms.forEach(function (r) {
        var b = r.tile.box;
        parts.push('<image href="' + esc(r.tile.url) + '" x="' + b[0] + '" y="' + b[1] + '" width="' + b[2] + '" height="' + b[3] + '" pointer-events="none" />');
      });
      tiledRooms.forEach(function (r) {
        var isSel = state.selectedNodeId === r.id;
        var anc = r.tile.anchor || [450, 450];
        var lp = r.tile.label_pos || anc;
        var shortName = (r.name || '').split('・').pop() || r.name;
        var occ = r.occupant_count || 0;
        var txt = shortName + (state.showOcc && occ > 0 ? (' · ' + occ + '人') : '');
        var fs = 14.0;
        var pw = Math.max(82, txt.length * 14.2 + 20);
        var ph = 26;
        var bg = isSel ? 'rgba(139, 58, 30, 0.94)' : 'rgba(18, 14, 10, 0.88)';
        var br = isSel ? '#ffd27d' : 'rgba(217, 164, 67, 0.52)';
        var fg = isSel ? '#fffaf0' : '#f5ebd8';
        parts.push(
          '<g data-node-id="' + esc(r.id) + '" style="cursor:pointer;">' +
          '<title>' + esc(r.name) + '｜在場 ' + occ + ' 人</title>' +
          '<circle cx="' + anc[0] + '" cy="' + anc[1] + '" r="68" fill="rgba(0,0,0,0.001)" />' +
          (isSel ? '<circle cx="' + anc[0] + '" cy="' + anc[1] + '" r="18" fill="rgba(201,56,36,0.22)" stroke="#f0b643" stroke-width="2.2" /><circle cx="' + anc[0] + '" cy="' + anc[1] + '" r="7.5" fill="#c93824" stroke="#fdf8ee" stroke-width="2.2" />' : '') +
          (state.showOcc && occ > 0 ? '<circle cx="' + (anc[0] + 34) + '" cy="' + (anc[1] - 28) + '" r="13" fill="#8b3a1e" stroke="#ffd27d" stroke-width="1.8" /><text x="' + (anc[0] + 34) + '" y="' + (anc[1] - 23.5) + '" text-anchor="middle" font-size="12" font-family="sans-serif" font-weight="700" fill="#fffaf0">' + occ + '</text>' : '') +
          '<g transform="translate(' + lp[0] + ',' + lp[1] + ')">' +
          '<rect x="' + (-pw / 2).toFixed(1) + '" y="' + (-ph / 2).toFixed(1) + '" width="' + pw.toFixed(1) + '" height="' + ph + '" rx="6.5" fill="' + bg + '" stroke="' + br + '" stroke-width="' + (isSel ? '2.4' : '1.4') + '" />' +
          '<text x="0" y="' + (fs * 0.36).toFixed(1) + '" text-anchor="middle" font-size="' + fs + '" font-weight="700" fill="' + fg + '">' + esc(txt) + '</text>' +
          '</g></g>'
        );
      });
    }
    parts.push('</svg>');
    return parts.join('');
  }

  function buildDngRoomSvg(rInfo) {
    var roomUrl = rInfo && rInfo.tile && rInfo.tile.room_url;
    if (!roomUrl) return '<div class="wa-empty-hint">尚未配置該石室細部圖</div>';
    var vb = (state.svgCam.cx - state.svgCam.w / 2).toFixed(1) + ' ' +
             (state.svgCam.cy - state.svgCam.h / 2).toFixed(1) + ' ' +
             state.svgCam.w.toFixed(1) + ' ' + state.svgCam.h.toFixed(1);
    return '<svg viewBox="' + vb + '" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="' + esc(rInfo.name) + '">' +
      '<rect x="-600" y="-600" width="2100" height="2100" fill="#12100e" />' +
      '<image href="' + esc(roomUrl) + '" x="0" y="0" width="900" height="900" preserveAspectRatio="xMidYMid slice" />' +
      '</svg>';
  }

  function renderMapStage() {
    if (!state.snap || !state.snap.map) return;
    var host5m = byId('wa5mHost');
    var svgHost = byId('svgHost');
    var leg = byId('mapLegend');

    if (isDungeonScale(state.scale)) {
      state.lastLegendClose = null;
      if (host5m) host5m.classList.add('hidden');
      if (svgHost) svgHost.classList.remove('hidden');
      if (state.scale.indexOf('dngroom:') === 0) {
        var rInfo = dngRoomForId(state.scale.slice(8));
        svgHost.innerHTML = buildDngRoomSvg(rInfo);
        leg.innerHTML = '<span>🕯️ 試煉坑單室細部圖：' + esc((rInfo && rInfo.name) || '') + '</span>';
      } else {
        svgHost.innerHTML = buildDungeonSvg();
        leg.innerHTML = '<span>⛏ 地底試煉坑全 6 室無迷霧展開（點選石室查看首殺、動態佔巢與異變首領）</span>';
      }
      return;
    }

    if (svgHost) svgHost.classList.add('hidden');
    if (host5m) host5m.classList.remove('hidden');
    var eng = ensureAtlas5mMounted();
    if (eng) eng.resize();
  }

  function renderHeader() { window.WorldAtlasPanels.renderHeader(state); }
  function renderResidentsTab() { window.WorldAtlasPanels.renderResidentsTab(state); }
  function renderPulseTab() { window.WorldAtlasPanels.renderPulseTab(state); }
  function renderAuditTab() { window.WorldAtlasPanels.renderAuditTab(state); }
  function renderInspector() { window.WorldAtlasPanels.renderInspector(state, townSlugForCell); }

  function focusOnActor(actorId) {
    if (!state.snap) return;
    var found = null;
    (state.snap.residents || []).forEach(function (r) {
      if (r.actor_id === actorId) found = r;
    });
    if (!found) return;
    state.selectedActorId = actorId;
    state.selectedCellId = found.cell_id;
    state.selectedNodeId = found.current_node_id;

    if (found.current_node_id.indexOf('oi:dng_') === 0) {
      switchScale('dungeon', false);
    } else {
      var sub = state.snap.map && state.snap.map.substrate;
      var tSlug = townSlugForCell(found.cell_id);
      switchScale(tSlug ? ('town:' + tSlug) : 'island', true);
      var eng = ensureAtlas5mMounted();
      if (eng) {
        window.Island5mEngine.ensureLoaded().then(function () {
          var pt = nodeTo5mTile(found.current_node_id, sub) || cellTo5mTile(found.cell_id, sub);
          if (pt) eng.setCamera(pt[0], pt[1], 80);
        });
      }
    }
    renderResidentsTab();
    loadNodeInspector(found.current_node_id, actorId);
  }

  function loadNodeInspector(queryId, highlightActorId) {
    apiFetch('/api/world_atlas/node?id=' + encodeURIComponent(queryId)).then(function (d) {
      if (!d || !d.ok) return;
      state.nodeDetail = d;
      state.selectedNodeId = d.node_id;
      state.selectedCellId = d.cell_id;
      if (highlightActorId) state.selectedActorId = highlightActorId;
      renderMapStage();
      renderInspector();
      var mBar = byId('mobilePickBar');
      if (mBar) {
        mBar.classList.remove('hidden');
        mBar.innerHTML =
          '<span>已選：<b>' + esc(d.name) + '</b>（在場 ' + (d.occupants || []).length + ' 人）</span>' +
          '<button type="button" id="btnOpenMobInsp">查看詳情 →</button>';
        var ob = byId('btnOpenMobInsp');
        if (ob) ob.onclick = function () { setMobilePane('right'); };
      }
    });
  }

  function populateCellMapSelect() {
    var sel = byId('waCellMapSelect');
    if (!sel || sel.dataset.filled === '1' || !state.snap || !state.snap.map) return;
    var cells = (state.snap.map.cells || []).slice().sort(function (a, b) { return a.cell_id - b.cell_id; });
    var burgs = cells.filter(function (c) { return c.kind === 'rural_settlement'; });
    var ruins = cells.filter(function (c) { return c.kind === 'plague_ruin'; });
    var bands = ((state.snap.autonomy_pulse && state.snap.autonomy_pulse.live_world && state.snap.autonomy_pulse.live_world.wilds && state.snap.autonomy_pulse.live_world.wilds.bands) || []).slice();
    function grpHtml(label, arr, prefix) {
      if (!arr.length) return '';
      return '<optgroup label="' + esc(label) + '">' + arr.map(function (c) {
        var cid = c.cell_id;
        var title = c.title || c.band_name_zh || ('#' + cid);
        return '<option value="' + prefix + cid + '">#' + cid + ' ' + esc(title) + '</option>';
      }).join('') + '</optgroup>';
    }
    sel.innerHTML =
      '<option value="">🏘️ 鄉野聚落／封村／營寨快選…</option>' +
      grpHtml('🏘️ 鄉野聚落（' + burgs.length + ' 處）', burgs, 'cell:') +
      grpHtml('⛩️ 南岸封村遺址（' + ruins.length + ' 處）', ruins, 'cell:') +
      grpHtml('⛺ 灰耳部族營寨（' + bands.length + ' 處）', bands, 'band:') +
      '<optgroup label="🌲 試煉坑"><option value="cell:4529">#4529 黑煤鎮塌陷坑舊址</option></optgroup>';
    sel.dataset.filled = '1';
  }

  function refreshSnapshot(isInitial) {
    return apiFetch('/api/world_atlas/snapshot').then(function (snap) {
      if (!snap || !snap.ok) return;
      state.snap = snap;
      populateCellMapSelect();
      if (isInitial) {
        ensureAtlas5mMounted();
        resetCameraForScale(state.scale);
      }
      // Feed ONLY real outdoor living residents to the 5m engine (uses authoritative current_indoor flag + real nodeTo5mTile coords — ZERO fake crowds & ZERO wilderness ghosts falling back to White Gull Harbor!)
      if (window.Island5mEngine && window.Island5mEngine.setTownOutdoorNpcs && Array.isArray(snap.residents)) {
        var residentsFor5m = snap.residents;
        var subFor5m = (snap && snap.map && snap.map.substrate) || snap.substrate;
        window.Island5mEngine.ensureLoaded().then(function () {
          var outdoorList = [];
          residentsFor5m.forEach(function (r) {
            var nid = r && r.current_node_id;
            if (!nid || r.current_indoor) return;
            var tilePt = nodeTo5mTile(nid, subFor5m);
            if (!tilePt) return;
            outdoorList.push({
              id: r.actor_id,
              actor_id: r.actor_id,
              name: r.display_name || r.name || r.role || '旅',
              race: r.race || '',
              role: r.role || '',
              node_id: nid,
              home_node: r.home_node || '',
              work_node: r.work_node || '',
              next_node: r.next_node || '',
              tx: tilePt[0],
              ty: tilePt[1],
            });
          });
          window.Island5mEngine.setTownOutdoorNpcs(outdoorList);
        });
      }
      renderHeader();
      renderResidentsTab();
      renderPulseTab();
      renderAuditTab();
      renderMapStage();

      if (isInitial) {
        var rawHash = '';
        try { rawHash = decodeURIComponent(location.hash.replace(/^#/, '')); } catch (_) { rawHash = ''; }
        if (rawHash && rawHash.indexOf('res:') === 0) {
          focusOnActor(rawHash);
          return;
        }
        if (rawHash && (rawHash.indexOf('oi:') === 0 || rawHash.indexOf('cell:') === 0)) {
          loadNodeInspector(rawHash, '');
          return;
        }
        loadNodeInspector(state.selectedNodeId, '');
      } else if (state.selectedNodeId) {
        loadNodeInspector(state.selectedNodeId, state.selectedActorId);
      }
    });
  }

  function bindEvents() {
    byId('chkUnbuilt').onchange = function (e) { state.showUnbuilt = e.target.checked; renderMapStage(); };
    byId('chkOcc').onchange = function (e) { state.showOcc = e.target.checked; renderMapStage(); };
    byId('chkAutoPoll').onchange = function (e) { state.autoPoll = e.target.checked; };
    byId('btnRefresh').onclick = function () { refreshSnapshot(false); };
    byId('btnTheme').onclick = function () {
      document.body.classList.toggle('night');
      renderMapStage();
    };

    Array.prototype.forEach.call(document.querySelectorAll('#waMobileTabs button'), function (btn) {
      btn.onclick = function () { setMobilePane(btn.getAttribute('data-mpane')); };
    });

    Array.prototype.forEach.call(document.querySelectorAll('#leftTabs button'), function (btn) {
      btn.onclick = function () {
        var tab = btn.getAttribute('data-ltab');
        state.leftTab = tab;
        Array.prototype.forEach.call(document.querySelectorAll('#leftTabs button'), function (b) {
          b.classList.toggle('active', b === btn);
        });
        byId('ltabResidents').classList.toggle('hidden', tab !== 'residents');
        byId('ltabPulse').classList.toggle('hidden', tab !== 'pulse');
        byId('ltabAudit').classList.toggle('hidden', tab !== 'audit');
      };
    });

    byId('resSearch').oninput = function (e) { state.resQuery = e.target.value; renderResidentsTab(); };
    Array.prototype.forEach.call(document.querySelectorAll('#resTownPills button'), function (btn) {
      btn.onclick = function () {
        state.resTown = btn.getAttribute('data-town');
        Array.prototype.forEach.call(document.querySelectorAll('#resTownPills button'), function (b) {
          b.classList.toggle('active', b === btn);
        });
        renderResidentsTab();
      };
    });
    Array.prototype.forEach.call(document.querySelectorAll('#resActPills button'), function (btn) {
      btn.onclick = function () {
        state.resAct = btn.getAttribute('data-act');
        Array.prototype.forEach.call(document.querySelectorAll('#resActPills button'), function (b) {
          b.classList.toggle('active', b === btn);
        });
        renderResidentsTab();
      };
    });

    Array.prototype.forEach.call(document.querySelectorAll('#scaleBar button'), function (btn) {
      btn.onclick = function () {
        var sc = btn.getAttribute('data-scale');
        switchScale(sc, false);
        if (sc === 'dungeon') loadNodeInspector('oi:dng_pit:entry', '');
        else if (sc.indexOf('dngroom:') === 0) loadNodeInspector(sc.slice(8), '');
        else if (sc.indexOf('town:') === 0) loadNodeInspector('town:' + sc.slice(5), '');
      };
    });
    var cellSelEl = byId('waCellMapSelect');
    if (cellSelEl) {
      cellSelEl.onchange = function () {
        var v = cellSelEl.value;
        if (!v) return;
        switchScale(v, false);
        if (v.indexOf('cell:') === 0) loadNodeInspector(v, '');
        else if (v.indexOf('band:') === 0) loadNodeInspector('oi:cell' + v.slice(5) + ':camp', '');
      };
    }

    function zoomBy(factor) {
      if (isDungeonScale(state.scale)) {
        state.svgCam.w = Math.max(state.defaultSvgCam.w * 0.16, Math.min(state.defaultSvgCam.w * 1.9, state.svgCam.w / factor));
        state.svgCam.h = Math.max(state.defaultSvgCam.h * 0.16, Math.min(state.defaultSvgCam.h * 1.9, state.svgCam.h / factor));
        renderMapStage();
      } else if (atlas5m) {
        atlas5m.zoomBy(factor);
      }
    }
    byId('btnZoomIn').onclick = function () { zoomBy(1.55); };
    byId('btnZoomOut').onclick = function () { zoomBy(1 / 1.55); };
    byId('btnZoomReset').onclick = function () {
      resetCameraForScale(state.scale);
      renderMapStage();
    };

    // 僅地底試煉坑 SVG 模式由外層處理拖曳與滾輪（戶外 5m 地圖由共用 Island5mEngine 自主處理拖曳與雙指縮放）
    var svgHost = byId('svgHost');
    svgHost.addEventListener('pointerdown', function (e) {
      if (!isDungeonScale(state.scale)) return;
      state.drag.active = true;
      state.drag.moved = false;
      state.drag.sx = e.clientX;
      state.drag.sy = e.clientY;
      state.drag.scx = state.svgCam.cx;
      state.drag.scy = state.svgCam.cy;
      byId('mapViewport').classList.add('dragging');
    });
    window.addEventListener('pointermove', function (e) {
      if (!state.drag.active || !isDungeonScale(state.scale)) return;
      var dx = e.clientX - state.drag.sx;
      var dy = e.clientY - state.drag.sy;
      if (Math.abs(dx) > 4 || Math.abs(dy) > 4) state.drag.moved = true;
      var rect = byId('mapViewport').getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        var su = Math.max(state.svgCam.w / rect.width, state.svgCam.h / rect.height);
        state.svgCam.cx = state.drag.scx - dx * su;
        state.svgCam.cy = state.drag.scy - dy * su;
      }
      renderMapStage();
    });
    window.addEventListener('pointerup', function () {
      if (!state.drag.active) return;
      state.drag.active = false;
      byId('mapViewport').classList.remove('dragging');
    });
    svgHost.addEventListener('wheel', function (e) {
      if (!isDungeonScale(state.scale)) return;
      e.preventDefault();
      zoomBy(e.deltaY > 0 ? (1 / 1.18) : 1.18);
    }, { passive: false });

    svgHost.addEventListener('click', function (e) {
      if (state.drag.moved) return;
      var nodeEl = e.target.closest('[data-node-id]');
      if (nodeEl) {
        state.selectedActorId = '';
        loadNodeInspector(nodeEl.getAttribute('data-node-id'), '');
      }
    });

    document.body.addEventListener('click', function (e) {
      var pickRes = e.target.closest('[data-pick-actor]');
      if (pickRes) {
        focusOnActor(pickRes.getAttribute('data-pick-actor'));
        if (window.innerWidth <= 1040) setMobilePane('right');
        return;
      }
      var jumpAct = e.target.closest('[data-jump-actor]');
      if (jumpAct) {
        focusOnActor(jumpAct.getAttribute('data-jump-actor'));
        if (window.innerWidth <= 1040) setMobilePane('right');
        return;
      }
      var focusCell = e.target.closest('[data-focus-cell]');
      if (focusCell) {
        var fcid = Number(focusCell.getAttribute('data-focus-cell'));
        switchScale('cell:' + fcid, false);
        loadNodeInspector('cell:' + fcid, '');
        if (window.innerWidth <= 1040) setMobilePane('map');
        return;
      }
      var occEl = e.target.closest('[data-select-occ]');
      if (occEl) {
        state.selectedActorId = occEl.getAttribute('data-select-occ');
        renderInspector();
        return;
      }
      var townJumpBtn = e.target.closest('button[data-town-jump]');
      if (townJumpBtn) {
        var slug2 = townJumpBtn.getAttribute('data-town-jump');
        switchScale('town:' + slug2, false);
        loadNodeInspector('town:' + slug2, '');
        if (window.innerWidth <= 1040) setMobilePane('map');
        return;
      }
      var dngRoomBtn = e.target.closest('button[data-dngroom-jump]');
      if (dngRoomBtn) {
        var dnid = dngRoomBtn.getAttribute('data-dngroom-jump');
        switchScale(dnid === 'overview' ? 'dungeon' : ('dngroom:' + dnid), false);
        if (dnid !== 'overview') loadNodeInspector(dnid, '');
        if (window.innerWidth <= 1040) setMobilePane('map');
        return;
      }
      var jumpNodeBtn = e.target.closest('#inspectorBody [data-node-id], #pulseBody [data-node-id]');
      if (jumpNodeBtn) {
        var nid2 = jumpNodeBtn.getAttribute('data-node-id');
        var sub = state.snap && state.snap.map && state.snap.map.substrate;
        if (nid2.indexOf('oi:dng_') === 0) {
          switchScale('dungeon', false);
        } else {
          if (isDungeonScale(state.scale)) switchScale('island', true);
          var eng = ensureAtlas5mMounted();
          if (eng) {
            window.Island5mEngine.ensureLoaded().then(function () {
              var pt = nodeTo5mTile(nid2, sub);
              if (pt) eng.setCamera(pt[0], pt[1], 80);
            });
          }
        }
        loadNodeInspector(nid2, '');
        if (window.innerWidth <= 1040) setMobilePane('map');
      }
    });

    if (typeof ResizeObserver === 'function') {
      new ResizeObserver(function () {
        if (atlas5m && !isDungeonScale(state.scale)) atlas5m.resize();
        renderMapStage();
      }).observe(byId('mapViewport'));
    }
  }

  bindEvents();
  window.addEventListener('hashchange', function () {
    var h = '';
    try { h = decodeURIComponent(location.hash.replace(/^#/, '')); } catch (_) { h = ''; }
    if (h.indexOf('res:') === 0) focusOnActor(h);
    else if (h.indexOf('oi:') === 0 || h.indexOf('cell:') === 0) loadNodeInspector(h, '');
  });
  refreshSnapshot(true);
  setInterval(function () {
    if (state.autoPoll && document.visibilityState !== 'hidden') {
      refreshSnapshot(false);
    }
  }, 5000);
})();
