/** A view of somebody's Moe, seen and touched by a link (`crates/moe-daemon/src/views/shares.rs`). The key is after the `#`, which no server is sent. */

import { straight } from "./direct.js";
import { mirror } from "./mirror.js";

const PT = {
  title: "Você foi convidado", why: "Alguém compartilhou uma tela com você. Dá para ver ao vivo, tocar e digitar, junto com quem estiver nela.", ask: "Pedir a vez", hand: "Passar a vez", leave: (n) => `Sair da fila (${n}º)`, mine: "É a sua vez.", looks: "Como ver", page: "Página", video: "Vídeo", only: "Esta página só dá para ver em vídeo.", watch: "Só quem está com a vez mexe. Peça a vez.",
  alone: "Agora cada um está na sua tela.", app: "O app que compartilharam com você", name: "Seu nome", enter: "Entrar",
  straight: "Ligação direta", straightWhy: "Mais rápida, sem passar pelo servidor. Quem compartilhou pode ver o endereço de IP deste aparelho.", served: "Pelo servidor", servedWhy: "As duas redes não deixaram ligar direto. Funciona igual, só um pouco mais devagar.",
  owner: "Dono", you: "Você", keys: "Teclado", screen: "Tela compartilhada", again: "Sem conexão. Tentando de novo…", back: "De volta.",
  ended: "Este convite acabou", endedWhy: "Quem compartilhou encerrou, ou passaram as 24 horas. Peça um link novo.",
  full: "A tela está cheia", fullWhy: "Já tem gente demais nela agora. Tente de novo daqui a pouco.", away: "O computador está desligado", awayWhy: "Quem compartilhou precisa estar com o Moe aberto. Tente de novo daqui a pouco.",
  what: "Este link está incompleto", whatWhy: "Copie o endereço inteiro, até a última letra, e abra de novo.", retry: "Tentar de novo",
};
const EN = {
  title: "You are invited", why: "Somebody shared a screen with you. You can watch it live, touch it and type in it, together with whoever is there.", ask: "Ask for a turn", hand: "Hand on the turn", leave: (n) => `Leave the line (${n})`, mine: "It is your turn.", looks: "How to see it", page: "Page", video: "Video", only: "This page can only be seen as video.", watch: "Only who has the turn touches it. Ask for a turn.",
  alone: "Now each one has a screen of their own.", app: "The app that was shared with you", name: "Your name", enter: "Come in",
  straight: "Direct connection", straightWhy: "Faster, with no server between. Whoever shared it can see the IP address of this device.", served: "Through the server", servedWhy: "The two networks did not let you connect directly. It works the same, only a little slower.",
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
let others = [];
let tries = 0;
/** How everybody is in the view (`How`, shares.rs): all in one screen, taking turns in it, or each with the app itself. */
let how = { mode: "together", turn: 0, line: [] };
/** Whether this browser may look for a way with no server between, which shows its address to who shares. A no stays. */
const wants = () => localStorage.straight !== "no";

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
  const box = h("input", { type: "checkbox", ...(wants() && { checked: "" }) });
  const go = (e) => {
    e.preventDefault();
    localStorage.straight = box.checked ? "yes" : "no";
    name = localStorage.guest = field.value.trim();
    if (name) enter();
  };
  alone(T.title, T.why, h("form", { class: "stack", onsubmit: go }, h("label", {}, T.name, field), h("label", { class: "way" }, box, h("span", {}, h("b", {}, T.straight), T.straightWhy)), h("button", { class: "first" }, T.enter)));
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

const by = $("way");
const way = straight(line, comes, (on) => {
  by.textContent = on ? T.straight : T.served;
  by.title = on ? T.straightWhy : T.servedWhy;
  by.hidden = !on && !direct();
});
/** Each with the app itself has nothing to send by it. */
const direct = () => how.direct && how.mode !== "each" && wants();

function comes(data) {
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
    if (localStorage.looks === "video") say({ Draws: false });
    room();
  };
  mine.onmessage = ({ data }) => comes(data);
  mine.onclose = ({ reason }) => {
    if (mine !== socket) return;
    way.ends();
    by.hidden = true;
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
    looks.hidden = !said.draws;
    can = true;
    looked();
    if (tries && notice.textContent) {
      notice.textContent = T.back;
      setTimeout(() => (notice.textContent = ""), 2000);
    }
    tries = 0;
  }
  if (said.can !== undefined) {
    can = said.can;
    looked();
  }
  if (said.who) {
    others = said.who;
    size = said.size;
    becomes(said.how ?? how);
    fit();
    draw();
  }
}

/** Whether the page that is there can be drawn here. What is chosen is of this browser, and stays. */
let can = true;
const looks = $("looks");
function looked() {
  const video = !can || localStorage.looks === "video";
  for (const b of looks.children) b.setAttribute("aria-checked", (b.value === "video") === video);
}
looks.setAttribute("aria-label", T.looks);
looks.append(...["page", "video"].map((value) => h("button", { value, class: "small", role: "radio", onclick: () => {
  if (value === "page" && !can) return tell(T.only);
  localStorage.looks = value;
  say({ Draws: value === "page" });
  looked();
} }, T[value])));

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
  way.may(direct());
  if (!direct()) by.hidden = true;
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
    e.style.transform = `translate(${left - from.left + (w.at[0] / size[0]) * width}px, ${top - from.top + (w.at[1] / size[1]) * height}px)`;
  }
  for (const e of [...points.children]) if (!here.has(e.id)) e.remove();
}

const pen = screen.getContext("2d");
/** The page itself, drawn here under the screen, which still takes the hand. */
const copy = mirror($("copy"), (its) => {
  size = its;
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
    image.close();
    wait.hidden = true;
    fit();
    place();
  }
  // Nobody looks at a page that is hidden: it asks for no more until it is back.
  if (document.hidden) await new Promise((go) => document.addEventListener("visibilitychange", go, { once: true }));
  say("Got");
}

const room = () => say({ Room: { width: Math.round(stage.clientWidth), height: Math.round(stage.clientHeight), scale: devicePixelRatio } });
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
  if (!next) requestAnimationFrame(() => { input({ Move: next }); next = null; });
  next = at(e);
}

let finger;
screen.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  screen.setPointerCapture(e.pointerId);
  screen.focus({ preventScroll: true });
  if (e.pointerType === "mouse") return input({ Down: at(e) });
  finger = { ...at(e), id: e.pointerId, far: false, from: [e.clientX, e.clientY] };
});
screen.addEventListener("pointermove", (e) => {
  if (e.pointerType === "mouse") return move(e);
  if (finger?.id !== e.pointerId) return;
  // A finger that goes far enough scrolls, as on any page; one that stayed is a press.
  if (!finger.far && Math.hypot(e.clientX - finger.from[0], e.clientY - finger.from[1]) < 8) return;
  const now = at(e);
  input({ Wheel: { ...now, dx: finger.x - now.x, dy: finger.y - now.y } });
  Object.assign(finger, now, { far: true });
});
const lift = (e) => {
  if (e.pointerType === "mouse") return e.button === 0 && input({ Up: at(e) });
  if (finger?.id === e.pointerId && !finger.far && e.type === "pointerup") {
    input({ Down: at(e) });
    input({ Up: at(e) });
  }
  finger = null;
};
screen.addEventListener("pointerup", lift);
screen.addEventListener("pointercancel", lift);
screen.addEventListener("wheel", (e) => {
  e.preventDefault();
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
screen.setAttribute("aria-label", T.screen);
wait.setAttribute("aria-label", T.screen);
screen.setAttribute("role", "application");
location.hash.includes(".") ? hello() : over("what");
