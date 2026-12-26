#!/bin/bash
# Builds dist/Moe.app with the Liquid Glass icon (assets/Moe.icon).
# Debug build by default (fast); PROFILE=release ./bundle.sh for an optimized one.
set -e
cd "$(dirname "$0")"
# One bundle.sh per checkout at a time (Autopilot's background run vs. a manual one):
# mkdir is atomic; the holder's pid is stale-checked; waits up to 10 min.
mkdir -p target
LOCK=target/.bundle.lock
waited=0
until mkdir "$LOCK" 2>/dev/null; do
  holder=$(cat "$LOCK/pid" 2>/dev/null || true)
  if [ -n "$holder" ] && ! kill -0 "$holder" 2>/dev/null; then
    echo "bundle.sh: lock holder pid $holder is gone; removing stale lock" >&2
    rm -rf "$LOCK"; continue
  fi
  if [ "$waited" -ge 600 ]; then echo "bundle.sh: gave up waiting for pid ${holder:-?} after 10 min" >&2; exit 1; fi
  [ $((waited % 10)) -eq 0 ] && echo "bundle.sh: waiting for another run (holder pid ${holder:-unknown}, ${waited}s)" >&2
  sleep 1; waited=$((waited + 1))
done
echo $$ > "$LOCK/pid"
# The app is put together in $NEW and takes the place of $APP only when it is complete (card #1164): a run that fails anywhere leaves the
# app that was there as it was. Every new holder, MCP server and task runner starts from that binary.
APP="dist/Moe.app"
NEW="dist/.Moe.app.new"
OLD="dist/.Moe.app.old"
tidy() {
  # Stopped between the two renames of the swap: the previous app goes back first, and is never deleted while it is the only one.
  if [ ! -e "$APP" ] && [ -e "$OLD" ]; then mv "$OLD" "$APP" || return 0; fi
  rm -rf "$NEW" "$OLD"
}
trap 'tidy; rm -rf "$LOCK"' EXIT
tidy # what a killed run left
# Debug while Moe is under development; PROFILE=release or the argument "release" for an optimized build.
PROFILE="${PROFILE:-debug}"
# Card #816: the snapshot renderer (Moe draws its own UI offscreen for the snapshot_ui tool), opt-in: it compiles gpui a second time with
# test-support, which the app itself never gets. MOE_BUNDLE_SNAPSHOT=1 or the argument "snapshot" puts it next to Moe, where snapshot_ui looks.
# The new interface as the app, and the current one beside it as Moe-classic (ADR 0177), opened with: open -n dist/Moe.app --args --classic
RUNE=
CLASSIC=
SNAPSHOT=
[ "${MOE_BUNDLE_SNAPSHOT:-0}" != 1 ] || SNAPSHOT=snapshot
for arg in "$@"; do
  case $arg in
    release | debug) PROFILE=$arg ;;
    snapshot) SNAPSHOT=snapshot ;;
    rune) RUNE=rune ;;
    # Compile the current interface again too; without it the one the app already has is kept.
    classic) CLASSIC=classic ;;
    *) echo "bundle.sh: unknown argument '$arg' (release, snapshot, rune, classic)" >&2; exit 2 ;;
  esac
done
# The binaries. As the task "bundle", the task "mac-build" already made them, here or on the project's machine (MOE_PREBUILT, ADR 0150);
# run by hand, they are compiled here.
BIN=target/mac-build/$PROFILE
[ -n "${MOE_PREBUILT:-}" ] || ./scripts/mac-build.sh "$PROFILE" $SNAPSHOT $RUNE $CLASSIC
# Built-in plugins (TypeScript → wasm); it builds only those whose content changed.
./scripts/build-plugins.sh

mkdir -p "$NEW/Contents/MacOS" "$NEW/Contents/Resources"
if [ -n "$RUNE" ]; then
  cp "$BIN/moe-rune" "$NEW/Contents/MacOS/Moe"
  classic="$BIN/moe"
  [ -f "$classic" ] || classic="$APP/Contents/MacOS/Moe-classic"
  # An app that is still the current interface is what will be beside the new one.
  if [ ! -f "$classic" ] && [ ! -e "$APP/Contents/Resources/rune-owner" ]; then classic="$APP/Contents/MacOS/Moe"; fi
  [ -f "$classic" ] || { echo "bundle.sh: the app has no current interface to keep: run it with the argument classic" >&2; exit 1; }
  cp "$classic" "$NEW/Contents/MacOS/Moe-classic"
  # What tells the program that here it is Moe, and not a window of another one.
  echo "ADR 0177" > "$NEW/Contents/Resources/rune-owner"
