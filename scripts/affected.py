#!/usr/bin/env python3
"""Which workspace crates does a diff touch, and which crates can it break? (card #736, ADR 0105)

Prints `key=value` lines for scripts/gate-card.sh:

  mode=subset|full|none   full = run everything (anything uncertain); none = nothing but docs changed
  reason=<why full/none>
  touched=<crates whose files changed>
  affected=<touched + every workspace crate that depends on one, directly or not>
  wasm=1|0                a touched crate is in the tree of the wasm check
  linux=1|0               a touched crate is in the tree of the linux check

Safety rule: when in doubt the answer is `full`. A file outside every crate that is not plain documentation,
a failed `cargo metadata`, a failed `git diff`, no base ref: all of them are `full`.

No third-party modules: the gates run it before anything is built.
"""
import json
import os
import subprocess
import sys

# Files outside a crate that cannot change a build or a test: documentation. Everything else outside a
# crate (Cargo.toml, Cargo.lock, rust-toolchain*, .moe/, .config/, .github/, scripts/, wit/, assets/, plugins/...) is `full`.
# design/ holds the FigCraft files (card #742); no build or test reads them.
DOC_DIRS = ("docs/", "design/")
DOC_FILES = ("README.md", "CONTRIBUTING.md", "LICENSE", "VERSION")

# Outside every crate too, but no compiler reads them: only the tests of this crate do, and it counts as touched (card MOE-1339). Not what
# the gate itself is made of: a change there is proved by a whole run.
READ_BY = "moe-host"
READ = (".moe/tasks.toml", ".moe/memory.md", ".github/", "bundle.sh", "scripts/")
OF_THE_GATE = tuple(f"scripts/{n}" for n in ("affected", "gate-card", "test-cache", "check-linux", "cargo-task", "build-plugins"))

# What the wasm and linux checks cover (keep in step with .moe/worktree.toml and scripts/check-linux.sh).
WASM_PACKAGES = ["moe-core", "moe-proto", "moe-i18n", "moe-rune-web"]
LINUX_PACKAGES = ["moe-host", "moe-daemon"]


class Uncertain(Exception):
    """Something we cannot compute: the caller runs the whole suite."""


def graph(meta):
    """(crates: name -> manifest dir relative to the workspace root, deps: name -> workspace crates it depends on)."""
    root = os.path.realpath(meta["workspace_root"])
    members = set(meta["workspace_members"])
    pkgs = [p for p in meta["packages"] if p["id"] in members]
    if not pkgs:
        raise Uncertain("cargo metadata lists no workspace crates")
    crates = {p["name"]: os.path.relpath(os.path.realpath(os.path.dirname(p["manifest_path"])), root) for p in pkgs}
    deps = {p["name"]: sorted({d["name"] for d in p["dependencies"] if d["name"] in crates}) for p in pkgs}
    return crates, deps


def closure(deps, start):
    """`start` and everything they depend on."""
    seen, todo = set(), [s for s in start if s in deps]
    while todo:
        c = todo.pop()
        if c not in seen:
            seen.add(c)
            todo.extend(deps.get(c, []))
    return seen


def reverse_closure(deps, start):
    """`start` and every crate that depends on one of them."""
    rdeps = {c: set() for c in deps}
    for c, ds in deps.items():
        for d in ds:
            rdeps[d].add(c)
    seen, todo = set(), list(start)
    while todo:
        c = todo.pop()
        if c not in seen:
            seen.add(c)
            todo.extend(rdeps.get(c, ()))
    return seen


def crate_of(path, crates):
    """The crate whose directory holds `path` (the deepest one), or None."""
    best = None
    for name, d in crates.items():
        if d == ".":
            continue  # a root package would own every file; treat the root as "outside any crate"
        if path == d or path.startswith(d + "/"):
            if best is None or len(d) > len(crates[best]):
                best = name
    return best


def is_doc(path):
    return path in DOC_FILES or path.startswith(DOC_DIRS) or (path.endswith(".md") and "/" not in path)


def plan(files, meta):
    """The decision for a list of changed paths (relative to the workspace root) and a `cargo metadata` document."""
    crates, deps = graph(meta)
    if not files:
        # An empty diff is not "nothing changed": the branch may already be merged into the base, or the base is wrong. Run everything.
        return {"mode": "full", "reason": "no changes against the base"}
    touched = set()
    for f in files:
        c = crate_of(f, crates)
        if c:
            touched.add(c)
        elif is_doc(f):
            continue
        elif f.startswith(READ) and not f.startswith(OF_THE_GATE) and READ_BY in crates:
            touched.add(READ_BY)
        else:
            return {"mode": "full", "reason": f"{f} is outside every crate"}
    if not touched:
        return {"mode": "none", "reason": "only documentation changed"}
    affected = reverse_closure(deps, touched)
    wasm_tree = closure(deps, WASM_PACKAGES)
    linux_tree = closure(deps, LINUX_PACKAGES)
    return {
        "mode": "subset",
        "reason": "",
        "touched": sorted(touched),
        "affected": sorted(affected),
        "wasm": int(bool(touched & wasm_tree)),
        "linux": int(bool(touched & linux_tree)),
    }


def run(cmd, cwd):
    r = subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if r.returncode != 0:
        raise Uncertain(f"{' '.join(cmd[:3])} failed: {r.stderr.strip()[:200]}")
    return r.stdout


def changed_files(cwd, base):
    """Paths changed since the merge-base with `base`: committed, staged, unstaged and untracked. A moved file is both its paths."""
    candidates = [base] if base else []
    candidates += [os.environ.get("MOE_GATE_BASE", ""), "develop", "main", "origin/develop", "origin/main"]
    for ref in [c for c in candidates if c]:
        try:
            mb = run(["git", "merge-base", ref, "HEAD"], cwd).strip()
        except Uncertain:
            continue
        files = set(run(["git", "diff", "--name-only", "--no-renames", mb], cwd).splitlines())
        files |= set(run(["git", "ls-files", "--others", "--exclude-standard"], cwd).splitlines())
        return sorted(f for f in files if f)
    raise Uncertain("no base ref found (develop, main)")


def render(d):
    reason = " ".join(str(d.get("reason", "")).split())  # one line, read back with `IFS== read -r key value`
    out = [f"mode={d['mode']}", f"reason={reason}"]
    for k in ("touched", "affected"):
        out.append(f"{k}={' '.join(d.get(k, []))}")
    out.append(f"wasm={d.get('wasm', 1)}")
    out.append(f"linux={d.get('linux', 1)}")
    return "\n".join(out)


def main(argv):
    cwd, base, meta_file = ".", None, None
    it = iter(argv)
    for a in it:
        if a == "--base":
            base = next(it)
        elif a == "--metadata":
            meta_file = next(it)  # tests and offline runs
        elif a == "--cwd":
            cwd = next(it)
        else:
            print(f"unknown argument {a}", file=sys.stderr)
            return 2
    try:
        files = changed_files(cwd, base)
        if meta_file:
            with open(meta_file) as fh:
                text = fh.read()
        else:
            text = run(["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"], cwd)
        try:
            meta = json.loads(text)
        except ValueError as e:
            raise Uncertain(f"cargo metadata is not JSON: {e}")
        d = plan(files, meta)
    except Uncertain as e:
        d = {"mode": "full", "reason": str(e)}
    except (OSError, KeyError, TypeError) as e:  # anything unexpected is also "run everything"
        d = {"mode": "full", "reason": f"affected: {type(e).__name__}: {e}"}
    print(render(d))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
