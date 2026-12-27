// The start of the app in a browser: `node --test scripts/boot_test.mjs`. The whole of boot.js runs, in its order, with a made-up page: on 2026-12-27
// each part was right and the app did not open.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const boot = readFileSync(new URL("../crates/moe-rune-web/web/boot.js", import.meta.url), "utf8");

async function starts(change = {}) {
  const done = [], errors = [];
  const size = { inner: 844 };
  const element = () => ({ style: {}, content: "viewport-fit=cover, x", remove() {}, hidden: true, getBoundingClientRect: () => ({ height: 912 }) });
  const world = {
    document: { cookie: "moe_csrf=1", visibilityState: "visible", documentElement: element(), body: element(), getElementById: element, querySelector: element, addEventListener() {} },
    screen: { width: 420, height: 912 }, navigator: { standalone: true, userAgent: "Version/26.2 Mobile" }, innerWidth: 420, scrollY: 0, scrollTo: () => (size.inner = 912),
    addEventListener() {}, setTimeout: (f) => queueMicrotask(f), fetch: (url) => { done.push(url); return Promise.resolve({ ok: false }); },
    history: { replaceState() {} }, location: { protocol: "https:", host: "moe.example", pathname: "/", reload() {} }, performance: { getEntriesByType: () => [] },
    console: { error: (e) => errors.push(e) },
    glue: async () => ({ default: async () => done.push("loaded"), start: (url) => done.push(url) }), ...change,
  };
  const text = boot.replace('import("/assets/__GLUE__")', "glue()").replace('import("/door.js")', "({ door: async () => {} })").replaceAll("import.meta.url", '"boot-0.js"').replaceAll("innerHeight", "size.inner");
  const AsyncFunction = (async () => {}).constructor;
  await new AsyncFunction(...Object.keys(world), "size", text)(...Object.values(world), size);
  await new Promise((r) => setImmediate(r));
  const said = done.filter((d) => d.startsWith("/assets/screen/")).map((d) => d.slice("/assets/screen/".length));
  return { opened: done.filter((d) => !d.startsWith("/assets/screen/")), said, errors };
}

const OPEN = ["loaded", "wss://moe.example/v1"];

test("the app opens, and an iPhone tries each way to the whole screen until one is", async () => {
  const { opened, said, errors } = await starts();
  assert.deepEqual(opened, OPEN);
  assert.deepEqual(said, [0, 1].map((n) => `ios26.2-fit${n}-420x912-in844-root912-y0`).concat("ios26.2-fit2-420x912-in912-root912-y0"));
  assert.deepEqual(errors, []);
});

test("a page of a browser is left as it is", async () => assert.deepEqual((await starts({ navigator: {} })).said, []));

test("a phone where it cannot be tried opens it too", async () => {
  const { opened, errors } = await starts({ document: { cookie: "moe_csrf=1", documentElement: {}, getElementById: () => ({ remove() {} }), addEventListener() {} } });
  assert.deepEqual(opened, OPEN);
  assert.equal(errors.length, 1);
});

test("only an iPhone with the bar of glass keeps the page whole under the keyboard, and says once what it covers", async () => {
  const start = async (userAgent) => {
    const meta = { content: "width=device-width, viewport-fit=cover, interactive-widget=resizes-content" };
    const heard = [], view = { height: 476, offsetTop: 0, addEventListener: (_, f) => heard.push(f) };
    const document = { cookie: "moe_csrf=1", visibilityState: "visible", documentElement: { style: {}, getBoundingClientRect: () => ({ height: 912 }) }, body: { style: {} }, getElementById: () => ({ remove() {} }), querySelector: () => meta, addEventListener() {} };
    const { opened, errors } = await starts({ document, navigator: { userAgent }, window: { visualViewport: view }, clearTimeout() {} });
    assert.deepEqual(opened, OPEN);
    assert.deepEqual(errors, []);
    return { content: meta.content, heard };
  };
  const glass = await start("Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) Version/27.3.1 Mobile/15E148 Safari/604.1");
  assert.equal(glass.content, "width=device-width, viewport-fit=cover");
  assert.equal(glass.heard.length, 1);
  for (const other of ["Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) Version/18.6 Mobile/15E148", "Mozilla/5.0 (Linux; Android 16) Chrome/140 Mobile"]) {
    const { content, heard } = await start(other);
    assert.match(content, /interactive-widget=resizes-content/);
    assert.equal(heard.length, 0);
  }
});

// At /app who is in is known by their account, and which computer by what was opened last.
test("the app of an account opens a computer that is on, and who is out goes to sign in and is sent back", async () => {
  const start = async (me, { hash = "", machine } = {}) => {
    const went = [], localStorage = { machine }, sessionStorage = { removeItem() {} };
    const location = { protocol: "https:", host: "moe.example", pathname: "/app", hash, replace: (to) => went.push(to), reload() {} };
    const fetch = async (url) => (url === "/api/me" ? { ok: true, json: async () => me } : { ok: false });
    const { opened, errors } = await starts({ location, localStorage, sessionStorage, fetch, navigator: {} });
    assert.deepEqual(errors, []);
    return { went, opened, kept: localStorage.machine };
  };
  const machines = [{ id: "a", on: false, label: "A" }, { id: "b", on: true, label: "B" }, { id: "c", on: true, label: "C" }];
  const opens = (id) => ({ went: [], opened: ["loaded", `wss://moe.example/v1/to/${id}`], kept: id });
  assert.deepEqual(await start({ account: {}, machines }), opens("b"));
  assert.deepEqual(await start({ account: {}, machines }, { machine: "c" }), opens("c"));
  assert.deepEqual(await start({ account: {}, machines }, { machine: "a" }), opens("b"), "the last one is off");
  assert.deepEqual(await start({ account: {}, machines }, { hash: "#c", machine: "b" }), opens("c"));
  assert.deepEqual((await start({ account: {}, machines: machines.slice(0, 1) })).went, ["/account?said=off"]);
  assert.deepEqual(await start({ offered: [] }), { went: ["/account?app"], opened: [], kept: undefined });
});

// The app asks for the account in words, and is told no with one word (`central/page/door.js`, MOE-1387).
test("the door of the account answers in words, refuses with one, and remembers where to come back to", async () => {
  const went = [];
  const input = { addEventListener: (what, f) => what === "cancel" && queueMicrotask(f), click() {} };
  Object.assign(globalThis, {
    window: {}, localStorage: {}, sessionStorage: {}, location: { assign: (to) => went.push(to) }, document: { createElement: () => ({ ...input }) },
    fetch: async (path, { method, body }) => ({ ok: path !== "/api/ways/github", json: async () => (path === "/api/ways/github" ? { no: "last" } : { method, path, body }) }),
  });
  const { door } = await import("../central/page/door.js");
  assert.deepEqual(JSON.parse(await door("PATCH", "/api/me", '{"name":"Ana"}')), { method: "PATCH", path: "/api/me", body: '{"name":"Ana"}' });
  await assert.rejects(door("DELETE", "/api/ways/github"), { message: "last" });
  assert.equal(await door("photo", "/api/me/photo"), "false", "none was picked");
  door("go", "/go/google");
  assert.deepEqual([went, sessionStorage.opens], [["/go/google"], "account"]);
});
