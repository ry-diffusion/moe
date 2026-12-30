/** A view of somebody's Moe, seen and touched by a link (`crates/moe-daemon/src/views/shares.rs`). The key is after the `#`, which no server is sent. */

import { straight } from "./direct.js";
import { mirror } from "./mirror.js";

const PT = {
  title: "Você foi convidado", why: "Alguém compartilhou uma tela com você. Dá para ver ao vivo, tocar e digitar, junto com quem estiver nela.", ask: "Pedir a vez", hand: "Passar a vez", leave: (n) => `Sair da fila (${n}º)`, mine: "É a sua vez.", watch: "Só quem está com a vez mexe. Peça a vez.",
  alone: "Agora cada um está na sua tela.", app: "O app que compartilharam com você", name: "Seu nome", enter: "Entrar",
  quality: "Qualidade", looks: "Qualidade da transmissão", page: "Melhor qualidade", pageTag: "Direct Drive", pageWhy: "Nítida e rápida. Recomendada.", only: "Não dá para esta página: ela só aparece em vídeo.",
  video: "Vídeo", videoWhy: "Use se alguma coisa aparecer errada.", light: "Vídeo econômico", lightWhy: "Gasta menos internet. A imagem perde nitidez.",
  speed: "Velocidade", still: "tela parada", delay: "Latência", more: "Avançado",
  access: "Conexão direta", accessTag: "Direct Access", accessWhy: "Desligada: tudo passa pelo servidor.", accessTries: "Tentando ligar direto…", accessOn: "Ligada: mais rápida, sem passar pelo servidor. Você e quem compartilhou podem ver o IP um do outro.", accessNot: "Esta rede não deixou. Está pelo servidor, e funciona igual.",
  copy: "Copiar", copied: "Copiado.", notCopied: "Não deu para copiar. Tente Ctrl+C.",
  owner: "Dono", you: "Você", keys: "Teclado", screen: "Tela compartilhada", again: "Sem conexão. Tentando de novo…", back: "De volta.",
  ended: "Este convite acabou", endedWhy: "Quem compartilhou encerrou, ou passaram as 24 horas. Peça um link novo.",
  full: "A tela está cheia", fullWhy: "Já tem gente demais nela agora. Tente de novo daqui a pouco.", away: "O computador está desligado", awayWhy: "Quem compartilhou precisa estar com o Moe aberto. Tente de novo daqui a pouco.",
  what: "Este link está incompleto", whatWhy: "Copie o endereço inteiro, até a última letra, e abra de novo.", retry: "Tentar de novo",
};
const EN = {
  title: "You are invited", why: "Somebody shared a screen with you. You can watch it live, touch it and type in it, together with whoever is there.", ask: "Ask for a turn", hand: "Hand on the turn", leave: (n) => `Leave the line (${n})`, mine: "It is your turn.", watch: "Only who has the turn touches it. Ask for a turn.",
  alone: "Now each one has a screen of their own.", app: "The app that was shared with you", name: "Your name", enter: "Come in",
  quality: "Quality", looks: "Stream quality", page: "Best quality", pageTag: "Direct Drive", pageWhy: "Sharp and fast. Recommended.", only: "Not for this page: it can only be seen as video.",
  video: "Video", videoWhy: "Use it if something looks wrong.", light: "Light video", lightWhy: "Uses less data. The picture is less sharp.",
  speed: "Speed", still: "nothing moves", delay: "Latency", more: "Advanced",
  access: "Direct connection", accessTag: "Direct Access", accessWhy: "Off: everything goes through the server.", accessTries: "Trying to connect directly…", accessOn: "On: faster, with no server between. You and whoever shared it can see the IP of each other.", accessNot: "This network did not allow it. It goes through the server, and works the same.",
  copy: "Copy", copied: "Copied.", notCopied: "It could not be copied. Try Ctrl+C.",
  owner: "Owner", you: "You", keys: "Keyboard", screen: "Shared screen", again: "No connection. Trying again…", back: "Back again.",
  ended: "This invite is over", endedWhy: "Whoever shared it ended it, or its 24 hours went by. Ask for a new link.",
  full: "The screen is full", fullWhy: "There are too many people in it now. Try again in a while.", away: "The computer is off", awayWhy: "Whoever shared it has to have Moe open. Try again in a while.",
  what: "This link is not complete", whatWhy: "Copy the whole address, to its last letter, and open it again.", retry: "Try again",
};
const pt = navigator.language.toLowerCase().startsWith("pt");
const T = pt ? PT : EN;
document.documentElement.lang = pt ? "pt-BR" : "en";

