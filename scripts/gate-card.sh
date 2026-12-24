#!/bin/sh
# One step of the card gate, limited to what the diff can break (card #736, ADR 0105).
#
#   sh scripts/gate-card.sh <clippy|wasm|linux|test|daemon|bins|plan>
#
# The affected crates come from scripts/affected.py (diff against the base, `cargo metadata`, reverse deps). Anything uncertain runs
# the whole suite. MOE_GATE_PHASE=integrate (set by Moe for the integrate gate) always runs the whole suite and never reads the diff.
# MOE_GATE_BASE (set by Moe for a fast-lane integrate, ADR 0119: `HEAD^1`, the merge's first parent) is the base affected.py diffs against.
# GATE_DRY_RUN=1 prints the command instead of running it (the tests use it); AFFECTED_CMD replaces the affected.py call (tests).
set -eu
step=${1:-plan}
# Only an explicit `card` limits the run: no variable (an older Moe, a manual run) means the whole suite.
phase=${MOE_GATE_PHASE:-full}
here=$(cd "$(dirname "$0")" && pwd)

mode=full reason="" affected="" wasm=1 linux=1
if [ "$phase" != card ]; then
  reason="phase $phase: the whole suite"
else
  if [ -n "${AFFECTED_CMD:-}" ]; then out=$(eval "$AFFECTED_CMD"); else out=$(python3 -I "$here/affected.py" ${MOE_GATE_BASE:+--base "$MOE_GATE_BASE"}); fi || out="mode=full
reason=affected.py failed"
  while IFS== read -r k v; do
    case "$k" in mode) mode=$v ;; reason) reason=$v ;; affected) affected=$v ;; wasm) wasm=$v ;; linux) linux=$v ;; esac
  done <<EOT
$out
EOT
  case "$mode" in full | subset | none) ;; *) mode=full reason="unknown mode" ;; esac
  # A subset with nothing in it is a bug somewhere: run everything.
  if [ "$mode" = subset ] && [ -z "$affected" ]; then mode=full reason="empty affected list"; fi
fi

run() {
  echo "+ $*"
  if [ "${GATE_DRY_RUN:-}" = 1 ]; then return 0; fi
  "$@"
}

# `-p a -p b` for the affected crates; `--workspace` for a full run.
scope() {
  if [ "$mode" = subset ]; then for c in $affected; do printf ' -p %s' "$c"; done; else printf ' --workspace'; fi
}

has_nextest() { [ "${GATE_DRY_RUN:-}" = 1 ] || cargo nextest --version >/dev/null 2>&1; }

# The tests that already passed as they are stay out (ADR 0154).
nextest() { run python3 -I "$here/test-cache.py" -- cargo nextest run "$@"; }

has_crate() { case " $affected " in *" $1 "*) return 0 ;; esac; return 1; }

# With the memory of the passed tests the test step proves the whole suite, so the tree that passes needs no second gate at the integrate
# (ADR 0155). Moe takes "subset" and "none" for a partial gate; "changed" says that only what was left out was already proved.
shown=$mode
if [ "$mode" = subset ] && has_nextest; then shown=changed; fi
echo "[gate-card] phase=$phase mode=$shown step=$step ${reason:+($reason)} affected: ${affected:-all}"

case "$mode:$step" in
  *:plan) exit 0 ;;
  none:*) echo "[gate-card] only documentation changed: nothing to run"; exit 0 ;;
esac

# shellcheck disable=SC2046
case "$step" in
  clippy) run cargo clippy $(scope) --all-targets --quiet -- -D warnings ;;
  wasm)
    if [ "$mode" = subset ] && [ "$wasm" != 1 ]; then echo "[gate-card] wasm: no touched crate is in its tree, skipped"; exit 0; fi
    run cargo check --target wasm32-unknown-unknown -p moe-core -p moe-proto -p moe-i18n -p moe-ui -p moe-web-app --quiet ;;
  linux)
    if [ "$mode" = subset ] && [ "$linux" != 1 ]; then echo "[gate-card] linux: no touched crate is in its tree, skipped"; exit 0; fi
    run sh "$here/check-linux.sh" ;;
  test)
    if ! has_nextest; then
      echo "[gate-card] cargo-nextest missing (cargo install cargo-nextest --locked): plain cargo test"
      # The daemon's process tests run in the daemon step: `--workspace` unifies features they cannot take (ADR 0093 item 5).
      run cargo test $(scope) --quiet
    elif [ "$mode" = subset ]; then
      # Every test, not only those of the affected crates: some read the files of a crate they do not depend on. The memory leaves out the rest.
      nextest --workspace --profile card --no-tests=pass -E 'not package(moe-daemon)'
    else
      nextest --workspace --profile full --no-tests=pass -E 'not package(moe-daemon)'
    fi ;;
  daemon)
    if [ "$mode" = subset ] && ! has_crate moe-daemon; then echo "[gate-card] daemon: not affected, skipped"; exit 0; fi
    if has_nextest; then run cargo nextest run -p moe-daemon --profile "$([ "$mode" = subset ] && echo card || echo full)"; else run cargo test -p moe-daemon --quiet; fi ;;
  bins) run cargo build $(scope) --bins --quiet ;;
  *) echo "gate-card: unknown step $step" >&2; exit 2 ;;
esac
