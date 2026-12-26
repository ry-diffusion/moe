// Starts moe-rune-web. A file of its own because the CSP forbids inline script; the build writes the hashed names over the two placeholders. The
// socket is the daemon's own /v1, and the device is known by the HttpOnly cookie of the pairing page (ADR 0101): there is no token here.
// A device that is not paired has none of the two cookies, and the socket could only be refused: it is paired first. An app on the home screen of
// an iPhone starts like this, since it does not share the cookies of Safari.
if (!document.cookie.includes("moe_csrf=")) location.replace("/pair");
else await open();

async function open() {
  const { default: init, start } = await import("/assets/__GLUE__");
  // The entries of a page that was loaded before are not of this one.
  history.replaceState(null, "", location.pathname);
  // Without it everything works, and starts slower.
  navigator.serviceWorker?.register("/sw.js").catch(() => {});
  await init({ module_or_path: "/assets/__WASM__" });
  start((location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/v1");
  document.getElementById("wait").remove();
  const now = performance.getEntriesByType("resource").map((r) => new URL(r.name).pathname).filter((p) => p.startsWith("/assets/"));
  navigator.serviceWorker?.ready.then((sw) => sw.active?.postMessage(now)).catch(() => {});
}