const $ = (id) => document.getElementById(id);
const [page, live, stage, screen, points, wait, who, type, keys, notice, turn] = ["page", "live", "stage", "screen", "points", "wait", "who", "type", "keys", "notice", "turn"].map($);
/** Of each one in the view, by their number: the same in Moe (`moe_kit::beside::GUESTS`). */
const COLOURS = ["#ff7b52", "#3ddbd9", "#be95ff", "#42be65", "#ff7eb6", "#f1c21b", "#78a9ff", "#d4bbff", "#08bdba"];
const ARROW = "M220.49,207.8,207.8,220.49a12,12,0,0,1-17,0l-56.57-56.57L115,214.08l-.13.33A15.84,15.84,0,0,1,100.26,224l-.78,0a15.82,15.82,0,0,1-14.41-11L32.8,52.92A15.95,15.95,0,0,1,52.92,32.8L213,85.07a16,16,0,0,1,1.41,29.8l-.33.13-50.16,19.27,56.57,56.56A12,12,0,0,1,220.49,207.8Z";

let name = "";
let me = 0;
let socket;
/** The page's size in its own points, which is what a touch is said in. */
let size = [0, 0];
/** The one the pointers are said in. For some frames it is not the one of what is drawn, which comes another way. */
let spoken = [0, 0];
let others = [];
let tries = 0;
/** How everybody is in the view (`How`, shares.rs): all in one screen, taking turns in it, or each with the app itself. */
let how = { mode: "together", turn: 0, line: [] };
/** Whether this browser may look for a way with no server between, which shows its address to who shares. A no that was said here stays. */
const wants = () => localStorage.access !== "no";

function h(tag, props = {}, ...inside) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) k.startsWith("on") ? e.addEventListener(k.slice(2), v) : e.setAttribute(k, v);
  e.append(...inside);
  return e;
}

function alone(title, why, ...inside) {
  live.hidden = true;
  page.hidden = false;
  page.replaceChildren(h("div", { class: "hero" }, h("img", { src: "/icon.png", alt: "" }), h("h1", {}, title), h("p", {}, why)), ...inside);
}

const over = (word) => alone(T[word], T[`${word}Why`], ...(word === "ended" || word === "what" ? [] : [h("div", { class: "stack" }, h("button", { class: "first", onclick: () => enter() }, T.retry))]));

function hello() {
  const field = h("input", { type: "text", autocomplete: "given-name", maxlength: "40", required: "", value: localStorage.guest ?? "" });
  const go = (e) => {
    e.preventDefault();
    name = localStorage.guest = field.value.trim();
    if (name) enter();
  };
  alone(T.title, T.why, h("form", { class: "stack", onsubmit: go }, h("label", {}, T.name, field), h("button", { class: "first" }, T.enter)));
  field.focus();
}

function enter() {
  page.hidden = true;
  live.hidden = false;
  wait.hidden = false;
  tries = 0;
  connect();
}

// ---- the line -------------------------------------------------------------------------------------------------------------------

const line = (what) => socket?.readyState === WebSocket.OPEN && socket.send(JSON.stringify(what));
const say = (what) => way.say(what) || line(what);

const way = straight(line, comes, (on) => (access.lastChild.lastChild.textContent = !direct() ? T.accessWhy : on ? T.accessOn : T.accessNot));
/** Each with the app itself has nothing to send by it. */
const direct = () => how.direct && how.mode !== "each" && wants();

let came = 0;
function comes(data) {
  came += data.length ?? data.byteLength;
  if (typeof data === "string") return told(JSON.parse(data));
  // A picture begins with its length, which is never this large.
  const bytes = new Uint8Array(data);
  bytes[3] === 0x40 ? copy.take(bytes[0], bytes.subarray(4)) : picture(data);
}

function connect() {
  const [machine, key] = location.hash.slice(1).split(".");
  if (!machine || !key) return over("what");
  const mine = (socket = new WebSocket(`${location.protocol === "http:" ? "ws" : "wss"}://${location.host}/v1/view/${encodeURIComponent(machine)}`));
  mine.binaryType = "arraybuffer";
  mine.onopen = () => {
    say({ key, name, mirror: true });
    if (video()) say({ Draws: false });
    room();
  };
  mine.onmessage = ({ data }) => comes(data);
  mine.onclose = ({ reason }) => {
    if (mine !== socket) return;
    way.ends();
    if (["ended", "full", "what"].includes(reason)) return over(reason);
    // The first time, somebody has to be told that nobody is there; later it is a line that fell.
    if (++tries > 5) return over("away");
    notice.textContent = T.again;
    setTimeout(connect, Math.min(1000 * 2 ** tries, 8000));
  };
}

