/** The page of the account: signing in, the person's own things, and the owner's panel. Drawn again after each change, from what the server says. */

const PT = {
  welcome: "Entrar no Moe", why: "Uma conta para todos os seus computadores.",
  github: "Entrar com o GitHub", google: "Entrar com o Google", passkey: "Entrar com Face ID ou Touch ID",
  haveCode: "Tenho um código", code: "Código", codeHelp: "São 10 letras. Quem cuida do servidor é que dá.", go: "Continuar", back: "Voltar",
  codeFor: (who) => `Falta o código de convite para ${who}.`, codeTitle: "Digite o código",
  choose: "Código certo", chooseHow: "Agora escolha como você quer entrar daqui em diante.",
  newGithub: "Usar o GitHub", newGoogle: "Usar o Google", newPasskey: "Usar Face ID ou Touch ID", name: "Seu nome", create: "Criar conta",
  photo: "Trocar a foto", photoOf: (who) => `Trocar a foto de ${who}`, noPhoto: "Tirar a foto", saved: "Salvo.", out: "Sair",
  waysIn: "Como você entra", add: "Adicionar", remove: "Tirar", passkeyName: "Face ID ou Touch ID", noWays: "Você entrou com um código. Adicione um jeito de entrar para voltar sem ele.",
  machines: "Computadores", openIt: "Abrir", isOn: "Ligado", isOff: "Desligado", seen: "Visto", noMachines: "Nenhum ainda. No Moe do computador, abra Configurações, Aparelhos, e toque em Entrar na conta.",
  addIt: (what) => `Adicionar ${what}?`, addWhy: "Os aparelhos da sua conta vão poder abrir esse computador e trabalhar nele. Só continue se foi você que pediu, agora, no Moe desse computador.", addYes: "Adicionar", addNo: "Não fui eu", added: "Pronto. O computador aparece na sua conta em alguns segundos.",
  devices: "Aparelhos", here: "Este aparelho", used: "Usado",
  panel: "Painel", people: "Contas", newPerson: "Criar usuário", personName: "Nome do usuário", personHelp: "Fica pronto com nome e foto. Quem digitar o código entra nele.",
  invites: "Convites", invite: "Criar convite", inviteHelp: "Um convite vale para uma conta nova.", pending: "Convite não usado", until: "Vale até",
  codeOf: (who) => `Código de ${who}`, newInvite: "Código do convite", copyLink: "Copiar link", copied: "Link copiado.", once: "Guarde agora: ele não aparece de novo.",
  manyTimes: "Pode ser usado mais de uma vez até a data.", oneTime: "Vale uma vez.",
  giveCode: "Gerar código", codeLeft: "Código vale até", endCode: "Cancelar código", never: "Nunca entrou", owner: "Dono", ready: "Usuário pronto", erase: "Apagar conta",
  eraseSure: (who) => `Apagar a conta de ${who}? Não dá para desfazer.`, eraseYes: "Apagar", keep: "Manter", retry: "Tentar de novo", close: "Fechar",
  no: {
    code: "Esse código não vale. Confira as letras ou peça outro.", wait: "Códigos errados demais. Espere uma hora e tente de novo.",
    late: "A entrada demorou demais ou começou em outra aba. Comece de novo.", refused: "A entrada foi cancelada.", provider: "O outro site não respondeu. Tente de novo.",
    taken: "Isso já entra em outra conta do Moe.", passkey: "Não deu para confirmar. Tente de novo ou entre de outro jeito.", last: "É o único jeito de entrar. Adicione outro antes de tirar este.",
    big: "A foto é grande demais.", photo: "Esse arquivo não é uma foto JPEG, PNG ou WebP.", name: "Digite um nome.", out: "Você saiu. Entre de novo.",
    gone: "Isso não existe mais.", net: "Sem conexão com o servidor. Confira a internet e tente de novo.", broken: "O servidor falhou. Tente de novo.",
  },
  said: { added: "Pronto: agora você também entra por aí.", off: "Nenhum computador está ligado agora. Abra o Moe em um deles e tente de novo." },
};

