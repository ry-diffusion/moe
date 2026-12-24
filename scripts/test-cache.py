#!/usr/bin/env python3
"""Per-binary test result cache for the integrate gate (card #838, ADR 0117, amends ADR 0105).

    python3 -I scripts/test-cache.py -- cargo nextest run --workspace --profile full -E 'not package(moe-daemon)'

A test binary (what nextest runs) that passed whole, with no flaky retry, and whose key is unchanged is left out of the next run with
`not binary_id(=...)`. The key is the sha256 of: the binary, every file of its crate (fixtures, goldens), the data dirs tests read across
crates (wit, plugins, assets, scripts, bench, .config, .moe, bundle.sh, root manifests and lock), the nextest profile name and .config/nextest.toml,
the toolchain (`cargo -vV`) and this script's version. Never skipped: a binary holding a test of the run-alone group of
.config/nextest.toml (clock, network, environment), a binary whose sources reach outside its crate or into target/, and any binary when
anything here is in doubt: every failure of the cache logic runs the plain command. MOE_GATE_NO_CACHE=1 turns it off for a run.
MOE_GATE_CACHE_DIR is the cache directory (Moe exports one per project); entries rotate by age and count.
"""
import hashlib
import json
import os
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

VERSION = "1"
MAX_ENTRIES = 3000
MAX_AGE_DAYS = 30
# Data dirs (relative to the workspace root) that tests read across crates. They go into every key.
SHARED = ("wit", "plugins", "assets", "scripts", "bench", ".config", ".moe")
SHARED_FILES = ("bundle.sh", "Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml")
SKIP_DIRS = {"target", ".git", "node_modules", "__pycache__"}


def log(msg):
    print(f"[test-cache] {msg}", flush=True)


def sha_file(path, h):
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)


def hash_tree(root, rel_base=None):
    """sha256 over (relative path, content) of every file under `root`, sorted; target/ and .git/ left out."""
    h = hashlib.sha256()
    base = rel_base or root
    for d, dirs, files in os.walk(root):
        dirs[:] = sorted(x for x in dirs if x not in SKIP_DIRS)
        for name in sorted(files):
            p = os.path.join(d, name)
            h.update(os.path.relpath(p, base).encode() + b"\0")
            try:
                sha_file(p, h)
            except OSError:
                h.update(b"unreadable")
    return h.hexdigest()


def shared_hash(ws_root):
    h = hashlib.sha256()
    for name in SHARED:
        p = os.path.join(ws_root, name)
        if os.path.isdir(p):
            h.update(name.encode() + hash_tree(p, ws_root).encode())
    for name in SHARED_FILES:
        p = os.path.join(ws_root, name)
        if os.path.isfile(p):
            h.update(name.encode())
            sha_file(p, h)
    return h.hexdigest()


def make_key(binary_sha, crate_sha, shared_sha, profile, profile_file_sha, toolchain, binary_id):
    h = hashlib.sha256()
    for part in (VERSION, binary_id, binary_sha, crate_sha, shared_sha, profile, profile_file_sha, toolchain):
        h.update(part.encode() + b"\0")
    return h.hexdigest()


def read_sources(crate_dir, kind, name):
    """The .rs text a binary was built from: src/ for a lib or bin, tests/<name>.rs (or tests/<name>/) for an integration test."""
    paths = []
    if kind == "test":
        f = os.path.join(crate_dir, "tests", name + ".rs")
        if os.path.isfile(f):
            paths.append(f)
        d = os.path.join(crate_dir, "tests", name)
        if os.path.isdir(d):
            paths += [os.path.join(a, b) for a, _, fs in os.walk(d) for b in fs if b.endswith(".rs")]
    else:
        src = os.path.join(crate_dir, "src")
        paths = [os.path.join(a, b) for a, _, fs in os.walk(src) for b in fs if b.endswith(".rs")]
    out = []
    for p in paths:
        try:
            with open(p, encoding="utf-8", errors="replace") as f:
                out.append(f.read())
        except OSError:
            return None
    return "\n".join(out) if out else None


