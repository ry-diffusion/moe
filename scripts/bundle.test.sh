#!/usr/bin/env bash
# Tests that a bundle.sh that fails at any step leaves the previous dist/Moe.app as it was (card #1164; run by moe-host's tests).
# A throwaway checkout with fake tools: nothing is compiled, signed or registered. FAIL names the step that fails.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
die() { echo "bundle.test: $*" >&2; cat "$tmp/out" >&2 || true; exit 1; }

mkdir -p bin scripts assets/icons/phosphor assets/plugins
cp "$root/bundle.sh" .
echo 2026.1.2.0 >VERSION
echo license >assets/icons/phosphor/LICENSE
echo wasm >assets/plugins/a.wasm; echo '{}' >assets/plugins/a.json
tool() { cat >"$1"; chmod +x "$1"; }
# The "compiled" app is a script that answers warm-plugins.
tool new-moe <<<$'#!/bin/sh\nexit 0'
tool bin/cargo <<'S'
#!/bin/sh
[ "$FAIL" != compile ] || exit 1
echo local >>built; mkdir -p target/debug; cp new-moe target/debug/moe-rune
S
cp "$root/scripts/mac-build.sh" scripts/
tool bin/uname <<<$'#!/bin/sh\necho Darwin'
tool scripts/build-plugins.sh <<'S'
#!/bin/sh
[ "$FAIL" != plugins ]
S
# A copy that runs out of disk half way: part of the binary is there.
tool bin/cp <<'S'
#!/bin/sh
for to; do :; done
case "$FAIL $to" in "copy "*/MacOS/Moe) echo cut >"$to"; exit 1;; esac
exec /bin/cp "$@"
S
# actool: --compile <folder>.
tool bin/xcrun <<'S'
#!/bin/sh
[ "$FAIL" != actool ] || exit 1
[ "$FAIL" = actool-silent ] || echo icons >"$3/Assets.car"
S
tool bin/security <<<$'#!/bin/sh\nexit 0'
tool bin/codesign <<'S'
#!/bin/sh
echo "$*" >>signed
case "$FAIL $1" in "sign --force"|"verify --verify") exit 1;; esac
S
# Fails only the rename that puts the new app in place.
tool bin/mv <<'S'
#!/bin/sh
case "$FAIL $1" in "swap "*.new) exit 1;; esac
exec /bin/mv "$@"
S

run() { # <failing step or none> <1 when the task mac-build already made the binaries, else empty> [arguments]
  local fail=$1 made=$2; shift 2
  FAIL=$fail MOE_PREBUILT=$made PROFILE=debug MOE_BUNDLE_SNAPSHOT=0 MOE_LSREGISTER=true PATH="$tmp/bin:$PATH" bash ./bundle.sh "$@" >out 2>&1
}
previous() { rm -rf dist; mkdir -p dist/Moe.app/Contents/MacOS dist/Moe.app/Contents/Resources; echo old >dist/Moe.app/Contents/MacOS/Moe; echo old >dist/Moe.app/Contents/Resources/r; }
only_the_app() { [ "$(ls -A dist)" = Moe.app ] || die "$1: left in dist: $(ls -A dist)"; [ ! -e target/.bundle.lock ] || die "$1: the lock stayed"; }

for prebuilt in "" 1; do
  for step in compile plugins copy actool actool-silent sign verify swap; do
    # Already compiled, there is no compile step to fail.
    [ "$prebuilt$step" != 1compile ] || continue
    previous; rm -rf before; cp -Rp dist/Moe.app before
    if run "$step" "$prebuilt"; then die "$step (prebuilt '$prebuilt') did not fail"; fi
    diff -r before dist/Moe.app >&2 || die "$step (prebuilt '$prebuilt') changed the previous app"
    only_the_app "$step (prebuilt '$prebuilt')"
  done
  previous; rm -rf built target/mac-build
  if [ -n "$prebuilt" ]; then mkdir -p target/mac-build/debug; cp new-moe target/mac-build/debug/moe-rune; fi
  run none "$prebuilt" || die "a good run (prebuilt '$prebuilt') failed"
  cmp -s new-moe dist/Moe.app/Contents/MacOS/Moe || die "the new binary is not in place"
  [ "$(ls dist/Moe.app/Contents/MacOS)" = Moe ] || die "another program is in the app"
  [ -s dist/Moe.app/Contents/Resources/rune-owner ] || die "the app is not told that it is Moe"
  [ ! -e dist/Moe.app/Contents/Resources/r ] || die "a file of the previous app stayed"
  for f in Info.plist Resources/Assets.car Resources/plugins/a.wasm; do [ -s "dist/Moe.app/Contents/$f" ] || die "no $f"; done
  only_the_app "good run"
  if [ -n "$prebuilt" ]; then [ ! -e built ] || die "compiled again"; else [ "$(cat built)" = local ] || die "not compiled here"; fi
done

# The word of when there were two interfaces changes nothing, and one it does not know is refused before anything is touched.
run none "" rune || die "the word rune is not taken"
cmp -s new-moe dist/Moe.app/Contents/MacOS/Moe || die "the word rune changed the app"
if run none "" classic; then die "an unknown word is taken"; fi
only_the_app "an unknown word"

# A run killed between the two renames: the next one puts the previous app back before anything else.
previous; mv dist/Moe.app dist/.Moe.app.old; mkdir dist/.Moe.app.new
if run compile ""; then die "compile did not fail"; fi
[ "$(cat dist/Moe.app/Contents/MacOS/Moe)" = old ] || die "the previous app was not put back"
only_the_app "after a killed run"

# The first build of a checkout: there is no previous app.
rm -rf dist; run none "" || die "a first build failed"
only_the_app "first build"
echo "bundle.test: ok"
