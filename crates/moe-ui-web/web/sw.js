// Keeps the files of the app on the device: they are eight megabytes, and a phone throws away what it only had in its cache of pages. A file under
// /assets/ has its own hash in its name, so one that is here is right for ever. Nothing else is touched: the page itself and the login in front
// of it always come from the network.
const KEPT = "moe-assets";
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));
self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== location.origin || !url.pathname.startsWith("/assets/")) return;
  e.respondWith((async () => {
    const kept = await caches.open(KEPT);
    const had = await kept.match(url.pathname);
    if (had) return had;
    const got = await fetch(e.request);
    // The answer of a login page is not the file.
    if (got.ok && !got.redirected) e.waitUntil(kept.put(url.pathname, got.clone()));
    return got;
  })());
});
// The page says which files are of this version; the others are of one that is gone.
self.addEventListener("message", (e) => e.waitUntil((async () => {
  const kept = await caches.open(KEPT);
  for (const one of await kept.keys()) if (!e.data.includes(new URL(one.url).pathname)) await kept.delete(one);
})()));
