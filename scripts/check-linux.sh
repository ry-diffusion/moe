#!/bin/sh
# Type-checks the daemon's crates for Linux x86-64 (ADR 0049 phase 2, ADR 0062 item 7). `cargo check` still runs the C build scripts of
# zstd-sys and libsqlite3-sys, so the target needs a C cross compiler: a native x86_64-linux-gnu-gcc (a Linux host or a toolchain), else
# `zig cc` (brew install zig). Needs `rustup target add x86_64-unknown-linux-gnu`.
set -eu
dir=$(cd "$(dirname "$0")" && pwd)
if [ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ]; then
  : # native: the host compiler is the right one
elif command -v x86_64-linux-gnu-gcc >/dev/null 2>&1; then
  : # cc-rs finds it by name
elif command -v zig >/dev/null 2>&1; then
  export CC_x86_64_unknown_linux_gnu="$dir/zig-cc-linux-x86_64.sh"
  export AR_x86_64_unknown_linux_gnu="$dir/zig-ar.sh"
else
  echo "check-linux: no C compiler for x86_64-unknown-linux-gnu (install zig or x86_64-linux-gnu-gcc)" >&2
  exit 1
fi
exec cargo check --target x86_64-unknown-linux-gnu -p moe-host -p moe-daemon --quiet
