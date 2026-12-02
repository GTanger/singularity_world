// 銀鷗島 5m×5m 硬體加速 WebGL2 渲染層（PixiJS v8 + 16×16 GPU 圖塊烘焙 + 零 GC 精靈物件池）
(function () {
  'use strict';

  var CHUNK_TILES = 16;
  var CHUNK_TILE_PX = 64; // 16 × 64 = 1024×1024 px per GPU terrain chunk (sharp up to 160px/tile, compact VRAM)
  var MAX_GPU_CHUNKS = 128; // Holds full 1920×1080 & 2560×1440 50m viewports without thrashing
  var MAX_BASEMAP_FRAMES = 512;
  var MAX_BAKES_PER_FRAME = 3;

  function createSpritePool(container) {
    var items = [];
    var used = 0;
    return {
      begin: function () {
        used = 0;
      },
      next: function (tex) {
        var sp;
        if (used < items.length) {
          sp = items[used];
          if (sp.texture !== tex) sp.texture = tex;
        } else {
          sp = new window.PIXI.Sprite(tex);
          items.push(sp);
          container.addChild(sp);
        }
        sp.visible = true;
        sp.alpha = 1;
        sp.tint = 0xffffff;
        sp.rotation = 0;
        sp.scale.set(1, 1);
        sp.blendMode = 'normal';
        sp.anchor.set(0, 0);
        used++;
        return sp;
      },
      end: function (fallbackTex) {
        for (var i = used; i < items.length; i++) {
          if (items[i].visible) items[i].visible = false;
          // Detach any cached texture from idle sprites so post-render LRU eviction can NEVER leave a dangling destroyed texture!
          if (fallbackTex && items[i].texture !== fallbackTex) items[i].texture = fallbackTex;
        }
      },
      reset: function (fallbackTex) {
        used = 0;
        for (var i = 0; i < items.length; i++) {
          items[i].visible = false;
          if (fallbackTex && items[i].texture !== fallbackTex) items[i].texture = fallbackTex;
        }
      },
      count: function () {
        return used;
      },
      destroy: function () {
        items.length = 0;
        used = 0;
      },
    };
  }

  function makeRadialGlowCanvas(size, innerRgba, midRgba, outerRgba) {
    var c = document.createElement('canvas');
    c.width = size;
    c.height = size;
    var g = c.getContext('2d');
    var r = size * 0.5;
    var gr = g.createRadialGradient(r, r, r * 0.04, r, r, r);
    gr.addColorStop(0, innerRgba);
    gr.addColorStop(0.48, midRgba);
    gr.addColorStop(1, outerRgba);
    g.fillStyle = gr;
    g.fillRect(0, 0, size, size);
    return c;
  }

  function makeSoftEllipseCanvas(w, h, rgba) {
    var c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    var g = c.getContext('2d');
    var rx = w * 0.48, ry = h * 0.46;
    var gr = g.createRadialGradient(w * 0.5, h * 0.5, rx * 0.15, w * 0.5, h * 0.5, rx);
    gr.addColorStop(0, rgba);
    gr.addColorStop(0.72, rgba);
    gr.addColorStop(1, 'rgba(20, 18, 14, 0)');
    g.save();
    g.translate(w * 0.5, h * 0.5);
    g.scale(1, ry / rx);
    g.fillStyle = gr;
    g.beginPath();
    g.arc(0, 0, rx, 0, Math.PI * 2);
    g.fill();
    g.restore();
    return c;
  }

  // Subtle ground-level weathered flagstone threshold step (drawn UNDER roof eaves on the street ground — NEVER on roofs!)
  function makeInkedDoorCanvas(active) {
    var w = 96, h = 44;
    var c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    var g = c.getContext('2d');
    // Soft contact ground shadow under the flagstone step
    g.fillStyle = active ? 'rgba(138, 88, 28, 0.24)' : 'rgba(34, 24, 14, 0.16)';
    g.beginPath();
    g.roundRect(7, 13, w - 14, h - 18, 6);
    g.fill();
    // Flat weathered slate-sandstone welcome flagstone slab (clearly legible on both sand & cobble while staying under roof eaves!)
    var grad = g.createLinearGradient(0, 8, 0, h - 8);
    if (active) {
      grad.addColorStop(0, '#f3e3ba');
      grad.addColorStop(1, '#d8bd84');
    } else {
      grad.addColorStop(0, 'rgba(196, 180, 152, 0.92)');
      grad.addColorStop(1, 'rgba(164, 148, 120, 0.88)');
    }
    g.fillStyle = grad;
    g.strokeStyle = active ? 'rgba(148, 88, 22, 0.90)' : 'rgba(64, 48, 32, 0.62)';
    g.lineWidth = active ? 2.4 : 1.8;
    g.beginPath();
    g.roundRect(10, 9, w - 20, h - 18, 5);
    g.fill();
    g.stroke();
    // Subtle hand-inked stone flagstone seam lines
    g.strokeStyle = active ? 'rgba(128, 80, 24, 0.40)' : 'rgba(64, 48, 32, 0.34)';
    g.lineWidth = 1.2;
    g.beginPath();
    g.moveTo(w * 0.36, 11); g.lineTo(w * 0.36, h - 11);
    g.moveTo(w * 0.64, 11); g.lineTo(w * 0.64, h - 11);
    g.stroke();
    return c;
  }

  function hasHardwareWebGL() {
    try {
      var probe = document.createElement('canvas');
      var ctx = probe.getContext('webgl2', { failIfMajorPerformanceCaveat: true })
        || probe.getContext('webgl', { failIfMajorPerformanceCaveat: true });
      if (!ctx) return false;
      var dbg = ctx.getExtension('WEBGL_debug_renderer_info');
      var ren = dbg ? String(ctx.getParameter(dbg.UNMASKED_RENDERER_WEBGL) || '') : '';
      if (/SwiftShader|llvmpipe|Software Rasterizer|Microsoft Basic Render/i.test(ren)) return false;
      return true;
    } catch (_) {
      return false;
    }
  }

  function createWebGLRenderer(glCanvas, opts) {
    if (!window.PIXI || !glCanvas) return null;
    if (!hasHardwareWebGL()) return null;
    opts = opts || {};
    var state = {
      ready: false,
      failed: false,
      destroyed: false,
      contextLost: false,
      app: null,
      width: Math.max(1, opts.width || 640),
      height: Math.max(1, opts.height || 480),
      resolution: Math.min(window.devicePixelRatio || 1, 2),
      imgTexCache: new WeakMap(),
      atlasFrameCache: new Map(),
      basemapFrameCache: new Map(), // key -> { tex, lastFrame }
      chunkCache: new Map(), // "cx,cy" -> { key, tex, canvas, lastFrame }
      chunkVersion: 0,
      frameId: 0,
      pools: null,
      textures: null,
      stats: {
        backend: 'webgl2',
        chunksCached: 0,
        chunksDrawn: 0,
        spritesDrawn: 0,
        bakesThisFrame: 0,
      },
    };

    glCanvas.addEventListener('webglcontextlost', function (e) {
      e.preventDefault();
      state.contextLost = true;
    }, false);
    glCanvas.addEventListener('webglcontextrestored', function () {
      state.contextLost = false;
      var whiteTex = state.textures && state.textures.white;
      if (state.pools && state.pools.chunk) state.pools.chunk.reset(whiteTex);
      state.chunkCache.forEach(function (ent) {
        try { if (ent && ent.tex) ent.tex.destroy(true); } catch (_) {}
      });
      state.chunkCache.clear();
    }, false);

    function getImgTexture(img) {
      if (!img) return null;
      var cached = state.imgTexCache.get(img);
      if (cached && !cached.destroyed && cached.source) return cached;
      var tex = window.PIXI.Texture.from(img);
      state.imgTexCache.set(img, tex);
      return tex;
    }

    function getAtlasFrameTexture(cacheKey, sheetImg, rx, ry, rw, rh) {
      var cached = state.atlasFrameCache.get(cacheKey);
      if (cached && !cached.destroyed && cached.source) return cached;
      var baseTex = getImgTexture(sheetImg);
      if (!baseTex || !baseTex.source) return null;
      var maxW = sheetImg.naturalWidth || sheetImg.width || baseTex.width || 1024;
      var maxH = sheetImg.naturalHeight || sheetImg.height || baseTex.height || 1024;
      var fx = Math.max(0, Math.min(maxW - 1, rx));
      var fy = Math.max(0, Math.min(maxH - 1, ry));
      var fw = Math.max(1, Math.min(maxW - fx, rw));
      var fh = Math.max(1, Math.min(maxH - fy, rh));
      var sub = new window.PIXI.Texture({
        source: baseTex.source,
        frame: new window.PIXI.Rectangle(fx, fy, fw, fh),
      });
      state.atlasFrameCache.set(cacheKey, sub);
      return sub;
    }

    function getBasemapSubTexture(drawImg, imgKey, srcX, srcY, srcSize) {
      var k = imgKey + ':' + Math.round(srcX) + ',' + Math.round(srcY) + ',' + Math.round(srcSize);
      var cached = state.basemapFrameCache.get(k);
      if (cached && cached.tex && !cached.tex.destroyed && cached.tex.source) {
        cached.lastFrame = state.frameId;
        // LRU touch
        state.basemapFrameCache.delete(k);
        state.basemapFrameCache.set(k, cached);
        return cached.tex;
      }
      if (cached) state.basemapFrameCache.delete(k);
      var baseTex = getImgTexture(drawImg);
      if (!baseTex || !baseTex.source) return null;
      var natW = drawImg.naturalWidth || drawImg.width || 512;
      var natH = drawImg.naturalHeight || drawImg.height || 512;
      var fx = Math.max(0, Math.min(natW - 1, srcX));
      var fy = Math.max(0, Math.min(natH - 1, srcY));
      var fw = Math.max(1, Math.min(natW - fx, srcSize));
      var fh = Math.max(1, Math.min(natH - fy, srcSize));
      var sub = new window.PIXI.Texture({
        source: baseTex.source,
        frame: new window.PIXI.Rectangle(fx, fy, fw, fh),
      });
      // NEVER destroy old sub-textures mid-frame; defer pruning to endFrame() strictly AFTER renderer.render()!
      state.basemapFrameCache.set(k, { tex: sub, lastFrame: state.frameId });
      return sub;
    }

    function getCachedTerrainChunk(cx, cy) {
      var key = cx + ',' + cy;
      var hit = state.chunkCache.get(key);
      if (hit && hit.tex && !hit.tex.destroyed && hit.tex.source) {
        hit.lastFrame = state.frameId;
        state.chunkCache.delete(key);
        state.chunkCache.set(key, hit);
        return hit.tex;
      }
      if (hit) state.chunkCache.delete(key);
      return null;
    }

    function bakeTerrainChunkNow(cx, cy, bakeFn) {
      var key = cx + ',' + cy;
      var sz = CHUNK_TILES * CHUNK_TILE_PX;
      var c = document.createElement('canvas');
      c.width = sz;
      c.height = sz;
      var g = c.getContext('2d');
      bakeFn(g, cx * CHUNK_TILES, cy * CHUNK_TILES, CHUNK_TILES, CHUNK_TILE_PX);
      var tex = window.PIXI.Texture.from(c);
      // NEVER evict/destroy mid-frame! Deferred pruning runs in endFrame() strictly AFTER render().
      state.chunkCache.set(key, { key: key, tex: tex, canvas: c, lastFrame: state.frameId });
      return tex;
    }

    function pruneCachesAfterRender() {
      var curFrame = state.frameId;
      if (state.chunkCache.size > MAX_GPU_CHUNKS) {
        var toEvict = [];
        var need = state.chunkCache.size - MAX_GPU_CHUNKS;
        state.chunkCache.forEach(function (ent, k) {
          if (toEvict.length < need && ent.lastFrame < curFrame) {
            toEvict.push(k);
          }
        });
        for (var i = 0; i < toEvict.length; i++) {
          var ek = toEvict[i];
          var oldEnt = state.chunkCache.get(ek);
          state.chunkCache.delete(ek);
          if (oldEnt && oldEnt.tex) {
            try { oldEnt.tex.destroy(true); } catch (_) {}
          }
        }
      }
      if (state.basemapFrameCache.size > MAX_BASEMAP_FRAMES) {
        var bmEvict = [];
        var bmNeed = state.basemapFrameCache.size - MAX_BASEMAP_FRAMES;
        state.basemapFrameCache.forEach(function (ent, k) {
          if (bmEvict.length < bmNeed && ent.lastFrame < curFrame) {
            bmEvict.push(k);
          }
        });
        for (var bi = 0; bi < bmEvict.length; bi++) {
          var bk = bmEvict[bi];
          var oldBm = state.basemapFrameCache.get(bk);
          state.basemapFrameCache.delete(bk);
          if (oldBm && oldBm.tex) {
            try { oldBm.tex.destroy(false); } catch (_) {}
          }
        }
      }
      state.stats.chunksCached = state.chunkCache.size;
    }

    var app = new window.PIXI.Application();
    var initPromise = app.init({
      canvas: glCanvas,
      width: state.width,
      height: state.height,
      resolution: state.resolution,
      autoDensity: false,
      antialias: true,
      backgroundAlpha: 1,
      backgroundColor: 0x2f6c7b,
      preference: 'webgl',
      autoStart: false,
      powerPreference: 'high-performance',
    }).then(function () {
      if (state.destroyed) {
        try { app.destroy(false); } catch (_) {}
        return;
      }
      state.app = app;
      // Sync to latest container dimensions recorded by resize() while app.init() was resolving!
      app.renderer.resolution = state.resolution;
      app.renderer.resize(state.width, state.height);
      var stage = app.stage;
      var basemapLayer = new window.PIXI.Container();
      var insetLayer = new window.PIXI.Container();
      var chunkLayer = new window.PIXI.Container();
      var shadowLayer = new window.PIXI.Container();
      var worldLayer = new window.PIXI.Container();
      var canopyLayer = new window.PIXI.Container();
      var lightLayer = new window.PIXI.Container();
      stage.addChild(basemapLayer, insetLayer, chunkLayer, shadowLayer, worldLayer, canopyLayer, lightLayer);

      state.pools = {
        basemap: createSpritePool(basemapLayer),
        inset: createSpritePool(insetLayer),
        chunk: createSpritePool(chunkLayer),
        shadow: createSpritePool(shadowLayer),
        world: createSpritePool(worldLayer),
        canopy: createSpritePool(canopyLayer),
        light: createSpritePool(lightLayer),
      };
      state.textures = {
        shadowDark: window.PIXI.Texture.from(makeSoftEllipseCanvas(64, 64, 'rgba(20, 18, 14, 0.30)')),
        shadowGreen: window.PIXI.Texture.from(makeSoftEllipseCanvas(64, 64, 'rgba(18, 32, 16, 0.24)')),
        mossBed: window.PIXI.Texture.from(makeSoftEllipseCanvas(64, 64, 'rgba(34, 56, 22, 0.34)')),
        doorIdle: window.PIXI.Texture.from(makeInkedDoorCanvas(false)),
        doorActive: window.PIXI.Texture.from(makeInkedDoorCanvas(true)),
        warmGlow: window.PIXI.Texture.from(makeRadialGlowCanvas(
          128,
          'rgba(255, 212, 128, 0.55)',
          'rgba(255, 188, 92, 0.18)',
          'rgba(255, 168, 72, 0)'
        )),
        coalClearing: window.PIXI.Texture.from((function () {
          var c = document.createElement('canvas');
          c.width = 256; c.height = 256;
          var g = c.getContext('2d');
          var cx = 128, cy = 128;
          // 1. Wide coal-slag & soot earth apron
          var gr0 = g.createRadialGradient(cx, cy, 18, cx, cy, 126);
          gr0.addColorStop(0, 'rgba(52, 46, 42, 0.86)');
          gr0.addColorStop(0.45, 'rgba(84, 74, 62, 0.56)');
          gr0.addColorStop(0.78, 'rgba(116, 102, 82, 0.24)');
          gr0.addColorStop(1, 'rgba(116, 102, 82, 0)');
          g.fillStyle = gr0;
          g.fillRect(0, 0, 256, 256);
          // 2. Jagged rocky collapse rim (irregular polygon instead of smooth black sticker oval!)
          function tracePitPoly(radX, radY, seed) {
            g.beginPath();
            var pts = 22;
            for (var i = 0; i <= pts; i++) {
              var a = (i / pts) * Math.PI * 2;
              var wob = 1 + Math.sin(a * 3 + seed) * 0.10 + Math.cos(a * 5 - seed * 1.3) * 0.06 + Math.sin(a * 7 + 0.7) * 0.04;
              var px = cx + Math.cos(a) * radX * wob;
              var py = cy + Math.sin(a) * radY * wob;
              if (i === 0) g.moveTo(px, py); else g.lineTo(px, py);
            }
            g.closePath();
          }
          // Outer rocky scree berm
          tracePitPoly(46, 36, 0.4);
          g.fillStyle = 'rgba(72, 64, 54, 0.78)';
          g.fill();
          g.strokeStyle = 'rgba(136, 124, 104, 0.55)';
          g.lineWidth = 3;
          g.stroke();
          // Stepped inner pit ledge
          tracePitPoly(35, 27, 1.1);
          g.fillStyle = 'rgba(36, 32, 28, 0.88)';
          g.fill();
          // Deep abyssal mine-shaft center
          tracePitPoly(22, 16, 2.0);
          g.fillStyle = 'rgba(14, 12, 11, 0.94)';
          g.fill();
          // Broken timber shaft bracing beams along the rim
          g.save();
          g.strokeStyle = '#6c5238';
          g.lineWidth = 3.2;
          g.lineCap = 'round';
          g.beginPath();
          g.moveTo(cx - 34, cy - 22); g.lineTo(cx + 28, cy - 26);
          g.moveTo(cx - 30, cy + 20); g.lineTo(cx + 24, cy + 24);
          g.moveTo(cx - 26, cy - 28); g.lineTo(cx - 22, cy + 25);
          g.stroke();
          g.restore();
          return c;
        })()),
        earthClearing: window.PIXI.Texture.from(makeRadialGlowCanvas(
          128,
          'rgba(176, 152, 114, 0.64)',
          'rgba(168, 154, 124, 0.28)',
          'rgba(168, 154, 124, 0)'
        )),
        white: window.PIXI.Texture.WHITE,
      };
      state.ready = true;
    }).catch(function (err) {
      state.failed = true;
      if (window.console && console.warn) {
        console.warn('[Island5mWebGL] WebGL init failed, falling back to Canvas 2D:', err);
      }
    });

    return {
      isReady: function () { return state.ready && !state.failed && !state.destroyed && !state.contextLost; },
      initPromise: initPromise,
      resize: function (w, h, dpr) {
        state.width = Math.max(1, Math.round(w));
        state.height = Math.max(1, Math.round(h));
        state.resolution = Math.min(dpr || window.devicePixelRatio || 1, 2);
        if (state.app && state.app.renderer && !state.destroyed) {
          state.app.renderer.resolution = state.resolution;
          state.app.renderer.resize(state.width, state.height);
        }
      },
      invalidateChunks: function () {
        var whiteTex = state.textures && state.textures.white;
        if (state.pools && state.pools.chunk) state.pools.chunk.reset(whiteTex);
        state.chunkCache.forEach(function (ent) {
          try { if (ent && ent.tex) ent.tex.destroy(true); } catch (_) {}
        });
        state.chunkCache.clear();
      },
      getStats: function () { return state.stats; },
      beginFrame: function () {
        if (!state.pools) return;
        state.frameId++;
        if (state.app && state.app.renderer && (state.app.renderer.screen.width !== state.width || state.app.renderer.screen.height !== state.height || state.app.renderer.resolution !== state.resolution)) {
          state.app.renderer.resolution = state.resolution;
          state.app.renderer.resize(state.width, state.height);
        }
        state.pools.basemap.begin();
        state.pools.inset.begin();
        state.pools.chunk.begin();
        state.pools.shadow.begin();
        state.pools.world.begin();
        state.pools.canopy.begin();
        state.pools.light.begin();
        state.stats.chunksDrawn = 0;
        state.stats.bakesThisFrame = 0;
      },
      addBasemapTile: function (drawImg, imgKey, srcX, srcY, srcSize, dstX, dstY, dstSz) {
        var tex = getBasemapSubTexture(drawImg, imgKey, srcX, srcY, srcSize);
        if (!tex) return;
        var sp = state.pools.basemap.next(tex);
        sp.position.set(dstX - 0.35, dstY - 0.35);
        sp.width = dstSz + 0.75;
        sp.height = dstSz + 0.75;
      },
      addTownInset: function (featheredCanvas, x, y, w, h, alpha) {
        var tex = getImgTexture(featheredCanvas);
        if (!tex) return;
        var sp = state.pools.inset.next(tex);
        sp.position.set(x, y);
        sp.width = w;
        sp.height = h;
        sp.alpha = alpha;
      },
      drawMicroTerrainChunks: function (cam, viewW, viewH, tx0, ty0, tx1, ty1, alpha, bakeFn) {
        var s = cam.tilePx;
        var cx0 = Math.floor(tx0 / CHUNK_TILES), cy0 = Math.floor(ty0 / CHUNK_TILES);
        var cx1 = Math.floor(tx1 / CHUNK_TILES), cy1 = Math.floor(ty1 / CHUNK_TILES);
        var drawn = 0;
        var missing = [];
        var camCx = cam.x / CHUNK_TILES;
        var camCy = cam.y / CHUNK_TILES;
        var pushChunkSprite = function (cx, cy, tex) {
          var sp = state.pools.chunk.next(tex);
          var sx = (cx * CHUNK_TILES - cam.x) * s + viewW * 0.5;
          var sy = (cy * CHUNK_TILES - cam.y) * s + viewH * 0.5;
          var sz = CHUNK_TILES * s;
          sp.position.set(sx - 0.3, sy - 0.3);
          sp.width = sz + 0.6;
          sp.height = sz + 0.6;
          sp.alpha = alpha;
          drawn++;
        };
        for (var cy = cy0; cy <= cy1; cy++) {
          for (var cx = cx0; cx <= cx1; cx++) {
            var tex = getCachedTerrainChunk(cx, cy);
            if (tex) {
              pushChunkSprite(cx, cy, tex);
            } else {
              var ddx = (cx + 0.5) - camCx;
              var ddy = (cy + 0.5) - camCy;
              missing.push({ cx: cx, cy: cy, d2: ddx * ddx + ddy * ddy });
            }
          }
        }
        var baked = 0;
        if (missing.length > 0) {
          if (missing.length > MAX_BAKES_PER_FRAME) {
            missing.sort(function (a, b) { return a.d2 - b.d2; });
          }
          var lim = Math.min(missing.length, MAX_BAKES_PER_FRAME);
          for (var mi = 0; mi < lim; mi++) {
            var mc = missing[mi];
            var newTex = bakeTerrainChunkNow(mc.cx, mc.cy, bakeFn);
            if (newTex) {
              pushChunkSprite(mc.cx, mc.cy, newTex);
              baked++;
            }
          }
        }
        state.stats.chunksDrawn = drawn;
        state.stats.chunksCached = state.chunkCache.size;
        state.stats.bakesThisFrame = baked;
      },
      addShadow: function (kind, cx, cy, w, h, rot, alpha) {
        var tex = kind === 'moss' ? state.textures.mossBed : (kind === 'green' ? state.textures.shadowGreen : state.textures.shadowDark);
        var sp = state.pools.shadow.next(tex);
        sp.anchor.set(0.5, 0.5);
        sp.position.set(cx, cy);
        sp.width = w;
        sp.height = h;
        sp.rotation = rot || 0;
        sp.alpha = alpha !== undefined ? alpha : 1;
      },
      addSiteClearing: function (isCoal, cx, cy, diam) {
        var tex = isCoal ? state.textures.coalClearing : state.textures.earthClearing;
        var sp = state.pools.shadow.next(tex);
        sp.anchor.set(0.5, 0.5);
        sp.position.set(cx, cy);
        sp.width = diam;
        sp.height = diam;
      },
      addWorldImg: function (img, cx, cy, w, h, rot, alpha) {
        var tex = getImgTexture(img);
        if (!tex) return;
        var sp = state.pools.world.next(tex);
        sp.anchor.set(0.5, 0.5);
        sp.position.set(cx, cy);
        sp.width = w;
        sp.height = h;
        sp.rotation = rot || 0;
        sp.alpha = alpha !== undefined ? alpha : 1;
      },
      addWorldAtlasSprite: function (cacheKey, sheetImg, rec, cx, cy, w, h, rot, alpha, flipX, tint) {
        var tex = getAtlasFrameTexture(cacheKey, sheetImg, rec.x, rec.y, rec.w, rec.h);
        if (!tex) return;
        var sp = state.pools.world.next(tex);
        sp.anchor.set(0.5, 0.5);
        sp.position.set(cx, cy);
        sp.width = w;
        sp.height = h;
        if (flipX) sp.scale.x = -Math.abs(sp.scale.x);
        sp.rotation = rot || 0;
        sp.alpha = alpha !== undefined ? alpha : 1;
        if (tint !== undefined && tint !== null) sp.tint = tint;
      },
      addInkedDoor: function (cx, cy, doorW, doorH, rot, isActive, hasWarmGlow) {
        // Rendered on the ground/shadow layer strictly UNDER building roofs so eaves overhang the threshold naturally!
        if (isActive && hasWarmGlow) {
          var glow = state.pools.shadow.next(state.textures.warmGlow);
          glow.anchor.set(0.5, 0.5);
          glow.position.set(cx, cy);
          glow.width = doorW * 2.4;
          glow.height = doorW * 2.4;
          glow.alpha = 0.68;
          glow.blendMode = 'add';
        }
        var sp = state.pools.shadow.next(isActive ? state.textures.doorActive : state.textures.doorIdle);
        sp.anchor.set(0.5, 0.5);
        sp.position.set(cx, cy);
        sp.width = doorW;
        sp.height = doorH;
        sp.rotation = rot || 0;
        sp.alpha = isActive ? 0.96 : 0.72;
      },
      addCanopyImg: function (img, cx, cy, w, h, rot, alpha) {
        var tex = getImgTexture(img);
        if (!tex) return;
        var sp = state.pools.canopy.next(tex);
        sp.anchor.set(0.5, 0.5);
        sp.position.set(cx, cy);
        sp.width = w;
        sp.height = h;
        sp.rotation = rot || 0;
        sp.alpha = alpha !== undefined ? alpha : 1;
      },
      addLightTint: function (tintHex, alpha, viewW, viewH) {
        var sp = state.pools.light.next(state.textures.white);
        sp.position.set(0, 0);
        sp.width = viewW;
        sp.height = viewH;
        sp.tint = tintHex;
        sp.alpha = alpha;
      },
      addAdditiveGlow: function (cx, cy, radius, alpha) {
        var sp = state.pools.light.next(state.textures.warmGlow);
        sp.anchor.set(0.5, 0.5);
        sp.position.set(cx, cy);
        sp.width = radius * 2;
        sp.height = radius * 2;
        sp.alpha = alpha !== undefined ? alpha : 0.6;
        sp.blendMode = 'add';
      },
      endFrame: function () {
        if (!state.pools || !state.app || !state.app.renderer) return;
        var whiteTex = state.textures && state.textures.white;
        state.pools.basemap.end(whiteTex);
        state.pools.inset.end(whiteTex);
        state.pools.chunk.end(whiteTex);
        state.pools.shadow.end(whiteTex);
        state.pools.world.end(whiteTex);
        state.pools.canopy.end(whiteTex);
        state.pools.light.end(whiteTex);
        state.stats.spritesDrawn =
          state.pools.basemap.count() +
          state.pools.inset.count() +
          state.pools.chunk.count() +
          state.pools.shadow.count() +
          state.pools.world.count() +
          state.pools.canopy.count() +
          state.pools.light.count();
        state.app.renderer.render(state.app.stage);
        pruneCachesAfterRender();
      },
      destroy: function () {
        state.destroyed = true;
        state.ready = false;
        var whiteTex = state.textures && state.textures.white;
        if (state.pools) {
          state.pools.basemap.reset(whiteTex);
          state.pools.inset.reset(whiteTex);
          state.pools.chunk.reset(whiteTex);
          state.pools.shadow.reset(whiteTex);
          state.pools.world.reset(whiteTex);
          state.pools.canopy.reset(whiteTex);
          state.pools.light.reset(whiteTex);
        }
        state.chunkCache.forEach(function (ent) {
          try { if (ent && ent.tex) ent.tex.destroy(true); } catch (_) {}
        });
        state.chunkCache.clear();
        state.atlasFrameCache.forEach(function (t) {
          try { if (t) t.destroy(false); } catch (_) {}
        });
        state.atlasFrameCache.clear();
        state.basemapFrameCache.forEach(function (ent) {
          try { if (ent && ent.tex) ent.tex.destroy(false); } catch (_) {}
        });
        state.basemapFrameCache.clear();
        if (state.app) {
          try { state.app.destroy(false); } catch (_) {}
          state.app = null;
        }
      },
    };
  }

  window.Island5mWebGL = {
    CHUNK_TILES: CHUNK_TILES,
    CHUNK_TILE_PX: CHUNK_TILE_PX,
    create: createWebGLRenderer,
  };
})();
