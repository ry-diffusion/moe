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

// The sizes an installed page has on an iPhone, said to the server's log as the name of a file that is not there: until its foot was seen right on
// a real one (MOE-1336). The page is measured when what changes them is over.
function measures() {
  if (navigator.standalone !== true) return;
  const probe = document.body.appendChild(document.createElement("div"));
  probe.className = "inset";
  let told, settled;
  const says = () => {
    const { paddingTop, paddingBottom } = getComputedStyle(probe);
    const root = document.documentElement.getBoundingClientRect().height;
    const canvas = document.querySelector("canvas")?.getBoundingClientRect().height ?? 0;
    const now = `${screen.width}x${screen.height}-in${innerHeight}-lvh${probe.offsetHeight}-t${parseFloat(paddingTop)}-b${parseFloat(paddingBottom)}-root${Math.round(root)}-canvas${Math.round(canvas)}`;
    if (now !== told) fetch(`/assets/screen/${told = now}`).catch(() => {});
  };
  const again = () => { clearTimeout(settled); settled = setTimeout(says, 500); };
  for (const what of ["resize", "pageshow"]) addEventListener(what, again);
  document.addEventListener("visibilitychange", again);
  again();
}

// An app of the home screen is kept for days as it was: back on the screen, it takes the version the server has now. What was written is kept.
async function renews() {
  if (document.visibilityState !== "visible") return;
  const page = await fetch("/", { cache: "no-store" }).then((r) => r.ok && !r.redirected ? r.text() : "", () => "");
  const [now] = page.match(/boot-[0-9a-f]+\.js/) ?? [];
  if (now && !import.meta.url.endsWith(now)) location.reload();
}

async function open() {
  // The size of the page is worth less than the page.
  try { measures(); } catch (e) { console.error(e); }
  document.addEventListener("visibilitychange", renews);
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
