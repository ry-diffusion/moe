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
is "[cargo][nextest][run][-p][moe-features][-p][moe-ui][-E][test(a) | test(b)]" cargo nextest run -p moe-ui -E 'test(a) | test(b)'
is "[cargo][check][-p][moe-features][--package=moe-ui]" cargo check --package=moe-ui
is "[cargo][test][-p][moe-features][-p][moe-ui][--][-p][x]" cargo test -p moe-ui -- -p x
# Left as they are.
is "[cargo][nextest][run][--workspace]" cargo nextest run --workspace
is "[cargo][check]" cargo check
is "[cargo][test][--][-p][x]" cargo test -- -p x
is "[cargo][check][--target][wasm32-unknown-unknown][-p][moe-ui]" cargo check --target wasm32-unknown-unknown -p moe-ui
is "[cargo][check][--manifest-path=x/Cargo.toml][-p][moe-ui]" cargo check --manifest-path=x/Cargo.toml -p moe-ui
# A copy with a cargo configuration of its own is entered, any other is not.
mkdir -p "$bin/own/.cargo" "$bin/plain"; : > "$bin/own/.cargo/config.toml"
is "[cargo][test][--manifest-path][$bin/own/Cargo.toml][-p][x] in the copy" cargo test --manifest-path "$bin/own/Cargo.toml" -p x
is "[cargo][test][--manifest-path=$bin/own/Cargo.toml] in the copy" cargo test --manifest-path="$bin/own/Cargo.toml"
is "[cargo][test][--manifest-path][$bin/plain/Cargo.toml]" cargo test --manifest-path "$bin/plain/Cargo.toml"
is "[cargo][test][--][--manifest-path=$bin/own/Cargo.toml]" cargo test -- --manifest-path="$bin/own/Cargo.toml"
# A copy of Moe with none gives its own crates a number that no other copy has: the folder where they are built is one for all.
for c in one two; do mkdir -p "$bin/$c/crates/moe-features" "$bin/$c/crates/moe-ui"; : > "$bin/$c/.git"; : > "$bin/$c/crates/moe-features/Cargo.toml"; : > "$bin/$c/crates/moe-ui/Cargo.toml"; done
number() { sh "$here/cargo-task.sh" cargo test --manifest-path "$bin/$1/Cargo.toml" -p moe-ui -- -p x | sed -n 's/.*package.moe-ui.codegen-units=\([0-9]*\).*/\1/p'; }
n=$(number one)
[ "$n" -ge 1000 ] && [ "$n" != "$(number two)" ] && [ "$n" = "$(number one)" ] || { echo "FAIL: the numbers of the copies: '$n' and '$(number two)'"; fail=1; }
is "[cargo][test][-p][moe-features][--config][profile.dev.package.moe-features.codegen-units=$n][--config][profile.dev.package.moe-ui.codegen-units=$n][--manifest-path][$bin/one/Cargo.toml][-p][moe-ui][--][-p][x]" cargo test --manifest-path "$bin/one/Cargo.toml" -p moe-ui -- -p x
is "[cargo][check][-p][moe-features][--manifest-path=$bin/one/Cargo.toml][--config][build.build-dir=\"x\"][-p][moe-ui]" cargo check --manifest-path="$bin/one/Cargo.toml" --config 'build.build-dir="x"' -p moe-ui
# Incremental only for a worker's check or test of some packages, on Linux.
on Linux
is "[cargo][check][-p][moe-features][-p][moe-ui] incremental=1" cargo check -p moe-ui
is "[cargo][nextest][run][-p][moe-features][-p][moe-ui] incremental=1" cargo nextest run -p moe-ui
is "[cargo][check][--workspace]" cargo check --workspace
is "[cargo][build][-p][moe-features][-p][moe-ui]" cargo build -p moe-ui
is "[cargo][test][-p][moe-features][--release][-p][moe-ui]" cargo test --release -p moe-ui
CARGO_INCREMENTAL=0
export CARGO_INCREMENTAL
is "[cargo][check][-p][moe-features][-p][moe-ui] incremental=0" cargo check -p moe-ui
[ "$fail" = 0 ] && echo "cargo-task: ok"
exit "$fail"
