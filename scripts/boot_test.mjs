// The foot of an installed page on an iPhone (MOE-1336): `node --test scripts/boot_test.mjs`. The part of boot.js that measures, with a made-up screen.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const boot = readFileSync(new URL("../crates/moe-rune-web/web/boot.js", import.meta.url), "utf8");
const part = boot.slice(boot.indexOf("const KEYBOARD"), boot.indexOf("// An app of the home screen"));

function page(now) {
  const classes = new Set(), heard = {}, timers = [];
  const root = { style: { setProperty() {} }, classList: { toggle: (c, on) => on ? classes.add(c) : classes.delete(c) } };
  const hears = (where) => (what, f) => (heard[`${where}${what}`] = f);
  const probe = { get offsetHeight() { return now.lvh ?? now.inner; } };
  const seen = { scale: 1, get height() { return now.seen ?? now.inner; }, addEventListener: hears("seen ") };
  const world = {
    document: { documentElement: root, body: { appendChild: () => probe }, createElement: () => ({}), querySelector: () => null, addEventListener: hears("") },
    window: { visualViewport: seen }, screen: { width: 420, height: 912 }, navigator: { get standalone() { return now.app ?? true; } },
    getComputedStyle: () => ({ paddingTop: `${now.top}px`, paddingBottom: "34px" }),
    ResizeObserver: class { constructor(f) { heard.insets = f; } observe() {} },
    addEventListener: hears(""), fetch: () => Promise.resolve(), clearTimeout() {}, setTimeout: (f) => timers.push(f),
  };
  const names = Object.keys(world);
  const run = new Function(...names, "size", `${part.replaceAll("innerHeight", "size.inner").replaceAll("innerWidth", "420")}\nmeasures();`);
  run(...names.map((n) => world[n]), now);
  return { short: () => classes.has("short"), heard, later: () => timers.splice(0).forEach((f) => f()) };
}

test("the insets that come after the start are seen", () => {
  const now = { inner: 844, top: 0 };
  const p = page(now);
  assert.equal(p.short(), false);
  now.top = 68;
  p.heard.insets();
  assert.equal(p.short(), true);
});

test("a keyboard has its own room, and when it goes the page is whole again with no last event", () => {
  const now = { inner: 844, top: 68 };
  const p = page(now);
  assert.equal(p.short(), true);
  now.seen = 500; // it covers the page
  p.heard["seen resize"]();
  assert.equal(p.short(), false);
  Object.assign(now, { seen: undefined, inner: 560 }); // or takes the page's room, and is on its way out
  p.heard.resize();
  assert.equal(p.short(), false);
  now.inner = 844;
  p.later();
  assert.equal(p.short(), true);
});

test("a page that has the whole screen, one of a browser and one below the clock are left as they are", () => {
  for (const now of [{ inner: 912, top: 68 }, { inner: 800, top: 68, app: false }, { inner: 868, top: 0 }]) assert.equal(page(now).short(), false, JSON.stringify(now));
  assert.equal(page({ inner: 810, top: 68 }).short(), true, "both insets left out");
});
