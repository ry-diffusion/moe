#!/bin/bash
# Builds the bundled plugins (plugins/*) and copies them into assets/plugins,
# where the app (and bundle.sh) pick them up as built-ins.
# A plugin is built only when the content it is built from changed, or its built wasm is not the one that build
# left (card #1096). File dates do not count: a merge or a version bump rewrites them. Delete
# assets/plugins/*.hash to build everything again.
set -eo pipefail
cd "$(dirname "$0")/../plugins"
mkdir -p ../assets/plugins

# Checksum of every file under the given paths, names included. Left out: what installing and building write.
checksum() {
  find -H "$@" \( -name node_modules -o -name dist -o -path sdk/src/wit -o -name .DS_Store \) -prune -o -type f -print0 |
    LC_ALL=C sort -z | xargs -0 shasum -a 256 | shasum -a 256 | cut -d' ' -f1
}

# bun links node_modules as APFS clones of its global cache: near-free per checkout.
install_deps() {
  if [ ! -d node_modules ] || [ "$(cat node_modules/.moe-lock 2>/dev/null)" != "$(checksum package.json bun.lock)" ]; then
    bun install
    checksum package.json bun.lock > node_modules/.moe-lock
  fi
}

for manifest in */plugin.json; do
  p="$(dirname "$manifest")"  # every plugin present, including private untracked ones
  out="../assets/plugins/$p"
  # The plugin itself, the SDK (and its build CLI), the WIT it is typed and componentized against, the locked
  # dependencies and this script.
  inputs=("$p" sdk ../wit package.json bun.lock ../scripts/build-plugins.sh)
  if [ -f "$out.wasm" ] && [ "$(cat "$out.hash" 2>/dev/null)" = "$(checksum "${inputs[@]}") $(checksum "$out.wasm")" ]; then
    echo "$p unchanged"
  else
    rm -f "$out.hash"
    install_deps  # may rewrite bun.lock, so the inputs are read after it and before the build
    built_from=$(checksum "${inputs[@]}")
    (cd "$p" && bunx moe-plugin build)
    cp "$p/dist/plugin.wasm" "$out.wasm"
    echo "$built_from $(checksum "$out.wasm")" > "$out.hash"
  fi
  # Cheap, so always: they match the sources whatever was in assets before.
  cp "$p/plugin.json" "$out.json"
  rm -rf "$out.locales"
  if [ -d "$p/locales" ]; then cp -R "$p/locales" "$out.locales"; fi
done
