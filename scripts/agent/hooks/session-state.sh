#!/usr/bin/env bash
# SessionStart(compact|resume): ループの状態を再注入する
s=$(timeout 25 "$(dirname "$0")/../workflow-status.sh" 2>/dev/null) || exit 0
jq -n --arg s "$s" '{hookSpecificOutput:{hookEventName:"SessionStart",additionalContext:("oxsh ワークフローの現在状態（scripts/agent/workflow-status.sh の出力）:\n" + $s)}}'
