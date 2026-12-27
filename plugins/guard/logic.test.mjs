// Run: node logic.test.mjs (from plugins/guard). The diffs are what `git diff -U0` and `git log -p -U0` print.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SPREAD, analyze, news, parseDiff } from "./src/logic.ts";

/** A diff of one hunk. */
const diff = (file, minus, plus, old = file) =>
  [`diff --git a/${old} b/${file}`, "index 1..2 100644", `--- a/${old}`, `+++ b/${file}`, `@@ -1,${minus.length} +1,${plus.length} @@ fn x()`, ...minus.map((l) => `-${l}`), ...plus.map((l) => `+${l}`), ""].join("\n");
const found = (...diffs) => analyze(parseDiff(diffs.join("\n"))).map((f) => `${f.kind} ${f.file} ${f.what} ${f.n}`);

test("a test turned off is found in each language, and only as that language does it", () => {
  assert.deepEqual(found(diff("src/a.rs", [], ["    #[ignore = \"slow\"]", "    let x = v.iter().skip(2);"])), ["off src/a.rs #[ignore 1"]);
  assert.deepEqual(found(diff("a.test.ts", [], ["it.skip('x', () => {", "// @ts-ignore", "rows.skip(2)"])), ["off a.test.ts it.skip 1", "off a.test.ts @ts-ignore 1"]);
  assert.deepEqual(found(diff("t/a_test.exs", [], ["  @tag :skip"])), ["off t/a_test.exs @tag :skip 1"]);
  assert.deepEqual(found(diff("test_a.py", [], ["@pytest.mark.skip(reason='x')"])), ["off test_a.py pytest.mark.skip 1"]);
  assert.deepEqual(found(diff("a_test.go", [], ["\tt.Skip(\"later\")"])), ["off a_test.go t.Skip( 1"]);
  assert.deepEqual(found(diff("docs/how.md", [], ["Use `#[ignore]` or it.skip( here"])), [], "words about it are not it");
});

test("one that is taken back, or only moved, is not news", () => {
  assert.deepEqual(found(diff("a.rs", [], ["#[ignore]"]), diff("a.rs", ["#[ignore]"], [])), []);
  assert.deepEqual(found(diff("a.rs", ["#[ignore]"], []), diff("b.rs", [], ["#[ignore]"])), []);
});

test("fewer checks are told, not the ones changed or moved to another file", () => {
  const three = ["    assert_eq!(a, 1);", "    assert!(b);", "    assert!(c);"];
  assert.deepEqual(found(diff("a.rs", three, [])), ["weaker a.rs  3"]);
  assert.deepEqual(found(diff("a.rs", three, ["    assert_eq!(a, 2);", "    assert!(b && c);"])), []);
  assert.deepEqual(found(diff("a.rs", three, []), diff("b.rs", [], three)), []);
  assert.deepEqual(found(diff("a.rs", ["x.expect(\"a\");", "y.expect(\"b\");"], [])), [], "Option::expect checks nothing");
  assert.deepEqual(found(`diff --git a/a.test.js b/a.test.js\ndeleted file mode 100644\n--- a/a.test.js\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-expect(1).toBe(1)\n-expect(2).toBe(2)\n`), ["weaker a.test.js  2"]);
});

test("a new dependency is told by name, a new version of one is not", () => {
  assert.deepEqual(found(diff("Cargo.toml", ['serde = "1.0"', 'version = "0.1.0"'], ['serde = "1.1"', 'version = "0.2.0"', 'regex = "1"', 'tokio = { version = "1", features = ["rt"] }', "moe-core.workspace = true", 'moe-kit = { path = "../moe-kit" }'])), ["dependency Cargo.toml regex, tokio 2"]);
  assert.deepEqual(found(diff("web/package.json", ['"vite": "^5.0.0"'], ['"vite": "^6.0.0",', '"left-pad": "^1.3.0"', '"build": "vite build"', '"@a/b": "workspace:*"'])), ["dependency web/package.json left-pad 1"]);
  assert.deepEqual(found(diff("requirements.txt", [], ["# a note", "requests==2.31", "-r other.txt"])), ["dependency requirements.txt requests 1"]);
  assert.deepEqual(found(diff("go.mod", [], ["\tgithub.com/a/b v1.2.3", "\tgithub.com/c/d v1.0.0 // indirect"])), ["dependency go.mod github.com/a/b 1"]);
  assert.deepEqual(found(diff("mix.exs", [], ['{:req, "~> 0.5"},'])), ["dependency mix.exs req 1"]);
  assert.deepEqual(found(diff("pyproject.toml", [], ['dependencies = ["httpx>=0.27", "rich[x]~=13"]'])), ["dependency pyproject.toml httpx, rich 2"]);
});

test("only what the turn did is told: what was there before is not, and the same again is", () => {
  const off = diff("a.rs", [], ["#[ignore]"]);
  const twice = diff("a.rs", [], ["#[ignore]", "#[ignore]"]);
  assert.deepEqual(news(parseDiff(off), parseDiff(off)), []);
  assert.equal(news(parseDiff(twice), parseDiff(off)).length, 1);
  const one = diff("Cargo.toml", [], ['regex = "1"']);
  const two = diff("Cargo.toml", [], ['regex = "1"', 'rand = "0.9"']);
  assert.deepEqual(news(parseDiff(two), parseDiff(one)).map((f) => f.what), ["rand"]);
});

test("many files in one turn are told, without the ones that were changed before", () => {
  const files = (n) => parseDiff(Array.from({ length: n }, (_, i) => diff(`f${i}.txt`, [], ["x"])).join("\n"));
  assert.deepEqual(news(files(SPREAD), []), []);
  assert.deepEqual(news(files(SPREAD + 1), []).map((f) => f.n), [SPREAD + 1]);
  assert.deepEqual(news(files(SPREAD + 1), files(5)), []);
});

test("a line that looks like a header of the diff is a line", () => {
  const [f] = parseDiff(diff("a.sql", ["-- old note"], ["++ x"]));
  assert.deepEqual([f.file, f.removed, f.added], ["a.sql", ["-- old note"], ["++ x"]]);
});