const EN = {
  welcome: "Sign in to Moe", why: "One account for all of your computers.",
  github: "Sign in with GitHub", google: "Sign in with Google", passkey: "Sign in with Face ID or Touch ID",
  haveCode: "I have a code", code: "Code", codeHelp: "It has 10 letters. It comes from who runs this server.", go: "Continue", back: "Back",
  codeFor: (who) => `${who} still needs an invite code.`, codeTitle: "Enter the code",
  choose: "That code is right", chooseHow: "Now choose how you will sign in from here on.",
  newGithub: "Use GitHub", newGoogle: "Use Google", newPasskey: "Use Face ID or Touch ID", name: "Your name", create: "Create account",
  photo: "Change the photo", photoOf: (who) => `Change the photo of ${who}`, noPhoto: "Remove the photo", saved: "Saved.", out: "Sign out",
  waysIn: "How you sign in", add: "Add", remove: "Remove", passkeyName: "Face ID or Touch ID", noWays: "You came in with a code. Add a way to sign in, to come back without it.",
  machines: "Computers", openIt: "Open", isOn: "On", isOff: "Off", seen: "Seen", noMachines: "None yet. In Moe on the computer, open Settings, Devices, and press Sign in to the account.",
  addIt: (what) => `Add ${what}?`, addWhy: "The devices of your account will be able to open that computer and work on it. Go on only if it was you who asked, just now, in Moe on that computer.", addYes: "Add", addNo: "It was not me", added: "Done. The computer shows in your account in a few seconds.",
  devices: "Devices", here: "This device", used: "Used",
  panel: "Panel", people: "Accounts", newPerson: "Create user", personName: "Name of the user", personHelp: "It is ready with a name and a photo. Who types the code is in it.",
  invites: "Invites", invite: "Create invite", inviteHelp: "An invite is good for one new account.", pending: "Invite not used", until: "Good until",
  codeOf: (who) => `Code of ${who}`, newInvite: "Code of the invite", copyLink: "Copy link", copied: "Link copied.", once: "Keep it now: it is not shown again.",
  manyTimes: "It can be used more than once until that day.", oneTime: "It works once.",
  giveCode: "Create code", codeLeft: "Code good until", endCode: "Cancel code", never: "Never came in", owner: "Owner", ready: "Ready user", erase: "Delete account",
  eraseSure: (who) => `Delete the account of ${who}? This cannot be undone.`, eraseYes: "Delete", keep: "Keep", retry: "Try again", close: "Close",
  no: {
    code: "That code does not work. Check the letters or ask for another.", wait: "Too many wrong codes. Wait an hour and try again.",
    late: "The sign-in took too long or began in another tab. Start again.", refused: "The sign-in was cancelled.", provider: "The other site did not answer. Try again.",
    taken: "That already opens another account of Moe.", passkey: "That could not be confirmed. Try again or sign in another way.", last: "It is the only way in. Add another before you remove this one.",
    big: "The photo is too big.", photo: "That file is not a JPEG, PNG or WebP photo.", name: "Enter a name.", out: "You are signed out. Sign in again.",
    gone: "That is not there any more.", net: "No connection to the server. Check the internet and try again.", broken: "The server failed. Try again.",
  },
  said: { added: "Done: you can sign in that way too.", off: "No computer is on now. Open Moe on one of them and try again." },
};

const pt = navigator.language.toLowerCase().startsWith("pt");
const T = pt ? PT : EN;
document.documentElement.lang = pt ? "pt-BR" : "en";

const page = document.getElementById("page");
const notice = document.getElementById("notice");
const WAYS = { github: "GitHub", google: "Google" };
const day = (at) => new Intl.DateTimeFormat(document.documentElement.lang, { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" }).format(at);

/** An element. A property that starts with `on` is heard, the rest is written. */
function h(tag, props = {}, ...inside) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (v === true) e.setAttribute(k, "");
    else if (v !== undefined && v !== null && v !== false) e.setAttribute(k, v);
  }
  e.append(...inside.flat().filter((x) => x || x === 0));
  return e;
}

let hush;
function tell(words, stays) {
  clearTimeout(hush);
  notice.textContent = words;
  if (!stays) hush = setTimeout(() => (notice.textContent = ""), 6000);
}