function told(said) {
  if (said.direct !== undefined) return way.told(said.direct);
  if (said.title) document.title = said.title;
  if (said.you !== undefined) {
    me = said.you;
    looks.firstChild.hidden = !said.draws;
    [picks, pings] = [!!said.picks, !!said.pings];
    can = true;
    looked();
    if (tries && notice.textContent) {
      notice.textContent = T.back;
      setTimeout(() => (notice.textContent = ""), 2000);
    }
    tries = 0;
  }
  if (said.pong !== undefined) return ponged(said.pong);
  if (said.can !== undefined) {
    can = said.can;
    looked();
  }
  if (said.who) {
    others = said.who;
    spoken = said.size;
    if (!size[0]) size = spoken;
    becomes(said.how ?? how);
    fit();
    draw();
  }
}

/** Whether the page that is there can be drawn here. What is chosen is of this browser, and stays. */
let can = true;
const video = () => ["video", "light"].includes(localStorage.looks);
const [looks, access, menu] = ["looks", "access", "menu"].map($);
const choice = (title, tag, why) => h("span", {}, h("b", {}, title, ...(tag ? [h("i", {}, tag)] : [])), h("small", {}, why));
function looked() {
  const now = can && !video() ? "page" : video() ? localStorage.looks : "video";
  for (const b of looks.children) b.setAttribute("aria-checked", b.value === now);
  looks.firstChild.disabled = !can;
  looks.firstChild.querySelector("small").textContent = can ? T.pageWhy : T.only;
}
looks.setAttribute("aria-label", T.looks);
looks.append(...["page", "video", "light"].map((value) => h("button", { value, role: "radio", onclick: () => {
  localStorage.looks = value;
  say({ Draws: value === "page" });
  room();
  looked();
  menu.hidePopover();
} }, choice(T[value], T[`${value}Tag`], T[`${value}Why`]))));

/** With no server between, or with it, as was chosen here and the other side lets. */
function goes() {
  access.setAttribute("aria-checked", wants());
  if (way.may(direct())) access.lastChild.lastChild.textContent = direct() ? T.accessTries : T.accessWhy;
}
access.append(choice(T.access, T.accessTag, T.accessWhy));
access.addEventListener("click", () => {
  localStorage.access = wants() ? "no" : "yes";
  goes();
});
$("more").firstChild.textContent = T.more;
$("menu-title").textContent = T.looks;

// How fast it comes and how long a word takes there and back, only while somebody looks at it.
const [speed, delay] = ["speed", "delay"].map((id) => { const e = h("b", {}, "…"); $(id).append(T[id], e); return e; });
let [pings, asked, rounds, looks_at] = [false, 0, 0, 0];
function measures() {
  const [from, since] = [came, performance.now()];
  if (pings) {
    asked = since;
    say({ Ping: ++rounds });
  }
  looks_at = setTimeout(() => {
    const bits = ((came - from) * 8) / ((performance.now() - since) / 1000);
    const n = (v) => v.toLocaleString(undefined, { maximumFractionDigits: v < 10 ? 1 : 0 });
    speed.textContent = bits < 1000 ? T.still : bits < 1e6 ? `${n(bits / 1e3)} kb/s` : `${n(bits / 1e6)} Mb/s`;
    measures();
  }, 1000);
}
const ponged = (n) => n === rounds && (delay.textContent = `${Math.max(1, Math.round(performance.now() - asked))} ms`);
menu.addEventListener("toggle", ({ newState }) => {
  clearTimeout(looks_at);
  $("delay").hidden = !pings;
  if (newState === "open") measures();
});
$("quality").append(T.quality);

let hush;
function tell(words) {
  clearTimeout(hush);
  notice.textContent = words;
  hush = setTimeout(() => (notice.textContent = ""), 4000);
}

/** Whether what this person does reaches the page. */
const may = () => how.mode === "together" || (how.mode === "turns" && how.turn === me);

