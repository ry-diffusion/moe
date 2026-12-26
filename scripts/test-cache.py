#!/usr/bin/env python3
"""Memory of the tests that already passed, for the card and the integrate gates (ADR 0117, amended by ADR 0154).

    python3 -I scripts/test-cache.py -- cargo nextest run --workspace --profile full -E 'not package(moe-daemon)'

A test that passed at the first try is left out of the next runs while the key of its binary is the same. The key is made of what the binary
is built from and reads, never of where it was built, so every checkout of the machine (both slots of a build host) shares the results: the
sources of its crate and of the workspace crates it depends on, the data dirs in SHARED that these name, the root manifests and lock,
.config/nextest.toml, the toolchain, cargo's configuration and the build arguments. A binary whose sources reach a file outside that is keyed by the whole tree.
A test binary of modules (tests/it/main.rs with nothing but `mod` lines) has a key per module: editing one runs that one and those that use it.
VERSION is not in the key of a crate that only gets it through a dependency: a bump after every landing would forget everything.
Always run: a test that needed a retry, a binary that reads target/ of the workspace, and everything when anything here is in doubt (the
plain command runs). There is no periodic full run, by the user's choice (ADR 0154): MOE_GATE_NO_CACHE=1 runs every test, by hand.
MOE_GATE_CACHE_DIR is the directory; entries rotate by age and count.
"""
import hashlib
import json
import os
import posixpath
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

FORMAT = "3"
MAX_ENTRIES = 3000
# A command line argument on Linux is at most 128 KB; past this a binary runs whole instead of test by test.
MAX_FILTER = 90_000
MAX_AGE_DAYS = 30
# Data dirs (relative to the workspace root) that tests read across crates. One goes into the key of a binary whose sources name it (card
# MOE-1339: a line in .moe/tasks.toml made every test run again). What builds and runs them all goes into every key.
SHARED = ("wit", "plugins", "assets", "scripts", "bench", ".config", ".moe")
SHARED_FILES = ("bundle.sh", "Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml")
FOR_ALL = ("Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml", ".config/nextest.toml")
# `../../assets/x`, however the path is put together: in an include, a macro or a string.
NAMES_SHARED = re.compile(rf"\.\./({'|'.join(re.escape(d) for d in (*SHARED, 'bundle.sh'))})(?![\w-])")


def log(msg):
    print(f"[test-cache] {msg}", flush=True)


def read_tree(ws_root):
    """{path relative to the root: sha256} of every file git knows or would add, as it is on the disk now."""
    names = out(["git", "-C", ws_root, "ls-files", "-z", "--cached", "--others", "--exclude-standard"]).split("\0")
    tree = {}
    for n in filter(None, names):
        p = os.path.join(ws_root, n)
        if os.path.islink(p):
            tree[n] = "link " + os.readlink(p)
        elif os.path.isfile(p):
            with open(p, "rb") as f:
                tree[n] = hashlib.sha256(f.read()).hexdigest()
    return tree


def digest(tree, wanted):
    h = hashlib.sha256()
    for n in sorted(tree):
        if wanted(n):
            h.update(n.encode() + b"\0" + tree[n].encode() + b"\0")
    return h.hexdigest()


def is_shared(path):
    return path in SHARED_FILES or path.split("/")[0] in SHARED


def closure(packages, name):
    """The workspace crates `name` is built from, itself left out: its own dependencies of every kind, then theirs without the dev ones."""
    seen, todo = set(), [(name, True)]
    while todo:
        n, dev = todo.pop()
        for d in packages[n]["deps"]:
            if d["name"] in packages and (dev or d["kind"] != "dev") and d["name"] not in seen and d["name"] != name:
                seen.add(d["name"])
                todo.append((d["name"], False))
    return seen