else
  cp "$BIN/moe" "$NEW/Contents/MacOS/Moe"
fi
[ -z "$SNAPSHOT" ] || cp "$BIN/moe-snapshot" "$NEW/Contents/MacOS/moe-snapshot"
cp assets/icons/phosphor/LICENSE "$NEW/Contents/Resources/Phosphor-LICENSE.txt"
# The pages a phone opens (ADR 0185): the ones built last, or the ones the app has. They take minutes to build (the task web-app), so not here.
web=target/web-app/bundle
[ -f "$web/manifest.json" ] || web="$APP/Contents/Resources/web"
[ ! -f "$web/manifest.json" ] || cp -R "$web" "$NEW/Contents/Resources/web"
# The browser engine's programs (ADR 0194), when engine/build.sh made them: building them needs CEF, so never here.
if [ -x engine/dist/moe-engine ] && [ -x engine/dist/moe-engine-helper ]; then
  cp -R engine/dist "$NEW/Contents/Resources/engine"
  for p in "$NEW/Contents/Resources/engine/"*; do codesign --force --sign - "$p"; done
fi
mkdir -p "$NEW/Contents/Resources/plugins"
cp assets/plugins/*.wasm assets/plugins/*.json "$NEW/Contents/Resources/plugins/"
for d in assets/plugins/*.locales; do [ -d "$d" ] && cp -R "$d" "$NEW/Contents/Resources/plugins/"; done
# Compile the plugins into the wasm cache now (~5 s cold in a debug build): the first launch then loads them in ms.
"$NEW/Contents/MacOS/Moe" warm-plugins || echo "bundle.sh: plugin cache warm-up failed (the app compiles on first launch)" >&2
# actool turns the .icon into Assets.car (light, dark, tinted, clear) plus a legacy Moe.icns.
# Absolute paths: actool's daemon may resolve relative ones against another cwd and fail silently.
xcrun actool --compile "$PWD/$NEW/Contents/Resources" --platform macosx --minimum-deployment-target 13.0 \
  --app-icon Moe --output-partial-info-plist "$PWD/target/moe-icon.plist" "$PWD/assets/Moe.icon" >/dev/null

VERSION=$(tr -d '[:space:]' < VERSION)   # YYYY.MM.PATCH.MINOR (ADR 0016)
SHORT_VERSION=${VERSION%.*}
cat > "$NEW/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>Moe</string>
  <key>CFBundleIdentifier</key><string>br.com.zesmoi.moe</string>
  <key>CFBundleName</key><string>Moe</string>
  <key>CFBundleDisplayName</key><string>Moe</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$SHORT_VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleIconFile</key><string>Moe</string>
  <key>CFBundleIconName</key><string>Moe</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>pt-BR</string></array>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSAppleEventsUsageDescription</key><string>Um agente do Moe pede para usar outro app do seu Mac, como o Mensagens. Nada acontece sem a sua permissão.</string>
</dict></plist>
EOF
# A stable identity keeps macOS privacy grants (TCC) and keychain access across rebuilds;
# ad-hoc signatures change every build, so macOS asks again each time.
SIGN_ID="${MOE_SIGN_ID:-675445212DA2B4E3C4A1AD973619C8DDB64476E3}"
if security find-identity -v -p codesigning | grep -q "$SIGN_ID"; then SIGN="$SIGN_ID"; else SIGN=-; fi
# A nested executable is signed before the bundle that holds it.
# The current app beside the new one is the same app to the system: the permissions and the keychain are given to this identifier.
if [ -n "$RUNE" ]; then codesign --force --sign "$SIGN" --identifier br.com.zesmoi.moe --timestamp=none "$NEW/Contents/MacOS/Moe-classic"; fi
if [ -f "$NEW/Contents/MacOS/moe-snapshot" ]; then codesign --force --sign "$SIGN" --timestamp=none "$NEW/Contents/MacOS/moe-snapshot"; fi
codesign --force --sign "$SIGN" --timestamp=none "$NEW"
# Whatever failed without saying so stops here, before the swap.
[ -s "$NEW/Contents/Resources/Assets.car" ] || { echo "bundle.sh: actool wrote no Assets.car" >&2; exit 1; }
codesign --verify "$NEW"
# The swap: two renames in the same folder. If the second fails, tidy puts the previous app back.
if [ -e "$APP" ]; then mv "$APP" "$OLD"; fi
mv "$NEW" "$APP"
# Make Finder and the Dock pick up the icon of a rebuilt bundle at the same path.
touch "$APP"
"${MOE_LSREGISTER:-/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister}" -f "$APP" || true
echo "Built $(pwd)/$APP ($PROFILE${RUNE:+, new interface})"
