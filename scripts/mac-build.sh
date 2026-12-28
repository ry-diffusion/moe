#!/bin/bash
# Compiles Moe for this Mac and leaves the binaries in target/mac-build/<profile> (ADR 0150): the task `mac-build`, and bundle.sh.
# Usage: mac-build.sh [release]
# On a Mac it is a plain cargo build. On Linux (the task running on the project's machine) it cross-compiles (ADR 0132): the machine needs
# rustup with the aarch64-apple-darwin target and llvm-tools, clang-19, rsync, and a macOS SDK in ~/.local/share/moe-macos-sdk.
# Moe does not ship the SDK; check Apple's terms before you put it there.
set -euo pipefail
cd "$(dirname "$0")/.."
PROFILE=${PROFILE:-debug}
for arg in "$@"; do
  case $arg in
    release | debug) PROFILE=$arg ;;
    # The word of when there were two interfaces.
    rune) ;;
    *) echo "mac-build: unknown argument '$arg' (release)" >&2; exit 2 ;;
  esac
done
FLAGS=()
[ "$PROFILE" != release ] || FLAGS+=(--release)
CARGO=(cargo)
BUILT=target/$PROFILE

if [ "$(uname -s)" != Darwin ]; then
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
  # Moe's own crates too, a little: without it a third of what the app took of the processor was in them (MOE-1253). Only this target has
  # them so, and nothing else builds in it.
  export CARGO_PROFILE_DEV_OPT_LEVEL=1

  FLAGS+=(--target aarch64-apple-darwin)
  BUILT=target/aarch64-apple-darwin/$PROFILE
fi

OUT=target/mac-build/$PROFILE
rm -rf "$OUT"
mkdir -p "$OUT"
"${CARGO[@]}" build ${FLAGS[@]+"${FLAGS[@]}"} -p moe-rune-app --bin moe-rune
cp "$BUILT/moe-rune" "$OUT/"