def built_from(path, crate_dir, own=None):
    """Whether `path` (relative to the root) can change the binary. Of a dependency (no `own`), not its tests. Of its own crate, `own` says
    which .rs of tests/ and the like count; what else is there (fixtures, goldens) counts for every binary: a unit test may read it."""
    if not path.startswith(crate_dir + "/"):
        return False
    rest = path[len(crate_dir) + 1 :]
    if not rest.startswith(("tests/", "benches/", "examples/")):
        return True
    return own is not None and (not rest.endswith(".rs") or own(rest))


def test_sources(ws_root, crate_dir, tree, kind, name, others):
    """`own` of [`built_from`]: a lib or a bin has no .rs there; an integration test has all but the other tests of the crate it does not name."""
    if kind != "test":
        return lambda rest: False
    text = ""
    for n in tree:
        if n == f"{crate_dir}/tests/{name}.rs" or n.startswith(f"{crate_dir}/tests/{name}/") and n.endswith(".rs"):
            with open(os.path.join(ws_root, n), encoding="utf-8", errors="replace") as f:
                text += f.read()
    left_out = {o for o in others if o != name and not re.search(rf"\bmod {re.escape(o)}\b|{re.escape(o)}(?:\.rs|/)", text)}
    return lambda rest: rest.split("/")[1].removesuffix(".rs") not in left_out


# A line that may be in the main.rs of a test binary whose modules have a key each.
MOD_LINE = re.compile(r"\s*(?://.*|#\[cfg\([^\[\]]*\)\]|(?:mod (\w+);)?)\s*")


def test_modules(ws_root, crate_dir, tree, name, own):
    """{module: `own` of [`built_from`]} of the integration test tests/<name>/main.rs, {} when it is anything but a list of modules. A module has
    its own files and those of the modules it names by `crate::` or `super::` (and of the ones these name); in doubt, all of them."""
    home = f"tests/{name}/"

    def read(path):
        with open(os.path.join(ws_root, path), encoding="utf-8", errors="replace") as f:
            return f.read()

    if f"{crate_dir}/{home}main.rs" not in tree:
        return {}
    lines = [MOD_LINE.fullmatch(line) for line in read(f"{crate_dir}/{home}main.rs").splitlines()]
    if not all(lines):
        return {}
    mods = [m.group(1) for m in lines if m.group(1)]

    def module_of(rest):
        first = rest[len(home) :].split("/")[0].removesuffix(".rs")
        return first if first in mods else None

    uses = {m: {m} for m in mods}
    for n in tree:
        rest = n[len(crate_dir) + 1 :]
        if not n.startswith(f"{crate_dir}/{home}") or not n.endswith(".rs") or not module_of(rest):
            continue
        text = read(n)
        named = set(re.findall(r"\b(?:crate|super)::\s*(\w+|\S)", text))
        named |= {o for o in mods if re.search(rf"\b{o}(?:\.rs|/)", text)}
        # `super::*` at the first column is the binary's root, where every module is in reach; inside `mod tests { }` it is the module's own.
        everything = named & {"{", "super", "self"} or re.search(r"(?m)^(?:pub )?use super::\*", text) or re.search(r"\bcrate::\*", text)
        uses[module_of(rest)] |= set(mods) if everything else named & set(mods)
    owns = {}
    for m in mods:
        needed, todo = set(), [m]
        while todo:
            o = todo.pop()
            if o not in needed:
                needed.add(o)
                todo += uses[o]

        def owned(rest, needed=frozenset(needed)):
            if not own(rest) or rest == home + "main.rs":
                return False
            return not rest.startswith(home) or module_of(rest) is None or module_of(rest) in needed

        owns[m] = owned
    return owns


INCLUDE = re.compile(r'(?:include(?:_str|_bytes)?!\s*\(\s*|#\[path\s*=\s*)"([^"]*\.\.[^"]*)"')


# A test module written in place, as rustfmt leaves it: to the brace that closes it in the first column.
TEST_MOD = re.compile(r"(?ms)^#\[cfg\(test\)\]\s*(?:pub(?:\([a-z]+\))? )?mod \w+ \{.*?^\}")


