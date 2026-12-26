#!/bin/sh
# Tests of scripts/cargo-task.sh (ADR 0160). Run: sh scripts/cargo-task.test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
fail=0
export CARGO_TASK_DRY_RUN=1
unset CARGO_INCREMENTAL
bin=$(mktemp -d)
trap 'rm -rf "$bin"' EXIT
on() { printf '#!/bin/sh\necho %s\n' "$1" > "$bin/uname"; chmod +x "$bin/uname"; PATH="$bin:$PATH"; }
on Darwin
is() { # expected, then the command
  want=$1; shift
  got=$(sh "$here/cargo-task.sh" "$@")
  [ "$got" = "$want" ] || { echo "FAIL: wanted $want"; echo "      got    $got"; fail=1; }
}
is "[cargo][nextest][run][-p][moe-features][-p][moe-rune][-E][test(a) | test(b)]" cargo nextest run -p moe-rune -E 'test(a) | test(b)'
is "[cargo][check][-p][moe-features][--package=moe-rune]" cargo check --package=moe-rune
is "[cargo][test][-p][moe-features][-p][moe-rune][--][-p][x]" cargo test -p moe-rune -- -p x
# Left as they are.
is "[cargo][nextest][run][--workspace]" cargo nextest run --workspace
is "[cargo][check]" cargo check
is "[cargo][test][--][-p][x]" cargo test -- -p x
is "[cargo][check][--target][wasm32-unknown-unknown][-p][moe-rune]" cargo check --target wasm32-unknown-unknown -p moe-rune
is "[cargo][check][--manifest-path=x/Cargo.toml][-p][moe-rune]" cargo check --manifest-path=x/Cargo.toml -p moe-rune
# A copy with a cargo configuration of its own is entered, any other is not.
mkdir -p "$bin/own/.cargo" "$bin/plain"; : > "$bin/own/.cargo/config.toml"
is "[cargo][test][--manifest-path][$bin/own/Cargo.toml][-p][x] in the copy" cargo test --manifest-path "$bin/own/Cargo.toml" -p x
is "[cargo][test][--manifest-path=$bin/own/Cargo.toml] in the copy" cargo test --manifest-path="$bin/own/Cargo.toml"
is "[cargo][test][--manifest-path][$bin/plain/Cargo.toml]" cargo test --manifest-path "$bin/plain/Cargo.toml"
is "[cargo][test][--][--manifest-path=$bin/own/Cargo.toml]" cargo test -- --manifest-path="$bin/own/Cargo.toml"
# Incremental only for a worker's check or test of some packages, on Linux.
on Linux
is "[cargo][check][-p][moe-features][-p][moe-rune] incremental=1" cargo check -p moe-rune
is "[cargo][nextest][run][-p][moe-features][-p][moe-rune] incremental=1" cargo nextest run -p moe-rune
is "[cargo][check][--workspace]" cargo check --workspace
is "[cargo][build][-p][moe-features][-p][moe-rune]" cargo build -p moe-rune
is "[cargo][test][-p][moe-features][--release][-p][moe-rune]" cargo test --release -p moe-rune
CARGO_INCREMENTAL=0
export CARGO_INCREMENTAL
is "[cargo][check][-p][moe-features][-p][moe-rune] incremental=0" cargo check -p moe-rune
[ "$fail" = 0 ] && echo "cargo-task: ok"
exit "$fail"
