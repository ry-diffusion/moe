#!/bin/sh
# Tests of scripts/gate-card.sh (card #736): the plan it runs for a card, for an integrate, and when the diff cannot be read.
# Run: sh scripts/gate-card.test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
fail=0
export GATE_DRY_RUN=1

check() { # name, expected substring, actual
  case "$3" in *"$2"*) ;; *) echo "FAIL $1: wanted [$2] in:"; echo "$3"; fail=1 ;; esac
}
refute() { # name, forbidden substring, actual
  case "$3" in *"$2"*) echo "FAIL $1: found [$2] in:"; echo "$3"; fail=1 ;; esac
}

# affected.py is replaced by a fixture command (AFFECTED_CMD) printing what it would print
out_for() { # step -> output with AFFECTED_CMD printing $1
  AFFECTED_CMD="printf '$1'" MOE_GATE_PHASE="$3" sh "$here/gate-card.sh" "$2" 2>&1
}

SUB='mode=subset\nreason=\ntouched=moe-rune\naffected=moe-rune moe-rune-app\nwasm=1\nlinux=0\n'

o=$(out_for "$SUB" test card)
check "card test uses the card profile" "--workspace --profile card" "$o"
check "card test goes through the memory" "test-cache.py --" "$o"
check "card gate is not partial for Moe" "mode=changed" "$o"
check "card test leaves the daemon to its own step" "not package(moe-daemon)" "$o"
o=$(out_for "$SUB" clippy card)
check "card clippy is per crate" "cargo clippy -p moe-rune -p moe-rune-app --all-targets" "$o"
refute "card clippy is not the workspace" "--workspace" "$o"
o=$(out_for "$SUB" linux card)
check "linux skipped when nothing in its tree changed" "skipped" "$o"
refute "linux not run" "check-linux.sh" "$o"
o=$(out_for "$SUB" wasm card)
check "wasm runs when a touched crate is in its tree" "wasm32-unknown-unknown" "$o"
o=$(out_for "$SUB" daemon card)
check "daemon skipped when not affected" "not affected, skipped" "$o"

# the INTEGRATE phase never reads the diff: same subset answer, still the whole workspace
for step in test clippy bins; do
  o=$(out_for "$SUB" $step integrate)
  check "integrate $step is the workspace" "--workspace" "$o"
  refute "integrate $step is not filtered" "rdeps" "$o"
  refute "integrate $step is not per crate" " -p moe-rune" "$o"
done
o=$(out_for "$SUB" test integrate)
check "integrate uses the full profile" "--profile full" "$o"
o=$(out_for "$SUB" wasm integrate)
check "integrate wasm always runs" "wasm32-unknown-unknown" "$o"
o=$(out_for "$SUB" linux integrate)
check "integrate linux always runs" "check-linux.sh" "$o"
o=$(out_for "$SUB" daemon integrate)
check "integrate daemon always runs" "-p moe-daemon" "$o"
o=$(AFFECTED_CMD="exit 9" MOE_GATE_PHASE=integrate sh "$here/gate-card.sh" test 2>&1)
check "integrate does not even call the affected script" "--profile full" "$o"

# no phase at all (an older Moe, a manual run) is the whole suite, never the card's subset
o=$(AFFECTED_CMD="printf 'mode=none\\n'" env -u MOE_GATE_PHASE sh "$here/gate-card.sh" test 2>&1)
check "no phase means the whole suite" "--workspace --profile full" "$o"
o=$(AFFECTED_CMD="printf 'mode=none\\n'" MOE_GATE_PHASE=whatever sh "$here/gate-card.sh" clippy 2>&1)
check "an unknown phase means the whole suite" "cargo clippy --workspace" "$o"

# a card whose diff cannot be read runs everything
o=$(AFFECTED_CMD="exit 9" MOE_GATE_PHASE=card sh "$here/gate-card.sh" test 2>&1)
check "a failing affected script means the whole suite" "--workspace --profile full" "$o"
o=$(out_for 'mode=full\nreason=Cargo.lock is outside every crate\n' test card)
check "full mode" "--workspace --profile full" "$o"
o=$(out_for 'mode=wat\n' test card)
check "an unknown mode means the whole suite" "--workspace --profile full" "$o"
o=$(out_for 'mode=subset\nreason=\ntouched=\naffected=\n' test card)
check "an empty subset means the whole suite" "--workspace --profile full" "$o"
o=$(out_for 'garbage' clippy card)
check "garbage means the whole suite" "cargo clippy --workspace" "$o"
o=$(out_for 'mode=none\nreason=only documentation changed\n' test card)
check "docs only runs nothing" "nothing to run" "$o"
check "docs only is partial for Moe" "mode=none" "$o"
refute "docs only runs no cargo" "+ cargo" "$o"

[ "$fail" = 0 ] && echo "gate-card tests: ok"
exit "$fail"
