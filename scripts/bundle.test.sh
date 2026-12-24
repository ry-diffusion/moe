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
echo local >>built; mkdir -p target/debug; cp new-moe target/debug/moe
S
tool scripts/remote-mac-build.sh <<'S'
#!/bin/sh
[ "$FAIL" != compile ] || exit 1
echo "remote $1" >>built; mkdir -p target/remote/debug; cp new-moe target/remote/debug/moe
S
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
case "$FAIL $1" in "sign --force"|"verify --verify") exit 1;; esac
S
# Fails only the rename that puts the new app in place.
tool bin/mv <<'S'
#!/bin/sh
case "$FAIL $1" in "swap "*.new) exit 1;; esac
exec /bin/mv "$@"
S

run() { # <failing step or none> <build host or empty>
  FAIL=$1 MOE_BUILD_HOST=$2 PROFILE=debug MOE_BUNDLE_SNAPSHOT=0 MOE_LSREGISTER=true PATH="$tmp/bin:$PATH" bash ./bundle.sh >out 2>&1
}
previous() { rm -rf dist; mkdir -p dist/Moe.app/Contents/MacOS dist/Moe.app/Contents/Resources; echo old >dist/Moe.app/Contents/MacOS/Moe; echo old >dist/Moe.app/Contents/Resources/r; }
only_the_app() { [ "$(ls -A dist)" = Moe.app ] || die "$1: left in dist: $(ls -A dist)"; [ ! -e target/.bundle.lock ] || die "$1: the lock stayed"; }

for host in "" devbox; do
  for step in compile plugins copy actool actool-silent sign verify swap; do
    previous; rm -rf before; cp -Rp dist/Moe.app before
    if run "$step" "$host"; then die "$step (host '$host') did not fail"; fi
    diff -r before dist/Moe.app >&2 || die "$step (host '$host') changed the previous app"
    only_the_app "$step (host '$host')"
  done
  previous; rm -f built
  run none "$host" || die "a good run (host '$host') failed"
  cmp -s new-moe dist/Moe.app/Contents/MacOS/Moe || die "the new binary is not in place"
  [ ! -e dist/Moe.app/Contents/Resources/r ] || die "a file of the previous app stayed"
  for f in Info.plist Resources/Assets.car Resources/plugins/a.wasm; do [ -s "dist/Moe.app/Contents/$f" ] || die "no $f"; done
  only_the_app "good run"
  if [ -n "$host" ]; then want="remote $host"; else want=local; fi
  [ "$(cat built)" = "$want" ] || die "built in the wrong place: $(cat built)"
done

# A run killed between the two renames: the next one puts the previous app back before anything else.
previous; mv dist/Moe.app dist/.Moe.app.old; mkdir dist/.Moe.app.new
if run compile ""; then die "compile did not fail"; fi
[ "$(cat dist/Moe.app/Contents/MacOS/Moe)" = old ] || die "the previous app was not put back"
only_the_app "after a killed run"

# The first build of a checkout: there is no previous app.
rm -rf dist; run none "" || die "a first build failed"
only_the_app "first build"
echo "bundle.test: ok"
