#!/bin/sh
# Builds the engine's two programs into engine/dist/. Needs cmake and ninja (and on Linux the libraries CEF links to, with
# their .so.N names: no -dev package), and the official minimal CEF archive of this system, whose address and SHA-256 are in
# crates/moe-engine/src/install.rs, given as the only argument. On a Mac bundle.sh puts engine/dist in Moe.app.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
archive=$1
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) pin=CEF_MACOS_ARM64 ;;
  Linux-x86_64) pin=CEF_LINUX_X86_64 ;;
  *) echo "there is no browser engine for this system yet" >&2; exit 1 ;;
esac
block=$(sed -n "/^pub const $pin: Pin/,/^};/p" "$here/../crates/moe-engine/src/install.rs")
hash() { if command -v sha"$1"sum >/dev/null; then sha"$1"sum "$2"; else shasum -a "$1" "$2"; fi | cut -d' ' -f1; }
pinned=$(printf '%s\n' "$block" | sed -n 's/^ *sha256: "\([0-9a-f]\{64\}\)",$/\1/p')
[ "$(hash 256 "$archive")" = "$pinned" ] || { echo "$archive is not the pinned archive" >&2; exit 1; }
name=$(printf '%s\n' "$block" | sed -n 's/^ *url: ".*\/\(cef_binary_[^"]*\)",$/\1/p' | sed 's/%2B/+/g')

target=${CARGO_TARGET_DIR:-$here/target}
sdk="$target/cef-sdk"
rm -rf "$sdk"
mkdir -p "$sdk"
# Headers, the wrapper's sources and the library; our CMakeLists.txt, so that no script of the archive runs.
if [ "$pin" = CEF_MACOS_ARM64 ]; then
  tar -xjf "$archive" -C "$sdk" --strip-components 1 '*/include/*' '*/libcef_dll/*' '*/Release/*'
  mv "$sdk/Release/Chromium Embedded Framework.framework" "$sdk/"
else
  tar -xjf "$archive" -C "$sdk" --strip-components 1 --wildcards '*/include/*' '*/libcef_dll/*' '*/Release/*' '*/Resources/*'
  mv "$sdk"/Release/* "$sdk"/Resources/* "$sdk/"
fi
cp "$here/cef/CMakeLists.txt" "$sdk/"
printf '{"type":"minimal","name":"%s","sha1":"%s"}' "$name" "$(hash 1 "$archive")" >"$sdk/archive.json"

CEF_PATH="$sdk" "${CARGO:-cargo}" build --release --locked --manifest-path "$here/Cargo.toml" --target-dir "$target"
mkdir -p "$here/dist"
cp "$target/release/moe-engine" "$target/release/moe-engine-helper" "$here/dist/"