# The same in a file of its own.
TEST_FILE = re.compile(r"(?m)^#\[cfg\(test\)\]\s*(?:pub(?:\([a-z]+\))? )?mod (\w+);")


def test_files(ws_root, files):
    """Those of `files` that are a module only the crate's own tests have (`#[cfg(test)] mod x;`), or below one."""
    roots = []
    for name in files:
        with open(os.path.join(ws_root, name), encoding="utf-8", errors="replace") as f:
            base, last = posixpath.split(name)
            base = base if last in ("lib.rs", "main.rs", "mod.rs") else name.removesuffix(".rs")
            roots += [f"{base}/{m}" for m in TEST_FILE.findall(f.read())]
    return {n for n in files if any(n == f"{r}.rs" or n.startswith(r + "/") for r in roots)}


def names_shared(ws_root, files, own):
    """The shared dirs these sources name. A script reads the others (it builds, bundles, reads .moe), so naming scripts/ names them all."""
    named = set()
    skip = set() if own else test_files(ws_root, files)
    for name in files:
        if name in skip:
            continue
        with open(os.path.join(ws_root, name), encoding="utf-8", errors="replace") as f:
            text = f.read()
        named |= set(NAMES_SHARED.findall(text if own else TEST_MOD.sub("", text)))
    return {*SHARED, *SHARED_FILES} if named & {"scripts", "bundle.sh"} else named


def reaches(ws_root, files, crate_dir, own):
    """What these sources (relative paths, all of `crate_dir`) name outside their folder: {path from the root: the file that names it}.
    "." is anything a path walks up to. An ignored test does not count, it does not run; nor do the tests of a dependency (not `own`)."""
    found = {}
    skip = set() if own else test_files(ws_root, files)
    for name in files:
        if name in skip:
            continue
        with open(os.path.join(ws_root, name), encoding="utf-8", errors="replace") as f:
            text = f.read()
        if not own:
            text = TEST_MOD.sub("", text)
        for m in INCLUDE.finditer(text):
            found.setdefault(posixpath.normpath(posixpath.join(posixpath.dirname(name), m.group(1))), name)
        for m in re.finditer(r"CARGO_MANIFEST_DIR", text):
            snippet = text[m.start() : m.start() + 240].split(";")[0]
            up = re.search(r"((?:\.\./)+[A-Za-z0-9_./-]+)", snippet)
            if "#[ignore" in text[max(0, m.start() - 400) : m.start()]:
                continue
            if re.search(r"ancestors\(|\.parent\(", snippet) or (".." in snippet and not up):
                found.setdefault(".", name)
            elif up:
                found.setdefault(posixpath.normpath(posixpath.join(crate_dir, up.group(1))), name)
    return found


def junit_passes(xml_text):
    """{binary id: {test: seconds}} of the tests that passed at the first try."""
    bad = ("flakyFailure", "flakyError", "rerunFailure", "rerunError", "failure", "error", "skipped")
    passed = {}
    for suite in ET.fromstring(xml_text).iter("testsuite"):
        for case in suite.iter("testcase"):
            if all(case.find(tag) is None for tag in bad):
                passed.setdefault(suite.get("name"), {})[case.get("name")] = float(case.get("time") or 0)
    return passed


def esc(name):
    return name.replace("\\", "\\\\").replace(")", "\\)")


def run_filter(orig, skip, partial):
    """The nextest filterset that keeps `orig`, leaves out the binaries `skip` and of each in `partial` runs only the tests given."""
    if not skip and not partial:
        return orig
    ids = " | ".join(f"binary_id(={esc(i)})" for i in sorted(set(skip) | set(partial)))
    keep = [f"not ({ids})"]
    for bid in sorted(partial):
        keep.append(f"(binary_id(={esc(bid)}) & ({' | '.join(f'test(={esc(t)})' for t in sorted(partial[bid]))}))")
    mine = " | ".join(keep)
    return f"({orig}) & ({mine})" if orig else mine


