#!/bin/sh
# A C compiler for x86_64-unknown-linux-gnu on a Mac, for the build scripts of zstd-sys and libsqlite3-sys when
# `cargo check --target x86_64-unknown-linux-gnu` runs (ADR 0062 item 7). Used through CC_x86_64_unknown_linux_gnu by check-linux.sh.
# cc-rs adds its own `--target=<rust triple>`, which zig does not parse: it is dropped and zig's own target is given.
for a in "$@"; do
  shift
  case "$a" in
    --target=*) ;;
    *) set -- "$@" "$a" ;;
  esac
done
exec zig cc -target x86_64-linux-gnu "$@"
