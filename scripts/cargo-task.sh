#!/bin/sh
# What the check, nextest, test and build tasks run (.moe/tasks.toml): cargo as given, plus `-p moe-features` when packages are named.
#
#   sh scripts/cargo-task.sh cargo nextest run -p moe-ui -E 'test(x)'
#
# Cargo picks the features of every library from the packages it is given, so each set of -p compiled its own copies. With moe-features
# selected (nothing of it is compiled) they are always those of the whole workspace: the copies the gates already built (ADR 0160).
# Left alone: a run with no -p (cargo's own default would be lost), another --target (the browser must not get native features),
# a --manifest-path that is not of a copy of Moe.
#
# The same runs, when they check or test on a Linux build host, compile Moe's own crates incrementally: 2 to 4 times faster after an edit,
# for about 4 GB per slot. The gates do not come through here and keep their own copies. A CARGO_INCREMENTAL already set wins.
# CARGO_TASK_DRY_RUN=1 prints the command (the tests use it).
#
# A copy of the project named by --manifest-path is entered when it has a .cargo/config.toml of its own: cargo reads the one of the folder
# it is called from, so the copy's was ignored and copies used each other's programs (card MOE-1310).
#
# A copy with none builds in the folder that all of them share, where cargo gives the crates of two copies the same name: the second one was
# told that all was built, and ran the first one's program. Moe's own crates get a number that is only of that copy, in a setting that changes
# nothing they do (how many parts a crate is compiled in), so each copy has its own and the libraries of others are still built once.
set -eu
named=0 other=0 path=0 apart=0 profile=dev before='' copy='' ours=0 id=''
for a in "$@"; do
  case $before in --manifest-path) copy=${a%/*} ;; esac
  before=$a
  case $a in --manifest-path=*) copy=${a#*=} copy=${copy%/*} ;; esac
  case $a in
    --) break ;;
    -p | -p?* | --package | --package=*) named=1 ;;
    --target | --target=*) other=1 ;;
    --manifest-path | --manifest-path=*) path=1 ;;
    --release | -r) profile=release ;;
    *build.build-dir*) apart=1 ;;
  esac
done
case $copy in /*) [ ! -d "$copy/crates/moe-features" ] || ours=1 ;; esac
if [ "$ours$apart" = 10 ] && [ -f "$copy/.git" ] && [ ! -f "$copy/.cargo/config.toml" ] && [ -z "${CARGO_BUILD_BUILD_DIR:-}" ]; then
  id=$((1000 + $(printf %s "$copy" | cksum | cut -d' ' -f1) % 1000000))
fi
[ "$path$ours" != 10 ] || other=1
if [ "$named$other" != 10 ]; then named=0; fi
if [ "$named" = 1 ]; then
  case "${2:-} $profile $(uname -s)" in
    "check dev Linux" | "test dev Linux" | "nextest dev Linux") export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-1}" ;;
  esac
fi
if [ "$named$id" != 0 ]; then
  [ "$1 ${2:-}" = "cargo nextest" ] && n=3 || n=2
  i=0
  # Turns the arguments round once, with the package after the subcommand: what follows a `--` stays last.
  for a in "$@"; do
    [ "$i" != 0 ] || set --
    set -- "$@" "$a"
    i=$((i + 1))
    [ "$i" = "$n" ] || continue
    [ "$named" = 0 ] || set -- "$@" -p moe-features
    [ -z "$id" ] || for crate in "$copy"/crates/*/Cargo.toml; do
      crate=${crate%/*}
      set -- "$@" --config "profile.$profile.package.${crate##*/}.codegen-units=$id"
    done
  done
fi
case $copy in /*) [ ! -f "$copy/.cargo/config.toml" ] || cd "$copy" ;; esac
if [ "${CARGO_TASK_DRY_RUN:-}" = 1 ]; then printf '[%s]' "$@"; [ "$PWD" != "$copy" ] || printf ' in the copy'; echo "${CARGO_INCREMENTAL:+ incremental=$CARGO_INCREMENTAL}"; exit 0; fi
exec "$@"
