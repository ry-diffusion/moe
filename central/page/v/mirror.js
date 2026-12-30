/** The copy of a shared page: what it is made of comes from the page itself (`crates/moe-daemon/src/views/mirror/page.js`) and this browser draws it. No
 * code of that page is in it, and nothing here can touch it: a hand goes to the page of who shares it, as it does with a picture. */

const MORE = 0x80, NEW = 0x40, KIND = 0x3f;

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

/** The scroll bars take of a box what they take on the page: its own may be of another system. What is selected is seen though the copy never has the
 * keyboard. The page's rules come after these. */
const bars = (width) => ["::selection { background: #ff7b5266 }", `::-webkit-scrollbar { width: ${width}px; height: ${width}px }`, ...(width ? ["::-webkit-scrollbar-thumb { background: #8888; border-radius: 9px; border: 3px solid transparent; background-clip: content-box }"] : [])];

/** The letter of a page that is nearest to this place, as its text and how far into it. */
function letter(page, x, y) {
  const spot = page.caretPositionFromPoint?.(x, y);
  if (spot) return [spot.offsetNode, spot.offset];
  const at = page.caretRangeFromPoint?.(x, y);
  return at && [at.startContainer, at.startOffset];
}

/** Whether these are words to read: right under this place, and not of something that is pressed, written in or dragged. */
function readable(page, x, y) {
  const [node] = letter(page, x, y) ?? [];
  const e = node?.nodeType === 3 && node.parentElement;
  if (!e || e.isContentEditable || e.closest("a[href], button, [draggable=true]")) return false;
  const { cursor, userSelect, webkitUserSelect } = getComputedStyle(e);
  if (!["auto", "text"].includes(cursor) || (userSelect ?? webkitUserSelect) === "none") return false;
  const all = page.createRange();
  all.selectNodeContents(node);
  return [...all.getClientRects()].some((r) => x >= r.left - 2 && x <= r.right + 2 && y >= r.top && y <= r.bottom);
}

