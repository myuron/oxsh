#!/usr/bin/env bash
# open PR のうち ci=pending のものが1つ以上 pending でなくなるまで待つ（最大 ${1:-600} 秒）。
set -uo pipefail
dir=$(dirname "$0"); limit=${1:-600}; start=$(date +%s)
snap() { for p in $(gh pr list --state open --limit 50 --json number --jq '.[].number'); do "$dir/pr-state.sh" "$p"; done; }
before=$(snap | grep -c 'ci=pending' || true)
[ "$before" -eq 0 ] && { echo "no pending CI"; snap; exit 0; }
while [ $(( $(date +%s) - start )) -lt "$limit" ]; do
  sleep 30
  now=$(snap | grep -c 'ci=pending' || true)
  [ "$now" -lt "$before" ] && break
done
snap
