// Starts moe-rune-web. A file of its own because the CSP forbids inline script; the build writes the hashed names over the two placeholders. The
// socket is the daemon's own /v1, and the device is known by the HttpOnly cookie of the pairing page (ADR 0101): there is no token here.
// A device that is not paired has none of the two cookies, and the socket could only be refused: it is paired first. An app on the home screen of
// an iPhone starts like this, since it does not share the cookies of Safari.
// What a keyboard takes is more than this, and what an iPhone leaves out of an installed page is less. These are here, before anything runs: a
// name of this file is not there until its line was reached, and the app did not open (2026-12-27).
const KEYBOARD = 120;
let probe, settled;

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

// An installed page on an iPhone starts behind the clock and is told it is as tall as the screen without it: a strip is left at the foot. The
// height is then the one of the screen, but with a keyboard up, which Rune sees to.
function whole() {
  const root = document.documentElement;
  const { paddingTop, paddingBottom } = getComputedStyle(probe);
  const [top, bottom] = [paddingTop, paddingBottom].map(parseFloat);
  const seen = window.visualViewport;
  const typing = seen && seen.scale < 1.01 && innerHeight - seen.height > KEYBOARD;
  const lacks = screen.height - Math.min(innerHeight, probe.offsetHeight || innerHeight);
  const short = navigator.standalone === true && innerHeight > innerWidth && top > 0 && lacks > 0 && lacks < KEYBOARD && !typing;
  root.style.setProperty("--full", `${screen.height}px`);
  root.classList.toggle("short", short);
  return `${screen.width}x${screen.height}-in${innerHeight}-lvh${probe.offsetHeight}-vv${Math.round(seen?.height ?? 0)}-t${top}-b${bottom}-app${navigator.standalone}-short${short}`;
}

// The iPhone says its insets some time after the page starts, and the height some time after the keyboard goes, with no event of its own: so it
// is measured at each thing that may change it, and once more when that is over.
function measures() {
  probe = document.body.appendChild(document.createElement("div"));
  probe.className = "inset";
  let told;
  const again = () => {
    whole();
    clearTimeout(settled);
    settled = setTimeout(() => {
      const now = `${whole()}-canvas${Math.round(document.querySelector("canvas")?.getBoundingClientRect().height ?? 0)}`;
      // Said to the server's log, as the name of a file that is not there: until the foot was seen right on a real iPhone (MOE-1336).
      if (navigator.standalone === true && now !== told) fetch(`/assets/screen/${told = now}`).catch(() => {});
    }, 500);
  };
  new ResizeObserver(again).observe(probe);
  for (const what of ["resize", "pageshow", "orientationchange"]) addEventListener(what, again);
  for (const what of ["visibilitychange", "focusin", "focusout"]) document.addEventListener(what, again);
  window.visualViewport?.addEventListener("resize", again);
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
