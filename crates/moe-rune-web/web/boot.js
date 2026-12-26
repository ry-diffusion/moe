// Starts moe-rune-web. A file of its own because the CSP forbids inline script; the build writes the hashed names over the two placeholders. The
// socket is the daemon's own /v1, and the device is known by the HttpOnly cookie of the pairing page (ADR 0101): there is no token here.
// A device that is not paired has none of the two cookies, and the socket could only be refused: it is paired first. An app on the home screen of
// an iPhone starts like this, since it does not share the cookies of Safari.
if (!document.cookie.includes("moe_csrf=")) await pair();
else await open();

// The page of the code is only there while the owner has a pairing open (it is another server); any other time the address is an error of whatever
// is in front of Moe. So this page says what to do, and goes on by itself when there is where to go.
async function pair() {
  const there = () => fetch("/pair", { cache: "no-store" }).then((r) => r.ok && !r.redirected, () => false);
  while (!(await there())) {
    document.getElementById("wait").hidden = true;
    document.getElementById("unpaired").hidden = false;
    await new Promise((r) => setTimeout(r, 3000));
  }
  location.replace("/pair");
}

// An icon that was installed when the status bar was see-through keeps it, and then an iPhone gives the page the height of the screen without that
// bar, while the page starts at the very top: a strip is left at the foot. The height is then the one of the screen.
function whole() {
  const root = document.documentElement;
  const probe = document.body.appendChild(document.createElement("div"));
  probe.className = "inset";
  const inset = probe.offsetHeight;
  probe.remove();
  const lacks = screen.height - innerHeight;
  const short = navigator.standalone === true && innerHeight > innerWidth && inset > 0 && Math.abs(lacks - inset) < 4;
  root.style.setProperty("--full", `${screen.height}px`);
  root.classList.toggle("short", short);
}

async function open() {
  whole();
  addEventListener("resize", whole);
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