class No extends Error {}
const wordsOf = (e) => (e instanceof No ? (T.no[e.message] ?? T.no.broken) : T.no.broken);

async function ask(method, path, body) {
  const file = body instanceof Blob;
  const said = await fetch(path, { method, body: file ? body : body && JSON.stringify(body), headers: file || !body ? {} : { "Content-Type": "application/json" } }).catch(() => {
    throw new No("net");
  });
  const is = await said.json().catch(() => ({}));
  if (!said.ok) throw new No(is.no ?? "broken");
  return is;
}

/** Runs what a press asks for once, shows that it runs, and says what went wrong. */
const press = (what) => async (event) => {
  const button = event.submitter ?? event.currentTarget;
  event.preventDefault();
  if (button.getAttribute("aria-busy") === "true") return;
  button.setAttribute("aria-busy", "true");
  try {
    await what(event);
  } catch (e) {
    if (!(e instanceof No)) console.error(e);
    if (e.message === "out") await load();
    tell(wordsOf(e));
  } finally {
    button.removeAttribute("aria-busy");
  }
};

/** Changes something, then draws what is. */
const change = (method, path, body) => press(async () => (await ask(method, path, typeof body === "function" ? body() : body), await load()));

function draw(alone, ...inside) {
  page.className = alone ? "alone" : "";
  page.removeAttribute("aria-busy");
  page.replaceChildren(...inside.flat().filter(Boolean));
}

// ---- the finger -----------------------------------------------------------------------------------------------------------------

const passkeys = !!window.PublicKeyCredential?.parseRequestOptionsFromJSON;

async function finger(first, last, asked) {
  const options = await ask("POST", `/api/passkey/${first}`, asked ?? {});
  const make = first === "new";
  const publicKey = make ? PublicKeyCredential.parseCreationOptionsFromJSON(options) : PublicKeyCredential.parseRequestOptionsFromJSON(options);
  const answer = await navigator.credentials[make ? "create" : "get"]({ publicKey }).catch((e) => {
    throw new No(e.name === "NotAllowedError" ? "refused" : e.name === "InvalidStateError" ? "taken" : "passkey");
  });
  await ask("POST", `/api/passkey/${last}`, { answer: answer.toJSON() });
}

// ---- outside --------------------------------------------------------------------------------------------------------------------

const hero = (title, words) => h("div", { class: "hero" }, h("img", { src: "/icon.png", alt: "" }), h("h1", {}, title), words && h("p", {}, words));
const GITHUB = "M12 .5a12 12 0 0 0-3.8 23.4c.6.1.8-.3.8-.6v-2c-3.3.7-4-1.6-4-1.6-.6-1.4-1.4-1.8-1.4-1.8-1-.7.1-.7.1-.7 1.2 0 1.9 1.2 1.9 1.2 1 1.8 2.8 1.3 3.5 1 0-.8.4-1.3.7-1.6-2.7-.3-5.5-1.3-5.5-6 0-1.2.5-2.3 1.3-3.1-.2-.4-.6-1.6 0-3.2 0 0 1-.3 3.4 1.2a11.5 11.5 0 0 1 6 0c2.3-1.5 3.3-1.2 3.3-1.2.6 1.6.2 2.8 0 3.2.9.8 1.3 1.9 1.3 3.2 0 4.6-2.8 5.6-5.5 5.9.5.4.9 1 .9 2.2v3.3c0 .3.1.7.8.6A12 12 0 0 0 12 .5z";

function mark(path) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const d = document.createElementNS("http://www.w3.org/2000/svg", "path");
  for (const [k, v] of [["viewBox", "0 0 24 24"], ["fill", "currentColor"], ["aria-hidden", "true"]]) svg.setAttribute(k, v);
  d.setAttribute("d", path);
  svg.append(d);
  return svg;
}

const wayButton = (way, words, first) => h("a", { class: first ? "button first" : "button", href: `/go/${way}` }, way === "github" && mark(GITHUB), words);

