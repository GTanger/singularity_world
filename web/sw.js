// PWA Service Worker（v20261202r104：嚴格僅快取 Zone 1 公開登入外殼，Zone 2 遊戲資產絕不落入快取）
const CACHE = 'sw-shell-v20261202r104';
const CORE_ASSETS = [
  '/',
  '/index.html',
  '/island-ui.css?v=20261202r104',
  '/island-ui.js?v=20261202r104',
  '/icon.svg',
  '/manifest.webmanifest'
];
const PUBLIC_SHELL_PATHS = new Set([
  '/',
  '/index.html',
  '/island-ui.css',
  '/island-ui.js',
  '/icon.svg',
  '/manifest.webmanifest'
]);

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
  var pathname = '';
  try {
    var u = new URL(e.request.url);
    if (u.origin !== self.location.origin) return;
    pathname = u.pathname;
    if (pathname.indexOf('/api/') === 0 || pathname === '/ws') return;
  } catch (_) {
    return;
  }
  if (!PUBLIC_SHELL_PATHS.has(pathname)) return;
  e.respondWith(
    fetch(e.request, { cache: 'reload' }).then(function (resp) {
      if (resp && resp.ok && resp.status === 200 && !resp.redirected) {
        var copy = resp.clone();
        caches.open(CACHE).then(function (cache) { cache.put(e.request, copy); }).catch(function () {});
      }
      return resp;
    }).catch(function () {
      return caches.match(e.request).then(function (cached) {
        if (cached) return cached;
        if (e.request.mode === 'navigate' || e.request.destination === 'document') {
          return caches.match('/index.html');
        }
        return fetch(e.request);
      });
    })
  );
});
