// The start of the app in a browser: `node --test scripts/boot_test.mjs`. The whole of boot.js runs, in its order, with a made-up page: on 2026-12-27
// each part was right and the app did not open.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const boot = readFileSync(new URL("../crates/moe-rune-web/web/boot.js", import.meta.url), "utf8");

async function starts(change = {}) {
  const done = [], errors = [], timers = [];
  const element = () => ({ remove() {}, hidden: true, offsetHeight: 912, getBoundingClientRect: () => ({ height: 912 }) });
  const world = {
    document: { cookie: "moe_csrf=1", visibilityState: "visible", documentElement: element(), body: { appendChild: element }, createElement: element, getElementById: element, querySelector: element, addEventListener() {} },
    screen: { width: 420, height: 912 }, navigator: { standalone: true }, innerHeight: 844,
    getComputedStyle: () => ({ paddingTop: "68px", paddingBottom: "34px" }),
    addEventListener() {}, clearTimeout() {}, setTimeout: (f) => timers.push(f), fetch: (url) => { done.push(url); return Promise.resolve({ ok: false }); },
    history: { replaceState() {} }, location: { protocol: "https:", host: "moe.example", pathname: "/", reload() {} }, performance: { getEntriesByType: () => [] },
    console: { error: (e) => errors.push(e) },
    glue: async () => ({ default: async () => done.push("loaded"), start: (url) => done.push(url) }), ...change,
  };
  const text = boot.replace('import("/assets/__GLUE__")', "glue()").replaceAll("import.meta.url", '"boot-0.js"');
  const AsyncFunction = (async () => {}).constructor;
  await new AsyncFunction(...Object.keys(world), text)(...Object.values(world));
  timers.forEach((f) => f());
  return { done, errors };
}

const OPEN = ["loaded", "wss://moe.example/v1"];

test("the app opens, from the first line of the file to the last, and an iPhone says its sizes", async () => {
  const { done, errors } = await starts();
  assert.deepEqual(done, [...OPEN, "/assets/screen/420x912-in844-lvh912-t68-b34-root912-canvas912"]);
  assert.deepEqual(errors, []);
});

test("a page of a browser says nothing", async () => assert.deepEqual((await starts({ navigator: {} })).done, OPEN));

test("a phone that cannot be measured opens it too", async () => {
  const { done, errors } = await starts({ document: { cookie: "moe_csrf=1", getElementById: () => ({ remove() {} }), addEventListener() {}, createElement: undefined } });
  assert.deepEqual(done, OPEN);
  assert.equal(errors.length, 1);
});