def reads_outside(text):
    """Why a binary's sources reach outside its crate (so its crate hash does not cover what it reads), or None.

    A `CARGO_MANIFEST_DIR/../<dir>` path into SHARED is covered by the key; anything else (another crate, the workspace root,
    `ancestors()`, `target/`) is not. Unknown source (None) counts as outside."""
    if text is None:
        return "sources not found"
    if re.search(r"target/(debug|release)", text):
        return "reads target/"
    for m in re.finditer(r"CARGO_MANIFEST_DIR", text):
        snippet = text[m.start() : m.start() + 240].split(";")[0]
        if re.search(r"ancestors\(|\.parent\(", snippet):
            return "walks up from the manifest dir"
        if ".." in snippet:
            comp = re.search(r"(?:\.\./)+([A-Za-z0-9_.-]+)", snippet)
            if not comp or comp.group(1) not in SHARED:
                return "reads outside the crate (" + (comp.group(1) if comp else "..") + ")"
    return None


def run_alone_filter(toml_text):
    """The `filter` of the nextest override that has `threads-required = "num-test-threads"` (the run-alone group), or None."""
    for block in re.split(r"(?m)^\[\[", toml_text):
        if re.search(r"(?m)^threads-required\s*=\s*\"num-test-threads\"", block):
            m = re.search(r"(?m)^filter\s*=\s*'([^']*)'", block)
            if m:
                return m.group(1)
    return None


def junit_verdicts(xml_text):
    """{binary id: True} for each testsuite that passed whole: no failure, no error, no flaky rerun, at least one test."""
    out = {}
    root = ET.fromstring(xml_text)
    for suite in root.iter("testsuite"):
        name = suite.get("name")
        clean = int(suite.get("tests", "0")) > 0 and int(suite.get("failures", "0")) == 0 and int(suite.get("errors", "0")) == 0
        for case in suite.iter("testcase"):
            for tag in ("flakyFailure", "flakyError", "rerunFailure", "rerunError", "failure", "error"):
                if case.find(tag) is not None:
                    clean = False
        out[name] = clean
    return out


def skip_filter(orig, ids):
    """The nextest filterset that keeps `orig` and leaves out the binaries `ids`."""
    if not ids:
        return orig
    skip = " | ".join("binary_id(=" + i.replace(")", "\\)") + ")" for i in sorted(ids))
    return f"({orig}) & not ({skip})" if orig else f"not ({skip})"


class Cache:
    def __init__(self, directory):
        self.dir = directory

    def has(self, key):
        p = os.path.join(self.dir, key + ".json")
        if os.path.isfile(p):
            os.utime(p, None)  # a hit keeps the entry young for the rotation
            return True
        return False

    def put(self, key, meta):
        os.makedirs(self.dir, exist_ok=True)
        tmp = os.path.join(self.dir, key + ".tmp")
        with open(tmp, "w") as f:
            json.dump(meta, f)
        os.replace(tmp, os.path.join(self.dir, key + ".json"))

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


def cache_dir(ws_root):
    env = os.environ.get("MOE_GATE_CACHE_DIR")
    if env:
        return env
    home = os.path.expanduser("~")
    base = os.path.join(home, "Library/Application Support/Moe") if sys.platform == "darwin" else os.path.join(os.environ.get("XDG_DATA_HOME", os.path.join(home, ".local/share")), "moe")
    return os.path.join(base, "gate-cache", hashlib.sha1(ws_root.encode()).hexdigest()[:12])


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


