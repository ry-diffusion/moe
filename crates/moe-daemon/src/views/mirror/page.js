// The page's end of a mirror (`views/mirror.rs`): what the page is made of goes to who came by a link, and then each change of it. It runs in
// the page after rrweb's recorder, in the world of Moe's own scripts: it sees the same document, and nothing of the page sees it.
//
// A message is a line: two digits for its head, and the rest in base64. The head is what it is (0 changes, 1 a file, 2 whether only a picture
// shows this page, 3 what is drawn in a canvas), MORE when the next line goes on with it, and NEW when it is the first of a file, or of the whole page: no change before it is of
// any use then.
const MORE = 0x80, NEW = 0x40;
/** Of one line, before the base64: with it and what goes around it, it fits where it goes by (`shares::MESSAGE_MOST`, `host::ANSWER`). */
const PIECE = 480_000;
const FILE_MOST = 4 << 20, FILES_MOST = 40 << 20, FILE_WAIT = 3000;
const LOOK = 200, ALONE = 15000, OFTEN = 2000;
/** A picture this small is no reason to leave the page's own words. */
const SMALL = 2500;
/** Of a canvas: how often it is read, the most of it that is, and how long one in which nothing is drawn yet is waited for. */
const DRAWN = 100, PIXELS = 2e6, BLANK = 1000;

// One of before, of whom nobody has anything.
globalThis.moeMirror?.stop();
const { record } = globalThis.rrwebRecord;
let out = [];
let wake;
let changes = [];
let busy = false;
let picture;
let loose;
let held = "";
let over = [];
let last = 0;
let brought = 0;
let number = 0;
let taken = Date.now();
const files = new Map();
const values = new WeakMap();
const drawings = new WeakMap();
/** How many times the page went whole: what was drawn before is not in the new copy. */
let times = 0;

const wait = (ms) => new Promise((go) => setTimeout(go, ms));
const node = (id) => record.mirror.getNode(id);

function base64(bytes) {
  let all = "";
  for (let at = 0; at < bytes.length; at += 32768) all += String.fromCharCode(...bytes.subarray(at, at + 32768));
  return btoa(all);
}

function put(kind, bytes, flags = 0) {
  for (let at = 0; at === 0 || at < bytes.length; at += PIECE) {
    const head = kind | (at ? 0 : flags) | (at + PIECE < bytes.length ? MORE : 0);
    out.push(head.toString(16).padStart(2, "0") + base64(bytes.subarray(at, at + PIECE)));
  }
  wake?.();
}

const small = async (words) => new Uint8Array(await new Response(new Blob([words]).stream().pipeThrough(new CompressionStream("deflate-raw"))).arrayBuffer());

/** A file the page shows, by the address it has there: the page asks for it, as it did before. Its number, or nothing when it cannot be had. */
async function file(url) {
  try {
    const answer = await fetch(url, { cache: "force-cache" });
    const type = answer.headers.get("content-type") ?? "";
    if (!answer.ok || type.startsWith("text/html")) return;
    const bytes = new Uint8Array(await answer.arrayBuffer());
    if (bytes.length > FILE_MOST || brought + bytes.length > FILES_MOST) return;
    brought += bytes.length;
    const n = number++;
    const head = new TextEncoder().encode(JSON.stringify({ n, type }));
    const all = new Uint8Array(2 + head.length + bytes.length);
    new DataView(all.buffer).setUint16(0, head.length);
    all.set(head, 2);
    all.set(bytes, 2 + head.length);
    put(1, all, NEW);
    return n;
  } catch {
    // Of another site that does not let it be read: the browser of the guest asks that site.
  }
}

const SHOWS = { src: ["img", "input"], srcset: ["img", "source"], poster: ["video"], href: ["image", "use"], "xlink:href": ["image", "use"] };

/** Rules as the copy needs them. Nothing in it is under a pointer or has the keyboard, so what is here is a class there, with the name rrweb gives it
 * (`hand`); it would do so itself, and leaves out the rules of what is not under the pointer. What the computer has is asked of this one. How wide a
 * scroll bar is goes apart (`bar`): these would have each system decide. */
