#!/bin/sh
# The pictures of the page that presents Moe: its own interface over made-up data, drawn with no window. They are not kept in the repository.
#   sh scripts/site-shots.sh <folder>
set -eu
to="$1"; mkdir -p "$to"
here=$(cd "$(dirname "$0")/.." && pwd)
draws="${MOE_FIXTURE:-$here/target/debug/moe-rune-fixture}"
[ -x "$draws" ] || { echo "build it first: cargo build -p moe-rune --bin moe-rune-fixture" >&2; exit 1; }
tmp=$(mktemp -d "${TMPDIR:-/tmp}/moe-shots.XXXXXX"); trap 'rm -rf "$tmp"' EXIT
shot() { # scene size name
  for theme in light dark; do
    "$draws" --scene "$1" --theme $theme --at 4 --size "$2" --snap "$tmp/$3-$theme.png" >/dev/null 2>&1
    cwebp -quiet -q 82 -m 6 "$tmp/$3-$theme.png" -o "$to/$3-$theme.webp"
  done
}
shot board 1280x800 board &
shot hub 1280x800 hub &
shot ready 390x844 phone-home &
shot question 390x844 phone-ask &
wait
ffmpeg -loglevel error -y -i "$tmp/board-dark.png" -vf "scale=1200:-1,crop=1200:630:0:0" -q:v 3 "$to/og.jpg"
[ "$(ls "$to" | wc -l)" -ge 9 ] || { echo "a picture did not come" >&2; exit 1; }
du -sh "$to" | cut -f1
