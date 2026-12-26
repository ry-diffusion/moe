#!/bin/sh
# What the check, nextest, test and build tasks run (.moe/tasks.toml): cargo as given, plus `-p moe-features` when packages are named.
#
#   sh scripts/cargo-task.sh cargo nextest run -p moe-rune -E 'test(x)'
#
# Cargo picks the features of every library from the packages it is given, so each set of -p compiled its own copies. With moe-features
# selected (nothing of it is compiled) they are always those of the whole workspace: the copies the gates already built (ADR 0160).
# Left alone: a run with no -p (cargo's own default would be lost), another --target (the browser must not get native features),
# another --manifest-path.
#
# The same runs, when they check or test on a Linux build host, compile Moe's own crates incrementally: 2 to 4 times faster after an edit,
# for about 4 GB per slot. The gates do not come through here and keep their own copies. A CARGO_INCREMENTAL already set wins.
# CARGO_TASK_DRY_RUN=1 prints the command (the tests use it).
#
# A copy of the project named by --manifest-path is entered when it has a .cargo/config.toml of its own: cargo reads the one of the folder
# it is called from, so the copy's was ignored and copies used each other's programs (card MOE-1310).
set -eu
named=0 other=0 release=0 before='' copy=''
for a in "$@"; do
  case $before in --manifest-path) copy=${a%/*} ;; esac
  before=$a
  case $a in --manifest-path=*) copy=${a#*=} copy=${copy%/*} ;; esac
  case $a in
    --) break ;;
    -p | -p?* | --package | --package=*) named=1 ;;
    --target | --target=* | --manifest-path | --manifest-path=*) other=1 ;;
    --release | -r) release=1 ;;
  esac
done
if [ "$named$other" = 10 ]; then
  case "${2:-} $release $(uname -s)" in
    "check 0 Linux" | "test 0 Linux" | "nextest 0 Linux") export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-1}" ;;
  esac
  [ "$1 ${2:-}" = "cargo nextest" ] && n=3 || n=2
  i=0
  # Turns the arguments round once, with the package after the subcommand: what follows a `--` stays last.
  for a in "$@"; do
    [ "$i" != 0 ] || set --
    set -- "$@" "$a"
    i=$((i + 1))
    [ "$i" != "$n" ] || set -- "$@" -p moe-features
  done
fi
case $copy in /*) [ ! -f "$copy/.cargo/config.toml" ] || cd "$copy" ;; esac
if [ "${CARGO_TASK_DRY_RUN:-}" = 1 ]; then printf '[%s]' "$@"; [ "$PWD" != "$copy" ] || printf ' in the copy'; echo "${CARGO_INCREMENTAL:+ incremental=$CARGO_INCREMENTAL}"; exit 0; fi
exec "$@"
