#!/usr/bin/env bash
# Builds moe-rune-web, the interface in a browser (ADR 0185), and packs the bundle the daemon serves (ADR 0100, card #723).
#
#   scripts/build-web-app.sh   -> target/web-app/bundle/   (what `moe-daemon run --listen --web-bundle <dir>` serves)
#                                 target/web-app/sizes.md  (the measurement)
#
# Steps: cargo build (profile web-release, wasm32-unknown-unknown) -> wasm-bindgen --target web -> measure (raw, brotli, wasm-opt, both)
# -> pack: content-hashed names under assets/, a brotli sibling for each compressible file, the icons, and manifest.json with the SHA-256 of
# every file (the daemon checks them at start). wasm-opt -Oz does NOT go into the bundle unless WEB_WASM_OPT=1: measured on 2026-12-18 it
# makes the brotli'd file larger (5.02 MB against 4.81 MB, docs/notes/web-app-size-722.md and -723.md).
# Needs: rustup target wasm32-unknown-unknown, wasm-bindgen-cli matching the wasm-bindgen in Cargo.lock, brotli (the pack refuses to run
# without it: the daemon would serve the bundle uncompressed). wasm-opt is optional (measurement only).
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/web-app
rm -rf "$out"
mkdir -p "$out/bindgen" "$out/bundle/assets"

# WEB_PROFILE=dev is quick to build and slow to run: for looking, not for serving.
profile=${WEB_PROFILE:-web-release}
CARGO_INCREMENTAL=0 cargo build --profile "$profile" --target wasm32-unknown-unknown -p moe-rune-web
wasm=target/wasm32-unknown-unknown/$([ "$profile" = dev ] && echo debug || echo "$profile")/moe_rune_web.wasm

want=$(awk '/^name = "wasm-bindgen"$/ {getline; gsub(/[version = "]/, ""); print; exit}' Cargo.lock)
have=$(wasm-bindgen --version | awk '{print $2}')
if [ "$want" != "$have" ]; then
  echo "wasm-bindgen-cli is $have but Cargo.lock has wasm-bindgen $want: cargo install wasm-bindgen-cli --version $want" >&2
  exit 1
fi
# Rune draws the diagrams of a page in a module of its own, which it builds as its scripts/web-build.sh does. The revision is the one of Cargo.toml.
rev=$(sed -n 's/^rune = .*rev = "\(.\{7\}\).*/\1/p' Cargo.toml)
rune=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/rune-*/"$rev" | head -1)
RUSTFLAGS="-C link-arg=--max-memory=67108864" CARGO_INCREMENTAL=0 cargo build --locked --release --target wasm32-unknown-unknown \
  --manifest-path "$rune/tools/mermaid-wasm/Cargo.toml" --target-dir target/mermaid-wasm
diagrams=target/mermaid-wasm/wasm32-unknown-unknown/release/mermaid_wasm.wasm

wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-dir "$out/bindgen" "$wasm"

raw="$out/bindgen/moe_rune_web_bg.wasm"
size() { stat -c %s "$1" 2>/dev/null || stat -f %z "$1"; }
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1" | awk '{print $1}'; else shasum -a 256 "$1" | awk '{print $1}'; fi; }
row() { printf '| %s | %s |\n' "$1" "$2"; }

shipped="$raw"
{
  echo "| artifact | bytes |"
  echo "|---|---|"
  row "wasm (wasm-bindgen output)" "$(size "$raw")"
  row "js glue" "$(size "$out/bindgen/moe_rune_web.js")"
  if command -v brotli >/dev/null; then
    brotli -q "${WEB_BROTLI:-11}" -f -o "$out/raw.wasm.br" "$raw"
    row "wasm, brotli -q "${WEB_BROTLI:-11}"" "$(size "$out/raw.wasm.br")"
  else
    row "wasm, brotli -q "${WEB_BROTLI:-11}"" "not measured: brotli not installed"
  fi
  # It takes minutes, so it runs only for the bundle that ships what comes out of it.
  if [ "${WEB_WASM_OPT:-0}" != 1 ]; then
    row "wasm, wasm-opt -Oz" "not asked (WEB_WASM_OPT=1)"
  elif command -v wasm-opt >/dev/null; then
    wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-reference-types -o "$out/opt.wasm" "$raw"
    row "wasm, wasm-opt -Oz" "$(size "$out/opt.wasm")"
    if command -v brotli >/dev/null; then
      brotli -q "${WEB_BROTLI:-11}" -f -o "$out/opt.wasm.br" "$out/opt.wasm"
      row "wasm, wasm-opt -Oz + brotli -q "${WEB_BROTLI:-11}"" "$(size "$out/opt.wasm.br")"
    fi
    shipped="$out/opt.wasm"; row "shipped" "the wasm-opt output"
  else
    row "wasm, wasm-opt -Oz" "not measured: wasm-opt (binaryen) not installed"
  fi
} | tee "$out/sizes.md"