class Cache:
    def __init__(self, directory):
        self.dir = directory

    def path(self, key):
        return os.path.join(self.dir, key + ".json")

    def passed(self, key):
        """The tests that passed under `key`; a hit keeps the entry young for the rotation."""
        try:
            with open(self.path(key), encoding="utf-8") as f:
                tests = set(json.load(f)["passed"])
            os.utime(self.path(key), None)
            return tests
        except (OSError, ValueError, KeyError, TypeError):
            return set()

    def add(self, key, binary_id, tests):
        """Two runs may write one entry at once: the last wins, and what the other had runs again."""
        os.makedirs(self.dir, exist_ok=True)
        tmp = f"{self.path(key)[:-5]}.{os.getpid()}.tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump({"binary_id": binary_id, "passed": sorted(self.passed(key) | set(tests))}, f)
        os.replace(tmp, self.path(key))

    def rotate(self, max_entries=MAX_ENTRIES, max_age_days=MAX_AGE_DAYS, now=None):
        """Drops entries older than `max_age_days`, then the oldest beyond `max_entries`. Returns how many went."""
        if not os.path.isdir(self.dir):
            return 0
        now = time.time() if now is None else now
        files = []
        for n in os.listdir(self.dir):
            p = os.path.join(self.dir, n)
            if n.endswith((".json", ".tmp")):
                files.append((os.stat(p).st_mtime, p))
        files.sort()
        gone = 0
        keep = []
        for mtime, p in files:
            if now - mtime > max_age_days * 86400:
                os.remove(p)
                gone += 1
            else:
                keep.append(p)
        for p in keep[: max(0, len(keep) - max_entries)]:
            os.remove(p)
            gone += 1
        return gone


def cache_dir():
    env = os.environ.get("MOE_GATE_CACHE_DIR")
    if env:
        return env
    home = os.path.expanduser("~")
    base = os.path.join(home, "Library/Application Support/Moe") if sys.platform == "darwin" else os.path.join(os.environ.get("XDG_DATA_HOME", os.path.join(home, ".local/share")), "moe")
    return os.path.join(base, "gate-cache", "shared")  # the key does not depend on the checkout, so all of them share it


def out(args):
    r = subprocess.run(args, capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"{' '.join(args)} failed: {r.stderr[-300:]}")
    return r.stdout


def list_args(run_args):
    """The run arguments `cargo nextest list` also takes, minus -E; None when one is not known (then nothing is cached)."""
    keep, i = [], 0
    while i < len(run_args):
        a = run_args[i]
        if a in ("--workspace", "--all-features", "--release", "--no-default-features"):
            keep.append(a)
        elif a in ("--profile", "-p", "--package", "--features", "--cargo-profile") and i + 1 < len(run_args):
            keep += [a, run_args[i + 1]]
            i += 1
        elif a in ("-E", "--filterset", "--no-tests") and i + 1 < len(run_args):
            i += 1
        elif a.startswith("--no-tests="):
            pass
        else:
            return None
        i += 1
    return keep


def split_filter(run_args):
    """(run args without -E, the original -E filter or '')."""
    rest, flt, i = [], "", 0
    while i < len(run_args):
        if run_args[i] in ("-E", "--filterset") and i + 1 < len(run_args):
            flt = run_args[i + 1]
            i += 2
            continue
        rest.append(run_args[i])
        i += 1
    return rest, flt


def profile_of(run_args):
    for i, a in enumerate(run_args):
        if a == "--profile" and i + 1 < len(run_args):
            return run_args[i + 1]
    return "default"


