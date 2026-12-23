#!/bin/bash
# Compiles Moe for this Mac on a Linux machine and brings the binaries back to target/remote/<profile> (ADR 0132).
# Usage: remote-mac-build.sh <host name> <debug|release> [snapshot]   (bundle.sh calls it when MOE_BUILD_HOST is set)
# The name is one of the user's task-hosts.toml (ADR 0124): the address is never in the repository.
# The host needs rustup with the aarch64-apple-darwin target and llvm-tools, clang-19, and a macOS SDK in
# ~/.local/share/moe-macos-sdk.
# Moe does not ship the SDK; check Apple's terms before you put it there.
set -euo pipefail
cd "$(dirname "$0")/.."
NAME=${1:?host name}
PROFILE=${2:?debug or release}
SNAPSHOT=${3:-}
HOSTS="$HOME/Library/Application Support/Moe/task-hosts.toml"
HOST=$(sed -n "s/^[[:space:]]*$NAME[[:space:]]*=[[:space:]]*[\"']\([^\"']*\)[\"'].*/\1/p" "$HOSTS")
[ -n "$HOST" ] || { echo "remote-mac-build: '$NAME' is not in task-hosts.toml" >&2; exit 1; }
SSH=(ssh -o BatchMode=yes -o ServerAliveInterval=30)
DIR=.cache/moe/mac-cross
ID="$(date +%s)-$$"

# The working tree (tracked and untracked, not ignored) as a commit with no parent, through a temporary index.
INDEX=$(mktemp)
trap 'rm -f "$INDEX"' EXIT
cp "$(git rev-parse --git-path index)" "$INDEX"
GIT_INDEX_FILE="$INDEX" git add -A
COMMIT=$(git commit-tree -m "remote-mac-build" "$(GIT_INDEX_FILE="$INDEX" git write-tree)")
# Where the time goes, one line per phase.
T=$SECONDS
took() { echo "remote-mac-build: $1 in $((SECONDS - T))s"; T=$SECONDS; }
"${SSH[@]}" "$HOST" "mkdir -p $DIR/out && git init -q $DIR/src"
GIT_SSH_COMMAND="${SSH[*]}" git push -q --no-verify --force "$HOST:$DIR/src" "$COMMIT:refs/moe/$ID"

took "sources sent"

# One build at a time in the host's directory (flock), so checkouts share a warm target without mixing sources.
"${SSH[@]}" "$HOST" "bash -ls -- $ID $PROFILE '$SNAPSHOT' $(git rev-parse --short=9 HEAD) '${CARGO_INCREMENTAL:-}' '${CARGO_PROFILE_DEV_DEBUG:-}' $(printf %q "$PWD/assets")" <<'REMOTE'
set -euo pipefail
ID=$1 PROFILE=$2 SNAPSHOT=$3
export MOE_GIT=$4
# Where the binaries will run from: the snapshot tool reads its icons there, not from this copy.
export MOE_ASSETS_DIR=$7
[ -z "$5" ] || export CARGO_INCREMENTAL=$5
[ -z "$6" ] || export CARGO_PROFILE_DEV_DEBUG=$6
W=$HOME/.cache/moe/mac-cross
exec 9>"$W/lock"
flock -n 9 || { echo "remote-mac-build: waiting for another build on the host" >&2; flock 9; }
cd "$W/src"
git checkout -qf --detach "refs/moe/$ID"
git clean -qfd
git update-ref -d "refs/moe/$ID"

SDK=$(ls -d "$HOME"/.local/share/moe-macos-sdk/*.sdk | head -1)
LLVM=$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin
# clang 19 (older ones cannot read the current SDK headers) compiles the C and links, with the lld and llvm-ar that rustup ships.
# The linker wrapper's name ends in "-clang": rustc reads the flavor from it, and otherwise passes ld's arguments, not clang's.
# -mlinker-version: clang does not ask lld its version, and passes an old linker's arguments without it.
printf '#!/bin/sh\nexec clang-19 --target=arm64-apple-macosx11.0 -isysroot "%s" "$@"\n' "$SDK" > "$W/cc"
printf '#!/bin/sh\nexec clang-19 --target=arm64-apple-macosx11.0 -isysroot "%s" -fuse-ld="%s" -mlinker-version=705 "$@"\n' "$SDK" "$LLVM/gcc-ld/ld64.lld" > "$W/mac-clang"
chmod +x "$W/cc" "$W/mac-clang"
export SDKROOT=$SDK
export CC_aarch64_apple_darwin=$W/cc AR_aarch64_apple_darwin=$LLVM/llvm-ar
export CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=$W/mac-clang

# gpui-pre-apple's build script, and its cbindgen build dependency, are gated on the machine that compiles, not on the
# target, so on Linux it writes no shaders. A patched copy drops both gates; a gpui bump that changes them stops here.
cargo fetch -q --target aarch64-apple-darwin
V=$(sed -n '/^name = "gpui-pre-apple"$/{n;s/^version = "\(.*\)"/\1/p;}' Cargo.lock)
P=$W/patch/gpui-pre-apple-$V
if [ ! -d "$P" ]; then
  mkdir -p "$W/patch"
  rm -rf "$P.tmp"
  cp -a "$HOME"/.cargo/registry/src/*/gpui-pre-apple-"$V" "$P.tmp"
  GATE='^ *#\[cfg(any(target_os = "macos", target_os = "ios"))\]$'
  [ "$(grep -c "$GATE" "$P.tmp/build.rs")" = 2 ] || { echo "remote-mac-build: gpui-pre-apple $V's build.rs changed; update the patch" >&2; exit 1; }
  sed -i "/$GATE/d" "$P.tmp/build.rs"
  DEP="^\[target\.'cfg(any(target_os = \"macos\", target_os = \"ios\"))'\.build-dependencies\.cbindgen\]$"
  grep -q "$DEP" "$P.tmp/Cargo.toml" || { echo "remote-mac-build: gpui-pre-apple $V's Cargo.toml changed; update the patch" >&2; exit 1; }
  sed -i "s/$DEP/[build-dependencies.cbindgen]/" "$P.tmp/Cargo.toml"
  mv "$P.tmp" "$P"
fi
CARGO=(cargo --config "patch.crates-io.gpui-pre-apple.path='$P'")

FLAGS=(--target aarch64-apple-darwin)
[ "$PROFILE" != release ] || FLAGS+=(--release)
OUT=target/aarch64-apple-darwin/$PROFILE
"${CARGO[@]}" build "${FLAGS[@]}" -p moe
mkdir -p "$W/out/$ID"
cp "$OUT/moe" "$W/out/$ID/"
# A separate run: built together, gpui's test-support would reach the app.
if [ -n "$SNAPSHOT" ]; then
  "${CARGO[@]}" build "${FLAGS[@]}" -p moe-snapshot --features snapshot
  cp "$OUT/moe-snapshot" "$W/out/$ID/"
fi
REMOTE
took "compiled"

mkdir -p "target/remote/$PROFILE"
rsync -z -e "${SSH[*]}" "$HOST:$DIR/out/$ID/*" "target/remote/$PROFILE/"
"${SSH[@]}" "$HOST" "rm -rf $DIR/out/$ID"
took "binaries fetched"
