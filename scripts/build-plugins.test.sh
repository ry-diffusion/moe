#!/bin/sh
# Tests of scripts/build-plugins.sh (card #1096): which plugins it builds again. bun and bunx are fakes.
# Run: sh scripts/build-plugins.test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
fail=0
mkdir -p "$here/../target"
t=$(mktemp -d "$here/../target/build-plugins-test.XXXXXX")
trap 'rm -rf "$t"' EXIT

check() { # name, expected, actual
  [ "$2" = "$3" ] || { echo "FAIL $1: wanted [$2], got [$3]"; fail=1; }
}

# The fake build writes the plugin's source as the wasm and, like the real one, rewrites the SDK's generated types.
mkdir -p "$t/bin" "$t/repo/scripts" "$t/repo/wit" "$t/repo/plugins/sdk/src/wit" "$t/repo/plugins/a/src" "$t/repo/plugins/b/src" "$t/repo/plugins/b/locales"
cat > "$t/bin/bun" <<'EOF'
#!/bin/sh
mkdir -p node_modules && echo install >> "$LOG"
EOF
cat > "$t/bin/bunx" <<'EOF'
#!/bin/sh
p=$(basename "$PWD")
echo "$p" >> "$LOG"
mkdir -p dist && cat src/* > dist/plugin.wasm
date > ../sdk/src/wit/plugin.d.ts
EOF
chmod +x "$t/bin/bun" "$t/bin/bunx"
cp "$here/build-plugins.sh" "$t/repo/scripts/"
cd "$t/repo"
echo wit > wit/plugin.wit
echo sdk > plugins/sdk/src/index.ts
echo '{}' > plugins/package.json
echo lock > plugins/bun.lock
for p in a b; do echo '{}' > "plugins/$p/plugin.json"; echo "$p" > "plugins/$p/src/index.ts"; done
echo hi > plugins/b/locales/en.ftl
echo 1 > VERSION

built() { # -> what the last run did, on one line
  : > "$t/log"
  LOG="$t/log" PATH="$t/bin:$PATH" bash scripts/build-plugins.sh > "$t/out" 2>&1 || { cat "$t/out" >&2; echo "exit $?"; }
  tr '\n' ' ' < "$t/log" | sed 's/ $//'
}

check "first run builds all" "install a b" "$(built)"
check "outputs are copied" "a hi {}" "$(cat assets/plugins/a.wasm assets/plugins/b.locales/en.ftl assets/plugins/b.json | tr '\n' ' ' | sed 's/ $//')"
check "nothing changed" "" "$(built)"

# What a merge or a version bump does: new dates on the same content, and files that are no plugin's input.
sleep 1
find plugins wit scripts -type f -exec touch {} +
echo 2 > VERSION
check "version bump and new dates" "" "$(built)"

echo a2 > plugins/a/src/index.ts
check "one plugin edited" "a" "$(built)"
check "its wasm is the new one" "a2" "$(cat assets/plugins/a.wasm)"
echo '{"version":"2"}' > plugins/b/plugin.json
check "manifest edited" "b" "$(built)"
echo bye > plugins/b/locales/en.ftl
check "locale edited" "b" "$(built)"
rm plugins/b/locales/en.ftl
check "file removed" "b" "$(built)"
echo sdk2 > plugins/sdk/src/index.ts
check "sdk edited" "a b" "$(built)"
echo wit2 > wit/plugin.wit
check "wit edited" "a b" "$(built)"
echo lock2 > plugins/bun.lock
check "lockfile edited" "install a b" "$(built)"
echo '# changed' >> scripts/build-plugins.sh
check "build script edited" "a b" "$(built)"
rm assets/plugins/a.wasm
check "wasm missing" "a" "$(built)"
echo stale > assets/plugins/b.wasm
check "wasm replaced by another build" "b" "$(built)"

[ "$fail" = 0 ] && echo "build-plugins.test.sh: ok"
exit "$fail"