def build_env():
    """What changes a build besides the sources: cargo's own configuration and the flags in the environment."""
    h = hashlib.sha256()
    home = os.environ.get("CARGO_HOME", os.path.join(os.path.expanduser("~"), ".cargo"))
    for n in ("config.toml", "config"):
        try:
            with open(os.path.join(home, n), "rb") as f:
                h.update(f.read())
        except OSError:
            pass
    for k in sorted(os.environ):
        if k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER") or k.startswith(("CARGO_PROFILE_", "CARGO_TARGET_", "CARGO_BUILD_RUSTFLAGS")) and k != "CARGO_TARGET_DIR":
            h.update(f"{k}={os.environ[k]}\0".encode())
    return h.hexdigest()


def binary_keys(ws_root, tree, metadata, binaries, common):
    """{unit: key} and {unit: why it has none, or why the whole tree is its key}. A unit is a binary id, or "<binary id> <module>"."""
    packages = {}
    for p in metadata["packages"]:
        d = os.path.relpath(os.path.dirname(p["manifest_path"]), ws_root).replace(os.sep, "/")
        packages[p["name"]] = {"dir": d, "id": p["id"], "tests": [t["name"] for t in p["targets"] if "test" in t["kind"]], "deps": [{"name": x["name"], "kind": x.get("kind")} for x in p["dependencies"] if x.get("path")]}
    names = {p["id"]: n for n, p in packages.items()}
    for_all, whole = digest(tree, lambda n: n in FOR_ALL), digest(tree, lambda n: True)
    keys, notes, reached, shares = {}, {}, {}, {}
    for bid, b in binaries.items():
        name = names.get(b.get("package-id"))
        if name is None:
            notes[bid] = "always runs: unknown package"
            continue
        home, target = packages[name]["dir"], b.get("binary-name", "")
        whole_own = test_sources(ws_root, home, tree, b.get("kind", ""), target, packages[name]["tests"])
        modules = test_modules(ws_root, home, tree, target, whole_own) if b.get("kind") == "test" else {}
        deps = [packages[d]["dir"] for d in closure(packages, name)]

        for unit, own in {f"{bid} {m}": o for m, o in modules.items()}.items() or [(bid, whole_own)]:

            def mine(n, own=own):
                return built_from(n, home, own) or any(built_from(n, d) for d in deps)

            outside, named = {}, set()
            for d in [home] + deps:
                which = (d, unit if d == home else "")
                if which not in reached:
                    sources = [n for n in tree if n.endswith(".rs") and (built_from(n, home, own) if d == home else built_from(n, d))]
                    reached[which] = reaches(ws_root, sources, d, d == home)
                    shares[which] = names_shared(ws_root, sources, d == home)
                named |= shares[which]
                outside.update({p: f for p, f in reached[which].items() if not (is_shared(p) or mine(p) or p == "VERSION" and d != home)})
            if any(p.split("/")[0] == "target" for p in outside):
                notes[unit] = "always runs: it reads target/"
                continue
            if outside:
                p = min(outside)
                notes[unit] = f"keyed by the whole tree: {outside[p]} reads {'files up from its crate' if p == '.' else p}"
            h = hashlib.sha256()
            shared = digest(tree, lambda n, named=named: n in named or n.split("/")[0] in named)
            for part in (FORMAT, unit, whole if outside else digest(tree, mine), shared, for_all, common):
                h.update(part.encode() + b"\0")
            keys[unit] = h.hexdigest()
    return keys, notes


def unit_of(bid, test, units):
    """The unit a test is remembered in: its module's, when the binary has a key per module."""
    module = f"{bid} {test.split('::')[0]}"
    return module if module in units else bid


