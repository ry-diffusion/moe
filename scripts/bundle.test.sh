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
tool new-rune <<<$'#!/bin/sh\n# rune\nexit 0'
tool bin/cargo <<'S'
#!/bin/sh
[ "$FAIL" != compile ] || exit 1
echo local >>built; mkdir -p target/debug; cp new-moe target/debug/moe; cp new-rune target/debug/moe-rune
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
  if [ -n "$prebuilt" ]; then mkdir -p target/mac-build/debug; cp new-moe target/mac-build/debug/moe; fi
  run none "$prebuilt" || die "a good run (prebuilt '$prebuilt') failed"
  cmp -s new-moe dist/Moe.app/Contents/MacOS/Moe || die "the new binary is not in place"
  [ ! -e dist/Moe.app/Contents/MacOS/Moe-classic ] && [ ! -e dist/Moe.app/Contents/Resources/rune-owner ] || die "the default is not the current app alone"
  [ ! -e dist/Moe.app/Contents/Resources/r ] || die "a file of the previous app stayed"
  for f in Info.plist Resources/Assets.car Resources/plugins/a.wasm; do [ -s "dist/Moe.app/Contents/$f" ] || die "no $f"; done
  only_the_app "good run"
  if [ -n "$prebuilt" ]; then [ ! -e built ] || die "compiled again"; else [ "$(cat built)" = local ] || die "not compiled here"; fi
done

# With the new interface: it is the app, and the current one is beside it, signed as the same app before the bundle is.
previous; rm -rf built signed target/mac-build
cp dist/Moe.app/Contents/MacOS/Moe was-moe
run none "" rune || die "a run with the new interface failed"
cmp -s new-rune dist/Moe.app/Contents/MacOS/Moe || die "the new interface is not the app"
cmp -s was-moe dist/Moe.app/Contents/MacOS/Moe-classic || die "the app that was there is not beside it"
[ -s dist/Moe.app/Contents/Resources/rune-owner ] || die "the new interface is not told that it is Moe"
grep -q '<string>br.com.zesmoi.moe</string>' dist/Moe.app/Contents/Info.plist || die "another identifier"
head -1 signed | grep -q -- '--identifier br.com.zesmoi.moe .*/Moe-classic$' || die "Moe-classic is not signed first, as Moe"
only_the_app "with the new interface"
rm -rf before; cp -Rp dist/Moe.app before
if run sign "" rune; then die "sign (new interface) did not fail"; fi
diff -r before dist/Moe.app >&2 || die "a failed run with the new interface changed the previous app"
run none "" || die "the default after it failed"
cmp -s new-moe dist/Moe.app/Contents/MacOS/Moe && [ ! -e dist/Moe.app/Contents/MacOS/Moe-classic ] || die "the default does not bring the current app back"

# A run killed between the two renames: the next one puts the previous app back before anything else.
previous; mv dist/Moe.app dist/.Moe.app.old; mkdir dist/.Moe.app.new
if run compile ""; then die "compile did not fail"; fi
[ "$(cat dist/Moe.app/Contents/MacOS/Moe)" = old ] || die "the previous app was not put back"
only_the_app "after a killed run"

# The first build of a checkout: there is no previous app.
rm -rf dist; run none "" || die "a first build failed"
only_the_app "first build"
echo "bundle.test: ok"
