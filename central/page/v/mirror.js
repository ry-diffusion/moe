/** The copy of a shared page: what it is made of comes from the page itself (`crates/moe-daemon/src/views/mirror/page.js`) and this browser draws it. No
 * code of that page is in it, and nothing here can touch it: a hand goes to the page of who shares it, as it does with a picture. */

const MORE = 0x80, NEW = 0x40;

let library;
/** Only for who has something to draw: it is large. */
const load = () => (library ??= new Promise((go, no) => {
  const script = document.createElement("script");
  script.src = "replay.min.js";
  script.onload = () => go(window.rrwebReplay.Replayer);
  script.onerror = no;
  document.head.append(script);
}));

const inflate = (bytes) => new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("deflate-raw"))).text();
const drawn = () => new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go)));

/** Draws in `root`; `shown` is called with its width and height when a whole page is there, and when it has another size. */
export function mirror(root, shown) {
  const files = new Map();
  let parts = [[], []];
  let line = Promise.resolve();
  let now, next, focus, asked;
  let place = "";

  function file(bytes) {
    const from = 2 + new DataView(bytes.buffer, bytes.byteOffset).getUint16(0);
    const { n, type } = JSON.parse(new TextDecoder().decode(bytes.subarray(2, from)));
    const was = files.get(n);
    files.set(n, URL.createObjectURL(new Blob([bytes.subarray(from)], { type })));
    // The page that is still on the screen may ask for it once more.
    if (was) setTimeout(() => URL.revokeObjectURL(was), 10000);
  }

  const drop = (page) => {
    page?.player.destroy();
    page?.box.remove();
  };

  /** A new page is made behind the one that is there, which goes when it is ready. */
  function fresh(Replayer) {
    drop(next);
    const box = document.createElement("div");
    box.style.transform = place;
    root.append(box);
    const player = new Replayer([], { root: box, liveMode: true, mouseTail: false, triggerFocus: false, useVirtualDom: false, showWarning: false, pauseAnimation: false });
    const page = (next = { player, box, ring: document.createElement("i") });
    box.append(page.ring);
    player.on("resize", ({ width, height }) => {
      page.size = [width, height];
      if (page === now) shown(page.size);
    });
    player.on("fullsnapshot-rebuilded", async () => {
      await drawn();
      if (page !== next) return;
      drop(now);
      [now, next, focus] = [page, null, null];
      box.className = "on";
      shown(page.size);
    });
    player.startLive(Date.now());
  }

  async function changes(bytes, anew) {
    const Replayer = await load();
    const words = (await inflate(bytes)).replace(/moe-file:(\d+);/g, (_, n) => files.get(Number(n)) ?? "about:blank");
    if (anew) fresh(Replayer);
    const page = next ?? now;
    if (!page) return;
    for (const e of JSON.parse(words)) {
      if (e.type === 4) page.player.iframe.style.colorScheme = e.data.dark ? "dark" : "light";
      if (e.type === 3 && e.data.source === 2 && (e.data.type === 5 || e.data.type === 6)) focus = e.data.type === 5 ? e.data.id : null;
      // By this clock and not by the other computer's: it is drawn as it comes.
      page.player.addEvent({ ...e, timestamp: Date.now() + 10 });
    }
    clearTimeout(asked);
    asked = setTimeout(ring, 60);
  }

  /** Around the field that has the keyboard on the page: here nothing has it. */
  function ring() {
    if (!now) return;
    const e = focus && now.player.getMirror().getNode(focus);
    const box = e?.matches?.("input, textarea, select, [contenteditable]") && e.getBoundingClientRect();
    now.ring.hidden = !box;
    if (box) Object.assign(now.ring.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
  }

  return {
    get on() { return !!now; },
    take(head, bytes) {
      const kind = head & 1;
      if (head & NEW) parts[kind] = [];
      const all = parts[kind];
      all.push(bytes);
      const anew = (all.anew ||= !!(head & NEW));
      if (head & MORE) return;
      parts[kind] = [];
      line = line.then(async () => {
        const whole = new Uint8Array(await new Blob(all).arrayBuffer());
        await (kind ? file(whole) : changes(whole, anew));
      }).catch((e) => console.error(e));
    },
    /** Only a picture shows the page now. */
    off() {
      drop(next);
      drop(now);
      now = next = focus = null;
    },
    fit(left, top, by) {
      place = `translate(${left}px, ${top}px) scale(${by})`;
      for (const page of [now, next]) if (page) page.box.style.transform = place;
    },
    /** What is at this place of the page, and where in it. */
    aim(x, y) {
      const e = now?.player.iframe.contentDocument?.elementFromPoint(x, y);
      const id = e ? now.player.getMirror().getId(e) : -1;
      if (id < 0) return null;
      const { left, top, width, height } = e.getBoundingClientRect();
      return { id, x: (x - left) / width, y: (y - top) / height };
    },
  };
}