def plan(run_args, ws_root, cache):
    """What to leave out: ({binary: its tests}, binaries to skip, {binary: tests still to run}, keys, notes, report), or raises (all of it runs)."""
    la = list_args(run_args)
    if la is None:
        raise RuntimeError("a nextest argument the cache does not know")
    metadata = json.loads(out(["cargo", "metadata", "--no-deps", "--format-version", "1"]))
    suites = json.loads(out(["cargo", "nextest", "list", "--list-type", "full", "--message-format", "json"] + la))["rust-suites"]
    tests = {bid: {n for n, c in s.get("testcases", {}).items() if not c.get("ignored")} for bid, s in suites.items()}
    if not any(tests.values()):
        raise RuntimeError("the full listing has no tests")
    # The profiles of the gates are the same but for the name (.config/nextest.toml is in SHARED); the other arguments change the features.
    build = [a for i, a in enumerate(la) if a != "--profile" and (i == 0 or la[i - 1] != "--profile")]
    common = "\0".join([out(["cargo", "-vV"]), build_env(), *build])
    keys, notes = binary_keys(ws_root, read_tree(ws_root), metadata, suites, common)
    skip, partial = set(), {}
    units = set(keys) | set(notes)
    passed = {unit: cache.passed(key) for unit, key in keys.items()}
    for bid in tests:
        left = {t for t in tests[bid] if t not in passed.get(unit_of(bid, t, units), ())}
        if not left:
            skip.add(bid)
        elif left != tests[bid]:
            partial[bid] = left
    while partial and len(run_filter("", skip, partial)) > MAX_FILTER:
        del partial[max(partial, key=lambda b: len(partial[b]))]
    return tests, skip, partial, keys, notes, os.path.join(metadata["target_directory"], "nextest", profile_of(run_args), "junit.xml")


def main(argv):
    if "--" not in argv:
        print(__doc__)
        return 2
    cmd = argv[argv.index("--") + 1 :]
    if cmd[:3] != ["cargo", "nextest", "run"]:
        log("not a `cargo nextest run` command: running it as it is")
        return subprocess.call(cmd)
    run_args = cmd[3:]
    if os.environ.get("MOE_GATE_NO_CACHE") == "1":
        log("off (MOE_GATE_NO_CACHE=1): every test runs")
        return subprocess.call(cmd)
    cache = Cache(cache_dir())
    try:
        tests, skip, partial, keys, notes, junit = plan(run_args, os.getcwd(), cache)
        if os.path.exists(junit):
            os.remove(junit)
    except Exception as e:  # any doubt: the plain command
        log(f"not used ({e}): every test runs")
        return subprocess.call(cmd)
    rest, orig = split_filter(run_args)
    # With every binary skipped nextest would fail on "no tests to run": the run passes on none.
    extra = [] if any(a.startswith("--no-tests") for a in rest) else ["--no-tests=pass"]
    final = ["cargo", "nextest", "run"] + rest + extra + ["-E", run_filter(orig, skip, partial)] if skip or partial else cmd
    left_out = sum(len(tests[b]) for b in skip) + sum(len(tests[b]) - len(t) for b, t in partial.items())
    log(f"{len(tests)} test binaries: {len(skip)} left out whole and {len(partial)} in part, {left_out} of {sum(map(len, tests.values()))} tests already passed as they are")
    for bid in sorted(notes):
        log(f"  {bid}: {notes[bid]}")
    rc = subprocess.call(final)
    written = 0
    try:
        with open(junit, encoding="utf-8") as f:
            passes = junit_passes(f.read())
        # A failed run counts too: nextest runs each test in a process of its own, so one that failed says nothing about the others.
        by_unit = {}
        for bid, ts in passes.items():
            for t in ts:
                by_unit.setdefault(unit_of(bid, t, set(keys) | set(notes)), []).append(t)
        for unit, ts in by_unit.items():
            if unit in keys:
                cache.add(keys[unit], unit, ts)
                written += len(ts)
        log("slowest:")
        for s, b, t in sorted(((s, b, t) for b, ts in passes.items() for t, s in ts.items()), reverse=True)[:15]:
            log(f"  {s:6.1f} s  {b} {t}")
    except Exception as e:
        log(f"results not recorded ({e})")
    log(f"summary: {left_out} tests left out, {written} recorded, {cache.rotate()} entries rotated out")
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