function becomes(now) {
  const was = how;
  how = now;
  live.dataset.mode = now.mode;
  $("more").hidden = !now.direct;
  goes();
  const place = now.line.indexOf(me) + 1;
  turn.hidden = now.mode !== "turns";
  turn.textContent = now.turn === me ? T.hand : place ? T.leave(place) : T.ask;
  turn.className = now.turn === me || !place ? "small first" : "small";
  if (now.mode === "turns" && now.turn === me && was.turn !== me) tell(T.mine);
  if (now.app?.pass !== was.app?.pass) open(now.app).catch((e) => { console.error(e); tell(T.again); });
}

/** The app itself, in this browser: a page of an address that is only for that, where the central server asks the computer that shares it. */
async function open(app) {
  $("app")?.remove();
  if (!app) return;
  const { at } = await (await fetch("/api/views")).json();
  if (how.app !== app) return;
  const asked = new URLSearchParams({ machine: location.hash.slice(1).split(".")[0], pass: app.pass, host: app.host, to: app.path });
  // It is code of somebody else: it does what a page does, and does not take this one elsewhere.
  stage.append(h("iframe", { id: "app", title: T.app, src: `${at}/~moe/in?${asked}`, sandbox: "allow-scripts allow-same-origin allow-forms allow-modals allow-popups allow-downloads", allow: "fullscreen; clipboard-write" }));
  tell(T.alone);
}
turn.addEventListener("click", () => say({ Turn: how.turn !== me && !how.line.includes(me) }));

const label = (w) => w.name || (w.n === 0 ? T.owner : "?");

function draw() {
  who.replaceChildren(...[{ n: me, name: `${name} (${T.you.toLowerCase()})` }, ...others].map((w) => {
    const li = h("li", {}, label(w));
    li.style.setProperty("--who", COLOURS[w.n % COLOURS.length]);
    if (how.mode === "turns" && w.n === how.turn) li.className = "has";
    return li;
  }));
  place();
}

/** As large as the stage lets a page of this shape be. Not as its picture is: while it scrolls they come smaller, to come faster. */
function fit() {
  if (!size[0]) return;
  const by = Math.min(stage.clientWidth / size[0], stage.clientHeight / size[1]);
  [screen.style.width, screen.style.height] = size.map((n) => `${n * by}px`);
  copy.fit((stage.clientWidth - size[0] * by) / 2, (stage.clientHeight - size[1] * by) / 2, by);
}

/** The pointers are kept from one time to the next, so that each goes to its new place and does not jump there. */
function place() {
  const here = new Set();
  const { left, top, width, height } = screen.getBoundingClientRect();
  const from = stage.getBoundingClientRect();
  for (const w of others) {
    if (!w.at || !size[0]) continue;
    const id = `point-${w.n}`;
    here.add(id);
    let e = $(id);
    if (!e) {
      e = h("div", { id, class: "point" });
      e.innerHTML = `<svg viewBox="0 0 256 256" fill="currentColor"><path d="${ARROW}"/></svg>`;
      e.append(h("b", {}, label(w)));
      e.style.setProperty("--who", COLOURS[w.n % COLOURS.length]);
      points.append(e);
    }
    e.lastChild.textContent = label(w);
    // On a whole point: where it stops between two, Safari draws it once more a little aside.
    const [x, y] = [left - from.left + (w.at[0] / spoken[0]) * width, top - from.top + (w.at[1] / spoken[1]) * height].map(Math.round);
    e.style.transform = `translate(${x}px, ${y}px)`;
  }
  for (const e of [...points.children]) if (!here.has(e.id)) e.remove();
}

const pen = screen.getContext("2d");
/** The page itself, drawn here under the screen, which still takes the hand. */
const copy = mirror($("copy"), (its) => {
  size = its;
  unpick();
  pen.clearRect(0, 0, screen.width, screen.height);
  wait.hidden = true;
  fit();
  place();
});
async function picture(data) {
  const head = new DataView(data);
  const image = await createImageBitmap(new Blob([new Uint8Array(data, 8)], { type: "image/jpeg" })).catch(() => null);
  if (image) {
    size = [head.getUint16(4, true), head.getUint16(6, true)];
    if (screen.width !== image.width || screen.height !== image.height) [screen.width, screen.height] = [image.width, image.height];
    pen.drawImage(image, 0, 0);
    copy.off();
    unpick();
    image.close();
    wait.hidden = true;
    fit();
    place();
  }
  // Nobody looks at a page that is hidden: it asks for no more until it is back.
  if (document.hidden) await new Promise((go) => document.addEventListener("visibilitychange", go, { once: true }));
  say("Got");
}

