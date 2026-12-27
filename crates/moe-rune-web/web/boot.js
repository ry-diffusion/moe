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

// On an installed iPhone page, WebKit can leave one or both safe areas out of the viewport height
// even when the page starts behind the clock. Check both the canvas viewport and Rune's 100lvh probe.
function whole() {
  const root = document.documentElement;
  if (navigator.standalone !== true || innerHeight <= innerWidth) {
    root.classList.remove("short");
    return;
  }
  const probe = document.body.appendChild(document.createElement("div"));
  probe.className = "inset";
  const style = getComputedStyle(probe);
  const top = parseFloat(style.paddingTop);
  const bottom = parseFloat(style.paddingBottom);
  const lacks = screen.height - Math.min(innerHeight, probe.offsetHeight || innerHeight);
  probe.remove();
  // A taller gap can be the keyboard. Leave that to Rune's visual viewport handling.
  const short = top > 0 && [top, bottom, top + bottom].some((inset) => inset > 0 && Math.abs(lacks - inset) < 4);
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