/** Draws in `root`; `shown` is called with its width and height when a whole page is there, and when it has another size. */
export function mirror(root, shown) {
  const files = new Map();
  const parts = {};
  let line = Promise.resolve();
  let now, next, asked;
  let place = "";
  /** Where the words that are selected begin. They are selected in this copy alone: the page does not know. */
  let start;

  function file(bytes) {
    const from = 2 + new DataView(bytes.buffer, bytes.byteOffset).getUint16(0);
    const { n, type } = JSON.parse(new TextDecoder().decode(bytes.subarray(2, from)));
    const was = files.get(n);
    files.set(n, URL.createObjectURL(new Blob([bytes.subarray(from)], { type })));
    // The page that is still on the screen may ask for it once more.
    if (was) setTimeout(() => URL.revokeObjectURL(was), 10000);
  }

  /** What is drawn in a canvas of the page, which here is an empty one: no script runs in the copy, so it shows a picture in its place. */
  async function drawing(bytes) {
    const page = next ?? now;
    if (!page) return;
    const head = new DataView(bytes.buffer, bytes.byteOffset);
    const [id, by] = [head.getUint32(0), head.getFloat32(4)];
    const url = URL.createObjectURL(new Blob([bytes.subarray(8)], { type: "image/webp" }));
    // Read before it takes the place of the last one, or there would be nothing in between.
    const early = page.player.iframe.contentDocument.createElement("img");
    early.src = url;
    await early.decode();
    const was = page.drawn.get(id);
    page.drawn.set(id, { url, rule: `[moe-drawn="${id}"] { content: ${by < 1 ? `image-set(url("${url}") ${by}x)` : `url("${url}")`} !important }` });
    page.looks.textContent = [...page.drawn.values()].map((d) => d.rule).join("\n");
    draws(page);
    if (was) setTimeout(() => URL.revokeObjectURL(was.url), 1000);
  }

  /** Each canvas is known by its number to the rules that show what is drawn in it. */
  function draws(page) {
    const its = page.player.iframe.contentDocument;
    if (page.drawn.size && !page.looks.isConnected) its?.documentElement?.append(page.looks);
    for (const id of page.drawn.keys()) page.player.getMirror().getNode(id)?.setAttribute?.("moe-drawn", id);
  }

  const drop = (page) => {
    for (const { url } of page?.drawn.values() ?? []) URL.revokeObjectURL(url);
    page?.player.destroy();
    page?.box.remove();
  };

  /** A new page is made behind the one that is there, which goes when it is ready. */
  function fresh(Replayer, { bar = 0 }) {
    drop(next);
    const box = document.createElement("div");
    box.style.transform = place;
    root.append(box);
    const player = new Replayer([], { root: box, liveMode: true, mouseTail: false, triggerFocus: false, useVirtualDom: false, showWarning: false, pauseAnimation: false, insertStyleRules: bars(bar) });
    const page = (next = { player, box, ring: document.createElement("i"), drawn: new Map(), looks: document.createElement("style"), from: performance.now(), began: Date.now() });
    box.append(page.ring);
    player.on("resize", ({ width, height }) => {
      page.size = [width, height];
      if (page === now) shown(page.size);
    });
    player.on("fullsnapshot-rebuilded", async () => {
      await drawn();
      // What is drawn in it comes right after it.
      const empty = () => page.player.iframe.contentDocument.querySelector("canvas:not([moe-drawn])");
      for (let n = 0; n < 10 && page === next && empty(); n++) await new Promise((go) => setTimeout(go, 50));
      if (page !== next) return;
      drop(now);
      [now, next] = [page, null];
      box.className = "on";
      shown(page.size);
    });
    player.on("custom-event", (e) => {
      if (e.data.tag === "hand") page.hand = e.data.payload;
    });
    player.on("event-cast", () => {
      if (!page.asked) page.asked = queueMicrotask(() => holds(page)) ?? true;
    });
    player.startLive(page.began);
  }

  async function changes(bytes, anew) {
    const Replayer = await load();
    const words = (await inflate(bytes)).replace(/moe-file:(\d+);/g, (_, n) => files.get(Number(n)) ?? "about:blank");
    const all = JSON.parse(words);
    if (anew) fresh(Replayer, all[0].data);
    const page = next ?? now;
    if (!page) return;
    for (const e of all) {
      if (e.type === 4) page.player.iframe.style.colorScheme = e.data.dark ? "dark" : "light";
      // As it comes, by the clock the player goes by: one that is set meanwhile would have it do a change before the one it is made to.
      page.player.addEvent({ ...e, timestamp: page.began + performance.now() - page.from + 10 });
    }
    clearTimeout(asked);
    asked = setTimeout(ring, 60);
  }

  /** Marks what is under the pointer, pressed or has the keyboard on the page, as its rules here ask (`rules`, page.js). After each change: one of the
   * classes of a thing takes these away. */
  function holds(page) {
    page.asked = false;
    draws(page);
    // A window that opens takes the keyboard to its first field, here too: what is typed is for the page itself, by the screen over the copy.
    if (document.activeElement === page.player.iframe) root.nextElementSibling.focus({ preventScroll: true });
    if (!page.hand) return;
    const { hover, active, focus, visible, over = [] } = page.hand;
    opens(page.player.iframe.contentDocument, over.map((id) => page.player.getMirror().getNode(id)));
    const has = new Map();
    const mark = (id, name, up) => {
      for (let e = page.player.getMirror().getNode(id); e?.classList; e = up ? e.parentElement : null) has.set(e, [...(has.get(e) ?? []), name]);
    };
    mark(hover, ":hover", true);
    mark(active, ":active", true);
    mark(focus, ":focus", false);
    mark(focus, ":focus-within", true);
    if (visible) mark(focus, ":focus-visible", false);
    for (const [e, names] of page.marked ?? []) for (const name of names) if (!has.get(e)?.includes(name)) e.classList.remove(name);
    for (const [e, names] of has) e.classList.add(...names);
    page.marked = has;
  }

  /** What is open over the page: only its own browser knows it, so here it is opened and closed as there. */
  function opens(page, over) {
    // The library closes a window by taking `open` off it, and a browser still holds one like that over all the rest.
    for (const e of page.querySelectorAll("dialog:modal:not([open])")) {
      e.setAttribute("open", "");
      e.close();
    }
    for (const e of page.querySelectorAll(":popover-open")) if (!over.includes(e)) e.hidePopover();
    for (const e of over) {
      if (!e?.isConnected || !e.popover || e.matches(":popover-open")) continue;
      // Some are placed beside the button that opens them.
      const by = e.id && [...page.querySelectorAll(`[popovertarget="${CSS.escape(e.id)}"]`)].find((b) => !e.contains(b));
      e.showPopover(by ? { source: by } : {});
    }
  }

  /** Around the field that has the keyboard on the page: here nothing has it. */
  function ring() {
    if (!now) return;
    const e = now.hand && now.player.getMirror().getNode(now.hand.focus);
    const box = e?.matches?.("input, textarea, select, [contenteditable]") && e.getBoundingClientRect();
    now.ring.hidden = !box;
    if (box) Object.assign(now.ring.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
  }

  return {
    get on() { return !!now; },
    take(head, bytes) {
      const kind = head & KIND;
      const all = (parts[kind] = (head & NEW ? null : parts[kind]) ?? []);
      all.push(bytes);
      const anew = (all.anew ||= !!(head & NEW));
      if (head & MORE) return;
      parts[kind] = [];
      line = line.then(async () => {
        const whole = new Uint8Array(await new Blob(all).arrayBuffer());
        await [() => changes(whole, anew), () => file(whole), null, () => drawing(whole)][kind]?.();
      }).catch((e) => console.error(e));
    },
    /** Only a picture shows the page now. */
    off() {
      drop(next);
      drop(now);
      now = next = null;
    },
    fit(left, top, by) {
      place = `translate(${left}px, ${top}px) scale(${by})`;
      for (const page of [now, next]) if (page) page.box.style.transform = place;
    },
    /** The list at this place of the page, which only its own browser can open: its number, where it is, and what there is to choose. */
    list(x, y) {
      const e = now?.player.iframe.contentDocument?.elementFromPoint(x, y)?.closest("select");
      const id = e && !e.multiple && e.size < 2 && !e.disabled ? now.player.getMirror().getId(e) : -1;
      if (id < 0) return null;
      const all = [...e.options].map((o) => ({ words: o.label, of: o.parentNode.label, off: o.disabled || !!o.parentNode.disabled, hidden: o.hidden }));
      return { id, all, at: e.selectedIndex, box: e.getBoundingClientRect() };
    },
    /** Whether a hand that is pulled from here selects words. */
    reads({ x, y }) {
      const page = now?.player.iframe.contentDocument;
      return !!page && readable(page, x, y);
    },
    /** Selects the word that is here; with `on` false begins at this letter, and with true goes on to it. What is selected, and the box of its last line. */
    selects({ x, y }, on) {
      const page = now?.player.iframe.contentDocument;
      const to = page && letter(page, x, y);
      if (!to) return null;
      const all = page.getSelection();
      if (on && start?.[0].isConnected) all.setBaseAndExtent(...start, ...to);
      else {
        const [node, n] = to;
        const word = on === undefined && node.nodeType === 3 && new Intl.Segmenter(undefined, { granularity: "word" }).segment(node.data).containing(Math.min(n, node.length - 1));
        start = word ? [node, word.index] : to;
        all.setBaseAndExtent(...start, node, word ? word.index + word.segment.length : n);
      }
      const words = all.toString();
      return words.trim() ? { words, box: [...all.getRangeAt(0).getClientRects()].at(-1) } : null;
    },
    /** Nothing is selected. */
    clears() {
      start = null;
      now?.player.iframe.contentDocument.getSelection()?.empty();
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