def plan(run_args, ws_root, cache):
    """Which binaries to skip. Returns (binaries, skip ids, keys by id, counters) or raises (the caller runs everything)."""
    la = list_args(run_args)
    if la is None:
        raise RuntimeError("a nextest argument the cache does not know")
    meta = json.loads(out(["cargo", "metadata", "--no-deps", "--format-version", "1"]))
    crates = {p["id"]: os.path.dirname(p["manifest_path"]) for p in meta["packages"]}
    listing = json.loads(out(["cargo", "nextest", "list", "--list-type", "binaries-only", "--message-format", "json"] + la))
    binaries = listing["rust-binaries"]
    toml_path = os.path.join(ws_root, ".config/nextest.toml")
    with open(toml_path, encoding="utf-8") as f:
        toml_text = f.read()
    alone_filter = run_alone_filter(toml_text)
    if not alone_filter:
        raise RuntimeError("no run-alone group found in .config/nextest.toml")
    suites = json.loads(out(["cargo", "nextest", "list", "--list-type", "full", "--message-format", "json"] + la + ["-E", alone_filter]))["rust-suites"]
    total_cases = sum(len(s.get("testcases", {})) for s in suites.values())
    if total_cases == 0:
        raise RuntimeError("the full listing has no tests")
    alone = set()
    for bid, s in suites.items():
        for c in s.get("testcases", {}).values():
            fm = c.get("filter-match")
            if fm is None or fm.get("status") == "matches":  # no verdict means unknown: alone
                alone.add(bid)
                break
    profile = profile_of(run_args)
    h = hashlib.sha256(toml_text.encode()).hexdigest()
    toolchain = out(["cargo", "-vV"])
    shared = shared_hash(ws_root)
    skip, keys, notes = set(), {}, {"alone": 0, "outside": 0, "nokey": 0}
    crate_hashes = {}
    for bid, b in binaries.items():
        if bid in alone:
            notes["alone"] += 1
            continue
        cdir = crates.get(b.get("package-id"))
        if not cdir or not os.path.isfile(b.get("binary-path", "")):
            notes["nokey"] += 1
            continue
        why = reads_outside(read_sources(cdir, b.get("kind", ""), b.get("binary-name", "")))
        if why:
            notes["outside"] += 1
            continue
        if cdir not in crate_hashes:
            crate_hashes[cdir] = hash_tree(cdir)
        bh = hashlib.sha256()
        sha_file(b["binary-path"], bh)
        key = make_key(bh.hexdigest(), crate_hashes[cdir], shared, profile, h, toolchain, bid)
        keys[bid] = key
        if cache.has(key):
            skip.add(bid)
    return binaries, skip, keys, notes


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
        log("off (MOE_GATE_NO_CACHE=1): every test binary runs")
        return subprocess.call(cmd)
    ws_root = os.getcwd()
    cache = Cache(cache_dir(ws_root))
    try:
        binaries, skip, keys, notes = plan(run_args, ws_root, cache)
    except Exception as e:  # any doubt: the plain command
        log(f"cache not used ({e}): every test binary runs")
        return subprocess.call(cmd)
    rest, orig = split_filter(run_args)
    # With every binary skipped nextest would fail on "no tests to run": the run passes on none.
    extra = [] if any(a.startswith("--no-tests") for a in rest) else ["--no-tests=pass"]
    final = ["cargo", "nextest", "run"] + rest + extra + ["-E", skip_filter(orig, skip)] if skip else cmd
    profile = profile_of(run_args)
    junit = None
    try:
        target = json.loads(out(["cargo", "metadata", "--no-deps", "--format-version", "1"]))["target_directory"]
        junit = os.path.join(target, "nextest", profile, "junit.xml")
        if os.path.exists(junit):
            os.remove(junit)
    except Exception:
        junit = None
    log(f"{len(binaries)} test binaries: {len(skip)} skipped by cache, {len(binaries) - len(skip)} run")
    if skip:
        log("skipped: " + ", ".join(sorted(skip)))
    rc = subprocess.call(final)
    written = 0
    # Only a green run writes: a binary that passed whole, with no flaky retry, in a run that passed.
    if rc == 0 and junit and os.path.isfile(junit):
        try:
            with open(junit, encoding="utf-8") as f:
                verdicts = junit_verdicts(f.read())
            for bid, key in keys.items():
                if bid not in skip and verdicts.get(bid) is True:
                    cache.put(key, {"binary_id": bid, "profile": profile, "at": int(time.time())})
                    written += 1
        except Exception as e:
            log(f"results not recorded ({e})")
    gone = cache.rotate()
    log(
        f"summary: {len(binaries)} binaries, {len(binaries) - len(skip)} ran, {len(skip)} skipped by cache, "
        f"{notes['alone']} run-alone and {notes['outside'] + notes['nokey']} not cacheable always run, {written} recorded, {gone} rotated out"
    )
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
