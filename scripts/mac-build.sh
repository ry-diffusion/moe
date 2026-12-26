#!/bin/bash
# Compiles Moe for this Mac and leaves the binaries in target/mac-build/<profile> (ADR 0150): the task `mac-build`, and bundle.sh.
# Usage: mac-build.sh [release] [snapshot] [rune] [classic]
# rune: the new interface, alone: bundle.sh keeps the current one the app already has beside it. With classic, that one is compiled too.
# On a Mac it is a plain cargo build. On Linux (the task running on the project's machine) it cross-compiles (ADR 0132): the machine needs
# rustup with the aarch64-apple-darwin target and llvm-tools, clang-19, rsync, and a macOS SDK in ~/.local/share/moe-macos-sdk.
# Moe does not ship the SDK; check Apple's terms before you put it there.
set -euo pipefail
cd "$(dirname "$0")/.."
PROFILE=${PROFILE:-debug} SNAPSHOT= RUNE= CLASSIC=
[ "${MOE_BUNDLE_SNAPSHOT:-0}" != 1 ] || SNAPSHOT=snapshot
for arg in "$@"; do
  case $arg in
    release | debug) PROFILE=$arg ;;
    snapshot) SNAPSHOT=snapshot ;;
    rune) RUNE=rune ;;
    classic) CLASSIC=classic ;;
    *) echo "mac-build: unknown argument '$arg' (release, snapshot, rune, classic)" >&2; exit 2 ;;
  esac
done
FLAGS=()
[ "$PROFILE" != release ] || FLAGS+=(--release)
CARGO=(cargo)
BUILT=target/$PROFILE

if [ "$(uname -s)" != Darwin ]; then
  # The binaries run from the checkout they go back to: the snapshot tool reads its icons there, not from this copy.
  [ -z "${MOE_LOCAL_TOP:-}" ] || export MOE_ASSETS_DIR="$MOE_LOCAL_TOP/assets"
  W=$HOME/.cache/moe/mac-cross
  mkdir -p "$W"
  SDK=$(ls -d "$HOME"/.local/share/moe-macos-sdk/*.sdk | head -1)
  LLVM=$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin
  # clang 19 (older ones cannot read the current SDK headers) compiles the C and links, with the lld and llvm-ar that rustup ships.
  # The linker wrapper's name ends in "-clang": rustc reads the flavor from it, and otherwise passes ld's arguments, not clang's.
  # -mlinker-version: clang does not ask lld its version, and passes an old linker's arguments without it.
  printf '#!/bin/sh\nexec clang-19 --target=arm64-apple-macosx11.0 -isysroot "%s" "$@"\n' "$SDK" > "$W/cc.$$"
  printf '#!/bin/sh\nexec clang-19 --target=arm64-apple-macosx11.0 -isysroot "%s" -fuse-ld="%s" -mlinker-version=705 "$@"\n' "$SDK" "$LLVM/gcc-ld/ld64.lld" > "$W/mac-clang.$$"
  chmod +x "$W/cc.$$" "$W/mac-clang.$$"
  # Two slots build at once on one machine (ADR 0148) and share this folder: each file is swapped in whole, never written in place.
  mv -f "$W/cc.$$" "$W/cc"
  mv -f "$W/mac-clang.$$" "$W/mac-clang"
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
    TMP=$P.tmp.$$
    trap 'rm -rf "$TMP"' EXIT
    cp -a "$HOME"/.cargo/registry/src/*/gpui-pre-apple-"$V" "$TMP"
    GATE='^ *#\[cfg(any(target_os = "macos", target_os = "ios"))\]$'
    [ "$(grep -c "$GATE" "$TMP/build.rs")" = 2 ] || { echo "mac-build: gpui-pre-apple $V's build.rs changed; update the patch" >&2; exit 1; }
    sed -i "/$GATE/d" "$TMP/build.rs"
    DEP="^\[target\.'cfg(any(target_os = \"macos\", target_os = \"ios\"))'\.build-dependencies\.cbindgen\]$"
    grep -q "$DEP" "$TMP/Cargo.toml" || { echo "mac-build: gpui-pre-apple $V's Cargo.toml changed; update the patch" >&2; exit 1; }
    sed -i "s/$DEP/[build-dependencies.cbindgen]/" "$TMP/Cargo.toml"
    # The other slot may have made it meanwhile: the same copy, so either one does.
    mv -T "$TMP" "$P" 2>/dev/null || [ -d "$P" ]
  fi
  CARGO=(cargo --config "patch.crates-io.gpui-pre-apple.path='$P'")
  FLAGS+=(--target aarch64-apple-darwin)
  BUILT=target/aarch64-apple-darwin/$PROFILE
fi

OUT=target/mac-build/$PROFILE
rm -rf "$OUT"
mkdir -p "$OUT"
if [ -z "$RUNE" ] || [ -n "$CLASSIC" ]; then
  "${CARGO[@]}" build ${FLAGS[@]+"${FLAGS[@]}"} -p moe
  cp "$BUILT/moe" "$OUT/"
fi
# A separate run: built together, gpui's test-support would reach the app.
if [ -n "$SNAPSHOT" ]; then
  "${CARGO[@]}" build ${FLAGS[@]+"${FLAGS[@]}"} -p moe-snapshot --features snapshot
  cp "$BUILT/moe-snapshot" "$OUT/"
fi
if [ -n "$RUNE" ]; then
  "${CARGO[@]}" build ${FLAGS[@]+"${FLAGS[@]}"} -p moe-rune-app --bin moe-rune
  cp "$BUILT/moe-rune" "$OUT/"
fi
