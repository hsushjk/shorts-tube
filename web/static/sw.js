/* shorts-tube service worker
   App shell and static assets use network-first with offline fallback: on a LAN the network is
   always faster than cache, so new releases take effect on reload instead of sticking to old files.
   Offline, cached assets still render the shell (video requires the server anyway).
   Video streams, danmaku, APIs, and posters are never cached. */

const CACHE = "shorts-tube-v11";
const SHELL = [
  "/",
  "/static/style.css",
  "/static/prefs.js",
  "/static/i18n.js",
  "/static/i18n/catalog.js",
  "/manifest.webmanifest",
  "/static/app-core.js",
  "/static/app-player.js",
  "/static/player/cards.js",
  "/static/player/feed.js",
  "/static/player/playback.js",
  "/static/player/progress.js",
  "/static/player/tracks.js",
  "/static/player/layout.js",
  "/static/player/debug.js",
  "/static/app-lists.js",
  "/static/app-admin.js",
  "/static/admin/state.js",
  "/static/admin/logs.js",
  "/static/admin/sections.js",
  "/static/admin/save.js",
  "/static/app-ass.js",
  "/static/app.js",
  "/static/icons/icon-192.png",
  "/static/icons/icon-512.png",
];

self.addEventListener("install", (ev) => {
  ev.waitUntil(
    caches.open(CACHE)
      .then((c) => c.addAll(SHELL))
      .then(() => self.skipWaiting())
      .catch(() => {})
  );
});

self.addEventListener("activate", (ev) => {
  ev.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim())
  );
});

self.addEventListener("fetch", (ev) => {
  const req = ev.request;
  if (req.method !== "GET") return;

  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;

  // Never cache video streams, danmaku, APIs, or posters.
  if (url.pathname.startsWith("/api/") || req.headers.has("range")) return;

  if (url.pathname === "/" || url.pathname.startsWith("/static/")) {
    ev.respondWith(
      fetch(req)
        .then((res) => {
          if (res && res.ok) {
            const copy = res.clone();
            caches.open(CACHE).then((c) => c.put(req, copy)).catch(() => {});
          }
          return res;
        })
        .catch(() => caches.match(req).then((hit) => hit || caches.match("/")))
    );
  }
});
