// PWA Service Worker（v20261130r63：PixiJS WebGL2 60fps 5m 大地圖＋GPU 圖塊烘焙＋古羊皮紙手繪門牌＋室內 1m×1m 逐格水彩地圖）
const CACHE = 'sw-shell-v20261130r63';
const CORE_ASSETS = [
  '/',
  '/index.html',
  '/island-ui.css?v=20261130r63',
  '/town-basemaps.js?v=20261130r63',
  '/static-node-map.js?v=20261130r63',
  '/vendor/pixi.min.js?v=20261130r63',
  '/island-5m-webgl.js?v=20261130r63',
  '/island-5m-engine.js?v=20261130r63',
  '/island-indoor-engine.js?v=20261130r63',
  '/island-ui.js?v=20261130r63',
  '/data/island-5m-world.json?v=20261130r63',
  '/maps/basemap/manifest.json?v=20261130r63',
  '/maps/basemap/0/0/0.webp?v=20261130r63',
  '/maps/tiles5m/terrain_lut.png?v=20261130r63',
  '/icon.svg',
  '/manifest.webmanifest'
];

self.addEventListener('install', function (e) {
  e.waitUntil(
    caches.open(CACHE).then(function (cache) {
      return cache.addAll(CORE_ASSETS).catch(function () {});
    }).then(function () {
      return self.skipWaiting();
    })
  );
});

self.addEventListener('activate', function (e) {
  e.waitUntil(
    caches.keys().then(function (keys) {
      return Promise.all(
        keys.filter(function (k) { return k !== CACHE; }).map(function (k) { return caches.delete(k); })
      );
    }).then(function () { return self.clients.claim(); })
  );
});

self.addEventListener('fetch', function (e) {
  if (e.request.method !== 'GET') return;
  try {
    var u = new URL(e.request.url);
    if (u.pathname.indexOf('/api/') === 0) return;
  } catch (_) {}
  var dest = e.request.destination;
  if (e.request.mode === 'navigate' || dest === 'document' || dest === 'script' || dest === 'style') {
    e.respondWith(
      fetch(e.request, { cache: 'reload' }).then(function (resp) {
        if (resp && resp.ok) {
          var copy = resp.clone();
          caches.open(CACHE).then(function (cache) { cache.put(e.request, copy); }).catch(function () {});
        }
        return resp;
      }).catch(function () {
        return caches.match(e.request).then(function (cached) {
          if (cached) return cached;
          if (e.request.mode === 'navigate' || dest === 'document') {
            return caches.match('/index.html');
          }
          return fetch(e.request);
        });
      })
    );
  }
});