/** How large the pictures are: half of it each way is a quarter of what goes. */
const room = () => {
  const by = localStorage.looks === "light" ? 0.5 : 1;
  say({ Room: { width: Math.round(stage.clientWidth * by), height: Math.round(stage.clientHeight * by), scale: devicePixelRatio } });
};
new ResizeObserver(() => { room(); fit(); place(); }).observe(stage);
// By the line also while nothing else goes by it: one that is silent is cut.
setInterval(() => line("Here"), 20000);

// ---- the hand -------------------------------------------------------------------------------------------------------------------

const NAMES = ["Enter", "Tab", "Escape", "Backspace", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"];
const input = (what) => {
  const press = Object(what).Down;
  if (!may() && press) tell(T.watch);
  // The letters of this computer may be wider than theirs, so a press says what it is on.
  const on = press && copy.aim(press.x, press.y);
  say(on ? { On: { ...on, input: what } } : { Input: what });
};

function at(e) {
  const { left, top, width, height } = screen.getBoundingClientRect();
  const inside = (v, most) => Math.min(Math.max(v, 0), most);
  return { x: inside(((e.clientX - left) / width) * size[0], size[0]), y: inside(((e.clientY - top) / height) * size[1], size[1]) };
}

let next;
/** The newest place, once for each frame of the screen. */
function move(e) {
  if (!next) requestAnimationFrame(() => {
    input({ Move: next });
    screen.style.cursor = copy.reads(next) ? "text" : "";
    next = null;
  });
  next = at(e);
}

/** A list of the page, opened here: what is chosen goes there. */
const pick = $("pick");
function opens({ id, all, at, box }) {
  pick.replaceChildren(...all.flatMap(({ words, of, off, hidden }, n) => {
    if (hidden) return [];
    const one = h("button", { role: "option", "aria-selected": n === at, ...(n === at && { autofocus: "" }), onclick: () => { say({ Pick: { id, n } }); pick.hidePopover(); } }, words || "\u00a0");
    one.disabled = off;
    return of && of !== all[n - 1]?.of ? [h("small", {}, of), one] : [one];
  }));
  const on = screen.getBoundingClientRect();
  const by = on.width / size[0];
  const [left, top, bottom] = [on.left + box.left * by, on.top + box.top * by, on.top + box.bottom * by];
  const under = innerHeight - bottom > Math.min(all.length * 44 + 16, top);
  Object.assign(pick.style, { left: `${left}px`, top: under ? `${bottom + 4}px` : "auto", bottom: under ? "auto" : `${innerHeight - top + 4}px`, minWidth: `${box.width * by}px`, maxHeight: `${(under ? innerHeight - bottom : top) - 16}px` });
  pick.showPopover();
  // Not over the edge of the window.
  pick.style.left = `${Math.max(8, Math.min(left, innerWidth - pick.offsetWidth - 8))}px`;
}
for (const all of [menu, pick]) all.addEventListener("keydown", (e) => {
  const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
  if (!by) return;
  e.preventDefault();
  const each = [...all.querySelectorAll("button:enabled:not([hidden])")];
  each.at((each.indexOf(document.activeElement) + by) % each.length)?.focus();
});

let list;
/** A Moe from before this would not know what was chosen. */
let picks = false;
const down = (at) => (list = picks && may() && copy.list(at.x, at.y)) || input({ Down: at });
function up(at) {
  // Once this press is over: the end of one closes what is open.
  if (list) setTimeout(opens, 0, list);
  else input({ Up: at });
  list = null;
}

/** What is selected here, its words and where they end. Anybody may, who has no turn too: nothing of it goes to the page. */
let picked;
const take = $("take");
function unpick() {
  if (picked) copy.clears();
  picked = null;
  take.hidden = true;
}
/** The button that copies it, under the words, or over them where there is no room. */
function offers() {
  if (!picked) return;
  const on = screen.getBoundingClientRect();
  const by = on.width / size[0];
  const [right, top, bottom] = [on.left + picked.box.right * by, on.top + picked.box.top * by, on.top + picked.box.bottom * by];
  take.hidden = false;
  const left = Math.max(8, Math.min(right - take.offsetWidth / 2, innerWidth - take.offsetWidth - 8));
  const under = bottom + 8 + take.offsetHeight < innerHeight;
  Object.assign(take.style, { left: `${left}px`, top: `${under ? bottom + 8 : Math.max(8, top - 8 - take.offsetHeight)}px` });
}
take.addEventListener("click", async () => {
  tell(await navigator.clipboard.writeText(picked.words).then(() => T.copied, () => T.notCopied));
  unpick();
});
document.addEventListener("copy", (e) => {
  if (!picked) return;
  e.clipboardData.setData("text/plain", picked.words);
  e.preventDefault();
  tell(T.copied);
});

/** A press on words that are to be read: until the hand is pulled or lifted it may be either. */
let pull;
let finger;
screen.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  unpick();
  screen.setPointerCapture(e.pointerId);
  screen.focus({ preventScroll: true });
  const here = at(e);
  const from = [e.clientX, e.clientY];
  if (e.pointerType === "mouse") {
    if (!copy.reads(here)) return down(here);
    pull = { at: here, from };
    return;
  }
  const mine = (finger = { ...here, id: e.pointerId, far: false, from });
  // One that stays on words selects them, as on any page.
  if (copy.reads(here)) setTimeout(() => {
    if (finger !== mine || mine.far) return;
    mine.picks = true;
    picked = copy.selects(here);
  }, 500);
});
screen.addEventListener("pointermove", (e) => {
  const far = (from) => Math.hypot(e.clientX - from[0], e.clientY - from[1]);
  if (e.pointerType === "mouse") {
    if (pull && !pull.far && far(pull.from) >= 4) {
      pull.far = true;
      copy.selects(pull.at, false);
    }
    if (pull?.far) picked = copy.selects(at(e), true);
    return move(e);
  }
  if (finger?.id !== e.pointerId) return;
  if (finger.picks) {
    if (far(finger.from) >= 8) picked = copy.selects(at(e), true);
    return;
  }
  // A finger that goes far enough scrolls, as on any page; one that stayed is a press.
  if (!finger.far && far(finger.from) < 8) return;
  const now = at(e);
  input({ Wheel: { ...now, dx: finger.x - now.x, dy: finger.y - now.y } });
  Object.assign(finger, now, { far: true });
});
const lift = (e) => {
  if (e.pointerType === "mouse") {
    if (e.button !== 0) return;
    const was = pull;
    pull = null;
    if (was?.far) return offers();
    if (was) down(was.at);
    return up(at(e));
  }
  if (finger?.id !== e.pointerId) return;
  if (finger.picks) offers();
  else if (!finger.far && e.type === "pointerup") {
    down(at(e));
    up(at(e));
  }
  finger = null;
};
screen.addEventListener("pointerup", lift);
screen.addEventListener("pointercancel", lift);
screen.addEventListener("dblclick", (e) => {
  if (!copy.reads(at(e))) return;
  picked = copy.selects(at(e));
  offers();
});
screen.addEventListener("wheel", (e) => {
  e.preventDefault();
  // The words go with the page, and what is beside them would not.
  take.hidden = true;
  const by = e.deltaMode === 1 ? 16 : 1;
  input({ Wheel: { ...at(e), dx: e.deltaX * by, dy: e.deltaY * by } });
}, { passive: false });
screen.addEventListener("contextmenu", (e) => e.preventDefault());

