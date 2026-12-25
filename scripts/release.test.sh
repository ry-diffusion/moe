#!/usr/bin/env bash
# Tests release.sh's bump logic (run by moe-core's tests).
set -euo pipefail
source "$(dirname "$0")/release.sh"
check() { [[ $1 == "$2" ]] || { echo "expected $2, got $1" >&2; exit 1; }; }
check "$(next_version 2026.11.0.0 patch 2026.11)" 2026.11.1.0
check "$(next_version 2026.11.1.3 patch 2026.11)" 2026.11.2.0
check "$(next_version 2026.11.1.0 minor 2026.11)" 2026.11.1.1
check "$(next_version 2026.11.4.2 patch 2026.12)" 2026.12.0.0
check "$(next_version 2026.11.4.2 minor 2027.1)" 2027.1.0.0
check "$(next_version 2026.11.0.0 bogus 2026.11 2>/dev/null || echo fail)" fail

# Two bumps in a throwaway repo: each commit changes VERSION and nothing else (a version in Cargo.toml duplicates every build, card #1135).
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/scripts"; cp "$(dirname "${BASH_SOURCE[0]}")/release.sh" "$tmp/scripts/"
printf '%s\n' "$(date +%Y.%m | sed 's/\.0*/./').4.0" >"$tmp/VERSION"
printf '[workspace.package]\nversion = "0.0.0"\n' >"$tmp/Cargo.toml"
g() { git -C "$tmp" -c user.name=t -c user.email=t@example.com -c commit.gpgsign=false "$@"; }
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com
g init -q; g add -A; g commit -qm start
for want in 5.0 6.0; do
  bash "$tmp/scripts/release.sh" patch --no-tag >/dev/null
  check "$(cut -d. -f3- "$tmp/VERSION")" "$want"
  check "$(g diff --name-only HEAD~1)" VERSION
done

# On a detached HEAD (Moe tests an integrate's merge on one, MOE-1180) it refuses and changes nothing.
g checkout -q --detach
before=$(g rev-parse HEAD)
said=$(bash "$tmp/scripts/release.sh" patch --no-tag 2>&1 && echo "it did not refuse" || true)
[[ $said == "HEAD is on no branch"* ]] || { echo "release.sh on a detached HEAD: $said" >&2; exit 1; }
check "$(g rev-parse HEAD)$(g status --porcelain)" "$before"
