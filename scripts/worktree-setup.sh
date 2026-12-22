#!/bin/sh
# Warm a new Cargo worker worktree with an APFS copy-on-write clone of the
# main checkout's target/, then drop `.fingerprint` entries of path packages
# so Cargo rebuilds workspace/path crates from this worktree's sources while
# reusing every compiled dependency (ADR 0008, ADR 0013).
set -eu

# cargo-nextest runs the gate's tests (card #736, docs/testing.md). Install the prebuilt binary when it is missing; never fatal: the gate
# falls back to `cargo test` without it.
if ! cargo nextest --version >/dev/null 2>&1; then
    case "$(uname -s)-$(uname -m)" in
        Darwin-*) NEXTEST_URL=https://get.nexte.st/latest/mac ;;
        Linux-x86_64) NEXTEST_URL=https://get.nexte.st/latest/linux ;;
        Linux-aarch64) NEXTEST_URL=https://get.nexte.st/latest/linux-arm ;;
        *) NEXTEST_URL="" ;;
    esac
    if [ -n "$NEXTEST_URL" ] && command -v curl >/dev/null 2>&1 && command -v tar >/dev/null 2>&1; then
        mkdir -p "${CARGO_HOME:-$HOME/.cargo}/bin" && curl -LsSf --max-time 120 "$NEXTEST_URL" | tar zxf - -C "${CARGO_HOME:-$HOME/.cargo}/bin" 2>/dev/null \
            || echo "worktree-setup: could not install cargo-nextest (cargo install cargo-nextest --locked); gates use cargo test" >&2
    fi
fi

# macOS clones with APFS (`cp -c`); Linux clones with a reflink where the filesystem has one (btrfs, xfs) and falls back to a plain copy
# elsewhere (`--reflink=auto`, ADR 0049 section 6 / card #490).
case "$(uname -s)" in
    Darwin) CP=/bin/cp; CP_ARGS="-cRp" ;;
    Linux) CP=$(command -v cp) || exit 0; CP_ARGS="-a --reflink=auto" ;;
    *) exit 0 ;;
esac
[ -x "$CP" ] || exit 0
[ -n "${MOE_PROJECT:-}" ] || exit 0
[ -f "Cargo.toml" ] || exit 0
# The target Moe names is the integrate's (card #978): the checkout's own target/ is only as fresh as the last build someone made there.
WARM="${MOE_WARM_TARGET:-$MOE_PROJECT/target}"
[ -d "$WARM" ] || exit 0
[ ! -e "target" ] || exit 0

# Collect workspace + path-dependency package names offline; if metadata fails,
# skip cloning so Cargo never reuses another checkout's path crate.
NAMES="$(python3 - "$PWD" <<'PY'
import json, os, subprocess, sys

roots, todo, names = [], [os.path.realpath(sys.argv[1])], set()
while todo:
    d = todo.pop()
    if any(d == r or d.startswith(r + os.sep) for r in roots):
        continue
    r = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"],
        cwd=d,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    if r.returncode != 0:
        sys.exit(1)
    v = json.loads(r.stdout)
    roots.append(os.path.realpath(v["workspace_root"]))
    for p in v.get("packages", []):
        if p.get("name"):
            names.add(p["name"])
        for dep in p.get("dependencies", []):
            if dep.get("path"):
                todo.append(os.path.realpath(dep["path"]))
print("\n".join(sorted(names)))
PY
)" || exit 0

[ -n "$NAMES" ] || exit 0

# macOS: one clonefile(2) call is an atomic snapshot, so an integrate building there can't make the copy fail halfway or mix two moments.
snapshot() {
    [ "$(uname -s)" = Darwin ] || return 1
    python3 -c 'import ctypes, os, sys
c = ctypes.CDLL(None).clonefile
sys.exit(c(os.fsencode(sys.argv[1]), os.fsencode(sys.argv[2]), 0) != 0)' "$1" "$2"
}

# shellcheck disable=SC2086 # CP_ARGS is a fixed list of flags
if ! snapshot "$WARM" "./target" && ! "$CP" $CP_ARGS "$WARM" "./target"; then
    rm -rf "./target"
    exit 0
fi

# Drop <pkg>-<16hex> in target/<profile>/.fingerprint and target/<triple>/<profile>/.fingerprint.
python3 - "$PWD/target" "$NAMES" <<'PY'
import os, shutil, sys

target, names = sys.argv[1], set(sys.argv[2].splitlines())

def is_unit(entry):
    if "-" not in entry:
        return False
    name, h = entry.rsplit("-", 1)
    return len(h) == 16 and all(c in "0123456789abcdefABCDEF" for c in h) and name in names

fp_dirs = []
for e in os.scandir(target):
    if not e.is_dir(follow_symlinks=False):
        continue
    p1 = os.path.join(e.path, ".fingerprint")
    if os.path.isdir(p1):
        fp_dirs.append(p1)
    for sub in os.scandir(e.path):
        if sub.is_dir(follow_symlinks=False):
            p2 = os.path.join(sub.path, ".fingerprint")
            if os.path.isdir(p2):
                fp_dirs.append(p2)

# Newer Cargo has no .fingerprint/: it keeps target/<profile>/build/<pkg>/<hash>/fingerprint.
for root, dirs, _ in os.walk(target):
    if os.path.basename(root) == "build":
        for d in dirs:
            if d in names:
                shutil.rmtree(os.path.join(root, d), ignore_errors=True)
        dirs.clear()

for fp in fp_dirs:
    for entry in os.scandir(fp):
        if is_unit(entry.name):
            shutil.rmtree(entry.path, ignore_errors=True)

# Drop cloned incremental caches: disposable worktrees build with CARGO_INCREMENTAL=0
# and otherwise rewrite GBs of incremental artifacts.
for e in os.scandir(target):
    if not e.is_dir(follow_symlinks=False):
        continue
    inc1 = os.path.join(e.path, "incremental")
    if os.path.isdir(inc1):
        shutil.rmtree(inc1, ignore_errors=True)
    for sub in os.scandir(e.path):
        if sub.is_dir(follow_symlinks=False):
            inc2 = os.path.join(sub.path, "incremental")
            if os.path.isdir(inc2):
                shutil.rmtree(inc2, ignore_errors=True)
PY