screen.addEventListener("keydown", (e) => {
  if (e.metaKey || e.ctrlKey || e.isComposing) return;
  if (NAMES.includes(e.key)) input({ Key: e.key });
  else if ([...e.key].length === 1) input({ Text: e.key });
  else return;
  e.preventDefault();
});
screen.addEventListener("paste", (e) => {
  const words = e.clipboardData?.getData("text/plain");
  if (words) input({ Text: words.slice(0, 1000) });
});

// The keyboard of a phone writes in a field and says little of its keys: what is in it goes to the page, and it stays with one letter to erase.
const KEPT = "\u200b";
type.addEventListener("click", () => { keys.value = KEPT; keys.focus({ preventScroll: true }); });
keys.addEventListener("keydown", (e) => {
  if (e.key !== "Enter" && e.key !== "Tab") return;
  e.preventDefault();
  input({ Key: e.key });
});
const typed = () => {
  const words = keys.value.replace(KEPT, "");
  if (words) input({ Text: words });
  else if (!keys.value) input({ Key: "Backspace" });
  keys.value = KEPT;
};
keys.addEventListener("input", (e) => { if (!e.isComposing) typed(); });
keys.addEventListener("compositionend", typed);

type.textContent = T.keys;
take.textContent = T.copy;
screen.setAttribute("aria-label", T.screen);
wait.setAttribute("aria-label", T.screen);
screen.setAttribute("role", "application");
location.hash.includes(".") ? hello() : over("what");
