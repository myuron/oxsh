#!/usr/bin/env bash
# ループの現在状態を短く出力する（オーケストレーターと SessionStart フック用）
set -uo pipefail
dir=$(dirname "$0")
"$dir/next-issues.sh" "${1:-3}"
for p in $(gh pr list --state open --limit 50 --json number --jq '.[].number'); do "$dir/pr-state.sh" "$p"; done
