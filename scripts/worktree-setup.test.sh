#!/bin/sh
# Two fake projects build into one shared build-dir; a new worktree of the first must get nothing of the second and still
# reuse the dependency they share (card MOE-1165). Needs cargo, git and python3; builds only the fake projects, offline.
# Run: sh scripts/worktree-setup.test.sh   (moe-host's tests run it too)
set -eu
SCRIPT="$(cd "$(dirname "$0")" && pwd)/worktree-setup.sh"
CARGO="${CARGO:-cargo}"
T="$(mktemp -d "${TMPDIR:-/tmp}/moe-worktree-setup.XXXXXX")"
T="$(cd "$T" && pwd -P)"
trap 'rm -rf "$T"' EXIT
unset CARGO_TARGET_DIR CARGO_BUILD_BUILD_DIR CARGO_BUILD_TARGET RUSTC_WRAPPER MOE_WARM_FILTER 2>/dev/null || true
export CARGO_INCREMENTAL=0
fail=0
check() { # check <description> <command...>
    what="$1"; shift
    "$@" || { echo "FAIL: $what" >&2; fail=1; }
}
absent() { [ -z "$(find "$1" -name "$2" -print 2>/dev/null)" ]; }
present() { ! absent "$1" "$2"; }

crate() { # crate <dir> <name> [dependency lines]
    mkdir -p "$1/src"
    printf '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\n%b\n' "$2" "${3:-}" > "$1/Cargo.toml"
    echo 'pub fn f() {}' > "$1/src/lib.rs"
}
# Git dependencies from local folders: not path dependencies, so their units are reused across checkouts, with no registry.
gitdep() {
    crate "$T/$1" "$1"
    git -C "$T/$1" init -q
    git -C "$T/$1" add .
    git -C "$T/$1" -c user.name=t -c user.email=t@example.com -c commit.gpgsign=false commit -qm x
}
gitdep shared-dep
gitdep other-dep
dep() { printf '%s = { git = "file://%s/%s" }\\n' "$1" "$T" "$1"; }

# Every build runs from inside its project: cargo reads the config files above the current folder, and a different
# rustflags there would compile the shared dependency again.
build() { # build <dir under $T> <args...>, into the shared build-dir unless BUILD_DIR says otherwise
    dir="$1"; shift
    (cd "$T/$dir" && CARGO_HOME="$T/home" CARGO_BUILD_BUILD_DIR="${BUILD_DIR:-$T/shared}" "$CARGO" build "$@")
}

crate "$T/mine" mine "$(dep shared-dep)"
crate "$T/theirs" theirs "$(dep shared-dep)$(dep other-dep)"
for p in mine theirs; do
    printf '[workspace]\n' >> "$T/$p/Cargo.toml"
    mkdir -p "$T/$p/examples"
    echo 'fn main() {}' > "$T/$p/examples/${p}_example.rs"
    build "$p" -q --all-targets
done
build theirs -q --release
mkdir -p "$T/shared/tmp/theirs-scratch" "$T/shared/debug/incremental/theirs-abc"

worktree() { # worktree <name> [VAR=value...]: a fresh checkout of "mine", warmed by the script
    wt="$T/$1"; shift
    mkdir -p "$wt"
    cp -R "$T/mine/Cargo.toml" "$T/mine/Cargo.lock" "$T/mine/src" "$T/mine/examples" "$wt/"
    [ -z "${NO_LOCK:-}" ] || rm "$wt/Cargo.lock"
    (cd "$wt" && env MOE_PROJECT="$T/mine" MOE_WARM_TARGET="$T/shared" "$@" sh "$SCRIPT")
}

# Off by default: today's clone, other projects' units included.
worktree plain
check "default: keeps the other project's dependency" present "$T/plain/target/debug" 'other_dep*'
check "default: keeps release" test -d "$T/plain/target/release"
check "default: drops incremental" absent "$T/plain/target" incremental

worktree filtered MOE_WARM_FILTER=1
F="$T/filtered/target"
for pattern in 'theirs*' 'other-dep*' 'other_dep*' incremental examples release tmp; do
    check "filtered: no $pattern" absent "$F" "$pattern"
done
check "filtered: keeps the shared dependency" present "$F" 'shared?dep*'
out="$(BUILD_DIR="$F" build filtered --offline --message-format=json 2>/dev/null)"
check "filtered: the shared dependency is not compiled again" \
    sh -c 'printf "%s\n" "$1" | grep compiler-artifact | grep "/shared-dep" | grep -q "\"fresh\":true"' sh "$out"

NO_LOCK=1 worktree nolock MOE_WARM_FILTER=1
check "no Cargo.lock: full clone" present "$T/nolock/target/debug" 'other_dep*'

[ "$fail" = 0 ] && echo "worktree-setup.test.sh: ok"
exit "$fail"
