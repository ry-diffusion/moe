#!/bin/sh
# Card #620: every spring, duration and easing lives in crates/moe-ui/src/motion.rs. This fails when another file writes one.
# Allowed elsewhere: the stepped infinite loops of the working indicator (they say `.repeat`, and card #332 rules their steps).
cd "$(dirname "$0")/.." || exit 2
bad=$(grep -rnE 'with_easing\(|ease_(in|out)[a-z_]*\(|cubic_bezier\(|bounce\(|SpringConfig::new|SpringAnimation::new|with_spring\(|Animation::new\(|Spring \{ *response' crates \
  --include='*.rs' \
  | grep -v '^crates/moe-ui/src/motion.rs:' \
  | grep -v '/tests/' \
  | grep -vE 'Animation::new\(.*\.repeat(_synced)?\(\)' \
  | grep -vE 'repeat\(\)\.with_easing\(.*pulsating_between' )
# Card #633: what leaves waits the motion module's exit duration (moe_ui::motion::exit_duration), never a number of its own:
# the files that run exits write no duration outside their tests.
for f in crates/moe-ui/src/exit.rs crates/moe/src/app/exits.rs; do
  own=$(sed '/^#\[cfg(test)\]/,$d' "$f" | grep -nE 'from_(millis|secs|micros|nanos)|Duration::new' | sed "s|^|$f:|" || true)
  [ -n "$own" ] && bad="$bad
$own"
done
if [ -n "$bad" ]; then
  echo "inline animation curves outside crates/moe-ui/src/motion.rs (use moe_ui::motion):" >&2
  echo "$bad" >&2
  exit 1
fi
echo "motion: no inline curves outside moe-ui/src/motion.rs"
