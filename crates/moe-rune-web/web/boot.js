// Starts moe-rune-web. A file of its own because the CSP forbids inline script; the build writes the hashed names over the two placeholders. The
// socket is the daemon's own /v1, and the device is known by the HttpOnly cookie of the pairing page (ADR 0101): there is no token here.
// A device that is not paired has none of the two cookies, and the socket could only be refused: it is paired first. An app on the home screen of
// an iPhone starts like this, since it does not share the cookies of Safari.
// At /app it is the central server that has this page (MOE-1378): who is in is known by their account, and nothing is paired.
document.documentElement.lang = /^pt/i.test(navigator.language ?? "") ? "pt-BR" : "en";
if (location.pathname === "/app") await choose();
else if (!document.cookie.includes("moe_csrf=")) await pair();
else await open("/v1");

// Which computer of the account: the one after the address, else the last one, else any that is on. With none, the page of the account says so.
async function choose() {
  const me = await fetch("/api/me", { cache: "no-store" }).then((r) => (r.ok ? r.json() : undefined), () => undefined);
  // No network yet, as when a phone wakes up: this page stays, and tries again.
  if (!me) return void setTimeout(choose, 3000);
  if (!me.account) return location.replace("/account?app");
  const on = me.machines.filter((m) => m.on);
  const wanted = [location.hash.slice(1), localStorage.machine].map((id) => on.find((m) => m.id === id)).find(Boolean) ?? on[0];
  if (!wanted) return location.replace("/account?said=off");
  localStorage.machine = wanted.id;
  // The app has the settings of the account too, and asks for them with the session of this page (MOE-1387).
  const { door } = await import("/door.js");
  // An iPad says that it is a Mac, and a Mac has no fingers on its screen.
  const here = me.devices?.find((d) => d.here);
  if (here?.label.startsWith("Mac") && navigator.maxTouchPoints > 1) door("PATCH", `/api/devices/${here.id}`, JSON.stringify({ name: here.label.replace("Mac", "iPad") })).catch(() => {});
  await open(`/v1/to/${wanted.id}`, wanted.label, door);
}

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

// An iPhone starts an installed page shorter than the screen by the strip of the clock, and gives it the rest when the page changes in some way
// that is not the same on each iOS (MOE-1336). app.css has the one that was enough for others; here each of the known ones is tried on top of the
// last, until one is, and the server's log is told which, as the name of a file that is not there.
async function fits() {
  if (navigator.standalone !== true) return;
  const all = [
    () => {},
    (root, body) => { root.style.overflow = body.style.overflow = "visible"; },
    (root, body) => { root.style.minHeight = body.style.minHeight = `${screen.height}px`; scrollTo(0, 1); scrollTo(0, 0); },
    (root, body) => { body.style.display = "none"; void body.offsetHeight; body.style.display = ""; },
    async (root, body, meta, wait) => { const was = meta.content; meta.content = was.replace("viewport-fit=cover, ", ""); await wait(100); meta.content = was; },
  ];
  const root = document.documentElement, body = document.body, meta = document.querySelector("meta[name=viewport]");
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  // A keyboard takes more than the strip of the clock.
  const lacks = () => innerWidth < innerHeight && screen.height - innerHeight > 0 && screen.height - innerHeight < 120;
  const ios = navigator.userAgent?.match(/Version\/([\d.]+)/)?.[1] ?? "0";
  const says = (what) => fetch(`/assets/screen/ios${ios}-${what}-${screen.width}x${screen.height}-in${innerHeight}-root${Math.round(root.getBoundingClientRect().height)}-y${Math.round(scrollY)}`).catch(() => {});
  if (!lacks()) return says("whole");
  for (const [n, fit] of all.entries()) {
    await fit(root, body, meta, wait);
    await wait(1200);
    says(`fit${n}`);
    if (!lacks()) return;
  }
  // None: a page that moves under the finger is worse than the strip.
  for (const one of [root, body]) one.style.overflow = one.style.minHeight = "";
}

// An app of the home screen is kept for days as it was: back on the screen, it takes the version the server has now. What was written is kept.
async function renews() {
  if (document.visibilityState !== "visible") return;
  const page = await fetch(location.pathname, { cache: "no-store" }).then((r) => r.ok && !r.redirected ? r.text() : "", () => "");
  const [now] = page.match(/boot-[0-9a-f]+\.js/) ?? [];
  if (now && !import.meta.url.endsWith(now)) location.reload();
}

// The bar of glass over the keyboard of an iPhone (Safari 26 on) has room of its own over it. With `resizes-content` the page ends above that
// room, and nothing can be drawn there; without it the page keeps its height and Moe is told how much is covered (`keyboard_air`, MOE-1367).
// What the phone says once the keyboard is up goes to the server's log, as in `fits`.
function keyboard() {
  const agent = navigator.userAgent ?? "";
  if (!agent.includes("iPhone") || !(Number(agent.match(/Version\/(\d+)/)?.[1]) >= 26)) return;
  const meta = document.querySelector("meta[name=viewport]");
  meta.content = meta.content.replace(/,? *interactive-widget=[a-z-]+/, "");
  const view = window.visualViewport;
  let said = false, after = 0;
  view?.addEventListener("resize", () => {
    clearTimeout(after);
    after = setTimeout(() => {
      if (said || screen.height - view.height < 200) return;
      said = true;
      fetch(`/assets/screen/keyboard-in${innerHeight}-seen${Math.round(view.height)}-top${Math.round(view.offsetTop)}`).catch(() => {});
    }, 600);
  });
}

async function open(path, name, door) {
  // The size of the page is worth less than the page.
  fits().catch((e) => console.error(e));
  try { keyboard(); } catch (e) { console.error(e); }
  document.addEventListener("visibilitychange", renews);
  const { default: init, start } = await import("/assets/__GLUE__");
  // The entries of a page that was loaded before are not of this one.
  history.replaceState(null, "", location.pathname);
  // Without it everything works, and starts slower.
  navigator.serviceWorker?.register("/sw.js").catch(() => {});
  await init({ module_or_path: "/assets/__WASM__" });
  start((location.protocol === "https:" ? "wss://" : "ws://") + location.host + path, "/assets/__MERMAID__", "/assets/__COLOURS__", name, door, door && sessionStorage.opens === "account");
  if (door) sessionStorage.removeItem("opens");
  document.getElementById("wait").remove();
  const now = performance.getEntriesByType("resource").map((r) => new URL(r.name).pathname).filter((p) => p.startsWith("/assets/"));
  navigator.serviceWorker?.ready.then((sw) => sw.active?.postMessage(now)).catch(() => {});
}
