/* 《奇點世界・銀鷗外島》三區鎖定前端控制器與三尺度彩色輿圖渲染器 */
(function () {
  'use strict';

  var appState = {
    authed: false,
    authMode: 'login',
    authInFlight: false,
    bootChecked: false,
    playerId: '',
    view: null,
    mapData: null,
    themeOverride: null, // null = follow server clock, 'day' | 'night'
    selectedRace: '人類',
    selectedOrigin: 'smith_apprentice',
    activeSheet: null, // 'here' | 'talk' | 'object' | 'world_prop' | 'self' | 'bag' | 'recap' | 'scroll' | null
    hereTab: 'people', // 'people' | 'objects' | 'doors'
    subtitleExpanded: false,
    priorityOverride: null, // 'skirmish' | 'transit' | 'waiting_transit' | 'overland_walk' | null
    nodeArrivedAt: 0,
    happeningArchive: [], // [{ key, speaker, text, nodeName }]
    spaceMode: 'outdoor_5m', // 'outdoor_5m' | 'indoor'
    talkNpc: null,
    talkHistory: {}, // npcId -> [{ kind: 'npc'|'me'|'overheard', text }]
    mapOpen: false,
    mapScaleMode: 'local', // 'local' | 'island'
    asideMode: 'local', // 'local' | 'island'
    mobileMapCollapsed: false,
    moveInFlight: false,
    lastCellId: null,
    lastNodeId: null,
    crowdExpanded: false,
    bootEpoch: 0,
    persistSeq: 0,
    serverOffsetSec: 0,
    pulseInFlight: false,
    lastAppliedSlot: -1,
    lastAppliedIsDark: null,
    lastAppliedExposure: '',
    cam: { cx: 634, cy: 413, pxPerTile: 13.0, followPlayer: true, dragging: false, lastX: 0, lastY: 0, downX: 0, downY: 0, hitTargets: [] },
    asideHitTargets: [],
    dngCam: { cx: null, cy: null, zoom: 1.0 },
    walkAnim: {
      active: false,
      inFlight: false,
      planInFlight: false,
      walkSeq: 0,
      displayPos: null,
      fullPath: [],
      segIdx: 0,
      srvIndex: 0,
      srvDone: true,
      pendingIndoor: null,
      lastFrameTs: 0,
      lastSyncTs: 0,
      rafId: 0
    },
    terrainDigest: '',
    terrainRefreshInFlight: false,
    lastUserActivityAt: Date.now(),
    hiddenSince: null
  };

  var SESSION_IDLE_MS = 30 * 60 * 1000;
  var REGISTRATION_OPEN = false;
  var mapEnginesPromise = null;

  function ensureMapEnginesLoaded() {
    if (window.Island5mEngine && window.IslandIndoorEngine) {
      return Promise.resolve(true);
    }
    if (mapEnginesPromise) return mapEnginesPromise;
    var ver = window.__OI_ASSET_VER || '20261202r101';
    var files = [
      'town-basemaps.js?v=' + ver,
      'static-node-map.js?v=' + ver,
      'vendor/pixi.min.js?v=' + ver,
      'island-5m-webgl.js?v=' + ver,
      'island-5m-engine.js?v=' + ver,
      'island-indoor-engine.js?v=' + ver
    ];
    mapEnginesPromise = new Promise(function (resolve) {
      var remaining = files.length;
      function doneOne() {
        remaining -= 1;
        if (remaining <= 0) resolve(true);
      }
      files.forEach(function (src) {
        var s = document.createElement('script');
        s.src = src;
        s.async = false; // 並行下載、嚴格按宣告順序執行
        s.onload = doneOne;
        s.onerror = doneOne;
        document.body.appendChild(s);
      });
    });
    return mapEnginesPromise;
  }

  function byId(id) {
    return document.getElementById(id);
  }

  function setTextIfChanged(el, txt) {
    if (el && el.textContent !== txt) el.textContent = txt;
  }

  function setHtmlIfChanged(el, html) {
    if (el && el.innerHTML !== html) el.innerHTML = html;
  }

  function pad2(n) {
    return n < 10 ? ('0' + n) : String(n);
  }

  var BELL_12_NAMES = [
    '子夜沉鐘', '殘夜二鐘', '破曉初鐘', '晨鐘二響', '晨鐘三響', '日高四響',
    '正午鐘響', '午後初鐘', '申時二鐘', '黃昏鐘響', '暮色二鐘', '入夜初鐘'
  ];

  var TIDE_48_SHORT_NAMES = [
    '夜央', '深宵', '寒更', '沉夜', '更深', '蒼暝', '夜闌', '曉星', '殘夜', '將曉', '拂曉', '破曉',
    '晨微', '朝露', '晨光', '朝日', '早潮', '朝晴', '晝前', '晴嵐', '隅中', '向午', '日高', '照融',
    '正晝', '日盛', '日中', '日斜', '午後', '日昳', '晚晴', '斜陽', '落照', '夕照', '夕景', '黃昏',
    '日暮', '暮色', '夕霧', '薄暮', '初夜', '夜幕', '星垂', '沉冥', '夜靜', '寒夜', '夜半', '深更'
  ];

  var SKY_TIDE_48_PALETTE = [
    { top: [13, 17, 26],    mid: [18, 24, 34],    bot: [25, 33, 45] },
    { top: [14, 18, 27],    mid: [19, 25, 35],    bot: [26, 34, 46] },
    { top: [14, 19, 28],    mid: [20, 26, 36],    bot: [27, 35, 47] },
    { top: [15, 20, 30],    mid: [21, 28, 38],    bot: [28, 36, 49] },
    { top: [16, 21, 32],    mid: [22, 29, 40],    bot: [30, 38, 51] },
    { top: [17, 23, 35],    mid: [24, 31, 43],    bot: [32, 41, 54] },
    { top: [19, 25, 38],    mid: [26, 34, 47],    bot: [35, 44, 58] },
    { top: [22, 29, 43],    mid: [30, 38, 52],    bot: [40, 50, 64] },
    { top: [26, 34, 50],    mid: [35, 44, 60],    bot: [47, 57, 72] },
    { top: [32, 42, 60],    mid: [43, 53, 70],    bot: [58, 68, 84] },
    { top: [40, 52, 72],    mid: [54, 66, 84],    bot: [76, 84, 98] },
    { top: [192, 208, 218], mid: [210, 220, 224], bot: [228, 224, 214] },
    { top: [202, 216, 224], mid: [218, 228, 232], bot: [234, 236, 232] },
    { top: [210, 222, 228], mid: [224, 232, 235], bot: [238, 241, 239] },
    { top: [216, 226, 228], mid: [229, 236, 236], bot: [241, 243, 240] },
    { top: [220, 228, 225], mid: [232, 237, 233], bot: [243, 244, 238] },
    { top: [224, 229, 222], mid: [235, 238, 230], bot: [245, 244, 236] },
    { top: [227, 230, 219], mid: [237, 238, 228], bot: [246, 244, 235] },
    { top: [229, 229, 216], mid: [239, 238, 226], bot: [247, 245, 235] },
    { top: [231, 228, 213], mid: [240, 237, 224], bot: [248, 245, 235] },
    { top: [232, 227, 210], mid: [241, 237, 223], bot: [248, 245, 235] },
    { top: [233, 226, 207], mid: [242, 236, 222], bot: [249, 245, 236] },
    { top: [234, 225, 204], mid: [243, 236, 221], bot: [249, 246, 236] },
    { top: [235, 224, 202], mid: [244, 236, 220], bot: [250, 246, 236] },
    { top: [235, 224, 200], mid: [244, 235, 218], bot: [250, 245, 235] },
    { top: [235, 223, 198], mid: [244, 234, 216], bot: [250, 244, 233] },
    { top: [234, 221, 196], mid: [243, 233, 214], bot: [249, 243, 231] },
    { top: [233, 219, 193], mid: [242, 231, 212], bot: [249, 242, 229] },
    { top: [232, 217, 190], mid: [241, 229, 209], bot: [248, 240, 226] },
    { top: [231, 214, 187], mid: [240, 227, 206], bot: [247, 238, 223] },
    { top: [230, 211, 183], mid: [239, 225, 203], bot: [247, 237, 220] },
    { top: [229, 208, 180], mid: [238, 222, 199], bot: [246, 235, 217] },
    { top: [227, 203, 174], mid: [236, 218, 194], bot: [245, 232, 212] },
    { top: [224, 196, 166], mid: [234, 212, 186], bot: [243, 227, 205] },
    { top: [220, 188, 157], mid: [231, 204, 177], bot: [241, 221, 197] },
    { top: [215, 179, 148], mid: [227, 196, 167], bot: [238, 214, 188] },
    { top: [206, 168, 140], mid: [220, 186, 158], bot: [233, 204, 178] },
    { top: [194, 156, 134], mid: [210, 174, 148], bot: [225, 192, 166] },
    { top: [52, 54, 76],    mid: [66, 66, 86],    bot: [88, 76, 90] },
    { top: [42, 48, 68],    mid: [54, 58, 78],    bot: [72, 70, 84] },
    { top: [34, 42, 60],    mid: [45, 52, 69],    bot: [60, 63, 76] },
    { top: [28, 36, 52],    mid: [38, 45, 61],    bot: [51, 56, 70] },
    { top: [23, 30, 45],    mid: [32, 39, 53],    bot: [44, 50, 63] },
    { top: [20, 26, 39],    mid: [27, 34, 47],    bot: [38, 45, 57] },
    { top: [17, 23, 34],    mid: [24, 30, 42],    bot: [33, 40, 52] },
    { top: [15, 20, 31],    mid: [21, 27, 38],    bot: [29, 37, 49] },
    { top: [14, 18, 28],    mid: [19, 25, 35],    bot: [27, 35, 46] },
    { top: [13, 17, 26],    mid: [18, 24, 34],    bot: [25, 33, 45] }
  ];

  function lerpRgb(c0, c1, t) {
    return [
      Math.round(c0[0] + (c1[0] - c0[0]) * t),
      Math.round(c0[1] + (c1[1] - c0[1]) * t),
      Math.round(c0[2] + (c1[2] - c0[2]) * t)
    ];
  }

  function rgbStr(c) {
    return 'rgb(' + c[0] + ', ' + c[1] + ', ' + c[2] + ')';
  }

  function formatSolarCalendar(days) {
    var d = Math.max(0, Math.floor(days));
    var rem = ((d % 364) + 364) % 364;
    var season = '初春';
    var dayIn = rem + 1;
    if (rem >= 91 && rem < 182) {
      season = '仲夏';
      dayIn = rem - 90;
    } else if (rem >= 182 && rem < 273) {
      season = '金秋';
      dayIn = rem - 181;
    } else if (rem >= 273) {
      season = '寒冬';
      dayIn = rem - 272;
    }
    var yr = Math.floor(d / 364) + 312;
    return '太陽曆 ' + yr + ' 年・' + season + '・' + dayIn + ' 日';
  }

  function esc(str) {
    return String(str == null ? '' : str)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function syncServerClockOffset(unixSec, unixMs) {
    var srvSec = (typeof unixMs === 'number' && unixMs > 0)
      ? (unixMs / 1000)
      : (typeof unixSec === 'number' && unixSec > 0 ? unixSec : 0);
    if (!srvSec) return;
    var cand = srvSec - (Date.now() / 1000);
    if (appState.serverOffsetSec === 0 || Math.abs(cand - appState.serverOffsetSec) > 1.8) {
      appState.serverOffsetSec = cand;
    } else if (cand > appState.serverOffsetSec) {
      appState.serverOffsetSec += (cand - appState.serverOffsetSec) * 0.25;
    }
  }

  var toastTimer = null;
  function showToast(msg) {
    var t = byId('oi-toast');
    if (!t || !msg) return;
    var text = String(msg);
    t.textContent = text;
    t.hidden = false;
    clearTimeout(toastTimer);
    var holdMs = Math.min(7200, Math.max(2800, text.length * 68));
    toastTimer = setTimeout(function () {
      t.hidden = true;
    }, holdMs);
  }

  function apiJson(url, method, bodyObj) {
    var opts = {
      method: method || 'GET',
      credentials: 'same-origin',
      cache: 'no-store',
      headers: {}
    };
    if (bodyObj) {
      opts.headers['Content-Type'] = 'application/json';
      opts.body = JSON.stringify(bodyObj);
    }
    return fetch(url, opts).then(function (r) {
      return r.json().then(function (data) {
        if (data && typeof data === 'object' && data.status == null) {
          data.status = r.status;
        }
        if (r.status === 401 && appState.authed && url !== '/api/rim/me' && url !== '/api/rim/auth' && url !== '/api/rim/logout') {
          appState.authed = false;
          appState.hiddenSince = null;
          closeSheet();
          showAuthScreen('通行憑證已逾時，請重新登入。');
        }
        return data;
      }).catch(function () {
        if (r.status === 401 && appState.authed && url !== '/api/rim/me' && url !== '/api/rim/auth' && url !== '/api/rim/logout') {
          appState.authed = false;
          appState.hiddenSince = null;
          closeSheet();
          showAuthScreen('通行憑證已逾時，請重新登入。');
        }
        return { ok: false, status: r.status, msg: '海風吹散了回音，請再試一次。' };
      });
    }).catch(function () {
      return { ok: false, network_error: true, msg: '連線中斷或伺服器暫無回應，請再試一次。' };
    });
  }

  function applySkyTidePalette(hourFloat, exposure) {
    var effHour = hourFloat;
    var effExp = exposure || 'outdoor';
    if (appState.themeOverride === 'night') {
      effHour = 22.0;
      effExp = 'outdoor';
    } else if (appState.themeOverride === 'day') {
      effHour = 12.0;
      effExp = 'outdoor';
    }
    var slotIdx = ((Math.floor(effHour * 2) % 48) + 48) % 48;
    if (
      slotIdx === appState.lastAppliedSlot &&
      effExp === appState.lastAppliedExposure &&
      appState.lastAppliedIsDark !== null
    ) {
      return;
    }

    var root = document.documentElement;
    var isDark = true;
    var bgPage, bgSurf, bgElev, bgChip, bgChipHover, inkMain, inkSub, inkMuted, borderCol;
    var accentMain, accentMainInk, accentGold, accentJade;

    if (effExp === 'sealed') {
      isDark = true;
      bgPage = '#15120f';
      bgSurf = '#1e1915';
      bgElev = '#27211c';
      bgChip = '#322a22';
      bgChipHover = '#3f352b';
      inkMain = '#ebe2d3';
      inkSub = '#c2b5a5';
      inkMuted = '#aa9d8e';
      borderCol = '#3d342a';
      accentMain = '#f09c76';
      accentMainInk = '#1a130e';
      accentGold = '#efc268';
      accentJade = '#76cfa8';
    } else {
      var entry = SKY_TIDE_48_PALETTE[slotIdx] || SKY_TIDE_48_PALETTE[24];
      var mid = entry.mid;
      var top = entry.top;
      var bot = entry.bot;
      if (effExp === 'windowed') {
        var winLum = (0.2126 * mid[0] + 0.7152 * mid[1] + 0.0722 * mid[2]) / 255;
        if (winLum < 0.50) {
          mid = lerpRgb(mid, [29, 23, 18], 0.55);
          top = lerpRgb(top, [23, 18, 14], 0.55);
          bot = lerpRgb(bot, [38, 30, 24], 0.55);
        } else {
          mid = lerpRgb(mid, [242, 235, 221], 0.45);
          top = lerpRgb(top, [234, 226, 210], 0.45);
          bot = lerpRgb(bot, [248, 243, 232], 0.45);
        }
      }
      var lum = (0.2126 * mid[0] + 0.7152 * mid[1] + 0.0722 * mid[2]) / 255;
      isDark = lum < 0.50;
      var warmBias = (slotIdx >= 30 && slotIdx <= 37) ? Math.min(1, (slotIdx - 30) / 7) : 0;
      var nightDepth = Math.max(0, Math.min(1, (0.42 - lum) / 0.30));

      bgPage = rgbStr(mid);
      bgSurf = rgbStr(lerpRgb(mid, isDark ? [34, 29, 24] : [252, 249, 242], isDark ? 0.36 : 0.48));
      bgElev = rgbStr(lerpRgb(bot, isDark ? [44, 38, 32] : [255, 253, 248], 0.46));
      bgChip = rgbStr(lerpRgb(top, isDark ? [54, 46, 38] : [224, 214, 198], 0.44));
      bgChipHover = rgbStr(lerpRgb(top, isDark ? [68, 58, 48] : [210, 198, 180], 0.52));

      if (isDark) {
        inkMain = rgbStr(lerpRgb([244, 238, 226], [230, 223, 210], nightDepth));
        inkSub = rgbStr(lerpRgb([216, 212, 206], [184, 190, 198], nightDepth));
        inkMuted = rgbStr(lerpRgb([206, 202, 196], [164, 172, 182], nightDepth));
        borderCol = rgbStr(lerpRgb(bot, [92, 84, 76], 0.45));
        accentMain = '#f4a27e';
        accentMainInk = '#1a130e';
        accentGold = '#f0c46c';
        accentJade = '#7cd4b8';
      } else {
        inkMain = rgbStr(lerpRgb([32, 26, 18], [34, 18, 10], warmBias));
        inkSub = rgbStr(lerpRgb([70, 60, 48], [54, 30, 16], warmBias));
        inkMuted = rgbStr(lerpRgb([88, 76, 62], [58, 32, 18], warmBias));
        borderCol = rgbStr(lerpRgb(top, [158, 142, 118], 0.45));
        accentMain = '#70240e';
        accentMainInk = '#fdfaf4';
        accentGold = '#593806';
        accentJade = '#174d3c';
      }
    }

    var crossedPolarity = appState.lastAppliedIsDark !== null && appState.lastAppliedIsDark !== isDark;
    if (crossedPolarity) {
      document.body.classList.remove('oi-sky-glide');
    } else if (appState.lastAppliedIsDark !== null) {
      document.body.classList.add('oi-sky-glide');
    }

    root.style.setProperty('--bg-page', bgPage);
    root.style.setProperty('--bg-surface', bgSurf);
    root.style.setProperty('--bg-elevated', bgElev);
    root.style.setProperty('--bg-chip', bgChip);
    root.style.setProperty('--bg-chip-hover', bgChipHover);
    root.style.setProperty('--ink-main', inkMain);
    root.style.setProperty('--ink-sub', inkSub);
    root.style.setProperty('--ink-muted', inkMuted);
    root.style.setProperty('--border-line', borderCol);
    root.style.setProperty('--accent-main', accentMain);
    root.style.setProperty('--accent-main-ink', accentMainInk);
    root.style.setProperty('--accent-gold', accentGold);
    root.style.setProperty('--accent-jade', accentJade);
    root.classList.toggle('sw-night', isDark);
    document.body.classList.toggle('sw-night', isDark);

    var themeMeta = document.querySelector('meta[name="theme-color"]');
    if (themeMeta) themeMeta.setAttribute('content', bgPage);

    var prevDark = appState.lastAppliedIsDark;
    appState.lastAppliedSlot = slotIdx;
    appState.lastAppliedExposure = effExp;
    appState.lastAppliedIsDark = isDark;

    if (crossedPolarity) {
      requestAnimationFrame(function () {
        requestAnimationFrame(function () {
          document.body.classList.add('oi-sky-glide');
        });
      });
      renderMapStage();
    } else if (prevDark === null) {
      requestAnimationFrame(function () {
        document.body.classList.add('oi-sky-glide');
      });
    }
  }

  function tickLocalIslandClock() {
    var view = appState.view;
    if (!view || !view.clock) return;
    var clk = view.clock;
    var hh = typeof clk.hour === 'number' ? clk.hour : 8;
    var mm = typeof clk.minute === 'number' ? clk.minute : 0;
    var cal = clk.calendar || '';
    var bell = clk.bell || '';
    var slot = typeof clk.tide_slot === 'number' ? clk.tide_slot : (Math.floor(hh * 2) % 48);
    var hourFloat = hh + mm / 60;

    if (typeof clk.epoch_unix === 'number' && clk.scale && clk.scale > 0) {
      var nowServerSec = (Date.now() / 1000) + appState.serverOffsetSec;
      if (nowServerSec >= clk.epoch_unix) {
        var secTotal = (nowServerSec - clk.epoch_unix) * clk.scale;
        var days = Math.floor(secTotal / 86400);
        var secDay = ((secTotal % 86400) + 86400) % 86400;
        hh = Math.floor(secDay / 3600) % 24;
        mm = Math.floor((secDay % 3600) / 60) % 60;
        hourFloat = secDay / 3600;
        slot = Math.floor(secDay / 1800) % 48;
        cal = formatSolarCalendar(days);
        bell = BELL_12_NAMES[Math.floor(hh / 2) % 12];
      }
    }

    var clockLine = (window.innerWidth < 460)
      ? (cal.replace(/^太陽曆\s*/, '').replace(/\s+/g, '') + ' ｜ ' + bell.slice(0, 2) + ' ' + pad2(hh) + ':' + pad2(mm))
      : (cal + ' ｜ ' + bell + ' ' + pad2(hh) + ':' + pad2(mm));
    setTextIfChanged(byId('oi-clock-text'), clockLine);
    var badgeEl = byId('oi-tide-weather');
    if (badgeEl) {
      var exp = clk.exposure || 'outdoor';
      var tName = TIDE_48_SHORT_NAMES[slot] || clk.tide_name || '早潮';
      var badgeTxt = exp === 'sealed'
        ? '坑道幽暗'
        : (tName + '・' + (clk.weather || '晴朗'));
      setTextIfChanged(badgeEl, badgeTxt);
    }
    applySkyTidePalette(hourFloat, clk.exposure || 'outdoor');
  }

  function syncTheme() {
    tickLocalIslandClock();
  }

  function expireIdleSessionIfNeeded(reasonMsg) {
    if (!appState.authed) return false;
    var now = Date.now();
    var hiddenOver = appState.hiddenSince && (now - appState.hiddenSince >= SESSION_IDLE_MS);
    var idleOver = (now - (appState.lastUserActivityAt || now)) >= SESSION_IDLE_MS;
    if (!hiddenOver && !idleOver) return false;
    appState.authed = false;
    appState.hiddenSince = null;
    stopIslandSocket();
    closeSheet();
    apiJson('/api/rim/logout', 'POST', {}).catch(function () {});
    showAuthScreen(reasonMsg || '離席超過 30 分鐘，請重新驗證通行。');
    return true;
  }

  /* ═══ 認證雙向 WebSocket 連線插座（自動重連、心跳保活、斷線無縫降級） ═══ */
  var islandSocket = {
    ws: null,
    connected: false,
    everConnected: false,
    shouldRun: false,
    reconnectTimer: null,
    pingTimer: null,
    attempt: 0,
    lastRecvAt: 0,
    lastSeq: 0
  };

  function updateWsBadge() {
    var pill = byId('oi-ws-pill');
    if (!pill) return;
    if (appState.authed && islandSocket.shouldRun && islandSocket.everConnected && !islandSocket.connected) {
      pill.textContent = '海訊重連中…';
      pill.hidden = false;
    } else {
      pill.hidden = true;
    }
  }

  function syncEngineWsFlag() {
    if (window.Island5mEngine && typeof window.Island5mEngine.setWsConnected === 'function') {
      window.Island5mEngine.setWsConnected(islandSocket.connected);
    }
    if (window.IslandIndoorEngine && typeof window.IslandIndoorEngine.setWsConnected === 'function') {
      window.IslandIndoorEngine.setWsConnected(islandSocket.connected);
    }
  }

  function clearIslandSocketTimers() {
    if (islandSocket.reconnectTimer) {
      clearTimeout(islandSocket.reconnectTimer);
      islandSocket.reconnectTimer = null;
    }
    if (islandSocket.pingTimer) {
      clearInterval(islandSocket.pingTimer);
      islandSocket.pingTimer = null;
    }
  }

  function stopIslandSocket() {
    islandSocket.shouldRun = false;
    islandSocket.connected = false;
    islandSocket.attempt = 0;
    clearIslandSocketTimers();
    if (islandSocket.ws) {
      try {
        islandSocket.ws.onopen = null;
        islandSocket.ws.onmessage = null;
        islandSocket.ws.onerror = null;
        islandSocket.ws.onclose = null;
        islandSocket.ws.close(1000, 'client_stop');
      } catch (_e) {}
      islandSocket.ws = null;
    }
    syncEngineWsFlag();
    updateWsBadge();
  }

  function sendIslandWsJson(obj) {
    if (!islandSocket.connected || !islandSocket.ws || islandSocket.ws.readyState !== 1) {
      return false;
    }
    try {
      islandSocket.ws.send(JSON.stringify(obj));
      return true;
    } catch (_e) {
      return false;
    }
  }

  function scheduleIslandSocketReconnect(immediate) {
    if (!islandSocket.shouldRun || !appState.authed) return;
    if (islandSocket.reconnectTimer) {
      clearTimeout(islandSocket.reconnectTimer);
      islandSocket.reconnectTimer = null;
    }
    var delay = immediate
      ? 60
      : Math.min(8000, 500 * Math.pow(2, Math.min(islandSocket.attempt, 4))) + Math.floor(Math.random() * 250);
    if (!immediate) islandSocket.attempt = Math.min(islandSocket.attempt + 1, 8);
    islandSocket.reconnectTimer = setTimeout(function () {
      islandSocket.reconnectTimer = null;
      connectIslandSocket();
    }, delay);
  }

  function handleIslandWsMessage(ev) {
    islandSocket.lastRecvAt = Date.now();
    var msg = null;
    try {
      msg = JSON.parse(ev.data);
    } catch (_e) {
      return;
    }
    if (!msg || typeof msg !== 'object') return;
    if (typeof msg.server_unix === 'number') {
      syncServerClockOffset(msg.server_unix, msg.server_unix_ms);
    }
    if (typeof msg.seq === 'number' && msg.seq > islandSocket.lastSeq) {
      islandSocket.lastSeq = msg.seq;
    }
    if (msg.type === 'snapshot') {
      if (typeof msg.boot_epoch === 'number') appState.bootEpoch = msg.boot_epoch;
      if (typeof msg.persist_seq === 'number') appState.persistSeq = Math.max(appState.persistSeq || 0, msg.persist_seq);
      if (msg.view && msg.view.ok) {
        applyServerView(msg.view, Boolean(msg.background));
      }
      if (msg.msg && /推門走入|取消候車|攔住|阻|對峙|無法/.test(msg.msg)) {
        showToast(msg.msg);
      }
      return;
    }
    if (msg.type === 'delta') {
      if (appState.view && msg.pos_5m && Number.isFinite(msg.pos_5m.x) && Number.isFinite(msg.pos_5m.y)) {
        if (appState.view.player) {
          appState.view.player.world_5m_xy = [msg.pos_5m.x, msg.pos_5m.y];
        }
        if (appState.view.scene) {
          appState.view.scene.active_door = msg.active_door || null;
        }
      }
      if (outdoorMap5m && typeof outdoorMap5m.applyWsDelta === 'function') {
        outdoorMap5m.applyWsDelta(msg);
      }
      if (msg.msg && /取消候車|攔住|阻|對峙|無法/.test(msg.msg)) {
        showToast(msg.msg);
      }
      return;
    }
    if (msg.type === 'indoor_delta') {
      if (appState.view && appState.view.scene && appState.view.scene.indoor_1m && msg.pos_1m) {
        var inPl = appState.view.scene.indoor_1m.player || {};
        if (Number.isFinite(msg.pos_1m.x) && Number.isFinite(msg.pos_1m.y)) {
          inPl.x = msg.pos_1m.x;
          inPl.y = msg.pos_1m.y;
          if (typeof msg.pos_1m.angle === 'number') inPl.angle = msg.pos_1m.angle;
          inPl.moving = !!msg.pos_1m.moving;
          inPl.goal = msg.pos_1m.goal || null;
          appState.view.scene.indoor_1m.player = inPl;
        }
        appState.view.scene.indoor_1m.active_door = msg.active_door || null;
      }
      if (indoorMap1m && typeof indoorMap1m.applyWsIndoorDelta === 'function') {
        indoorMap1m.applyWsIndoorDelta(msg);
      }
      if (msg.msg && /鎖|攔住|阻|對峙|無法|無權/.test(msg.msg)) {
        showToast(msg.msg);
      }
      return;
    }
    if (msg.type === 'ambient') {
      if (window.Island5mEngine && typeof window.Island5mEngine.applyWsAmbient === 'function') {
        window.Island5mEngine.applyWsAmbient(msg.tread_traces, msg.vehicles);
      }
      return;
    }
    if (msg.type === 'notice' && msg.msg) {
      if (msg.ok === false) {
        if (outdoorMap5m && typeof outdoorMap5m.clearGoalOnReject === 'function') outdoorMap5m.clearGoalOnReject();
        if (indoorMap1m && typeof indoorMap1m.clearGoalOnReject === 'function') indoorMap1m.clearGoalOnReject();
      }
      showToast(msg.msg);
    }
  }

  function connectIslandSocket() {
    if (!islandSocket.shouldRun || !appState.authed || typeof WebSocket === 'undefined') return;
    if (islandSocket.ws && (islandSocket.ws.readyState === 0 || islandSocket.ws.readyState === 1)) {
      return;
    }
    var proto = (window.location.protocol === 'https:') ? 'wss:' : 'ws:';
    var url = proto + '//' + window.location.host + '/api/island/ws';
    var ws;
    try {
      ws = new WebSocket(url);
    } catch (_e) {
      scheduleIslandSocketReconnect(false);
      return;
    }
    islandSocket.ws = ws;

    ws.onopen = function () {
      if (islandSocket.ws !== ws) return;
      islandSocket.connected = true;
      islandSocket.everConnected = true;
      islandSocket.attempt = 0;
      islandSocket.lastRecvAt = Date.now();
      syncEngineWsFlag();
      updateWsBadge();
      if (islandSocket.pingTimer) clearInterval(islandSocket.pingTimer);
      islandSocket.pingTimer = setInterval(function () {
        if (!islandSocket.connected || islandSocket.ws !== ws) return;
        if (Date.now() - islandSocket.lastRecvAt > 35000) {
          try { ws.close(4000, 'heartbeat_timeout'); } catch (_e) {}
          return;
        }
        sendIslandWsJson({ type: 'ping', ts: Date.now() });
      }, 15000);
    };

    ws.onmessage = function (ev) {
      if (islandSocket.ws !== ws) return;
      handleIslandWsMessage(ev);
    };

    ws.onerror = function () {
      // onclose handles reconnect uniformly
    };

    ws.onclose = function () {
      if (islandSocket.ws !== ws) return;
      islandSocket.ws = null;
      islandSocket.connected = false;
      if (islandSocket.pingTimer) {
        clearInterval(islandSocket.pingTimer);
        islandSocket.pingTimer = null;
      }
      syncEngineWsFlag();
      updateWsBadge();
      if (islandSocket.shouldRun && appState.authed) {
        scheduleIslandSocketReconnect(false);
      }
    };
  }

  function startIslandSocket() {
    if (!appState.authed) return;
    islandSocket.shouldRun = true;
    connectIslandSocket();
  }

  function pollIslandPulse() {
    var wa = appState.walkAnim;
    if (!appState.authed || document.visibilityState === 'hidden' || appState.pulseInFlight || wa.active || wa.inFlight || wa.planInFlight) {
      return;
    }
    if (expireIdleSessionIfNeeded('久未操作已逾 30 分鐘，請重新驗證通行。')) {
      return;
    }
    if (!appState.view || !appState.view.setup_done) {
      return;
    }
    if (islandSocket.connected && (Date.now() - islandSocket.lastRecvAt) < 30000) {
      return;
    }
    var pulseSeq = wa.walkSeq;
    appState.pulseInFlight = true;
    apiJson('/api/island/pulse', 'GET').then(function (res) {
      if (!res || !res.ok) {
        appState.pulseInFlight = false;
        if (res && res.status === 401 && appState.authed) {
          appState.authed = false;
          closeSheet();
          showAuthScreen('通行憑證已逾時，請重新登入。');
        }
        return;
      }
      syncServerClockOffset(res.server_unix, res.server_unix_ms);
      var epochChanged = res.boot_epoch && appState.bootEpoch && res.boot_epoch !== appState.bootEpoch;
      var seqAdvanced = typeof res.persist_seq === 'number' && res.persist_seq > appState.persistSeq;
      if (epochChanged || seqAdvanced) {
        return apiJson('/api/island/state', 'GET').then(function (st) {
          var waNow = appState.walkAnim;
          if (
            st && st.ok &&
            pulseSeq === waNow.walkSeq &&
            !waNow.active && !waNow.inFlight && !waNow.planInFlight
          ) {
            applyServerView(st, true);
          }
          appState.pulseInFlight = false;
        });
      }
      appState.pulseInFlight = false;
    }).catch(function () {
      appState.pulseInFlight = false;
    });
  }

  /* ═══ 認證與初抵白鷗港登岸冊 ═══ */
  function hideBootVeil() {
    var veil = byId('oi-boot-veil');
    if (veil) veil.hidden = true;
  }

  function checkSessionOnBoot() {
    if (appState.bootChecked) return;
    appState.bootChecked = true;
    apiJson('/api/rim/me', 'GET').then(function (res) {
      if (res && res.ok) {
        appState.authed = true;
        appState.playerId = res.player_id || '';
        loadWorldAndMap(true);
      } else {
        showAuthScreen(res && res.network_error ? res.msg : '');
      }
    });
  }

  function showAuthScreen(errMsg) {
    hideBootVeil();
    stopIslandSocket();
    if (window.Island5mEngine && typeof window.Island5mEngine.stopLiveLayerPolling === 'function') {
      window.Island5mEngine.stopLiveLayerPolling();
    }
    if (outdoorMap5m && typeof outdoorMap5m.setFrozen === 'function') outdoorMap5m.setFrozen(true);
    if (indoorMap1m && typeof indoorMap1m.setFrozen === 'function') indoorMap1m.setFrozen(true);
    appState.authInFlight = false;
    appState.talkHistory = {};
    appState.happeningArchive = [];
    appState.talkNpc = null;
    closeSheet();
    var authEl = byId('oi-auth-screen');
    var originEl = byId('oi-origin-screen');
    var shellEl = byId('oi-shell');
    if (authEl) authEl.hidden = false;
    if (originEl) originEl.hidden = true;
    if (shellEl) shellEl.hidden = true;
    var submitBtn = byId('oi-auth-submit');
    var toggleBtn = byId('oi-auth-toggle');
    if (submitBtn) submitBtn.disabled = false;
    if (toggleBtn) {
      toggleBtn.disabled = !REGISTRATION_OPEN;
      toggleBtn.setAttribute('aria-disabled', REGISTRATION_OPEN ? 'false' : 'true');
    }
    var msgEl = byId('oi-auth-msg');
    if (msgEl && typeof errMsg === 'string') {
      msgEl.textContent = errMsg;
    }
    // 遊戲地圖引擎屬 Zone 2 登入後資產，於 loadWorldAndMap 通過認證後並行載入
  }

  function bindAuthEvents() {
    var form = byId('oi-auth-form');
    var toggleBtn = byId('oi-auth-toggle');
    var submitBtn = byId('oi-auth-submit');
    var hintEl = byId('oi-auth-sub');
    var msgEl = byId('oi-auth-msg');
    var idInp = byId('oi-auth-id');
    var pwInp = byId('oi-auth-pw');
    if (!form || !toggleBtn || !submitBtn || form.dataset.bound === '1') return;
    form.dataset.bound = '1';

    function setAuthBusy(busy) {
      appState.authInFlight = !!busy;
      submitBtn.disabled = !!busy;
      toggleBtn.disabled = !REGISTRATION_OPEN || !!busy;
    }

    if (!REGISTRATION_OPEN) {
      appState.authMode = 'login';
      toggleBtn.disabled = true;
      toggleBtn.setAttribute('aria-disabled', 'true');
    }

    toggleBtn.addEventListener('click', function () {
      if (!REGISTRATION_OPEN || appState.authInFlight) return;
      if (appState.authMode === 'login') {
        appState.authMode = 'create';
        submitBtn.textContent = '登記新身世';
        toggleBtn.textContent = '已有帳號？返回登入';
        if (hintEl) hintEl.textContent = '建立你在銀鷗外島的旅人通行帳號';
        if (idInp) idInp.placeholder = '2 至 32 字';
        if (pwInp) {
          pwInp.placeholder = '至少 6 個字元';
          pwInp.autocomplete = 'new-password';
        }
      } else {
        appState.authMode = 'login';
        submitBtn.textContent = '踏入海港';
        toggleBtn.textContent = '初次登島？登記帳號';
        if (hintEl) hintEl.textContent = '輸入旅人帳號與通行密語，重返白鷗港';
        if (idInp) idInp.placeholder = '請輸入旅人帳號';
        if (pwInp) {
          pwInp.placeholder = '請輸入通行密語';
          pwInp.autocomplete = 'current-password';
        }
      }
      if (msgEl) msgEl.textContent = '';
    });

    form.addEventListener('submit', function (ev) {
      ev.preventDefault();
      if (appState.authInFlight) return;
      var pid = (idInp && idInp.value || '').trim();
      var pw = (pwInp && pwInp.value) || '';
      if (appState.authMode === 'create') {
        if (pid.length < 2 || pw.length < 6) {
          if (msgEl) msgEl.textContent = '帳號需至少 2 字，通行密語至少 6 字。';
          return;
        }
      } else {
        if (!pid || !pw) {
          if (msgEl) msgEl.textContent = '請輸入旅人帳號與通行密語。';
          return;
        }
      }
      setAuthBusy(true);
      if (msgEl) msgEl.textContent = '正在核對港務通行冊……';
      apiJson('/api/rim/auth', 'POST', {
        action: (REGISTRATION_OPEN && appState.authMode === 'create') ? 'create' : 'login',
        player_id: pid,
        password: pw
      }).then(function (res) {
        if (!res || !res.ok) {
          setAuthBusy(false);
          if (msgEl) msgEl.textContent = (res && res.msg) || '無法通過查驗，請確認帳號與密語。';
          return;
        }
        appState.authed = true;
        appState.playerId = res.player_id || pid;
        if (msgEl) msgEl.textContent = '查驗通過，正載入白鷗港……';
        loadWorldAndMap(true, function (errTxt) {
          setAuthBusy(false);
          if (msgEl) msgEl.textContent = errTxt || '海港資料載入受阻，請再點一次「踏入海港」。';
        });
      });
    });

    // 初抵白鷗港登岸冊
    var raceContainer = byId('oi-race-grid');
    if (raceContainer) {
      raceContainer.addEventListener('click', function (ev) {
        var card = ev.target.closest('[data-race]');
        if (!card) return;
        appState.selectedRace = card.getAttribute('data-race');
        Array.prototype.forEach.call(raceContainer.querySelectorAll('[data-race]'), function (el) {
          el.classList.toggle('active', el === card);
        });
      });
    }

    var originContainer = byId('oi-pack-grid');
    if (originContainer) {
      originContainer.addEventListener('click', function (ev) {
        var card = ev.target.closest('[data-pack]');
        if (!card) return;
        appState.selectedOrigin = card.getAttribute('data-pack');
        Array.prototype.forEach.call(originContainer.querySelectorAll('[data-pack]'), function (el) {
          el.classList.toggle('active', el === card);
        });
      });
    }

    var originForm = byId('oi-origin-form');
    if (originForm) {
      originForm.addEventListener('submit', function (ev) {
        ev.preventDefault();
        var dname = (byId('oi-origin-name').value || '').trim() || appState.playerId;
        var app = (byId('oi-origin-app').value || '').trim();
        var errEl = byId('oi-origin-msg');
        if (errEl) errEl.textContent = '';
        apiJson('/api/island/setup', 'POST', {
          display_name: dname,
          race: appState.selectedRace,
          appearance: app,
          origin_pack: appState.selectedOrigin
        }).then(function (res) {
          if (!res || !res.ok) {
            if (errEl) errEl.textContent = (res && res.msg) || '登記未成，請檢查名號字數。';
            return;
          }
          if (res.view) {
            applyServerView(res.view);
          }
          refreshMapData(true);
          showToast(res.msg || '已踏上白鷗港石棧橋');
        });
      });
    }
  }

  function loadWorldAndMap(centerCamera, onFail) {
    Promise.all([
      apiJson('/api/island/state', 'GET'),
      ensureMapEnginesLoaded()
    ]).then(function (pair) {
      var res = pair[0];
      if (!res || !res.ok) {
        var errTxt = (res && res.msg) || '';
        appState.authed = false;
        showAuthScreen(onFail ? errTxt : '');
        if (onFail) onFail(errTxt);
        return;
      }
      appState.authInFlight = false;
      appState.lastUserActivityAt = Date.now();
      appState.hiddenSince = null;
      applyServerView(res);
      refreshMapData(centerCamera);
      startIslandSocket();
    });
  }

  function fitIslandCameraBounds(m, boxW, boxH) {
    var sub = m && m.substrate;
    var b = (m && m.camera_bounds) || [1360, 628, 1506, 792];
    if (!sub) return { cx: 430, cy: 465, pxPerTile: 0.7 };
    var gx0 = (b[0] - sub.wx0) * sub.scale;
    var gy0 = (b[1] - sub.wy0) * sub.scale;
    var gx1 = (b[2] - sub.wx0) * sub.scale;
    var gy1 = (b[3] - sub.wy0) * sub.scale;
    var spanW = Math.max(40, gx1 - gx0);
    var spanH = Math.max(40, gy1 - gy0);
    var cw = Math.max(220, boxW || 380);
    var ch = Math.max(220, boxH || 380);
    var fitPx = Math.max(0.38, Math.min(3.4, Math.min(cw / spanW, ch / spanH) * 0.90));
    return {
      cx: Math.max(0, Math.min(sub.grid_w, (gx0 + gx1) * 0.5)),
      cy: Math.max(0, Math.min(sub.grid_h, (gy0 + gy1) * 0.5)),
      pxPerTile: fitPx
    };
  }

  function pushUniquePathPt(pts, pt) {
    if (!pt) return;
    var last = pts.length ? pts[pts.length - 1] : null;
    if (!last || Math.hypot(pt[0] - last[0], pt[1] - last[1]) > 0.04) {
      pts.push([pt[0], pt[1]]);
    }
  }

  function currentWalkProgress(wa) {
    if (!wa.displayPos || !wa.fullPath || wa.segIdx + 1 >= wa.fullPath.length) {
      return wa.segIdx;
    }
    var p0 = wa.fullPath[wa.segIdx];
    var p1 = wa.fullPath[wa.segIdx + 1];
    var segLen = Math.hypot(p1[0] - p0[0], p1[1] - p0[1]);
    var frac = segLen > 1e-4
      ? Math.min(1.0, Math.hypot(wa.displayPos[0] - p0[0], wa.displayPos[1] - p0[1]) / segLen)
      : 0.0;
    return wa.segIdx + frac;
  }

  function applyWalkMapSync(sync, expectedSeq, isStepResponse) {
    if (!sync || !appState.mapData || !appState.mapData.substrate) return;
    var wa = appState.walkAnim;
    if (typeof expectedSeq === 'number' && expectedSeq !== wa.walkSeq) return;
    var m = appState.mapData;
    var sub = m.substrate;
    var prevInDungeon = !!m.in_dungeon;
    if (typeof sync.current_cell_id === 'number') m.current_cell_id = sync.current_cell_id;
    if (sync.current_node_id) m.current_node_id = sync.current_node_id;
    if (sync.current_node_name != null) m.current_node_name = sync.current_node_name;
    m.in_dungeon = !!sync.in_dungeon;
    if (Array.isArray(sync.nearby_actors)) sub.nearby_actors = sync.nearby_actors;
    if (Array.isArray(sync.proximity_capsules)) sub.proximity_capsules = sync.proximity_capsules;
    if (Array.isArray(sync.pois)) sub.pois = sync.pois;
    if (Array.isArray(sync.rumor_pins)) sub.rumor_pins = sync.rumor_pins;
    if (Array.isArray(sync.building_hits)) sub.building_hits = sync.building_hits;
    if (sync.terrain_digest) appState.terrainDigest = sync.terrain_digest;

    var rawWps = sync.walk_waypoints || [];
    sub.walk_waypoints = rawWps;
    var mappedWps = rawWps.map(function (pt) { return [pt[0] + 0.5, pt[1] + 0.5]; });
    var srvPos = sync.player_pos;
    var largeNonStepJump = !isStepResponse && mappedWps.length === 0 && srvPos && wa.displayPos &&
      Math.hypot(srvPos[0] - wa.displayPos[0], srvPos[1] - wa.displayPos[1]) > 12.0;

    if (!wa.displayPos || m.in_dungeon !== prevInDungeon || largeNonStepJump) {
      if (srvPos) wa.displayPos = [srvPos[0], srvPos[1]];
      wa.fullPath = [];
      wa.segIdx = 0;
      wa.srvIndex = 0;
      wa.srvDone = true;
      wa.pendingIndoor = null;
      wa.active = false;
    } else if (!isStepResponse) {
      var startPt = [wa.displayPos[0], wa.displayPos[1]];
      var pts = [startPt];
      var skipSrvHook = false;
      if (srvPos && mappedWps.length > 0 && Math.hypot(srvPos[0] - startPt[0], srvPos[1] - startPt[1]) <= 2.2) {
        var v1x = srvPos[0] - startPt[0], v1y = srvPos[1] - startPt[1];
        var v2x = mappedWps[0][0] - srvPos[0], v2y = mappedWps[0][1] - srvPos[1];
        if (v1x * v2x + v1y * v2y < -0.01) {
          skipSrvHook = true;
        }
      }
      if (!skipSrvHook && srvPos) pushUniquePathPt(pts, srvPos);
      wa.srvIndex = pts.length - 1;
      for (var mi = 0; mi < mappedWps.length; mi++) {
        pushUniquePathPt(pts, mappedWps[mi]);
      }
      wa.fullPath = pts;
      wa.segIdx = 0;
      wa.srvDone = mappedWps.length === 0;
    } else {
      var matchIdx = -1;
      if (srvPos) {
        for (var k = Math.max(0, wa.srvIndex); k < wa.fullPath.length; k++) {
          if (Math.hypot(wa.fullPath[k][0] - srvPos[0], wa.fullPath[k][1] - srvPos[1]) < 0.15) {
            matchIdx = k;
            break;
          }
        }
      }
      var ptsStep;
      if (matchIdx >= 0) {
        ptsStep = wa.fullPath.slice(0, matchIdx + 1);
        wa.srvIndex = matchIdx;
      } else {
        var keepEnd = Math.max(wa.segIdx + 1, wa.srvIndex);
        ptsStep = wa.fullPath.slice(0, Math.min(wa.fullPath.length, keepEnd + 1));
        if (!ptsStep.length && wa.displayPos) ptsStep = [[wa.displayPos[0], wa.displayPos[1]]];
        if (srvPos) pushUniquePathPt(ptsStep, srvPos);
        wa.srvIndex = Math.max(0, ptsStep.length - 1);
      }
      for (var mj = 0; mj < mappedWps.length; mj++) {
        pushUniquePathPt(ptsStep, mappedWps[mj]);
      }
      wa.fullPath = ptsStep;
      wa.srvDone = mappedWps.length === 0;
    }

    var hasRemainPath = wa.segIdx + 1 < wa.fullPath.length && !m.in_dungeon;
    if (sync.in_indoor && !m.in_dungeon && hasRemainPath) {
      wa.pendingIndoor = {
        in_indoor: true,
        indoor_node_id: sync.indoor_node_id || null,
        indoor_label: sync.indoor_label || null
      };
      sub.in_indoor = false;
      sub.indoor_node_id = null;
      sub.indoor_label = null;
    } else {
      wa.pendingIndoor = null;
      sub.in_indoor = !!sync.in_indoor;
      sub.indoor_node_id = sync.indoor_node_id || null;
      sub.indoor_label = sync.indoor_label || null;
    }

    sub.player_pos = wa.displayPos ? [wa.displayPos[0], wa.displayPos[1]] : srvPos;
    sub.render_waypoints = hasRemainPath ? wa.fullPath.slice(wa.segIdx + 1) : [];
    wa.active = sub.render_waypoints.length > 0;
    if (wa.active) ensureWalkAnimationLoop();

    if (m.in_dungeon !== prevInDungeon || sync.terrain_dirty) {
      if (!appState.terrainRefreshInFlight) {
        refreshMapData(false);
      }
    }
    renderMapStage();
  }

  function syncWalkStateFromMap(m, centerCamera) {
    var sub = m && m.substrate;
    var wa = appState.walkAnim;
    if (sub && sub.terrain_digest) {
      appState.terrainDigest = sub.terrain_digest;
    }
    if (!sub || !sub.player_pos) {
      wa.active = false;
      wa.fullPath = [];
      wa.segIdx = 0;
      wa.srvIndex = 0;
      wa.srvDone = true;
      wa.pendingIndoor = null;
      return;
    }
    var srvPos = sub.player_pos;
    var mappedWps = (sub.walk_waypoints || []).map(function (pt) { return [pt[0] + 0.5, pt[1] + 0.5]; });
    if (
      !wa.displayPos ||
      centerCamera ||
      m.in_dungeon ||
      (mappedWps.length === 0 && Math.hypot(wa.displayPos[0] - srvPos[0], wa.displayPos[1] - srvPos[1]) > 12.0)
    ) {
      wa.displayPos = [srvPos[0], srvPos[1]];
      if (centerCamera) appState.cam.followPlayer = true;
      var pts = [[wa.displayPos[0], wa.displayPos[1]]];
      wa.srvIndex = 0;
      for (var i = 0; i < mappedWps.length; i++) pushUniquePathPt(pts, mappedWps[i]);
      wa.fullPath = pts;
      wa.segIdx = 0;
      wa.srvDone = mappedWps.length === 0;
    } else {
      var pts2 = [[wa.displayPos[0], wa.displayPos[1]]];
      pushUniquePathPt(pts2, srvPos);
      wa.srvIndex = pts2.length - 1;
      for (var j = 0; j < mappedWps.length; j++) pushUniquePathPt(pts2, mappedWps[j]);
      wa.fullPath = pts2;
      wa.segIdx = 0;
      wa.srvDone = mappedWps.length === 0;
      sub.player_pos = [wa.displayPos[0], wa.displayPos[1]];
    }
    wa.pendingIndoor = null;
    sub.render_waypoints = (wa.segIdx + 1 < wa.fullPath.length && !m.in_dungeon)
      ? wa.fullPath.slice(wa.segIdx + 1)
      : [];
    wa.active = sub.render_waypoints.length > 0;
    if (wa.active) ensureWalkAnimationLoop();
  }

  function stepWalkAnimation(now) {
    var wa = appState.walkAnim;
    wa.rafId = 0;
    if ((!wa.active && !wa.inFlight && !wa.planInFlight) || !appState.mapData || !appState.mapData.substrate) return;
    var sub = appState.mapData.substrate;
    var dt = wa.lastFrameTs > 0 ? Math.min(0.050, Math.max(0.004, (now - wa.lastFrameTs) / 1000)) : 0.016;
    wa.lastFrameTs = now;

    if (wa.active && wa.displayPos && wa.segIdx + 1 < wa.fullPath.length) {
      var feProg = currentWalkProgress(wa);
      var lead = feProg - wa.srvIndex;
      var baseSpeed = 6.0;
      var speed = baseSpeed;
      if (!wa.srvDone && lead > 1.6) {
        speed = baseSpeed * Math.max(0.0, (2.6 - lead) / 1.0);
      } else if (lead < -1.2) {
        speed = baseSpeed + Math.min(5.0, (-lead - 1.2) * 2.2);
      }

      var remain = speed * dt;
      while (remain > 0 && wa.segIdx + 1 < wa.fullPath.length) {
        var target = wa.fullPath[wa.segIdx + 1];
        var dx = target[0] - wa.displayPos[0];
        var dy = target[1] - wa.displayPos[1];
        var dist = Math.hypot(dx, dy);
        if (dist <= remain) {
          wa.displayPos[0] = target[0];
          wa.displayPos[1] = target[1];
          wa.segIdx++;
          remain -= dist;
        } else {
          wa.displayPos[0] += (dx / dist) * remain;
          wa.displayPos[1] += (dy / dist) * remain;
          remain = 0;
        }
      }
      sub.player_pos = [wa.displayPos[0], wa.displayPos[1]];
      sub.render_waypoints = wa.fullPath.slice(wa.segIdx + 1);

      if (appState.mapOpen && appState.mapScaleMode !== 'island' && !appState.cam.dragging) {
        if (appState.cam.followPlayer) {
          var camAlpha = 1 - Math.exp(-10.0 * dt);
          appState.cam.cx += (wa.displayPos[0] - appState.cam.cx) * camAlpha;
          appState.cam.cy += (wa.displayPos[1] - appState.cam.cy) * camAlpha;
        } else {
          var mapWrap = byId('oi-map-canvas');
          if (mapWrap) {
            var z = appState.cam.pxPerTile || 13.0;
            var halfW = (mapWrap.clientWidth * 0.36) / z;
            var halfH = (mapWrap.clientHeight * 0.36) / z;
            var offX = wa.displayPos[0] - appState.cam.cx;
            var offY = wa.displayPos[1] - appState.cam.cy;
            var edgeAlpha = 1 - Math.exp(-6.0 * dt);
            if (Math.abs(offX) > halfW) {
              var tgtCx = wa.displayPos[0] - Math.sign(offX) * halfW;
              appState.cam.cx += (tgtCx - appState.cam.cx) * edgeAlpha;
            }
            if (Math.abs(offY) > halfH) {
              var tgtCy = wa.displayPos[1] - Math.sign(offY) * halfH;
              appState.cam.cy += (tgtCy - appState.cam.cy) * edgeAlpha;
            }
          }
        }
      }

      if (wa.segIdx + 1 >= wa.fullPath.length && wa.srvDone) {
        if (wa.pendingIndoor) {
          sub.in_indoor = !!wa.pendingIndoor.in_indoor;
          sub.indoor_node_id = wa.pendingIndoor.indoor_node_id;
          sub.indoor_label = wa.pendingIndoor.indoor_label;
          wa.pendingIndoor = null;
        }
        sub.render_waypoints = [];
        wa.active = false;
      }

      renderMapStage();
    } else if (wa.segIdx + 1 >= wa.fullPath.length && wa.srvDone) {
      if (wa.pendingIndoor) {
        sub.in_indoor = !!wa.pendingIndoor.in_indoor;
        sub.indoor_node_id = wa.pendingIndoor.indoor_node_id;
        sub.indoor_label = wa.pendingIndoor.indoor_label;
        wa.pendingIndoor = null;
      }
      sub.render_waypoints = [];
      wa.active = false;
      renderMapStage();
    }

    if (!wa.srvDone && !wa.inFlight && !wa.planInFlight && now - wa.lastSyncTs >= 220) {
      var postProg = currentWalkProgress(wa);
      var need = Math.ceil(postProg + 1.0) - wa.srvIndex;
      if (need >= 1) {
        var reqSteps = Math.max(1, Math.min(4, need));
        var mySeq = wa.walkSeq;
        wa.inFlight = true;
        wa.lastSyncTs = now;
        apiJson('/api/island/move', 'POST', {
          to: '',
          mode: 'step',
          steps: reqSteps,
          prev_digest: appState.terrainDigest || undefined
        }).then(function (res) {
          if (mySeq !== wa.walkSeq) return;
          wa.inFlight = false;
          if (res && res.view) applyServerView(res.view, true);
          if (res && res.msg && (!res.ok || /停步|沖斷|疫氣|變故|力竭|阻/.test(res.msg))) {
            showToast(res.msg);
          }
          if (res && res.map_sync) {
            applyWalkMapSync(res.map_sync, mySeq, true);
          } else {
            refreshMapData(false);
          }
        }).catch(function () {
          if (mySeq === wa.walkSeq) wa.inFlight = false;
        });
      }
    }

    if (wa.active || wa.inFlight || wa.planInFlight) {
      wa.rafId = requestAnimationFrame(stepWalkAnimation);
    }
  }

  function ensureWalkAnimationLoop() {
    var wa = appState.walkAnim;
    if ((wa.active || wa.inFlight || wa.planInFlight) && !wa.rafId) {
      wa.lastFrameTs = performance.now();
      wa.rafId = requestAnimationFrame(stepWalkAnimation);
    }
  }

  function moveNodeTo(targetNid, w5x, w5y) {
    if (!targetNid || appState.moveInFlight) return;
    if (appState.view && appState.view.scene && appState.view.scene.node_id === targetNid) return;
    appState.moveInFlight = true;
    var payload = {
      to: targetNid,
      mode: 'node'
    };
    if (typeof w5x === 'number' && isFinite(w5x) && typeof w5y === 'number' && isFinite(w5y)) {
      payload.gx = w5x;
      payload.gy = w5y;
    }
    apiJson('/api/island/move', 'POST', payload).then(function (res) {
      appState.moveInFlight = false;
      if (res && res.view) {
        applyServerView(res.view, false);
      }
      if (res && res.msg && (!res.ok || /停步|沖斷|疫氣|變故|力竭|攔住|阻|海浪|無法|隔開|對峙/.test(res.msg))) {
        showToast(res.msg);
      }
    }).catch(function () {
      appState.moveInFlight = false;
      showToast('腳步略頓，請再點一次。');
    });
  }

  function sendMove5mIntent(mode, gx, gy, run, toNode) {
    if (!appState.authed || appState.moveInFlight) return Promise.resolve(null);
    if (islandSocket.connected && islandSocket.ws && islandSocket.ws.readyState === 1) {
      var wsMsg = null;
      if (mode === 'intent_5m' && typeof gx === 'number' && isFinite(gx) && typeof gy === 'number' && isFinite(gy)) {
        wsMsg = { type: 'intent_5m', gx: gx, gy: gy, run: !!run };
      } else if (mode === 'vel_5m' && typeof gx === 'number' && isFinite(gx) && typeof gy === 'number' && isFinite(gy)) {
        wsMsg = { type: 'vel_5m', dx: gx, dy: gy, run: !!run };
      } else if (mode === 'stop_5m') {
        wsMsg = { type: 'stop_5m' };
      } else if (mode === 'door_dock' && typeof toNode === 'string' && toNode) {
        wsMsg = { type: 'door_dock', to: toNode, run: !!run };
      }
      if (wsMsg && sendIslandWsJson(wsMsg)) {
        return Promise.resolve({ ok: true, via_ws: true });
      }
    }
    var payload = {
      to: (typeof toNode === 'string') ? toNode : '',
      mode: mode,
      run: !!run
    };
    if (typeof gx === 'number' && isFinite(gx)) payload.gx = gx;
    if (typeof gy === 'number' && isFinite(gy)) payload.gy = gy;
    return apiJson('/api/island/move', 'POST', payload).then(function (res) {
      if (res && res.view) {
        applyServerView(res.view, false);
      }
      if (res && res.msg && (!res.ok || /推門走入|取消候車|攔住|阻|對峙|無法/.test(res.msg))) {
        showToast(res.msg);
      }
      return res;
    }).catch(function () { return null; });
  }

  function sendMove1mIntent(mode, gx, gy, run, toNode, doorDir) {
    if (!appState.authed || appState.moveInFlight) return Promise.resolve(null);
    if (islandSocket.connected && islandSocket.ws && islandSocket.ws.readyState === 1) {
      var wsMsg = null;
      if (mode === 'intent_1m' && typeof gx === 'number' && isFinite(gx) && typeof gy === 'number' && isFinite(gy)) {
        wsMsg = { type: 'intent_1m', gx: gx, gy: gy, run: !!run };
      } else if (mode === 'vel_1m' && typeof gx === 'number' && isFinite(gx) && typeof gy === 'number' && isFinite(gy)) {
        wsMsg = { type: 'vel_1m', dx: gx, dy: gy, run: !!run };
      } else if (mode === 'stop_1m') {
        wsMsg = { type: 'stop_1m' };
      } else if (mode === 'door_1m' && typeof toNode === 'string' && toNode) {
        wsMsg = { type: 'door_1m', to: toNode, door_dir: (typeof doorDir === 'string') ? doorDir : '', run: !!run };
      }
      if (wsMsg && sendIslandWsJson(wsMsg)) {
        return Promise.resolve({ ok: true, via_ws: true });
      }
    }
    var payload = {
      to: (typeof toNode === 'string') ? toNode : '',
      door_dir: (typeof doorDir === 'string') ? doorDir : '',
      mode: mode,
      run: !!run
    };
    if (typeof gx === 'number' && isFinite(gx)) payload.gx = gx;
    if (typeof gy === 'number' && isFinite(gy)) payload.gy = gy;
    return apiJson('/api/island/move', 'POST', payload).then(function (res) {
      if (res && res.view) {
        applyServerView(res.view, false);
      }
      if (res && res.msg && (!res.ok || /鎖|攔住|阻|對峙|無法|無權|推門|步出|踏出/.test(res.msg))) {
        showToast(res.msg);
      }
      return res;
    }).catch(function () { return null; });
  }

  function walkToOutdoorExit(targetNid) {
    if (!targetNid) return;
    if (appState.view && appState.view.transit) {
      showToast('你正坐在車船座艙內，請先示意靠站下車再步行。');
      return;
    }
    if (!outdoorMap5m) {
      renderMapStage();
    }
    var eng = outdoorMap5m;
    var wres = eng && eng.walkToExit ? eng.walkToExit(targetNid, false) : null;
    if (wres && wres.ok) {
      if (appState.activeSheet === 'here' && window.innerWidth < 960) closeSheet();
      if (wres.kind === 'far_road' && wres.distM >= 500) {
        showToast('已朝【' + wres.label + '】方向靠雙腳徒步前行（實距 ' + (wres.distM / 1000).toFixed(1) + ' 公里，跨城建議至站牌候乘馬車／帆駁）。');
      } else if (wres.kind === 'door' && wres.distM >= 12) {
        showToast('正沿街步行前往【' + wres.label + '】門口（約 ' + wres.distM + 'm）。');
      }
      return;
    }
    var exits = (appState.view && appState.view.scene && appState.view.scene.exits) || [];
    var matchedEx = exits.find(function (e) { return e && e.to === targetNid; });
    if (matchedEx && matchedEx.kind === 'secret') {
      moveNodeTo(targetNid);
      return;
    }
    showToast('請在地圖上點選路線或使用 WASD 靠雙腳前行。');
  }

  function walkToIndoorExit(targetNid) {
    if (!targetNid) return;
    if (indoorMap1m && indoorMap1m.walkToExit) {
      var ires = indoorMap1m.walkToExit(targetNid, false);
      if (ires && ires.ok) {
        if (appState.activeSheet === 'here' && window.innerWidth < 960) closeSheet();
        return;
      }
    }
    moveNodeTo(targetNid);
  }

  function startGridWalk(opts) {
    if (opts && opts.to) {
      moveNodeTo(opts.to);
    }
  }

  function refreshMapData() {
    if (appState.terrainRefreshInFlight) return;
    appState.terrainRefreshInFlight = true;
    apiJson('/api/island/map', 'GET').then(function (m) {
      appState.terrainRefreshInFlight = false;
      if (!m || !m.ok) return;
      appState.lastCellId = m.current_cell_id;
      appState.lastMapNodeId = m.current_node_id;
      appState.mapData = m;
      if (window.Island5mEngine && window.Island5mEngine.setTreadTraces && m.substrate && Array.isArray(m.substrate.tread_traces)) {
        window.Island5mEngine.setTreadTraces(m.substrate.tread_traces);
      }
      renderMapStage();
    }).catch(function () {
      appState.terrainRefreshInFlight = false;
    });
  }

  function applyServerView(view, isBackgroundSync) {
    if (
      isBackgroundSync &&
      view &&
      view.sync &&
      appState.bootEpoch &&
      view.sync.boot_epoch === appState.bootEpoch &&
      typeof view.sync.persist_seq === 'number' &&
      view.sync.persist_seq < appState.persistSeq
    ) {
      return;
    }
    var prevNid = appState.lastNodeId;
    var nextNid = view && view.scene && view.scene.node_id;
    if (nextNid && nextNid !== prevNid) {
      appState.lastNodeId = nextNid;
      appState.nodeArrivedAt = Date.now();
      appState.subtitleExpanded = false;
      appState.crowdExpanded = false;
    }
    if (view && view.sync) {
      if (view.sync.boot_epoch) appState.bootEpoch = view.sync.boot_epoch;
      if (typeof view.sync.persist_seq === 'number') appState.persistSeq = view.sync.persist_seq;
    }
    if (view && view.clock) {
      syncServerClockOffset(view.clock.server_unix, view.clock.server_unix_ms);
    }
    appState.view = view;
    syncTheme();

    if (!view.setup_done) {
      hideBootVeil();
      byId('oi-auth-screen').hidden = true;
      byId('oi-shell').hidden = true;
      byId('oi-origin-screen').hidden = false;
      var nameInp = byId('oi-origin-name');
      if (!nameInp.value) {
        nameInp.value = (view.player && view.player.name) || appState.playerId;
      }
      return;
    }

    hideBootVeil();
    byId('oi-auth-screen').hidden = true;
    byId('oi-origin-screen').hidden = true;
    byId('oi-shell').hidden = false;

    renderTopbar(view);
    renderSceneStage(view);
    renderMapStage();
    if (appState.activeSheet && appState.activeSheet !== 'talk') {
      if (!isBackgroundSync || appState.activeSheet === 'here') {
        renderActiveSheet();
      }
    }
  }

  /* ═══ 三區主畫面渲染 ═══ */
  function renderTopbar(view) {
    if (!view) return;
    tickLocalIslandClock();
  }

  function deriveRegionBreadcrumb(sc) {
    if (!sc) return '';
    if (sc.dungeon) return '銀鷗東岸 › 黑水斷橋坑道';
    var sm = sc.static_map || {};
    var pos = sm.cell_center || sc.pos;
    var sector = '銀鷗海領';
    if (Array.isArray(pos) && pos.length >= 2) {
      var x = pos[0], y = pos[1];
      if (y < 660) sector = '銀鷗北岸';
      else if (y > 728) sector = '銀鷗南境';
      else if (x < 1405) sector = '銀鷗西岸';
      else if (x > 1452) sector = '銀鷗東岸';
      else sector = '銀鷗島心';
    }
    var ct = String(sm.cell_title || '').trim();
    if (!ct) return sector;
    var cleanCt = ct.replace(/（[^）]*）/g, '').trim();
    if (sc.name && String(sc.name).indexOf(cleanCt) === 0 && !sc.indoor) {
      return sector;
    }
    return sector + ' › ' + cleanCt;
  }

  function buildLeadHtml(view) {
    if (!view || !view.scene || view.skirmish || view.transit || view.overland_walk) return '';
    var sc = view.scene || {};
    var p = view.player || {};
    var bag = p.backpack || [];
    var hasCrate = bag.some(function (i) { return i.slug === 'dock_cargo_crate' && i.count > 0; });
    var hasVoucher = bag.some(function (i) { return i.is_voucher && i.count > 0; });
    var hasRubbing = bag.some(function (i) { return i.slug === 'stele_rubbing' && i.count > 0; });
    var hc = p.hunt_clue || {};
    if (hasCrate) {
      return '<strong>肩頭貨箱</strong>：正扛著港務貨箱，送至指定鋪倉即可交差領取工錢。';
    }
    if (hc.active && hc.next_hint) {
      return '<strong>荒野追獵</strong>：' + esc(hc.beast_title || '') + '【' + esc(hc.beast_name || '') + '】— ' + esc(hc.next_hint);
    }
    if (hasVoucher && (p.inn_nights_left || 0) <= 0 && String(sc.node_id || '').indexOf('oi:white_gull_harbor:') === 0 && sc.node_id !== 'oi:white_gull_harbor:tavern' && sc.node_id !== 'oi:white_gull_harbor:rusty_anchor_tavern') {
      return '<strong>隨身憑據</strong>：懷中收著【鏽錨酒館抵宿券】，自港務棧橋向南過臨津石拱橋即可到酒館兌宿。';
    }
    if (hasRubbing) {
      return '<strong>古碑拓片</strong>：背囊藏著石碑拓片，可向城鎮掌櫃、旅人或長者開口出示打探來歷。';
    }
    if (sc.town_lead && sc.town_lead.text) {
      return '<strong>' + esc(sc.town_lead.tag || '鎮上缺口') + '</strong>：' + esc(sc.town_lead.text);
    }
    return '';
  }

  function archiveHappenings(sc) {
    var haps = (sc && sc.happenings) || [];
    if (!haps.length) return;
    for (var i = 0; i < haps.length; i++) {
      var hp = haps[i];
      if (!hp || !hp.text) continue;
      var k = (hp.speaker || '') + '|' + String(hp.text).slice(0, 48);
      var exists = appState.happeningArchive.some(function (x) { return x.key === k; });
      if (!exists) {
        appState.happeningArchive.push({
          key: k,
          speaker: hp.speaker || '眼前動靜',
          text: hp.text,
          nodeName: sc.name || ''
        });
        if (appState.happeningArchive.length > 24) {
          appState.happeningArchive.shift();
        }
      }
    }
  }

  function shortBodyCueTag(c) {
    var t = String((c && c.text) || '');
    if (c && c.kind === 'wound') return '傷';
    if (/飢|餓|空腹/.test(t)) return '飢';
    if (/疲|乏|累|倦/.test(t)) return '疲';
    if (/渴/.test(t)) return '渴';
    if (/寒|冷/.test(t)) return '寒';
    return '異';
  }

  function renderPriorityCardHtml(kind, view) {
    var p = view.player || {};
    if (kind === 'skirmish' && view.skirmish) {
      var sk = view.skirmish;
      var allMoves = sk.moves || [];
      var mainMovesHtml = allMoves.filter(function (mv) { return mv.id !== 'skirmish_retreat'; }).map(function (mv) {
        return '<button type="button" class="oi-deed-btn" data-act="' + esc(mv.id) + '" data-param="' + esc(mv.param || '') + '">' +
          '<strong>' + esc(mv.label) + '</strong>' +
          '<small>' + esc(mv.hint || '') + '</small></button>';
      }).join('');
      var retreatMv = allMoves.find(function (mv) { return mv.id === 'skirmish_retreat'; });
      var retreatHtml = retreatMv
        ? ('<div class="oi-retreat-row"><button type="button" class="oi-deed-btn" data-act="skirmish_retreat" data-param=""><strong>' + esc(retreatMv.label) + '</strong><small>' + esc(retreatMv.hint || '') + '</small></button></div>')
        : '';
      return '<div class="oi-skirmish-card">' +
        '<h3 class="oi-skirmish-title">短兵相接：' + esc(sk.foe_name) + '</h3>' +
        '<div style="font-size:0.86rem;color:var(--ink-sub);">掌中器物：' + esc(p.weapon && p.weapon.name) +
        (sk.staggered ? ' ｜ 對方氣息浮動，正可順勢定局' : ' ｜ 擇定臨陣步調迎敵') + '</div>' +
        '<div class="oi-skirmish-grid">' + mainMovesHtml + '</div>' +
        retreatHtml +
        '</div>';
    }
    if (kind === 'transit' && view.transit) {
      var tr = view.transit;
      var nextStop = tr.next_stop_name || '前方站口';
      var transitCue = tr.alight_next_stop
        ? ('已向駕手示意：抵達前方【' + esc(nextStop) + '】即停靠落腳')
        : ('車船穩步前行，正朝前方【' + esc(nextStop) + '】駛去');
      return '<div class="oi-skirmish-card">' +
        '<h3 class="oi-skirmish-title">' + esc(tr.line_name) + '</h3>' +
        '<div style="font-size:0.86rem;color:var(--ink-sub);">' + transitCue + '</div>' +
        '<div class="oi-skirmish-grid">' +
        '<button type="button" class="oi-deed-btn" data-act="transit_alight_next"><strong>下一站停靠下車</strong><small>抵前方站口落腳</small></button>' +
        '<button type="button" class="oi-deed-btn" data-act="carriage_alight"><strong>招呼就地停靠</strong><small>當場改為步行</small></button>' +
        '</div></div>';
    }
    if (kind === 'waiting_transit' && view.waiting_transit) {
      var wt = view.waiting_transit;
      var wtLoc = wt.nearest_vehicle_loc || '途中';
      var wtSteps = typeof wt.stops_away === 'number' ? wt.stops_away : 1;
      return '<div class="oi-skirmish-card">' +
        '<h3 class="oi-skirmish-title">站牌候車待乘：' + esc(wt.line_name || '班車') + '</h3>' +
        '<div style="font-size:0.85rem;color:var(--ink-sub);">最近一班【' + esc(wt.nearest_vehicle_name || '班車') + '】現正行至【' + esc(wtLoc) + '】（距此 ' + esc(wtSteps) + ' 站）；進站自動付票登乘，離開站牌即取消。</div>' +
        '<div class="oi-skirmish-grid">' +
        '<button type="button" class="oi-deed-btn" data-act="cancel_waiting_transit"><strong>取消候車待乘</strong><small>離開站牌改回步行</small></button>' +
        '</div></div>';
    }
    if (kind === 'overland_walk' && view.overland_walk) {
      var ow = view.overland_walk;
      var destLabel = ow.target_cell_title || ow.target_name || '前方地界';
      return '<div class="oi-overland-bar">' +
        '<div class="oi-overland-info">' +
          '<div class="oi-overland-title">徒步行旅：' + (ow.dir ? ('往' + esc(ow.dir) + ' · ') : '') + esc(destLabel) + '</div>' +
          '<div class="oi-overland-cue">' + esc(ow.pace_cue || '正沿山海路途穩步前行') + '</div>' +
        '</div>' +
        '<button type="button" class="oi-overland-cancel" data-act="cancel_activity">停步折返</button>' +
      '</div>';
    }
    return '';
  }

  function renderSceneStage(view) {
    var sc = view.scene || {};
    var p = view.player || {};
    archiveHappenings(sc);

    // 1. 左上極薄地名膠囊＋異常體感微徽（健康無異時隱藏）
    var isIndoorNow = !!(sc.indoor || sc.dungeon);
    var placeTagEl = byId('oi-place-tag');
    if (placeTagEl) {
      placeTagEl.hidden = !isIndoorNow;
      if (isIndoorNow) {
        setTextIfChanged(placeTagEl, sc.dungeon ? '坑道' : '室內');
      }
    }
    setTextIfChanged(byId('oi-place-name'), sc.name || '銀鷗島');

    var cuePill = byId('oi-cue-pill');
    var cues = p.body_cues || [];
    if (cuePill) {
      if (cues.length > 0) {
        var tags = [];
        for (var ci = 0; ci < cues.length; ci++) {
          var tg = shortBodyCueTag(cues[ci]);
          if (tags.indexOf(tg) < 0) tags.push(tg);
        }
        cuePill.hidden = false;
        setTextIfChanged(cuePill, tags.join('・'));
      } else {
        cuePill.hidden = true;
      }
    }

    // 2. 底欄微徽點（此處有活群戲或隨身線索；自身有未讀離線回顧）
    var leadHtml = buildLeadHtml(view);
    var haps = sc.happenings || [];
    var dotHere = byId('oi-dot-here');
    if (dotHere) dotHere.hidden = !(haps.length > 0 || !!leadHtml);
    var offInfo = p.offline || {};
    var offDiary = offInfo.diary || [];
    var dotSelf = byId('oi-dot-self');
    if (dotSelf) dotSelf.hidden = !(offInfo.unread_recap && offDiary.length > 0);

    // 3. 高優先單槽狀態卡＋次態折疊膠囊（戰鬥 ＞ 乘車 ＞ 候車 ＞ 徒步）
    var activeStates = [];
    if (view.skirmish) activeStates.push({ kind: 'skirmish', label: '⚔ 戰鬥中' });
    if (view.transit) activeStates.push({ kind: 'transit', label: '🐎 乘車操作' });
    if (view.waiting_transit) activeStates.push({ kind: 'waiting_transit', label: '🚏 候車中' });
    if (view.overland_walk) activeStates.push({ kind: 'overland_walk', label: '🚶 徒步中' });

    var priSlot = byId('oi-priority-slot');
    var subBar = byId('oi-subtitle-bar');
    if (activeStates.length > 0) {
      var primary = activeStates[0];
      if (appState.priorityOverride) {
        var foundOv = activeStates.find(function (s) { return s.kind === appState.priorityOverride; });
        if (foundOv) primary = foundOv;
        else appState.priorityOverride = null;
      }
      var secChips = activeStates.filter(function (s) { return s.kind !== primary.kind; }).map(function (s) {
        return '<button type="button" class="oi-priority-chip" data-priority-pick="' + esc(s.kind) + '">切換：' + esc(s.label) + '</button>';
      }).join('');
      var secRow = secChips ? ('<div class="oi-priority-secondary-row">' + secChips + '</div>') : '';
      priSlot.hidden = false;
      setHtmlIfChanged(priSlot, secRow + renderPriorityCardHtml(primary.kind, view));
      if (subBar) {
        subBar.hidden = true;
        setHtmlIfChanged(subBar, '');
      }
      requestAnimationFrame(function () {
        var h = priSlot && !priSlot.hidden ? (priSlot.offsetHeight + 14) : 0;
        document.documentElement.style.setProperty('--oi-priority-h', h + 'px');
      });
    } else {
      appState.priorityOverride = null;
      if (priSlot) {
        priSlot.hidden = true;
        setHtmlIfChanged(priSlot, '');
      }
      document.documentElement.style.setProperty('--oi-priority-h', '0px');

      // 4. 底緣 1 行活字幕條（現場活群戲 ＞ 初抵地塊 1 句導語 ＞ 最新 1 筆氣息）
      if (subBar) {
        var rawBreaths = sc.breaths || [];
        var latestBreath = '';
        for (var bi = rawBreaths.length - 1; bi >= 0; bi--) {
          var bl = String(rawBreaths[bi] || '').trim();
          if (bl) { latestBreath = bl; break; }
        }
        var hp0 = haps.length > 0 ? haps[0] : null;
        var justArrived = sc.desc && appState.nodeArrivedAt && (Date.now() - appState.nodeArrivedAt < 5500);
        if (hp0) {
          subBar.hidden = false;
          subBar.classList.add('is-happening');
          if (appState.subtitleExpanded) {
            var optsHtml = (hp0.options || []).map(function (op) {
              if (op.act === 'open_talk') {
                return '<button type="button" class="oi-happening-btn" data-open-talk-token="' + esc(op.param || '') + '">' + esc(op.label) + '</button>';
              }
              return '<button type="button" class="oi-happening-btn" data-act="' + esc(op.act || '') + '" data-param="' + esc(op.param || '') + '">' + esc(op.label) + '</button>';
            }).join('');
            setHtmlIfChanged(
              subBar,
              '<div class="oi-subtitle-expanded">' +
                '<div class="oi-subtitle-exp-head"><span>💬 ' + esc(hp0.speaker || '眼前動靜') + '</span><span data-subtitle-collapse="1" style="cursor:pointer;">收合 ▾</span></div>' +
                '<div class="oi-subtitle-exp-body">' + esc(hp0.text || '') + '</div>' +
                (optsHtml ? ('<div class="oi-subtitle-exp-actions">' + optsHtml + '</div>') : '') +
              '</div>'
            );
          } else {
            setHtmlIfChanged(
              subBar,
              '<span class="oi-subtitle-badge">💬 ' + esc(hp0.speaker || '動靜') + '</span>' +
              '<span class="oi-subtitle-text">' + esc(hp0.text || '') + '</span>' +
              '<span class="oi-subtitle-cta">展開</span>'
            );
          }
        } else if (justArrived) {
          subBar.hidden = false;
          subBar.classList.remove('is-happening');
          var firstSent = String(sc.desc).split(/[。！？]/)[0] || String(sc.desc);
          setHtmlIfChanged(
            subBar,
            '<span class="oi-subtitle-badge">初抵</span>' +
            '<span class="oi-subtitle-text">' + esc(firstSent) + '。</span>' +
            '<span class="oi-subtitle-cta">此處</span>'
          );
        } else if (latestBreath) {
          subBar.hidden = false;
          subBar.classList.remove('is-happening');
          setHtmlIfChanged(
            subBar,
            '<span class="oi-subtitle-text">' + esc(latestBreath) + '</span>' +
            '<span class="oi-subtitle-cta">近事</span>'
          );
        } else {
          subBar.hidden = true;
          setHtmlIfChanged(subBar, '');
        }
      }
    }

    syncNavHighlight();
  }

  function syncNavHighlight() {
    var mapNav = {
      here: byId('oi-nav-here'),
      self: byId('oi-nav-self'),
      bag: byId('oi-nav-bag'),
      recap: byId('oi-nav-recap')
    };
    Object.keys(mapNav).forEach(function (k) {
      if (mapNav[k]) mapNav[k].classList.toggle('active', appState.activeSheet === k);
    });
  }

  function cleanExitPillLabel(ex) {
    var shortDest = String(ex.to_name || '').split('・').pop() || ex.to_name || '';
    var cleanDir = String(ex.dir || '').replace(/（[^）]*）/g, '').trim();
    if (!cleanDir || cleanDir === shortDest || cleanDir.indexOf(shortDest) >= 0 || shortDest.indexOf(cleanDir) >= 0) {
      return shortDest;
    }
    if (/^(訪|進)/.test(cleanDir) && (ex.to_kind === 'house' || ex.to_kind === 'house_vacant' || ex.to_kind === 'inn_room')) {
      return shortDest;
    }
    return cleanDir + ' · ' + shortDest;
  }

  function syncDrawerViewportInset() {
    var open = !!appState.activeSheet;
    var isDesktop = window.innerWidth >= 960;
    document.body.classList.toggle('oi-drawer-open', open && isDesktop);
    var inset = { right: 0, bottom: 0 };
    if (open) {
      if (isDesktop) {
        var sheetEl = byId('oi-bottom-sheet');
        inset.right = sheetEl ? Math.min(420, Math.max(320, sheetEl.offsetWidth || 380)) : 380;
      } else {
        var sheetMob = byId('oi-bottom-sheet');
        var priH = parseInt(getComputedStyle(document.documentElement).getPropertyValue('--oi-priority-h'), 10) || 0;
        inset.bottom = (sheetMob ? (sheetMob.offsetHeight || Math.round(window.innerHeight * 0.45)) : Math.round(window.innerHeight * 0.45)) + priH;
      }
    }
    if (outdoorMap5m && outdoorMap5m.setViewportInset) outdoorMap5m.setViewportInset(inset);
    if (indoorMap1m && indoorMap1m.setViewportInset) indoorMap1m.setViewportInset(inset);
  }

  /* ═══ 抽屜面板（此處／當面交談／自身／行囊木箱／近事） ═══ */
  function openTalkSheet(npcId, npcName, npcRole, isPlayer) {
    appState.activeSheet = 'talk';
    appState.talkNpc = { id: npcId, name: npcName, role: npcRole, isPlayer: !!isPlayer };
    byId('oi-sheet-backdrop').hidden = false;
    renderActiveSheet();
    syncNavHighlight();
    requestAnimationFrame(syncDrawerViewportInset);
    if (!isPlayer && (!appState.talkHistory[npcId] || !appState.talkHistory[npcId].length)) {
      sendTalkRequest('greet', '');
    }
  }

  function openObjectSheet(objectId) {
    appState.activeSheet = 'object';
    appState.activeObjectId = objectId;
    byId('oi-sheet-backdrop').hidden = false;
    renderActiveSheet();
    syncNavHighlight();
    requestAnimationFrame(syncDrawerViewportInset);
  }

  function inspectWorldProp(prop) {
    if (!prop) return;
    if (prop.liveObjectId) {
      openObjectSheet(prop.liveObjectId);
      return;
    }
    appState.activeSheet = 'world_prop';
    appState.activeProp = prop;
    byId('oi-sheet-backdrop').hidden = false;
    renderActiveSheet();
    syncNavHighlight();
    requestAnimationFrame(syncDrawerViewportInset);
  }

  function openInfoSheet(kind, forceOpen) {
    if (!forceOpen && appState.activeSheet === kind) {
      closeSheet();
      return;
    }
    appState.activeSheet = kind;
    byId('oi-sheet-backdrop').hidden = false;
    renderActiveSheet();
    syncNavHighlight();
    requestAnimationFrame(syncDrawerViewportInset);
  }

  function closeSheet() {
    appState.activeSheet = null;
    byId('oi-sheet-backdrop').hidden = true;
    syncNavHighlight();
    syncDrawerViewportInset();
  }

  function renderActiveSheet() {
    var titleEl = byId('oi-sheet-title');
    var bodyEl = byId('oi-sheet-body');
    var view = appState.view;
    if (!view || !appState.activeSheet) return;
    var p = view.player || {};

    if (appState.activeSheet === 'here') {
      var scH = view.scene || {};
      var crumbH = deriveRegionBreadcrumb(scH);
      titleEl.textContent = scH.name || '此處風物';

      // Body cues quick-action strip
      var cuesH = p.body_cues || [];
      var cuesHtmlH = cuesH.length > 0
        ? ('<div class="oi-body-cues" style="margin-bottom:8px;">' + cuesH.map(function (c) {
            var rowCls = 'oi-body-cue-row' + (c.kind === 'wound' ? ' is-wound' : '');
            var btnHtml = c.action
              ? ('<button type="button" class="oi-body-cue-btn" data-sheet-act="' + esc(c.action.id) + '" data-sheet-param="' + esc(c.action.param || '') + '">' + esc(c.action.label) + '</button>')
              : '';
            return '<div class="' + rowCls + '"><span>' + esc(c.text) + '</span>' + btnHtml + '</div>';
          }).join('') + '</div>')
        : '';

      var leadHtmlH = buildLeadHtml(view);
      var leadBlockH = leadHtmlH ? ('<div class="oi-lead-ribbon" style="margin-top:8px;">' + leadHtmlH + '</div>') : '';

      var hapsH = scH.happenings || [];
      var hapBlockH = (hapsH.length > 0 && !view.skirmish && !view.transit)
        ? ('<div class="oi-live-stage" style="margin:8px 0 10px;">' + hapsH.slice(0, 1).map(function (hp) {
            var cardCls = 'oi-happening-card' + (hp.kind === 'npc_duo_tension' ? ' is-tension' : '');
            var optsHtml = (hp.options || []).map(function (op) {
              if (op.act === 'open_talk') {
                return '<button type="button" class="oi-happening-btn" data-open-talk-token="' + esc(op.param || '') + '">' + esc(op.label) + '</button>';
              }
              return '<button type="button" class="oi-happening-btn" data-sheet-act="' + esc(op.act || '') + '" data-sheet-param="' + esc(op.param || '') + '">' + esc(op.label) + '</button>';
            }).join('');
            return '<article class="' + cardCls + '">' +
              '<div class="oi-happening-head">' + esc(hp.speaker || '眼前動靜') + '</div>' +
              '<p class="oi-happening-text">' + esc(hp.text || '') + '</p>' +
              (optsHtml ? ('<div class="oi-happening-actions">' + optsHtml + '</div>') : '') +
              '</article>';
          }).join('') + '</div>')
        : '';

      // 100% full people roster (visible npcs + crowd_overflow — NEVER drops NPC #15+)
      var allPeople = (scH.npcs || []).concat(scH.crowd_overflow || []);
      var allObjs = scH.objects || [];
      var allExits = scH.exits || [];

      var curTab = appState.hereTab || 'people';
      if (curTab === 'people' && allPeople.length === 0 && allObjs.length > 0) curTab = 'objects';
      else if (curTab === 'people' && allPeople.length === 0 && allObjs.length === 0 && allExits.length > 0) curTab = 'doors';

      var tabContentHtml = '';
      if (curTab === 'people') {
        if (!allPeople.length) {
          tabContentHtml = '<div class="oi-here-empty">四下暫無旁人。</div>';
        } else {
          tabContentHtml = '<div class="oi-presence-people" style="margin:0;">' + allPeople.map(function (n) {
            var isStr = String(n.name || '').indexOf('陌生的') === 0;
            var shortRole = isStr ? (n.role || '') : ((n.peer && n.peer.phase_badge) ? n.peer.phase_badge : (n.role || ''));
            var subHtml = shortRole ? ('<span class="oi-person-tag">' + esc(shortRole) + '</span>') : '';
            return '<button type="button" class="oi-person-btn' + (isStr ? ' is-stranger' : '') + '" data-npc-id="' + esc(n.id) + '" data-npc-name="' + esc(n.name) + '" data-npc-role="' + esc(n.race + '・' + n.role) + '" data-is-player="' + (n.is_player ? '1' : '0') + '" title="' + esc(n.cue || '') + '">' +
              '<span class="oi-person-dot"></span>' +
              '<span class="oi-person-top">' + esc(n.name) + '</span>' +
              subHtml +
              '</button>';
          }).join('') + '</div>';
        }
      } else if (curTab === 'objects') {
        if (!allObjs.length) {
          tabContentHtml = '<div class="oi-here-empty">眼前沒有可細看的物件或站牌。</div>';
        } else {
          tabContentHtml = '<div class="oi-here-list">' + allObjs.map(function (ob) {
            var isNotice = /碑|木欄|站牌|告示|牌|急收/.test(ob.name || '');
            return '<button type="button" class="oi-deed-btn" data-object-id="' + esc(ob.object_id) + '" style="width:100%;' + (isNotice ? 'border-left-color:var(--accent-gold);' : '') + '">' +
              '<strong>' + esc(ob.name) + '</strong>' +
              '<small>' + esc(ob.cue || ob.desc || '點擊檢視互動') + '</small>' +
              '</button>';
          }).join('') + '</div>';
        }
      } else {
        if (!allExits.length) {
          tabContentHtml = '<div class="oi-here-empty">此處暫無可通行的門戶。</div>';
        } else {
          tabContentHtml = '<div class="oi-doors-grid">' + allExits.map(function (ex) {
            var lbl = cleanExitPillLabel(ex);
            return '<button type="button" class="oi-door-chip" data-move-to="' + esc(ex.to) + '" title="' + esc(ex.ambient_cue || ex.to_name) + '">' +
              esc(lbl) + '</button>';
          }).join('') + '</div>';
        }
      }

      bodyEl.innerHTML =
        '<div class="oi-here-summary">' +
          (crumbH ? ('<div class="oi-here-crumb">' + esc(crumbH) + '</div>') : '') +
          '<p class="oi-here-desc">' + esc(scH.desc || '') + '</p>' +
          leadBlockH +
        '</div>' +
        cuesHtmlH +
        hapBlockH +
        '<div class="oi-here-tabs">' +
          '<button type="button" class="oi-here-tab' + (curTab === 'people' ? ' active' : '') + '" data-here-tab="people">人物 (' + allPeople.length + ')</button>' +
          '<button type="button" class="oi-here-tab' + (curTab === 'objects' ? ' active' : '') + '" data-here-tab="objects">物件 (' + allObjs.length + ')</button>' +
          '<button type="button" class="oi-here-tab' + (curTab === 'doors' ? ' active' : '') + '" data-here-tab="doors">門戶 (' + allExits.length + ')</button>' +
        '</div>' +
        tabContentHtml;
      return;
    }

    if (appState.activeSheet === 'talk' && appState.talkNpc) {
      var npc = appState.talkNpc;
      titleEl.textContent = npc.name + '（' + npc.role + '）';
      var hist = appState.talkHistory[npc.id] || [];
      var bubbles = hist.map(function (item) {
        var cls = 'oi-talk-bubble ' + (item.kind || 'npc');
        return '<div class="' + cls + '">' + esc(item.text) + '</div>';
      }).join('');
      if (!bubbles) {
        bubbles = npc.isPlayer
          ? '<div class="oi-talk-bubble">對方是同在此處的旅人，可直接開口傳話（加前綴〔矮人語〕／〔精靈語〕可母語密談）、亮物談價或講定點到為止切磋。</div>'
          : '<div class="oi-talk-bubble">正在上前搭話……</div>';
      }
      var allScenePeople = ((view.scene && view.scene.npcs) || []).concat((view.scene && view.scene.crowd_overflow) || []);
      var liveEntry = null;
      for (var pi = 0; pi < allScenePeople.length; pi++) {
        if (allScenePeople[pi].id === npc.id) { liveEntry = allScenePeople[pi]; break; }
      }
      var peer = (liveEntry && liveEntry.peer) || {};
      var peerBtns = [];
      if (peer.in_skirmish) {
        peerBtns.push('<button type="button" class="oi-topic-chip" data-peer-act="peer_assist" data-peer-param="' + esc(npc.id) + '">拔刀相助迎擊' + esc(peer.in_skirmish) + '</button>');
      }
      if (peer.incoming_offer) {
        peerBtns.push('<button type="button" class="oi-topic-chip" data-peer-act="peer_accept_offer" data-peer-param="">點頭付 ' + esc(peer.incoming_offer.price_copper) + ' 銅接手【' + esc(peer.incoming_offer.item_name) + '】</button>');
      }
      var pacts = peer.open_pacts || [];
      for (var ci = 0; ci < pacts.length; ci++) {
        var pc = pacts[ci];
        if (pc.can_accept) {
          peerBtns.push('<button type="button" class="oi-topic-chip" data-peer-act="accept_pact" data-peer-param="' + esc(pc.contract_id) + '">接下託付（保付 ' + esc(pc.reward_copper) + ' 銅）</button>');
        } else if (pc.can_fulfill) {
          peerBtns.push('<button type="button" class="oi-topic-chip" data-peer-act="fulfill_pact" data-peer-param="' + esc(pc.contract_id) + '">當面交差領賞（' + esc(pc.reward_copper) + ' 銅）</button>');
        }
      }
      var goods = peer.tradable_goods || [];
      for (var gi = 0; gi < goods.length; gi++) {
        var gd = goods[gi];
        peerBtns.push('<button type="button" class="oi-topic-chip" data-peer-act="peer_buy_item" data-peer-param="' + esc(npc.id + '|' + gd.slug) + '">以 ' + esc(gd.ask_copper) + ' 銅購【' + esc(gd.name) + '】</button>');
      }
      peerBtns.push('<button type="button" class="oi-topic-chip" data-peer-act="propose_courier_pact" data-peer-param="' + esc(npc.id) + '">託人送家書予他（保付5銅）</button>');
      peerBtns.push('<button type="button" class="oi-topic-chip" data-peer-act="propose_escort_pact" data-peer-param="">徵求同行護衛（保付6銅）</button>');
      var sparLabel = peer.incoming_spar ? '拱手應戰切磋' : (npc.isPlayer ? '拱手邀約切磋' : '點到為止切磋');
      peerBtns.push('<button type="button" class="oi-topic-chip" data-peer-act="peer_spar" data-peer-param="' + esc(npc.id) + '">' + sparLabel + '</button>');

      var offerables = (p.backpack || []).filter(function (i) { return !i.is_voucher && i.count > 0; });
      var offerBarHtml = '';
      if (offerables.length > 0) {
        var optsHtml = offerables.map(function (it) {
          var fc = it.fair_copper || (it.is_vessel ? 14 : 5);
          return '<option value="' + esc(it.slug) + '" data-fair="' + esc(fc) + '">' + esc(it.name) + '（×' + esc(it.count) + '）</option>';
        }).join('');
        var defFair = offerables[0].fair_copper || (offerables[0].is_vessel ? 14 : 5);
        offerBarHtml =
          '<div style="display:flex;gap:6px;align-items:center;margin:6px 0;flex-wrap:wrap;">' +
          '<select id="oi-offer-slug" class="oi-talk-input" style="flex:1 1 150px;padding:6px 8px;">' + optsHtml + '</select>' +
          '<input type="number" id="oi-offer-price" class="oi-talk-input" min="1" max="500" value="' + esc(defFair) + '" style="width:76px;flex:0 0 auto;padding:6px 8px;" aria-label="報價銅幣">' +
          '<button type="button" class="oi-topic-chip" data-submit-offer="' + esc(npc.id) + '">亮物報價</button>' +
          '</div>';
      }

      var hasRubbing = (p.backpack || []).some(function (i) { return i.slug === 'stele_rubbing'; });
      var rubbingBtn = (!npc.isPlayer && hasRubbing)
        ? '<button type="button" class="oi-topic-chip" data-topic="show_rubbing">出示古碑拓片</button>'
        : '';
      var dynTopicsHtml = (!npc.isPlayer && Array.isArray(peer.dynamic_topics) && peer.dynamic_topics.length > 0)
        ? peer.dynamic_topics.map(function (dt) {
            return '<button type="button" class="oi-topic-chip" data-topic="' + esc(dt.topic) + '">' + esc(dt.label) + '</button>';
          }).join('')
        : '';
      var npcTopicRow = npc.isPlayer ? '' : (
        dynTopicsHtml +
        '<button type="button" class="oi-topic-chip" data-topic="work">打聽活計與價目</button>' +
        '<button type="button" class="oi-topic-chip" data-topic="rumor">探聽北林與渡口風聲</button>' +
        '<button type="button" class="oi-topic-chip" data-topic="learn_lang">請教幾句日常母語</button>' +
        rubbingBtn
      );

      var liveDeeds = (liveEntry && liveEntry.deeds) || [];
      var counterDeedsHtml = liveDeeds.length > 0
        ? ('<div class="oi-counter-deeds">' + liveDeeds.map(function (d) {
            return '<button type="button" class="oi-deed-btn" data-sheet-act="' + esc(d.id) + '" data-sheet-param="' + esc(d.param || '') + '">' +
              '<strong>' + esc(d.label) + '</strong>' +
              '<small>' + esc(d.sub || '') + '</small></button>';
          }).join('') + '</div>')
        : '';

      bodyEl.innerHTML =
        counterDeedsHtml +
        '<div class="oi-talk-log" id="oi-talk-log">' + bubbles + '</div>' +
        '<div class="oi-talk-topics">' +
        npcTopicRow +
        peerBtns.join('') +
        '</div>' +
        offerBarHtml +
        '<form class="oi-talk-form" id="oi-talk-form">' +
        '<input type="text" class="oi-talk-input" id="oi-talk-input" maxlength="80" autocomplete="off" placeholder="直接輸入你想對他說的話……">' +
        '<button type="submit" class="oi-btn oi-btn-primary" style="flex:0 0 auto;">開口</button>' +
        '</form>';

      var logEl = byId('oi-talk-log');
      if (logEl) logEl.scrollTop = logEl.scrollHeight;
      return;
    }

    if (appState.activeSheet === 'object') {
      var sceneObjs = (view.scene && view.scene.objects) || [];
      var curObj = null;
      for (var obi = 0; obi < sceneObjs.length; obi++) {
        if (sceneObjs[obi].object_id === appState.activeObjectId) {
          curObj = sceneObjs[obi];
          break;
        }
      }
      if (!curObj) {
        closeSheet();
        return;
      }
      titleEl.textContent = curObj.name;
      var objOpts = curObj.options || [];
      var optsListHtml = objOpts.map(function (op) {
        return '<button type="button" class="oi-deed-btn" data-sheet-act="' + esc(op.id) + '" data-sheet-param="' + esc(op.param || '') + '" data-close-on-ok="1" style="width:100%;">' +
          '<strong>' + esc(op.label) + '</strong>' +
          '<small>' + esc(op.sub || '') + '</small></button>';
      }).join('');
      bodyEl.innerHTML =
        '<div class="oi-kv-list">' +
        '<div class="oi-kv-card"><div style="line-height:1.65;color:var(--ink-main);">' + esc(curObj.desc || curObj.cue || '') + '</div></div>' +
        optsListHtml +
        '</div>';
      return;
    }

    if (appState.activeSheet === 'world_prop') {
      var curProp = appState.activeProp;
      if (!curProp) {
        closeSheet();
        return;
      }
      titleEl.textContent = curProp.label || '路邊物件';
      var kindTag = curProp.kindLabel || '地標物件';
      if (curProp.vehicle) {
        var veh = curProp.vehicle;
        var signboards = (view.scene && view.scene.transit_signboards) || [];
        var matchedSb = null;
        for (var sbi = 0; sbi < signboards.length; sbi++) {
          if (signboards[sbi] && signboards[sbi].line_id === veh.line_id) {
            matchedSb = signboards[sbi];
            break;
          }
        }
        var boardHtml = '';
        if (!view.transit && !view.skirmish && matchedSb) {
          var alreadyWaitingHere = !!(view.waiting_transit && view.waiting_transit.line_id === veh.line_id);
          if (alreadyWaitingHere) {
            boardHtml =
              '<div style="margin-top:10px;">' +
              '<button type="button" class="oi-deed-btn" data-sheet-act="cancel_waiting_transit" data-sheet-param="" data-close-on-ok="1">' +
              '<strong>已在本站候車待乘中（點此取消）</strong>' +
              '<small>車船實際進站將自動付票登乘；自行走離站牌亦會取消</small>' +
              '</button></div>';
          } else {
            boardHtml =
              '<div style="margin-top:10px;">' +
              '<button type="button" class="oi-deed-btn" data-sheet-act="board_transit" data-sheet-param="' + esc(veh.line_id) + '" data-close-on-ok="1">' +
              '<strong>' + (matchedSb.at_node_now ? '立即登乘【' + esc(veh.name_zh) + '】' : '站牌候車待乘此班線') + ' · ' + esc(veh.fare_copper || 2) + ' 枚銅幣</strong>' +
              '<small>' + esc(matchedSb.at_node_now ? (matchedSb.status_zh || '正停靠本站') : ((matchedSb.status_zh || '行進中') + '（進站自動登乘，不瞬移拉車）')) + '</small>' +
              '</button></div>';
          }
        }
        bodyEl.innerHTML =
          '<div class="oi-kv-list">' +
          '<div class="oi-kv-card">' +
          '<div style="font-size:0.82rem;color:var(--ink-sub);margin-bottom:6px;">' + esc(kindTag) + '</div>' +
          '<div style="line-height:1.7;color:var(--ink-main);">' +
          '<div><b>目前位置：</b>' + esc(veh.node_name || '途中') + '</div>' +
          '<div><b>前行方向：</b>往' + esc(veh.dest_name || '終點') + (veh.next_node_name ? '（下一站：' + esc(veh.next_node_name) + '）' : '') + '</div>' +
          '<div><b>裝載貨箱：</b>' + (veh.cargo_crates > 0 ? esc(veh.cargo_crates + ' 箱' + (veh.cargo_summary ? '・' + veh.cargo_summary : '')) : '空艙待載') + '</div>' +
          '<div><b>在乘人數：</b>' + esc(veh.passenger_count || 0) + ' 位 ｜ <b>票價：</b>' + esc(veh.fare_copper || 2) + ' 枚銅幣</div>' +
          (veh.route_blocked ? '<div style="margin-top:6px;color:var(--danger-ink);">前方河谷木橋沖毀，車隊暫時受阻</div>' : '') +
          '</div>' + boardHtml + '</div></div>';
        return;
      }
      var descTxt = curProp.liveObjectCue || curProp.desc || '風化已久的石刻地標靜靜立在路畔。';
      bodyEl.innerHTML =
        '<div class="oi-kv-list">' +
        '<div class="oi-kv-card">' +
        '<div style="font-size:0.82rem;color:var(--ink-sub);margin-bottom:6px;">' + esc(kindTag) + '</div>' +
        '<div style="line-height:1.7;color:var(--ink-main);">' + esc(descTxt) + '</div>' +
        '</div></div>';
      return;
    }

    if (appState.activeSheet === 'self') {
      titleEl.textContent = p.name + '・' + p.race;
      var w = p.weapon || {};
      var langsHtml = (p.languages || []).map(function (l) {
        return '<div class="oi-item-row"><span>' + esc(l.name) + '</span><span style="color:var(--ink-sub);">' + esc(l.tier) + '</span></div>';
      }).join('');
      var offInfoS = p.offline || {};
      var offDiaryS = offInfoS.diary || [];
      var unreadRecapCard = (offInfoS.unread_recap && offDiaryS.length > 0)
        ? ('<div class="oi-kv-card" style="border-left:3px solid var(--accent-jade);">' +
          '<div style="display:flex;justify-content:space-between;align-items:center;gap:8px;margin-bottom:6px;">' +
          '<strong style="color:var(--accent-jade);">暫離期間經歷回顧（' + esc(offInfoS.current_label || '') + '）</strong>' +
          '<button type="button" class="oi-happening-btn" data-sheet-act="dismiss_offline_recap" data-sheet-param="">收妥見聞</button>' +
          '</div>' +
          offDiaryS.slice(-3).map(function (ln) {
            return '<div style="font-size:0.86rem;line-height:1.58;color:var(--ink-main);margin-top:4px;">' + esc(ln) + '</div>';
          }).join('') + '</div>')
        : '';
      bodyEl.innerHTML =
        '<div class="oi-kv-list">' +
        unreadRecapCard +
        '<div class="oi-kv-card"><strong>外貌與體態</strong><div style="margin-top:4px;color:var(--ink-sub);">' + esc(p.appearance) + ' ｜ ' + esc(p.vibe) + '</div>' +
        (p.temper_cue ? '<div style="margin-top:4px;font-size:0.86rem;color:var(--ink-sub);">' + esc(p.temper_cue) + '</div>' : '') +
        (p.wound ? '<div style="margin-top:6px;color:var(--danger-ink);">傷勢：' + esc(p.wound) + '</div>' : '') +
        '</div>' +
        '<div class="oi-kv-card"><strong>隨身兵刃與全身多部位工具</strong>' +
        '<div style="margin-top:6px;font-size:0.9rem;"><b>雙手所持：</b>' + esc(w.name) +
        (w.rune ? '（已鑲【' + esc(w.rune) + '】）' : '') + '</div>' +
        '<div style="margin-top:2px;font-size:0.84rem;color:var(--ink-sub);">' + esc(w.provenance) + ' ｜ 器況：' + esc(w.wear) + ' ｜ 手感：' + esc(w.grip) + '</div>' +
        (function () {
          var bg = p.body_gear || {};
          var slotDefs = [
            { key: 'arms', label: '雙臂護具', empty: '未穿戴（硬撼重甲時手腕易受反震）' },
            { key: 'feet', label: '足腿靴履', empty: '未穿戴（野外山路與涉水耗力較重）' },
            { key: 'torso', label: '軀幹背負', empty: '未背負採集背架（跨城僅宜帶樣品）' }
          ];
          return slotDefs.map(function (sd) {
            var pc = bg[sd.key];
            if (!pc) {
              return '<div style="margin-top:6px;font-size:0.85rem;color:var(--ink-muted);"><b>' + sd.label + '：</b>' + sd.empty + '</div>';
            }
            var repairBtn = pc.needs_repair
              ? '<button type="button" class="oi-icon-btn" data-sheet-act="repair_body_gear" data-sheet-param="' + sd.key + '" style="flex:0 0 auto;margin-right:4px;">修補</button>'
              : '';
            var wearLine = pc.wear_label ? (' ｜ 器況：' + esc(pc.wear_label)) : '';
            return '<div style="margin-top:6px;padding-top:6px;border-top:1px dashed var(--border-line);display:flex;justify-content:space-between;align-items:flex-start;gap:8px;">' +
              '<div style="font-size:0.85rem;"><b>' + sd.label + '：</b>' + esc(pc.name) +
              '<div style="font-size:0.79rem;color:var(--ink-sub);margin-top:2px;">' + esc(pc.sense) + wearLine + '</div></div>' +
              '<span style="display:flex;flex:0 0 auto;">' + repairBtn +
              '<button type="button" class="oi-icon-btn" data-sheet-act="unequip_body_gear" data-sheet-param="' + sd.key + '" style="flex:0 0 auto;">卸下</button></span>' +
              '</div>';
          }).join('') +
          (bg.bulk_sense ? '<div style="margin-top:6px;font-size:0.8rem;color:var(--ink-sub);">負重體感：' + esc(bg.bulk_sense) + '</div>' : '');
        })() +
        (p.mastery ? '<div style="margin-top:6px;font-size:0.86rem;color:var(--accent-jade);">歷練成相：' + esc(p.mastery) + '</div>' : '') +
        '</div>' +
        (function () {
          var ep = p.eight_phases || {};
          var mList = ep.martial || [];
          var cList = ep.craft || [];
          if (!mList.length && !cList.length) return '';
          var mHtml = mList.map(function (r) {
            var writeBtn = ep.can_author_manual
              ? '<button type="button" class="oi-icon-btn" data-sheet-act="write_martial_manual" data-sheet-param="' + esc(r.slot_code) + '" style="flex:0 0 auto;">著譜手札</button>'
              : '';
            return '<div style="margin-top:8px;padding-top:8px;border-top:1px dashed var(--border-line);">' +
              '<div style="display:flex;justify-content:space-between;align-items:center;gap:8px;">' +
              '<div style="font-size:0.88rem;"><b>' + esc(r.slot_label) + '・【' + esc(r.formal_name) + '】</b></div>' +
              writeBtn +
              '</div>' +
              '<div style="font-size:0.78rem;color:var(--accent-jade);margin-top:2px;">' + esc(r.specialty) + ' ｜ ' + esc(r.comp_note) + '</div>' +
              '<div style="font-size:0.78rem;color:var(--ink-sub);margin-top:2px;">碎招：' + esc(r.chain) + '（' + esc(r.turn_branch) + '）</div>' +
              '</div>';
          }).join('');
          var cHtml = cList.map(function (r) {
            return '<div style="margin-top:5px;font-size:0.82rem;color:var(--ink-sub);"><b>' + esc(r.slot_label) + '・【' + esc(r.formal_name) + '】</b> — ' + esc(r.chain) + '</div>';
          }).join('');
          var studied = ep.studied_manuals || [];
          var studiedHtml = studied.length
            ? ('<div style="margin-top:6px;font-size:0.8rem;color:var(--accent-main);">已參悟手札：' + esc(studied.join('、')) + '</div>')
            : '';
          return '<div class="oi-kv-card"><strong>個人之相與自然成相（臨陣四武相 × 百工四藝相）</strong>' +
            (ep.bone_sense ? '<div style="margin-top:4px;font-size:0.82rem;color:var(--ink-sub);">先天骨相：' + esc(ep.bone_sense) + '</div>' : '') +
            studiedHtml +
            mHtml +
            '<div style="margin-top:10px;padding-top:8px;border-top:1px solid var(--border-line);"><b style="font-size:0.84rem;">百工四藝相（採獵・鍛造・庖廚・行旅）</b>' + cHtml + '</div>' +
            '</div>';
        })() +
        '<div class="oi-kv-card"><strong>住宿與契約</strong><div style="margin-top:4px;font-size:0.88rem;color:var(--ink-sub);">' +
        '二樓宿房剩餘：' + esc(p.inn_nights_left || 0) + ' 宿 ｜ 逾時搜救契：' + (p.rescue_pact ? '已登記生效' : '未登記') +
        (p.owned_house_node ? ' ｜ 已置辦自有屋舍' : '') + '</div></div>' +
        (function () {
          var ls = p.lifestyle || {};
          var furn = ls.furnishings || [];
          var plots = ls.my_plots || [];
          var hc = p.hunt_clue || {};
          var plotsHtml = plots.length
            ? ('<div style="margin-top:6px;padding-top:6px;border-top:1px dashed var(--border-line);font-size:0.82rem;"><b>名下田壟與藥圃：</b>' +
                plots.map(function (pl) {
                  return '<div style="margin-top:3px;color:var(--ink-sub);">・【' + esc(pl.node_name) + '】' + esc(pl.stage_sense) + '</div>';
                }).join('') + '</div>')
            : '';
          var huntHtml = hc.active
            ? ('<div style="margin-top:6px;padding-top:6px;border-top:1px dashed var(--border-line);font-size:0.82rem;color:var(--accent-main);"><b>荒野巨獸追獵線索：</b>' + esc(hc.beast_title || '') + '【' + esc(hc.beast_name || '') + '】— ' + esc(hc.next_hint || '') + '</div>')
            : '';
          return '<div class="oi-kv-card"><strong>起居日常與居所佈置</strong>' +
            '<div style="margin-top:4px;font-size:0.84rem;color:var(--ink-sub);"><b>身上穿搭：</b>' + esc(ls.outfit_name || '海風舊斗篷與粗麻行裝') + '</div>' +
            '<div style="margin-top:3px;font-size:0.82rem;color:var(--ink-sub);"><b>身面清爽：</b>' + esc(ls.cleanliness_sense || '') + '</div>' +
            '<div style="margin-top:3px;font-size:0.82rem;color:var(--ink-sub);"><b>今日飲食：</b>' + esc(ls.meal_sense || '') + '</div>' +
            '<div style="margin-top:3px;font-size:0.82rem;color:var(--ink-sub);"><b>居所陳設：</b>' + (furn.length ? esc(furn.join('、')) : '尚無額外木作陳設（可於市集木作坊添置）') + '</div>' +
            plotsHtml + huntHtml + '</div>';
        })() +
        (function () {
          var off = p.offline || {};
          var opts = off.options || [];
          if (!opts.length) return '';
          return '<div class="oi-kv-card"><strong>暫離／離線自主行事方針（目前：' + esc(off.current_label || '客房歇息養傷') + '）</strong>' +
            '<div class="oi-policy-grid">' +
            opts.map(function (o) {
              return '<button type="button" class="oi-policy-btn' + (o.active ? ' active' : '') + '" data-sheet-act="set_offline_policy" data-sheet-param="' + esc(o.id) + '">' +
                '<strong>' + esc(o.label) + '</strong><small>' + esc(o.desc) + '</small></button>';
            }).join('') +
            '</div></div>';
        })() +
        '<div class="oi-kv-card"><strong>略通的各族言語</strong>' + langsHtml + '</div>' +
        '<button type="button" class="oi-btn" id="oi-btn-logout" style="width:100%;margin-top:4px;">暫別海港（登出帳號）</button>' +
        '</div>';
      return;
    }

    if (appState.activeSheet === 'bag') {
      titleEl.textContent = '隨身行囊與宿房木箱';
      var sc = view.scene || {};
      var canUseLocker = (sc.kind === 'inn_room' && (p.inn_nights_left || 0) > 0) || (p.owned_house_node && p.owned_house_node === sc.node_id);
      var bagItems = p.backpack || [];
      var bagHtml = bagItems.length
        ? bagItems.map(function (it) {
            var eatBtn = it.slug === 'rye_bread'
              ? '<button type="button" class="oi-icon-btn" data-sheet-act="eat_ration" data-sheet-param="" style="margin-right:4px;">取食</button>'
              : '';
            var dropCrateBtn = it.slug === 'dock_cargo_crate'
              ? '<button type="button" class="oi-icon-btn" data-sheet-act="cancel_activity" data-sheet-param="" style="margin-right:4px;">卸在腳邊</button>'
              : '';
            var equipBtn = it.is_vessel
              ? '<button type="button" class="oi-icon-btn" data-equip-slug="' + esc(it.slug) + '" style="margin-right:4px;">換握上手</button>'
              : (it.is_gear
                ? '<button type="button" class="oi-icon-btn" data-sheet-act="equip_body_gear" data-sheet-param="' + esc(it.slug) + '" style="margin-right:4px;">穿戴上身</button>'
                : (it.is_manual
                  ? '<button type="button" class="oi-icon-btn" data-sheet-act="study_martial_manual" data-sheet-param="' + esc(it.slug) + '" style="margin-right:4px;">研讀參悟</button>'
                  : (it.is_outfit
                    ? '<button type="button" class="oi-icon-btn" data-sheet-act="change_outfit" data-sheet-param="' + esc(it.slug) + '" style="margin-right:4px;">換穿上身</button>'
                    : '')));
            var lockBtn = (canUseLocker && !it.is_voucher)
              ? '<button type="button" class="oi-icon-btn" data-store-slug="' + esc(it.slug) + '">鎖入木箱</button>'
              : '';
            var tag = it.is_voucher ? '（隨身憑據）' : (it.is_unclaimed ? '（拾遺未報備）' : (it.is_vessel ? '（落款器物）' : (it.is_gear ? '（多部位裝備）' : (it.is_manual ? '（功法手札）' : (it.is_outfit ? '（隨身成衣）' : '')))));
            return '<div class="oi-item-row"><span>' + esc(it.name) + ' × ' + esc(it.count) + ' <small style="color:var(--ink-muted);">' + esc(tag) + '</small></span><span>' + eatBtn + dropCrateBtn + equipBtn + lockBtn + '</span></div>';
          }).join('')
        : '<div style="color:var(--ink-muted);font-size:0.9rem;padding:6px 0;">背囊裡目前空空如也。</div>';

      var lockerItems = p.inn_locker || [];
      var lockerHtml = lockerItems.length
        ? lockerItems.map(function (it) {
            var takeBtn = canUseLocker
              ? '<button type="button" class="oi-icon-btn" data-take-slug="' + esc(it.slug) + '">取出隨身</button>'
              : '';
            return '<div class="oi-item-row"><span>' + esc(it.name) + ' × ' + esc(it.count) + '</span>' + takeBtn + '</div>';
          }).join('')
        : '<div style="color:var(--ink-muted);font-size:0.9rem;padding:6px 0;">床頭厚木箱目前沒有存放貨品。</div>';

      var fieldRecipes = (p.body_gear && p.body_gear.field_recipes) || [];
      var fieldCraftHtml = fieldRecipes.length
        ? ('<div class="oi-kv-card"><strong>就地綁製初階工具與護具（零工坊門檻）</strong>' +
          '<div style="font-size:0.8rem;color:var(--ink-sub);margin:4px 0 8px;">城外河灘林緣可徒手拾撿硬石、枯枝與韌藤，隨手綁成生存工具與護具。</div>' +
          '<div class="oi-policy-grid">' +
          fieldRecipes.map(function (rc) {
            return '<button type="button" class="oi-policy-btn' + (rc.ready ? ' active' : '') + '" data-sheet-act="field_bind_craft" data-sheet-param="' + esc(rc.id) + '">' +
              '<strong>' + esc(rc.name) + ' <small style="display:inline;font-weight:400;">(' + esc(rc.slot) + ')</small></strong>' +
              '<small>' + (rc.ready ? '料齊・點擊就地綁製' : ('需：' + esc(rc.need))) + '</small></button>';
          }).join('') +
          '</div></div>')
        : '';

      bodyEl.innerHTML =
        '<div class="oi-kv-list">' +
        '<div class="oi-kv-card"><strong>懷中錢袋：' + esc(p.copper || 0) + ' 枚銅幣</strong>' +
        '<div style="font-size:0.83rem;color:var(--ink-sub);margin-top:4px;">重要採集貨品可在進入深山前鎖入二樓宿房厚木箱保管。</div></div>' +
        '<div class="oi-kv-card"><strong>肩上背囊</strong>' + bagHtml + '</div>' +
        fieldCraftHtml +
        '<div class="oi-kv-card"><strong>宿房床頭厚木箱' + (canUseLocker ? '（可存取）' : '（回二樓宿房可開啟）') + '</strong>' + lockerHtml + '</div>' +
        '</div>';
      return;
    }

    if (appState.activeSheet === 'recap') {
      titleEl.textContent = '行旅生平與近事錄';
      var selfBioHtml = p.self_bio
        ? ('<div class="oi-kv-card" style="margin-bottom:12px;border-left:3px solid var(--accent-main);">' +
          '<strong>個人生平小傳</strong>' +
          String(p.self_bio).split('\n\n').map(function (para) {
            return '<p style="margin-top:8px;line-height:1.85;text-indent:2em;color:var(--ink-main);">' + esc(para) + '</p>';
          }).join('') + '</div>')
        : '';
      var offDiaryList = (p.offline && p.offline.diary) || [];
      var offDiaryHtml = offDiaryList.length
        ? ('<div class="oi-kv-card" style="margin-bottom:12px;border-left:3px solid var(--accent-jade);">' +
          '<strong>暫離期間自主經歷錄</strong>' +
          offDiaryList.slice().reverse().map(function (dline) {
            return '<div style="margin-top:6px;line-height:1.65;color:var(--ink-main);">' + esc(dline) + '</div>';
          }).join('') + '</div>')
        : '';
      var hapArchiveHtml = appState.happeningArchive.length
        ? ('<div class="oi-kv-card" style="margin-bottom:12px;border-left:3px solid var(--accent-gold);">' +
          '<strong>沿途聽聞與現場群戲</strong>' +
          appState.happeningArchive.slice().reverse().map(function (h) {
            return '<div style="margin-top:7px;line-height:1.6;color:var(--ink-main);">' +
              '<small style="color:var(--accent-main);font-weight:700;">' + esc(h.speaker) + (h.nodeName ? (' · ' + esc(h.nodeName)) : '') + '</small>' +
              '<div>' + esc(h.text) + '</div></div>';
          }).join('') + '</div>')
        : '';
      var lines = ((view.scene && view.scene.breaths) || []).slice().reverse();
      bodyEl.innerHTML = selfBioHtml + offDiaryHtml + hapArchiveHtml + lines.map(function (l) {
        return '<div class="oi-kv-card" style="margin-bottom:8px;line-height:1.6;">' + esc(l) + '</div>';
      }).join('');
      return;
    }

    if (appState.activeSheet === 'scroll' && appState.scrollData) {
      var sd = appState.scrollData;
      var art = sd.article || {};
      titleEl.textContent = sd.mode === 'annals' ? '海峽與蒼淵兵燹抄本' : '廣場鎮志與開埠石碑';
      var tabsHtml = (sd.catalog || []).map(function (it) {
        var activeStyle = it.id === sd.selected_id
          ? 'background:var(--accent-main);color:#fff;border-color:var(--accent-main);'
          : '';
        return '<button type="button" class="oi-icon-btn" data-scroll-mode="' + esc(sd.mode) + '" data-scroll-id="' + esc(it.id) + '" style="margin:0 5px 6px 0;' + activeStyle + '">' + esc(it.title_zh) + '</button>';
      }).join('');
      var parasHtml = (art.paragraphs || []).map(function (para) {
        return '<p style="margin-top:12px;line-height:1.95;text-indent:2em;text-align:justify;">' + esc(para) + '</p>';
      }).join('');
      bodyEl.innerHTML =
        '<div style="margin-bottom:10px;display:flex;flex-wrap:wrap;">' + tabsHtml + '</div>' +
        '<div class="oi-kv-card" style="padding:16px 18px;">' +
        '<div style="font-size:1.15rem;font-weight:700;margin-bottom:4px;">' + esc(art.title_zh || '') + '</div>' +
        '<div style="font-size:0.84rem;color:var(--ink-muted);margin-bottom:6px;">' + esc(art.era_zh || '') + ' ｜ ' + esc(art.carrier_zh || '') + '</div>' +
        parasHtml +
        '</div>';
    }
  }

  function openWorldScrollSheet(mode, targetId) {
    var qs = '?mode=' + encodeURIComponent(mode) + (targetId ? ('&id=' + encodeURIComponent(targetId)) : '');
    apiJson('/api/island/scroll' + qs, 'GET').then(function (res) {
      if (!res || !res.ok) return;
      appState.scrollData = res;
      openInfoSheet('scroll', true);
    });
  }

  function appendTalkLogIfOpen(npcId) {
    if (appState.activeSheet !== 'talk' || !appState.talkNpc || appState.talkNpc.id !== npcId) {
      return false;
    }
    var logEl = byId('oi-talk-log');
    if (!logEl) return false;
    var hist = appState.talkHistory[npcId] || [];
    var bubbles = hist.map(function (item) {
      var cls = 'oi-talk-bubble ' + (item.kind || 'npc');
      return '<div class="' + cls + '">' + esc(item.text) + '</div>';
    }).join('');
    setHtmlIfChanged(logEl, bubbles);
    logEl.scrollTop = logEl.scrollHeight;
    setTextIfChanged(byId('oi-sheet-title'), appState.talkNpc.name + '（' + appState.talkNpc.role + '）');
    return true;
  }

  function sendTalkRequest(topic, message) {
    if (!appState.talkNpc) return;
    var npcId = appState.talkNpc.id;
    if (!appState.talkHistory[npcId]) {
      appState.talkHistory[npcId] = [];
    }
    if (message) {
      appState.talkHistory[npcId].push({ kind: 'me', text: '你：「' + message + '」' });
      if (!appendTalkLogIfOpen(npcId)) {
        renderActiveSheet();
      }
    }
    apiJson('/api/island/talk', 'POST', {
      npc_id: npcId,
      topic: topic || 'chat',
      message: message || ''
    }).then(function (res) {
      if (!res || !res.ok) {
        showToast((res && res.msg) || '對方正忙著手頭活計');
        return;
      }
      if (res.npc_name && appState.talkNpc && appState.talkNpc.id === npcId) {
        appState.talkNpc.name = res.npc_name;
      }
      if (res.side_overheard) {
        appState.talkHistory[npcId].push({ kind: 'overheard', text: res.side_overheard });
      }
      var rawReply = String(res.reply || '').trim();
      if (res.is_peer_player) {
        if (rawReply) {
          appState.talkHistory[npcId].push({ kind: 'overheard', text: rawReply });
        }
      } else {
        var spName = res.npc_name || (appState.talkNpc && appState.talkNpc.name) || '街坊';
        var bubbleText = (rawReply.charAt(0) === '「' && rawReply.indexOf('」') > 0 && rawReply.indexOf(spName) > rawReply.indexOf('」'))
          ? rawReply
          : ('「' + rawReply.replace(/^[「『]+|[」』]+$/g, '') + '」' + spName + '應道。');
        appState.talkHistory[npcId].push({
          kind: 'npc',
          text: bubbleText
        });
      }
      if (res.lang_note) {
        showToast(res.lang_note);
      }
      if (res.view) {
        applyServerView(res.view, true);
      }
      if (appState.activeSheet === 'talk' && appState.talkNpc && appState.talkNpc.id === npcId) {
        if (!appendTalkLogIfOpen(npcId)) {
          renderActiveSheet();
        }
      }
    });
  }

  /* ═══ 零外部圖檔・全島單一無縫水彩古卷 Canvas2D 輿圖控制器 ═══ */
  function ensureCanvasElement(wrapEl, canvasId) {
    var existing = byId(canvasId);
    if (existing && existing.parentElement === wrapEl) return existing;
    wrapEl.innerHTML = '';
    var c = document.createElement('canvas');
    c.id = canvasId;
    c.className = 'oi-map-canvas-el';
    c.setAttribute('role', 'img');
    c.setAttribute('aria-label', '銀鷗外島彩色水彩輿圖');
    wrapEl.appendChild(c);
    return c;
  }

  function isCurrentCellInTown(m) {
    if (!m) return false;
    var towns = m.town_micro_maps || {};
    return Object.keys(towns).some(function (k) {
      return towns[k].cell_id === m.current_cell_id;
    });
  }

  var outdoorMap5m = null;
  var indoorMap1m = null;

  function talkToPersonById(pid) {
    var v = appState.view;
    var sc = (v && v.scene) || {};
    var people = (Array.isArray(sc.npcs) ? sc.npcs : []).concat(Array.isArray(sc.crowd_overflow) ? sc.crowd_overflow : []);
    var found = people.find(function (p) { return String(p.id || p.resident_id) === String(pid); });
    if (!found && indoorMap1m && typeof indoorMap1m.findVisibleActorById === 'function') {
      found = indoorMap1m.findVisibleActorById(pid);
    }
    if (!found && outdoorMap5m && typeof outdoorMap5m.findVisibleActorById === 'function') {
      found = outdoorMap5m.findVisibleActorById(pid);
    }
    if (found) {
      var roleText = (found.race ? (found.race + '・') : '') + (found.role || '');
      openTalkSheet(found.id || found.resident_id || String(pid), found.name || found.label || '旅人', roleText, !!found.is_player);
    }
  }

  function openObjectById(oid) {
    var sObjs = (appState.view && appState.view.scene && appState.view.scene.objects) || [];
    var foundObj = null;
    for (var oi2 = 0; oi2 < sObjs.length; oi2++) {
      if (sObjs[oi2].object_id === oid) { foundObj = sObjs[oi2]; break; }
    }
    if (!foundObj) return;
    if (foundObj.direct_action && foundObj.direct_action.id) {
      var daId = foundObj.direct_action.id;
      if (daId === 'open_scroll_stele') {
        openWorldScrollSheet('stele', '');
        return;
      }
      if (daId === 'open_scroll_annals') {
        openWorldScrollSheet('annals', '');
        return;
      }
      apiJson('/api/island/act', 'POST', {
        action: daId,
        param: foundObj.direct_action.param || ''
      }).then(function (res) {
        if (res && res.view) applyServerView(res.view);
        if (res && res.msg) showToast(res.msg);
        refreshMapData(false);
      });
      return;
    }
    openObjectSheet(oid);
  }

  function renderMapStage() {
    var shell = byId('oi-shell');
    if (shell && shell.hidden) return;
    var outWrap = byId('oi-outdoor-stage');
    var inWrap = byId('oi-indoor-stage');
    var v = appState.view;
    if (!outWrap || !inWrap || !v || !v.scene) return;

    var sc = v.scene;
    var isIndoor = !!(sc.indoor || sc.dungeon);
    appState.spaceMode = isIndoor ? 'indoor' : 'outdoor_5m';

    if (isIndoor) {
      if (window.Island5mEngine) window.Island5mEngine.syncFromServerView(v);
      if (outdoorMap5m && outdoorMap5m.setFrozen) outdoorMap5m.setFrozen(true);
      outWrap.hidden = true;
      inWrap.hidden = false;

      if (window.IslandIndoorEngine) {
        if (!indoorMap1m) {
          indoorMap1m = window.IslandIndoorEngine.mount(inWrap, {
            initialView: v,
            onMoveNode: function (nid) { moveNodeTo(nid); },
            onMoveIntent1m: sendMove1mIntent,
            onTalkPerson: talkToPersonById,
            onInspectObject: openObjectById
          });
          syncEngineWsFlag();
        } else {
          syncEngineWsFlag();
          if (indoorMap1m.setFrozen) indoorMap1m.setFrozen(false);
          indoorMap1m.updateView(v);
        }
      }
    } else {
      if (indoorMap1m && indoorMap1m.setFrozen) indoorMap1m.setFrozen(true);
      inWrap.hidden = true;
      outWrap.hidden = false;

      if (window.Island5mEngine) {
        if (!outdoorMap5m) {
          outdoorMap5m = window.Island5mEngine.mount(outWrap, {
            isModal: false,
            startOverview: false,
            initialView: v,
            onMoveNode: moveNodeTo,
            onMoveIntent5m: sendMove5mIntent,
            onTalkPerson: talkToPersonById,
            onInspectProp: inspectWorldProp
          });
          syncEngineWsFlag();
        } else {
          syncEngineWsFlag();
          if (outdoorMap5m.setFrozen) outdoorMap5m.setFrozen(false);
          outdoorMap5m.updateView(v);
        }
      }
    }
    syncDrawerViewportInset();
  }

  /* ═══ 全域事件委派與手機虛擬鍵盤貼齊 ═══ */
  function bindMainEvents() {
    setInterval(tickLocalIslandClock, 500);
    setInterval(pollIslandPulse, 2000);
    function markUserActivity() {
      appState.lastUserActivityAt = Date.now();
    }
    window.addEventListener('pointerdown', markUserActivity, { passive: true });
    window.addEventListener('keydown', markUserActivity, { passive: true });
    window.addEventListener('touchstart', markUserActivity, { passive: true });
    document.addEventListener('visibilitychange', function () {
      if (document.visibilityState === 'hidden') {
        appState.hiddenSince = Date.now();
        return;
      }
      if (document.visibilityState === 'visible') {
        if (expireIdleSessionIfNeeded('分頁切離超過 30 分鐘，請重新驗證通行。')) {
          return;
        }
        appState.hiddenSince = null;
        tickLocalIslandClock();
        if (appState.authed && islandSocket.shouldRun) {
          if (!islandSocket.connected) {
            islandSocket.attempt = 0;
            scheduleIslandSocketReconnect(true);
          } else if (Date.now() - islandSocket.lastRecvAt > 12000) {
            sendIslandWsJson({ type: 'resync' });
          }
        }
        pollIslandPulse();
      }
    });
    window.addEventListener('online', function () {
      if (appState.authed && islandSocket.shouldRun && !islandSocket.connected) {
        islandSocket.attempt = 0;
        scheduleIslandSocketReconnect(true);
      }
    });
    window.addEventListener('pagehide', function () {
      stopIslandSocket();
      if (appState.authed && navigator.sendBeacon) {
        navigator.sendBeacon('/api/island/leave', '{}');
      }
    });

    // 主舞台浮層與按鈕事件（地名膠囊、異常體感、單槽狀態卡、底緣活字幕條）
    byId('oi-shell').addEventListener('click', function (ev) {
      var placeBtn = ev.target.closest('#oi-place-pill');
      if (placeBtn) {
        openInfoSheet('here');
        return;
      }
      var cueBtn = ev.target.closest('#oi-cue-pill');
      if (cueBtn) {
        openInfoSheet('self');
        return;
      }
      var priPick = ev.target.closest('[data-priority-pick]');
      if (priPick) {
        appState.priorityOverride = priPick.getAttribute('data-priority-pick');
        if (appState.view) renderSceneStage(appState.view);
        return;
      }
      var subCollapse = ev.target.closest('[data-subtitle-collapse]');
      if (subCollapse) {
        ev.stopPropagation();
        appState.subtitleExpanded = false;
        if (appState.view) renderSceneStage(appState.view);
        return;
      }
      var openTalkBtn = ev.target.closest('[data-open-talk-token]');
      if (openTalkBtn) {
        ev.stopPropagation();
        talkToPersonById(openTalkBtn.getAttribute('data-open-talk-token'));
        return;
      }
      var actBtn = ev.target.closest('[data-act]');
      if (actBtn) {
        ev.stopPropagation();
        var act = actBtn.getAttribute('data-act');
        if (act === 'open_scroll_stele') { openWorldScrollSheet('stele', ''); return; }
        if (act === 'open_scroll_annals') { openWorldScrollSheet('annals', ''); return; }
        var actParam = actBtn.getAttribute('data-param') || '';
        apiJson('/api/island/act', 'POST', { action: act, param: actParam }).then(function (res) {
          if (res && res.view) applyServerView(res.view);
          if (res && res.msg && (!res.ok || act === 'intervene_vignette' || act === 'dismiss_offline_recap')) {
            showToast(res.msg);
          }
          refreshMapData(false);
        });
        return;
      }
      var subBar = ev.target.closest('#oi-subtitle-bar');
      if (subBar) {
        var haps = (appState.view && appState.view.scene && appState.view.scene.happenings) || [];
        if (haps.length > 0) {
          appState.subtitleExpanded = !appState.subtitleExpanded;
          if (appState.view) renderSceneStage(appState.view);
        } else if (subBar.textContent.indexOf('初抵') >= 0) {
          openInfoSheet('here');
        } else {
          openInfoSheet('recap');
        }
        return;
      }
    });

    // 底欄五鍵（此處／自身／行囊／搜巡／近事）
    byId('oi-nav-here').addEventListener('click', function () { openInfoSheet('here'); });
    byId('oi-nav-self').addEventListener('click', function () { openInfoSheet('self'); });
    byId('oi-nav-bag').addEventListener('click', function () { openInfoSheet('bag'); });
    byId('oi-nav-recap').addEventListener('click', function () { openInfoSheet('recap'); });
    byId('oi-nav-explore').addEventListener('click', function () {
      apiJson('/api/island/act', 'POST', { action: 'explore', param: '' }).then(function (res) {
        if (res && res.view) applyServerView(res.view);
        if (res && (!res.ok || !res.view) && res.msg) showToast(res.msg);
      });
    });

    window.addEventListener('resize', function () {
      renderMapStage();
      syncDrawerViewportInset();
    });

    // 抽屜內部互動（關閉、吞掉手機背景手勢防誤走、此處頁籤與人物/物件/門戶、對話、木箱、登出）
    byId('oi-sheet-close').addEventListener('click', closeSheet);
    byId('oi-sheet-backdrop').addEventListener('pointerdown', function (ev) {
      if (ev.target === byId('oi-sheet-backdrop') && window.innerWidth < 960) {
        ev.stopPropagation();
        ev.preventDefault();
      }
    });
    byId('oi-sheet-backdrop').addEventListener('click', function (ev) {
      if (ev.target === byId('oi-sheet-backdrop')) {
        ev.stopPropagation();
        ev.preventDefault();
        closeSheet();
        return;
      }
      var hereTabBtn = ev.target.closest('[data-here-tab]');
      if (hereTabBtn) {
        appState.hereTab = hereTabBtn.getAttribute('data-here-tab') || 'people';
        renderActiveSheet();
        return;
      }
      var openTalkBtn2 = ev.target.closest('[data-open-talk-token]');
      if (openTalkBtn2) {
        talkToPersonById(openTalkBtn2.getAttribute('data-open-talk-token'));
        return;
      }
      var personBtn = ev.target.closest('[data-npc-id]');
      if (personBtn) {
        openTalkSheet(
          personBtn.getAttribute('data-npc-id'),
          personBtn.getAttribute('data-npc-name'),
          personBtn.getAttribute('data-npc-role'),
          personBtn.getAttribute('data-is-player') === '1'
        );
        return;
      }
      var objBtn = ev.target.closest('[data-object-id]');
      if (objBtn) {
        openObjectById(objBtn.getAttribute('data-object-id'));
        return;
      }
      var moveBtn = ev.target.closest('[data-move-to]');
      if (moveBtn) {
        var dst = moveBtn.getAttribute('data-move-to');
        var curSc = appState.view && appState.view.scene;
        if (curSc && !curSc.indoor && !curSc.dungeon && window.Island5mEngine) {
          walkToOutdoorExit(dst);
        } else if (curSc && (curSc.indoor || curSc.dungeon) && window.IslandIndoorEngine) {
          walkToIndoorExit(dst);
        } else {
          moveNodeTo(dst);
        }
        return;
      }
      var topicBtn = ev.target.closest('[data-topic]');
      if (topicBtn) {
        sendTalkRequest(topicBtn.getAttribute('data-topic'), '');
        return;
      }
      var scrollTab = ev.target.closest('[data-scroll-id]');
      if (scrollTab) {
        openWorldScrollSheet(
          scrollTab.getAttribute('data-scroll-mode') || 'stele',
          scrollTab.getAttribute('data-scroll-id')
        );
        return;
      }
      var offerBtn = ev.target.closest('[data-submit-offer]');
      if (offerBtn) {
        var targetPeerId = offerBtn.getAttribute('data-submit-offer');
        var selEl = byId('oi-offer-slug');
        var prEl = byId('oi-offer-price');
        var chosenSlug = selEl ? selEl.value : '';
        var chosenPrice = Math.max(1, Math.min(500, parseInt(prEl && prEl.value, 10) || 10));
        if (!chosenSlug) return;
        apiJson('/api/island/act', 'POST', {
          action: 'peer_offer_item',
          param: targetPeerId + '|' + chosenSlug + '|' + chosenPrice
        }).then(function (res) {
          if (res && res.view) applyServerView(res.view);
          if (res && res.msg) {
            showToast(res.msg);
            if (appState.talkNpc) {
              var nid2 = appState.talkNpc.id;
              if (!appState.talkHistory[nid2]) appState.talkHistory[nid2] = [];
              appState.talkHistory[nid2].push({ kind: 'overheard', text: res.msg });
            }
          }
          if (appState.activeSheet === 'talk') renderActiveSheet();
        });
        return;
      }
      var sheetActBtn = ev.target.closest('[data-sheet-act]');
      if (sheetActBtn) {
        var sAct = sheetActBtn.getAttribute('data-sheet-act');
        var sParam = sheetActBtn.getAttribute('data-sheet-param') || '';
        var closeOnOk = sheetActBtn.getAttribute('data-close-on-ok') === '1';
        if ((sAct === 'board_transit' || sAct === 'board_carriage_west' || sAct === 'board_carriage_east') && window.Island5mEngine) {
          var curScB = appState.view && appState.view.scene;
          var dsB = window.Island5mEngine._debugState ? window.Island5mEngine._debugState() : null;
          if (curScB && !curScB.indoor && !curScB.dungeon && dsB && Math.hypot(dsB.x - dsB.anchorX, dsB.y - dsB.anchorY) > 12) {
            var engB = outdoorMap5m;
            var walkBack = engB && engB.walkToStopAnchor ? engB.walkToStopAnchor() : { distM: Math.round(Math.hypot(dsB.x - dsB.anchorX, dsB.y - dsB.anchorY) * 5) };
            closeSheet();
            showToast('你已走離站牌 ' + walkBack.distM + 'm，正靠雙腳走回站牌旁，抵達後即可候車登乘。');
            return;
          }
        }
        apiJson('/api/island/act', 'POST', {
          action: sAct,
          param: sParam
        }).then(function (res) {
          if (res && res.view) applyServerView(res.view);
          if (res && res.msg) {
            showToast(res.msg);
            if (appState.activeSheet === 'talk' && appState.talkNpc) {
              var tnId = appState.talkNpc.id;
              if (!appState.talkHistory[tnId]) appState.talkHistory[tnId] = [];
              appState.talkHistory[tnId].push({ kind: 'overheard', text: res.msg });
            }
          }
          refreshMapData(false);
          if (res && res.ok && closeOnOk) {
            closeSheet();
          } else if (appState.activeSheet) {
            renderActiveSheet();
          }
        });
        return;
      }
      var peerActBtn = ev.target.closest('[data-peer-act]');
      if (peerActBtn) {
        var pactAct = peerActBtn.getAttribute('data-peer-act');
        var pactParam = peerActBtn.getAttribute('data-peer-param') || '';
        apiJson('/api/island/act', 'POST', {
          action: pactAct,
          param: pactParam
        }).then(function (res) {
          if (res && res.view) applyServerView(res.view);
          if (res && res.msg) {
            showToast(res.msg);
            if (appState.talkNpc) {
              var nid = appState.talkNpc.id;
              if (!appState.talkHistory[nid]) appState.talkHistory[nid] = [];
              appState.talkHistory[nid].push({ kind: 'overheard', text: res.msg });
            }
          }
          if (appState.activeSheet === 'talk') renderActiveSheet();
        });
        return;
      }
      var equipBtn = ev.target.closest('[data-equip-slug]');
      if (equipBtn) {
        apiJson('/api/island/act', 'POST', {
          action: 'equip_vessel',
          param: equipBtn.getAttribute('data-equip-slug')
        }).then(function (res) {
          if (res && res.view) applyServerView(res.view);
          if (res && res.msg) showToast(res.msg);
        });
        return;
      }
      var storeBtn = ev.target.closest('[data-store-slug]');
      if (storeBtn) {
        apiJson('/api/island/act', 'POST', {
          action: 'store_item',
          param: storeBtn.getAttribute('data-store-slug')
        }).then(function (res) {
          if (res && res.view) applyServerView(res.view);
          if (res && res.msg) showToast(res.msg);
        });
        return;
      }
      var takeBtn = ev.target.closest('[data-take-slug]');
      if (takeBtn) {
        apiJson('/api/island/act', 'POST', {
          action: 'take_item',
          param: takeBtn.getAttribute('data-take-slug')
        }).then(function (res) {
          if (res && res.view) applyServerView(res.view);
          if (res && res.msg) showToast(res.msg);
        });
        return;
      }
      if (ev.target.closest('#oi-btn-logout')) {
        stopIslandSocket();
        apiJson('/api/rim/logout', 'POST', {}).then(function () {
          closeSheet();
          appState.authed = false;
          showAuthScreen();
        });
      }
    });

    byId('oi-sheet-backdrop').addEventListener('change', function (ev) {
      if (ev.target && ev.target.id === 'oi-offer-slug') {
        var opt = ev.target.options[ev.target.selectedIndex];
        var pr = byId('oi-offer-price');
        if (opt && pr) {
          pr.value = opt.getAttribute('data-fair') || '10';
        }
      }
    });

    byId('oi-sheet-backdrop').addEventListener('submit', function (ev) {
      if (ev.target && ev.target.id === 'oi-talk-form') {
        ev.preventDefault();
        var inp = byId('oi-talk-input');
        var val = (inp && inp.value || '').trim();
        if (!val) return;
        inp.value = '';
        sendTalkRequest('chat', val);
      }
    });

    // 手機虛擬鍵盤彈出時動態貼齊抽屜底部
    if (window.visualViewport) {
      window.visualViewport.addEventListener('resize', function () {
        var sheet = byId('oi-bottom-sheet');
        if (!sheet) return;
        var offset = Math.max(0, window.innerHeight - window.visualViewport.height);
        sheet.style.transform = offset > 0 ? ('translateY(-' + offset + 'px)') : '';
      });
    }
  }

  var appBooted = false;
  function bootApp() {
    if (appBooted) return;
    appBooted = true;
    window.__oiBootReady = true;
    try { bindAuthEvents(); } catch (e) { console.error('[island-ui] bindAuthEvents failed:', e); }
    try { bindMainEvents(); } catch (e) { console.error('[island-ui] bindMainEvents failed:', e); }
    try { checkSessionOnBoot(); } catch (e) {
      console.error('[island-ui] checkSessionOnBoot failed:', e);
      showAuthScreen('系統初始化發生例外，請重新輸入帳號登入。');
    }
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', bootApp);
  } else {
    bootApp();
  }
})();