command -v brotli >/dev/null || { echo "brotli is required to pack the bundle" >&2; exit 1; }

# ---- pack ----
b="$out/bundle"
# add <source> <name-stem> <ext>: copies to assets/<stem>-<first 16 hex of its sha256>.<ext> and prints that file name.
add() {
  local h; h=$(sha "$1" | cut -c1-16)
  local name="$2-$h.$3"
  cp "$1" "$b/assets/$name"
  echo "$name"
}
wasm_name=$(add "$shipped" moe_rune_web_bg wasm)
glue_name=$(add "$out/bindgen/moe_rune_web.js" moe_rune_web js)
mermaid_name=$(add "$diagrams" mermaid wasm)
# What colours the code, which Rune ships built.
colours_name=$(add "$rune/crates/rune-highlights/vendor/highlights.wasm" highlights wasm)
sed -e "s|__GLUE__|$glue_name|" -e "s|__WASM__|$wasm_name|" -e "s|__MERMAID__|$mermaid_name|" -e "s|__COLOURS__|$colours_name|" crates/moe-rune-web/web/boot.js > "$out/boot.js"
boot_name=$(add "$out/boot.js" boot js)
css_name=$(add crates/moe-rune-web/web/app.css app css)
icon_name=$(add crates/moe-rune-web/web/icon.png icon png)
sed -e "s|__ICON__|$icon_name|" crates/moe-rune-web/web/app.json > "$out/app.json"
app_name=$(add "$out/app.json" app json)
sed -e "s|__BOOT__|$boot_name|" -e "s|__CSS__|$css_name|" -e "s|__APP__|$app_name|" -e "s|__ICON__|$icon_name|g" crates/moe-rune-web/web/index.html > "$b/index.html"
# What Rune's own glue imports, by a path beside it: each folder already has a hash of its content in its name.
[ ! -d "$out/bindgen/snippets" ] || cp -R "$out/bindgen/snippets" "$b/assets/snippets"

# At the root, or it would only see the pages under /assets/.
cp crates/moe-rune-web/web/sw.js "$b/sw.js"

# Compress what counts, then the manifest.
for f in "$b/index.html" "$b/assets/$wasm_name" "$b/assets/$glue_name" "$b/assets/$boot_name" "$b/assets/$css_name" "$b/assets/$mermaid_name" "$b/assets/$colours_name"; do
  # The largest takes a minute, and it was compressed above to be measured.
  if [ "$f" = "$b/assets/$wasm_name" ] && [ "$shipped" = "$raw" ]; then cp "$out/raw.wasm.br" "$f.br"; else brotli -q "${WEB_BROTLI:-11}" -f -o "$f.br" "$f"; fi
done
{
  printf '{"files":['
  first=1
  while IFS= read -r f; do
    rel=${f#"$b/"}
    [ "$first" = 1 ] || printf ','
    first=0
    if [ -f "$f.br" ]; then
      printf '{"path":"%s","sha256":"%s","br_sha256":"%s"}' "$rel" "$(sha "$f")" "$(sha "$f.br")"
    else
      printf '{"path":"%s","sha256":"%s"}' "$rel" "$(sha "$f")"
    fi
  done < <(find "$b" -type f ! -name '*.br' ! -name manifest.json | LC_ALL=C sort)
  printf ']}\n'
} > "$b/manifest.json"
echo "bundle: $b ($(find "$b" -type f ! -name '*.br' ! -name manifest.json | wc -l | tr -d ' ') files); serve with: moe-daemon run --listen --web-bundle $b"