const rules = (css) => css
  .replace(/(?<!\\|hover\s*):(hover|focus-within|focus-visible|focus|active)(?![\w-])/g, ".\\3a $1")
  .replace(/\((?:any-)?(?:hover|pointer)\s*:\s*\w+\s*\)/g, (asked) => (matchMedia(asked).matches ? "(min-width: 0px)" : "(max-width: 0px)"))
  .replace(/scrollbar-(color\s*:[^;}]*|width\s*:\s*(thin|auto)\s*);?/g, "");

/** The same event, with `see` of each address of a file in it. */
function walk(v, see, key, tag) {
  if (typeof v === "string") {
    if (tag === "style" || key === "_cssText") v = rules(v);
    if (v.includes("url(")) return v.replace(/url\(\s*(["']?)([^"')]+)\1\s*\)/g, (_, _q, url) => `url("${see(url)}")`);
    if (!SHOWS[key]?.includes(tag)) return v;
    return key === "srcset" ? v.replace(/(^|,\s+)(\S+)/g, (_, before, url) => before + see(url)) : see(v);
  }
  if (Array.isArray(v)) return v.map((one) => walk(one, see, key, tag));
  if (!v || typeof v !== "object") return v;
  // A change says of what it is by its number; one of words is of what they are in.
  const its = v.tagName || !v.id ? undefined : v.attributes ? node(v.id) : "value" in v ? node(v.id)?.parentNode : undefined;
  const of = v.tagName ?? its?.nodeName?.toLowerCase() ?? tag;
  // What the page does at a press is code, and none of it goes.
  const kept = Object.entries(v).filter(([k]) => key !== "attributes" || !k.startsWith("on"));
  const all = Object.fromEntries(kept.map(([k, one]) => [k, walk(one, see, k, of)]));
  // The copy opens and closes them (`hand`), and none by itself for another that opens.
  if (typeof all.attributes?.popover === "string") all.attributes.popover = "manual";
  // The icon of the tab, and what a page asks for early: not what it shows.
  if (of === "link" && all.attributes && !/stylesheet/.test(all.attributes.rel ?? node(v.id)?.rel)) delete all.attributes.href;
  // Nobody sees it on the page.
  if (of === "input" && all.attributes && (all.attributes.type ?? node(v.id)?.type) === "hidden") delete all.attributes.value;
  return all;
}

async function send() {
  if (busy) return;
  busy = true;
  while (changes.length) {
    // What changes together goes together.
    await wait(16);
    const from = changes.findLastIndex((e) => e.type === 4);
    const all = changes.splice(0).slice(Math.max(from, 0));
    const asked = new Set();
    walk(all, (url) => (/^(https?|blob):/.test(url) && asked.add(url.split("#")[0]), url));
    for (const url of asked) if (!files.has(url)) files.set(url, file(url));
    const have = new Map();
    await Promise.race([Promise.all([...asked].map(async (url) => have.set(url, await files.get(url)))), wait(FILE_WAIT)]);
    const words = walk(all, (url) => {
      const [at, part] = url.split("#");
      const n = have.get(at);
      return n === undefined ? url : `moe-file:${n};${part ? `#${part}` : ""}`;
    });
    const bytes = await small(JSON.stringify(words));
    // Pieces of files stay: the ones that were sent are not asked for again.
    if (from >= 0) out = out.filter((line) => (parseInt(line.slice(0, 2), 16) & 0x3f) !== 0);
    if (picture) continue;
    put(0, bytes, from >= 0 ? NEW : 0);
    if (from >= 0) {
      times++;
      setTimeout(draw);
    }
  }
  busy = false;
}

function emit(e) {
  if (picture) return;
  // Its address is not for who looks.
  if (e.type === 4) Object.assign(e.data, { href: "", dark: matchMedia("(prefers-color-scheme: dark)").matches, bar: bar() });
  if (e.type === 3 && e.data.source === 5) values.set(node(e.data.id), state(node(e.data.id)));
  changes.push(e);
  if (e.type === 2) {
    held = "";
    setTimeout(hand);
  }
  send();
}

/** What is under the pointer, what is pressed and what has the keyboard, and what is open over the page (`popover`), the last one on top: its
 * document says none of it. */
// shortcut: not what is inside of a shadow; look into each if an app made of those is shared.
function hand() {
  const id = (e) => (e ? record.mirror.getId(e) : -1);
  const under = (what) => id([...document.querySelectorAll(what)].pop());
  const has = document.activeElement === document.body ? null : document.activeElement;
  const open = [...document.querySelectorAll(":popover-open")].map(id);
  over = [...over.filter((one) => open.includes(one)), ...open.filter((one) => !over.includes(one))];
  const payload = { hover: under(":hover"), active: under(":active"), focus: id(has), visible: !!has?.matches(":focus-visible"), over };
  const now = JSON.stringify(payload);
  if (now === held) return;
  held = now;
  emit({ type: 5, timestamp: Date.now(), data: { tag: "hand", payload } });
}

/** How much of a box its scroll bar takes: nothing on most Macs, and a good piece elsewhere. Of one that scrolls and has no bar of its own making. */
function bar() {
  for (const e of document.querySelectorAll("*")) {
    if (e.scrollHeight <= e.clientHeight || !e.clientHeight) continue;
    if (e === document.documentElement) {
      if (getComputedStyle(e).overflowY !== "hidden") return innerWidth - e.clientWidth;
      continue;
    }
    const its = getComputedStyle(e);
    if (!/auto|scroll/.test(its.overflowY) || getComputedStyle(e, "::-webkit-scrollbar").width !== "auto") continue;
    return Math.max(0, Math.round(e.offsetWidth - e.clientWidth - parseFloat(its.borderLeftWidth) - parseFloat(its.borderRightWidth)));
  }
  return 0;
}

const seen = (e) => e.checkVisibility({ visibilityProperty: true });

/** What is drawn in each canvas goes as a picture of it alone, when it is another than before: its document says none of it. */
function draw() {
  for (const e of document.querySelectorAll("canvas")) {
    if (!drawings.has(e)) drawings.set(e, { since: picture === undefined ? 0 : Date.now(), next: 0 });
    const its = drawings.get(e);
    if (its.busy || Date.now() < its.next || its.flat === false || (its.flat && picture) || !e.width || !e.height || !seen(e)) continue;
    const { top, bottom } = e.getBoundingClientRect();
    // One that is far from what is on the screen is read when it comes near.
    if (its.flat && (bottom < -innerHeight || top > 2 * innerHeight)) continue;
    const from = performance.now();
    const by = Math.min(1, Math.sqrt(PIXELS / (e.width * e.height)));
    const [width, height] = [Math.ceil(e.width * by), Math.ceil(e.height * by)];
    if (its.of?.width !== width || its.of.height !== height) its.of = new OffscreenCanvas(width, height);
    const pen = its.of.getContext("2d", { willReadFrequently: true });
    let sum = 0, any = 0;
    try {
      pen.clearRect(0, 0, width, height);
      pen.drawImage(e, 0, 0, width, height);
      for (const dot of new Uint32Array(pen.getImageData(0, 0, width, height).data.buffer)) {
        sum = (Math.imul(sum, 31) + dot) | 0;
        any |= dot;
      }
      // Only of one with something in it is it asked what draws there: on an empty one the question itself would decide it, for the page too.
      if (any) its.flat ??= !!e.getContext("2d");
    } catch {
      // It has something of another site in it, or is drawn elsewhere.
      its.flat = false;
    }
    const id = record.mirror.getId(e);
    const same = its.sum === sum && its.times === times;
    // A page is not slowed by who looks at it: a tenth of its time, and less while nothing changes.
    its.next = Date.now() + (performance.now() - from) * (same ? 20 : 10);
    if (!its.flat || same || picture !== false || !times || id < 0) continue;
    [its.sum, its.times, its.busy] = [sum, times, true];
    drawing(id, its, by).finally(() => { its.busy = false; });
  }
}

async function drawing(id, its, by) {
  for (const quality of [0.9, 0.6, 0.3]) {
    const picture = await its.of.convertToBlob({ type: "image/webp", quality });
    if (picture.size + 8 > PIECE) continue;
    const all = new Uint8Array(8 + picture.size);
    const head = new DataView(all.buffer);
    head.setUint32(0, id);
    head.setFloat32(4, by);
    all.set(new Uint8Array(await picture.arrayBuffer()), 8);
    return put(3, all, NEW);
  }
  its.flat = false;
}

/** Whether the copy has what is drawn there. An empty one is new, or the glass over another, or has what this world cannot read (WebGL). */
function copied(e) {
  const { flat, since } = drawings.get(e) ?? {};
  if (flat !== undefined || Date.now() - since < BLANK) return flat ?? true;
  for (let one = e; (one = one.previousElementSibling); ) if (drawings.get(one)?.flat) return true;
  return false;
}

const state = (e) => e && `${e.type} ${e.checked} ${e.value}`;

/** What a page can do that its document does not say, seen from this world: it is looked for. */
function look() {
  // Nobody asks any more.
  if (Date.now() - taken > ALONE) return stop();
  if (picture !== false) draw();
  const only = [...document.querySelectorAll("canvas, video, iframe, embed, object")].some((e) => {
    if (e.nodeName === "IFRAME" && e.contentDocument) return false;
    const { width, height } = e.getBoundingClientRect();
    return width * height > SMALL && seen(e) && !(e.nodeName === "CANVAS" && copied(e));
  });
  if (only !== picture) {
    const back = picture;
    picture = only;
    put(2, new Uint8Array([Number(only)]));
    if (back) whole();
  }
  if (picture) return;
  hand();
  // A value that the page set by itself.
  for (const e of document.querySelectorAll("input, textarea, select")) {
    const now = state(e);
    const id = values.has(e) && values.get(e) !== now && e.type !== "hidden" ? record.mirror.getId(e) : -1;
    values.set(e, now);
    if (id > 0) emit({ type: 3, timestamp: Date.now(), data: { source: 5, id, text: e.type === "password" ? "*".repeat(e.value.length) : e.value, isChecked: !!e.checked } });
  }
  // shortcut: rules put in a sheet with no text (styled-components and emotion in production) send the page whole again; send only the rule if
  // a page that does it all the time is slow to follow.
  const many = (sheet) => { try { return sheet.cssRules.length; } catch { return 0; } };
  const blank = [...document.styleSheets].filter((s) => s.ownerNode?.nodeName === "STYLE" && !s.ownerNode.textContent.trim());
  const now = [...blank, ...document.adoptedStyleSheets].map(many).join();
  // Not again at once: the copy of before has to be on a screen first.
  if (now !== loose && Date.now() - last > OFTEN) {
    if (loose !== undefined) whole();
    loose = now;
  }
}

function whole() {
  last = Date.now();
  record.takeFullSnapshot(true);
}

look();
const quit = record({ emit, recordAfter: "DOMContentLoaded", slimDOMOptions: "all", inlineStylesheet: true, sampling: { mousemove: false, mouseInteraction: false, scroll: 50 } });
const again = setInterval(look, LOOK);
const drawn = setInterval(() => picture || draw(), DRAWN);
const moves = ["mouseover", "mousedown", "mouseup", "focusin", "focusout", "toggle"];
// Once the page is done with it.
const moved = () => setTimeout(hand);
for (const one of moves) addEventListener(one, moved, true);
function stop() {
  clearInterval(again);
  clearInterval(drawn);
  for (const one of moves) removeEventListener(one, moved, true);
  quit?.();
  delete globalThis.moeMirror;
}

globalThis.moeMirror = {
  stop,
  /** Somebody came who has none of it. */
  anew() {
    if (!picture) whole();
  },
  /** What there is to tell, after the site it is of; it waits a while for something. */
  async take() {
    taken = Date.now();
    if (!out.length) await Promise.race([new Promise((go) => { wake = go; }), wait(900)]);
    let n = 0;
    while (n < out.length && (n === 0 || out.slice(0, n + 1).reduce((sum, line) => sum + line.length, 0) < 900_000)) n++;
    return [location.origin, ...out.splice(0, n)].join("\n");
  },
  /** What a guest chose of a list: the one that the engine opens is no part of the page, so they open their own. */
  pick(id, n) {
    const e = node(id);
    const one = e?.nodeName === "SELECT" && e.isConnected && !e.disabled && e.options[n];
    if (!one || one.selected || one.disabled || one.parentNode.disabled) return;
    e.selectedIndex = n;
    for (const type of ["input", "change"]) e.dispatchEvent(new Event(type, { bubbles: true }));
  },
  /** Where a place of something in the copy is here: the letters of the guest's computer may be wider. */
  at(id, x, y) {
    const e = node(id);
    const box = e?.isConnected && e.getBoundingClientRect?.();
    if (!box || !box.width || !box.height || e.ownerDocument !== document) return "";
    const [left, top] = [box.left + x * box.width, box.top + y * box.height];
    return left >= 0 && top >= 0 && left < innerWidth && top < innerHeight ? `${left} ${top}` : "";
  },
};
return "on";
