// What a turn's diff says about shortcuts. Pure: no host calls, so node runs its tests.

export type Kind = "off" | "weaker" | "dependency" | "spread";
/** `n` is how many times, so the same thing done again later is news. */
export type Finding = { kind: Kind; file: string; what: string; n: number };
export type FileDiff = { file: string; added: string[]; removed: string[] };

/** More files than this in one turn is worth a look. */
export const SPREAD = 30;
/** Fewer checks than before, by this many: one may only have been joined to another. */
const WEAKER = 2;

/** The lines a diff adds and takes from each file. The same file in several commits is one. */
export function parseDiff(diff: string): FileDiff[] {
  const files = new Map<string, FileDiff>();
  let old = "";
  let cur: FileDiff | undefined;
  // Lines of the hunk still to come: a removed line may start with "-- ", as a header does.
  let [minus, plus] = [0, 0];
  for (const line of diff.split("\n")) {
    if (minus > 0 && line.startsWith("-")) {
      minus--;
      cur?.removed.push(line.slice(1).trim());
    } else if (plus > 0 && line.startsWith("+")) {
      plus--;
      cur?.added.push(line.slice(1).trim());
    } else if (line.startsWith("--- ")) {
      old = name(line);
    } else if (line.startsWith("+++ ")) {
      const file = name(line) || old;
      cur = files.get(file) ?? { file, added: [], removed: [] };
      files.set(file, cur);
    } else {
      const hunk = /^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@/.exec(line);
      if (hunk) [minus, plus] = [Number(hunk[1] ?? 1), Number(hunk[2] ?? 1)];
    }
  }
  return [...files.values()];
}

/** "" for /dev/null: the file is new or gone. */
const name = (line: string) => {
  const path = line.slice(4).replace(/\t$/, "").replace(/^"(.*)"$/, "$1");
  return path === "/dev/null" ? "" : path.replace(/^[ab]\//, "");
};

const JS = /\.[cm]?[jt]sx?$|\.(svelte|vue)$/;
/** What turns a check off, by language: `.skip(` is a test in JavaScript and an iterator in Rust. */
const OFF: [RegExp, RegExp][] = [
  [/\.rs$/, /^#\[ignore\b\]?|\ballow\(warnings\)/],
  [JS, /\b(?:it|test|describe|suite)\.(?:skip|only|todo)\b|\bx(?:it|test|describe)\(|@ts-(?:ignore|nocheck|expect-error)\b|\beslint-disable\b/],
  [/\.py$/, /\bpytest\.mark\.(?:skip|skipif|xfail)\b|\bpytest\.skip\(|\bunittest\.skip\w*|# type: ignore\b/],
  [/\.go$/, /\bt\.Skip(?:f|Now)?\(/],
  [/\.exs?$/, /@(?:module|describe)?tag :?skip\b/],
];
const CHECK: [RegExp, RegExp][] = [
  [/\.rs$/, /\b(?:prop_)?assert\w*!/],
  [JS, /\bexpect\(|\bassert\b/],
  [/\.py$/, /^assert\b|\bself\.assert\w+\(/],
  [/\.go$/, /\bt\.(?:Error|Fatal)f?\(|\b(?:assert|require)\.\w+\(/],
  [/\.exs?$/, /^(?:assert|refute)\w*\b/],
];
const of = (table: [RegExp, RegExp][], file: string) => table.find(([ext]) => ext.test(file))?.[1];

/** The names a line of a manifest declares as dependencies. */
function dependencies(file: string, line: string): string[] {
  const all = (re: RegExp) => [...line.matchAll(re)].map((m) => m[1]);
  switch (file.slice(file.lastIndexOf("/") + 1)) {
    case "Cargo.toml":
      // One of the workspace, or of a path in it, is not new to the project.
      return all(/^([\w-]+)\s*=\s*(?:"[\^~=<>*\s]*[\d*]|\{.*\b(?:version|git)\s*=)/g).filter((n) => !/^(version|edition|rust-version|resolver)$/.test(n));
    case "package.json":
      return all(/^"([^"]+)":\s*"(?:[\^~<>=]*\d|latest"|npm:|git|github:|https?:.*\.tgz)/g).filter((n) => !/^(version|node|npm|bun|pnpm|yarn)$/.test(n));
    case "requirements.txt":
      return all(/^([\w.-]+)(?:\[[^\]]*\])?\s*(?:[<>=~!]=?|$|;|@)/g);
    case "pyproject.toml":
      return all(/"([\w.-]+)(?:\[[^\]]*\])?\s*[<>=~!]=?\s*\d/g);
    case "go.mod":
      return /\/\/ indirect/.test(line) ? [] : all(/^(?:require\s+)?([\w-]+(?:\.[\w-]+)+\/\S+)\s+v\d/g);
    case "mix.exs":
      return all(/\{:(\w+),\s*(?:"|git:|github:)/g);
    default:
      return [];
  }
}

/** How many of each. */
function count(all: string[]): Map<string, number> {
  const n = new Map<string, number>();
  for (const x of all) n.set(x, (n.get(x) ?? 0) + 1);
  return n;
}

/** The ones of `a` that are not in `b`, one for one: a line that only moved is in both. */
function without(a: string[], b: Map<string, number>): string[] {
  const left = new Map(b);
  return a.filter((x) => {
    const n = left.get(x) ?? 0;
    if (n > 0) left.set(x, n - 1);
    return n === 0;
  });
}

export function analyze(files: FileDiff[]): Finding[] {
  const found: Finding[] = [];
  const added = count(files.flatMap((f) => f.added));
  const removed = count(files.flatMap((f) => f.removed));
  for (const { file, added: plus, removed: minus } of files) {
    const [came, went] = [without(plus, removed), without(minus, added)];
    const off = of(OFF, file);
    if (off) {
      const marks = (lines: string[]) => lines.flatMap((l) => off.exec(l)?.[0] ?? []);
      const gone = count(marks(went));
      for (const [what, n] of count(marks(came))) {
        const more = n - (gone.get(what) ?? 0);
        if (more > 0) found.push({ kind: "off", file, what, n: more });
      }
    }
    const check = of(CHECK, file);
    if (check) {
      const n = went.filter((l) => check.test(l)).length - came.filter((l) => check.test(l)).length;
      if (n >= WEAKER) found.push({ kind: "weaker", file, what: "", n });
    }
    // A new version of one that was there takes its line and puts another.
    const had = new Set(minus.flatMap((l) => dependencies(file, l)));
    const news = new Set(plus.flatMap((l) => dependencies(file, l)).filter((d) => !had.has(d)));
    if (news.size > 0) found.push({ kind: "dependency", file, what: [...news].join(", "), n: news.size });
  }
  return found;
}

/** What the turn did itself: `before` is what was already in the folder, not committed, when it began. */
export function news(turn: FileDiff[], before: FileDiff[]): Finding[] {
  const key = (f: Finding) => `${f.kind} ${f.file} ${f.kind === "dependency" ? "" : f.what}`;
  const had = new Map(analyze(before).map((f) => [key(f), f]));
  const found = analyze(turn).flatMap((f): Finding[] => {
    const old = had.get(key(f));
    if (!old) return [f];
    if (f.kind !== "dependency") return f.n > old.n ? [f] : [];
    const names = f.what.split(", ").filter((d) => !old.what.split(", ").includes(d));
    return names.length > 0 ? [{ ...f, what: names.join(", "), n: names.length }] : [];
  });
  const touched = new Set(before.map((f) => f.file));
  const n = turn.filter((f) => !touched.has(f.file)).length;
  return n > SPREAD ? [...found, { kind: "spread", file: "", what: "", n }] : found;
}
