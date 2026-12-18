#!/usr/bin/env bash
# Builds moe-web-app for the browser (ADR 0099, card #722) and measures the bundle.
#
#   scripts/build-web-app.sh            -> target/web-app/{index.html,moe_web_app.js,moe_web_app_bg.wasm,icons/} and target/web-app/sizes.md
#
# Steps: cargo build (profile web-release, wasm32-unknown-unknown) -> wasm-bindgen --target web -> optional wasm-opt -Oz ->
# brotli -q 11. Sizes are measured raw, with wasm-opt, with brotli and with both. A missing wasm-opt or brotli is said in the table,
# never silently skipped. Needs: rustup target wasm32-unknown-unknown, wasm-bindgen-cli matching the wasm-bindgen in Cargo.lock.
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/web-app
rm -rf "$out"
mkdir -p "$out"

CARGO_INCREMENTAL=0 cargo build --profile web-release --target wasm32-unknown-unknown -p moe-web-app
wasm=target/wasm32-unknown-unknown/web-release/moe_web_app.wasm

want=$(awk '/^name = "wasm-bindgen"$/ {getline; gsub(/[version = "]/, ""); print; exit}' Cargo.lock)
have=$(wasm-bindgen --version | awk '{print $2}')
if [ "$want" != "$have" ]; then
  echo "wasm-bindgen-cli is $have but Cargo.lock has wasm-bindgen $want: cargo install wasm-bindgen-cli --version $want" >&2
  exit 1
fi
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-dir "$out" "$wasm"
cp crates/moe-web-app/web/index.html "$out/"
mkdir -p "$out/icons" && cp -R assets/icons/. "$out/icons/"

raw="$out/moe_web_app_bg.wasm"
size() { stat -f %z "$1" 2>/dev/null || stat -c %s "$1"; }
row() { printf '| %s | %s |\n' "$1" "$2"; }

{
  echo "| artifact | bytes |"
  echo "|---|---|"
  row "wasm (wasm-bindgen output)" "$(size "$raw")"
  row "js glue" "$(size "$out/moe_web_app.js")"
  if command -v brotli >/dev/null; then
    brotli -q 11 -f -o "$out/raw.wasm.br" "$raw"
    row "wasm, brotli -q 11" "$(size "$out/raw.wasm.br")"
  else
    row "wasm, brotli -q 11" "not measured: brotli not installed"
  fi
  if command -v wasm-opt >/dev/null; then
    wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-reference-types -o "$out/opt.wasm" "$raw"
    row "wasm, wasm-opt -Oz" "$(size "$out/opt.wasm")"
    if command -v brotli >/dev/null; then
      brotli -q 11 -f -o "$out/opt.wasm.br" "$out/opt.wasm"
      row "wasm, wasm-opt -Oz + brotli -q 11" "$(size "$out/opt.wasm.br")"
    fi
    cp "$out/opt.wasm" "$raw"
  else
    row "wasm, wasm-opt -Oz" "not measured: wasm-opt (binaryen) not installed"
  fi
  fonts=$(cat assets/fonts/AtkinsonHyperlegibleNext-{Regular,Medium,SemiBold,Bold}.ttf | wc -c | tr -d ' ')
  row "fonts embedded in the wasm (4 x ttf, part of the rows above)" "$fonts"
  row "icons directory (served next to the wasm, not embedded)" "$(du -sk "$out/icons" | awk '{print $1*1024}')"
} | tee "$out/sizes.md"