function outside(is) {
  if (is.who) return codePage(is, T.codeFor(is.who.label || WAYS[is.who.way]));
  const ways = [
    ...is.offered.map((way, n) => wayButton(way, T[way], n === 0)),
    passkeys && h("button", { class: is.offered.length ? "" : "first", onclick: press(async () => (await finger("ask", "in"), await load())) }, T.passkey),
  ];
  draw(true, hero(T.welcome, T.why), h("div", { class: "stack" }, ways, h("button", { class: "plain", onclick: () => codePage(is) }, T.haveCode)));
}

function codePage(is, words) {
  const given = new URLSearchParams(location.hash.slice(1)).get("code") ?? sessionStorage.code ?? "";
  const code = h("input", { type: "text", class: "code", autocomplete: "one-time-code", autocapitalize: "characters", spellcheck: "false", maxlength: 40, required: true, value: given });
  const wrong = h("p", { class: "wrong", role: "alert" });
  const send = press(async () => {
    wrong.textContent = "";
    try {
      const said = await ask("POST", "/api/join", { code: code.value });
      history.replaceState(null, "", "/account");
      if (said.choose) return choosePage(is, code.value);
      sessionStorage.removeItem("code");
      await load();
    } catch (e) {
      wrong.textContent = wordsOf(e);
      code.focus();
    }
  });
  draw(true, hero(T.codeTitle, words), h("form", { class: "stack", onsubmit: send }, h("label", {}, T.code, code), wrong, h("p", {}, T.codeHelp), h("button", { class: "first" }, T.go), h("button", { type: "button", class: "plain", onclick: press(async () => { sessionStorage.removeItem("code"); await ask("POST", "/api/out").catch(() => {}); outside({ ...is, who: undefined }); }) }, T.back)));
  code.focus();
  code.setSelectionRange(code.value.length, code.value.length);
}

/** The code is good and nobody is there yet. GitHub and Google come back to this page, so the code waits here for them. */
function choosePage(is, code) {
  sessionStorage.code = code;
  const name = h("input", { type: "text", autocomplete: "name", maxlength: 60, required: true });
  const byFinger = h("form", { class: "stack", hidden: true, onsubmit: press(async () => { await finger("new", "keep", { code, name: name.value }); sessionStorage.removeItem("code"); await load(); }) }, h("label", {}, T.name, name), h("button", { class: "first" }, T.create));
  const show = (e) => { e.currentTarget.hidden = true; byFinger.hidden = false; name.focus(); };
  draw(true, hero(T.choose, T.chooseHow), h("div", { class: "stack" }, is.offered.map((way, n) => wayButton(way, way === "github" ? T.newGithub : T.newGoogle, n === 0)), passkeys && h("button", { onclick: show }, T.newPasskey), byFinger));
}

// ---- inside ---------------------------------------------------------------------------------------------------------------------

const face = (a) => (a.photo ? h("img", { class: "face", src: `/photo/${a.id}?${a.photo}`, alt: "" }) : h("span", { class: "face", "aria-hidden": "true" }, [...a.name][0]?.toUpperCase() ?? "?"));

/** A square of 320 points, made here: the original never leaves the device, nor where it was taken. */
async function square(file) {
  const picture = await createImageBitmap(file).catch(() => {
    throw new No("photo");
  });
  const side = Math.min(picture.width, picture.height);
  const canvas = h("canvas", { width: 320, height: 320 });
  canvas.getContext("2d").drawImage(picture, (picture.width - side) / 2, (picture.height - side) / 2, side, side, 0, 0, 320, 320);
  return new Promise((done) => canvas.toBlob(done, "image/jpeg", 0.9));
}

function pick(a, path, label) {
  const button = h("button", { class: "pick", "aria-label": label, title: label, onclick: () => {
    const input = h("input", { type: "file", accept: "image/*" });
    input.addEventListener("change", () => press(async () => (await ask("PUT", path, await square(input.files[0])), await load()))({ preventDefault() {}, currentTarget: button }));
    input.click();
  } }, face(a));
  return button;
}

const line = (title, words, ...buttons) => h("li", {}, h("span", { class: "grow" }, h("b", {}, title), words && h("small", {}, words)), buttons);
const part = (title, action, ...inside) => h("section", {}, h("div", { class: "head" }, h("h2", {}, title), action), inside);
const small = (words, onclick, bad) => h("button", { class: bad ? "small bad" : "small", onclick }, words);

