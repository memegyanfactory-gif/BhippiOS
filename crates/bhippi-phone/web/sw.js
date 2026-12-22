// Bhippi phone app: keeps the app shell for a quick start. The API and the
// socket are never cached; nothing about your chats is stored here.
//
// The shell is named by its version, which the PC writes in. The kept page
// opens at once; when the PC has another one the page hears so when it
// connects, drops this and loads again.
const SHELL = "bhippi-shell-__VERSION__";
const FILES = ["/", "/app.js?v=__VERSION__", "/app.css?v=__VERSION__", "/widgets.css?v=__VERSION__", "/pcm-worklet.js", "/manifest.webmanifest", "/icon-192.png", "/icon.svg"];

self.addEventListener("install", (e) => {
  e.waitUntil(caches.open(SHELL).then((c) => c.addAll(FILES)).then(() => self.skipWaiting()));
});

self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== SHELL).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== location.origin) return;
  const known = e.request.mode === "navigate" ? url.pathname === "/" && "/" : FILES.includes(url.pathname + url.search) && e.request;
  if (!known) return;
  e.respondWith(caches.match(known).then((kept) => kept || fetch(e.request)));
});