/** Shown until the page is left or another one is made: the server has only its hash. */
let given;

const givenCard = () => given && h("div", { class: "given", role: "status" }, h("p", {}, given.title), h("output", {}, `${given.code.slice(0, 5)}-${given.code.slice(5)}`), h("p", {}, `${T.once} ${T.until} ${day(given.until)}. ${given.many ? T.manyTimes : T.oneTime}`),
  h("div", { class: "row" }, small(T.copyLink, press(async () => { await navigator.clipboard.writeText(`${location.origin}/account#code=${given.code}`); tell(T.copied); })), small(T.close, () => { given = undefined; load(); })));

async function inside(is) {
  const { account, ways, passkeys: keys, devices } = is;
  const owns = account.owner && (await ask("GET", "/api/accounts"));
  // An iPad says that it is a Mac, and a Mac has no fingers on its screen.
  const here = devices.find((d) => d.here);
  if (here?.label.startsWith("Mac") && navigator.maxTouchPoints > 1) {
    here.label = here.label.replace("Mac", "iPad");
    ask("PATCH", `/api/devices/${here.id}`, { name: here.label }).catch(() => {});
  }

  const name = h("input", { type: "text", autocomplete: "name", maxlength: 60, value: account.name });
  const rename = async () => {
    if (name.value.trim() === account.name) return;
    try {
      await ask("PATCH", "/api/me", { name: name.value });
      account.name = name.value.trim();
      tell(T.saved);
    } catch (e) {
      tell(wordsOf(e));
    }
  };
  name.addEventListener("blur", rename);
  name.addEventListener("keydown", (e) => e.key === "Enter" && name.blur());

  const missing = is.offered.filter((w) => !ways.some((has) => has.id === w));
  const alone = ways.length + keys.length < 2;
  const drop = (path) => !alone && small(T.remove, change("DELETE", path));
  draw(false,
    h("div", { class: "me" }, pick(account, "/api/me/photo", T.photo), h("label", {}, T.name, name)),
    account.photo && h("button", { class: "plain small", onclick: change("DELETE", "/api/me/photo") }, T.noPhoto),
    part(T.waysIn, null, !ways.length && !keys.length && h("p", {}, T.noWays), h("ul", {},
      ways.map((w) => line(WAYS[w.id], w.label, drop(`/api/ways/${w.id}`))),
      keys.map((k) => line(T.passkeyName, `${k.label}, ${day(k.at)}`, drop(`/api/passkeys/${k.id}`))),
      missing.map((w) => h("li", {}, h("span", { class: "grow" }, h("b", {}, WAYS[w])), h("a", { class: "button small", href: `/go/${w}` }, T.add))),
      passkeys && line(T.passkeyName, null, small(T.add, press(async () => (await finger("new", "keep"), await load())))))),
    part(T.machines, null, !is.machines.length && h("p", {}, T.noMachines), is.machines.length > 0 && h("ul", {}, is.machines.map((m) => line(m.label, m.on ? T.isOn : `${T.isOff}. ${T.seen} ${day(m.at)}`,
      m.on && h("a", { class: "button small first", href: `/app#${m.id}` }, T.openIt), small(T.remove, change("DELETE", `/api/machines/${m.id}`)))))),
    part(T.devices, null, h("ul", {}, devices.map((d) => line(d.label, d.here ? T.here : `${T.used} ${day(d.at)}`, small(d.here ? T.out : T.remove, change("DELETE", `/api/devices/${d.id}`)))))),
    owns && panel(owns));
}

function panel({ accounts, invites }) {
  const show = (title, many, made) => { given = { ...made, title, many }; };
  const who = h("input", { type: "text", maxlength: 60, required: true, placeholder: "" });
  const add = press(async () => { const name = who.value; show(T.codeOf(name), true, await ask("POST", "/api/accounts", { name })); await load(); });
  return h("div", {},
    part(T.panel, null, givenCard(),
      h("form", { class: "stack", onsubmit: add }, h("label", {}, T.personName, who), h("p", {}, T.personHelp), h("button", { class: "first" }, T.newPerson))),
    part(T.people, null, h("ul", {}, accounts.map((a) => person(a, show)))),
    part(T.invites, small(T.invite, press(async () => { show(T.newInvite, false, await ask("POST", "/api/invites")); await load(); })), h("p", {}, T.inviteHelp),
      invites.length > 0 && h("ul", {}, invites.map((c) => line(T.pending, `${T.until} ${day(c.until)}`, small(T.endCode, change("DELETE", `/api/codes/${c.id}`)))))));
}

function person(a, show) {
  const seen = a.seen ? `${T.used} ${day(a.seen)}` : T.never;
  if (a.owner) return h("li", {}, face(a), h("span", { class: "grow" }, h("b", {}, a.name), h("small", {}, `${T.owner}. ${seen}`)));
  const sure = h("div", { class: "open stack", hidden: true }, h("p", {}, T.eraseSure(a.name)), h("div", { class: "row" }, small(T.eraseYes, change("DELETE", `/api/accounts/${a.id}`), true), small(T.keep, () => (sure.hidden = true))));
  const code = async () => { show(T.codeOf(a.name), true, await ask("POST", `/api/accounts/${a.id}/code`)); await load(); };
  return h("li", {}, pick(a, `/api/accounts/${a.id}/photo`, T.photoOf(a.name)), h("span", { class: "grow" }, h("b", {}, a.name), h("small", {}, a.ways || a.seen ? seen : T.ready)),
    small(T.giveCode, press(code)), small(T.erase, () => (sure.hidden = false), true), sure,
    a.codes.map((c) => h("div", { class: "open row" }, h("small", { class: "grow" }, `${T.codeLeft} ${day(c.until)}`), small(T.endCode, change("DELETE", `/api/codes/${c.id}`)))));
}

/** A Moe asked to be of this account. Who came by a link reads what it is before they say yes. */
async function machinePage(code) {
  const is = await ask("GET", `/api/machines/asked/${code}`);
  const leave = () => { sessionStorage.removeItem("machine"); history.replaceState(null, "", "/account"); };
  draw(true, hero(T.addIt(is.name), T.addWhy), h("div", { class: "stack" },
    h("button", { class: "first", onclick: press(async () => { await ask("POST", `/api/machines/asked/${code}`); leave(); await load(); tell(T.added); setTimeout(load, 4000); }) }, T.addYes),
    h("button", { class: "plain", onclick: press(async () => { leave(); await load(); }) }, T.addNo)));
}

// ---- which ----------------------------------------------------------------------------------------------------------------------

async function load() {
  try {
    const is = await ask("GET", "/api/me");
    const asked = new URLSearchParams(location.hash.slice(1));
    // Kept while the person signs in: GitHub comes back to the page with nothing after its address.
    const machine = asked.get("machine");
    if (machine) sessionStorage.machine = machine;
    if (is.account && sessionStorage.machine) {
      try {
        return await machinePage(sessionStorage.machine);
      } catch (e) {
        sessionStorage.removeItem("machine");
        history.replaceState(null, "", "/account");
        tell(wordsOf(e));
      }
    }
    if (is.account && (toApp || Date.now() - (localStorage.toApp ?? 0) < 15 * 60000)) {
      localStorage.removeItem("toApp");
      return location.replace("/app");
    }
    localStorage.removeItem("toApp");
    if (is.account) return await inside(is);
    if (asked.has("code") || (is.who && sessionStorage.code)) return codePage(is, is.who && T.codeFor(is.who.label));
    outside(is);
  } catch (e) {
    if (!(e instanceof No)) console.error(e);
    draw(true, hero("Moe", wordsOf(e)), h("button", { class: "first", onclick: press(load) }, T.retry));
  }
}

const query = new URLSearchParams(location.search);
const came = query.get("said");
// Moe sent somebody who is out: they go back to it once they are in. An app of the first screen of a phone opens GitHub in a window of its own,
// over this page, so it is said to that one too, and looked at again when this one is back.
const toApp = query.has("app");
if (toApp) localStorage.toApp = Date.now();
if (came || toApp) history.replaceState(null, "", "/account");
document.addEventListener("visibilitychange", () => { if (toApp && document.visibilityState === "visible") load(); });
await load();
if (came && came !== "code") tell(T.said[came] ?? T.no[came] ?? T.no.broken);
