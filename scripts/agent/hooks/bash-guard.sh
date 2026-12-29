#!/usr/bin/env bash
# PreToolUse(Bash|REPL): ループを壊す・ゴールをごまかす操作を拒否する。
input=$(cat)
cmd=$(jq -r '.tool_input.command // .tool_input.code // ""' <<<"$input")
aid=$(jq -r '.agent_id // empty' <<<"$input")
deny() { jq -n --arg r "$1" '{hookSpecificOutput:{hookEventName:"PreToolUse",permissionDecision:"deny",permissionDecisionReason:$r}}'; exit 0; }
grep -Eq 'gh +issue +(close|delete)' <<<"$cmd" && deny "issue は PR の Closes #N がマージされたときだけ閉じる。閉じるべき issue があれば、ラベル needs-human を付けて理由をコメントし、人間に任せること。"
grep -Eq 'gh +pr +merge.*--admin' <<<"$cmd" && deny "--admin でのマージは禁止（CI やレビューを迂回するため）。"
grep -Eq 'git +push.*(\s-f\b|--force)' <<<"$cmd" && deny "force push は禁止。git merge origin/main で取り込んでから通常の push をすること。"
if [ -n "$aid" ]; then
  grep -Eq 'gh +pr +(merge|close)' <<<"$cmd" && deny "サブエージェントは PR をマージ・クローズしない。報告に結果を書いて終了すること。"
  grep -Eq 'git +push.*(\smain\b|:main\b|HEAD:refs/heads/main)' <<<"$cmd" && deny "main へは push しない。issue ブランチに push すること。"
  grep -Eq 'git +(switch|checkout) +main\b.*&&.*git +commit' <<<"$cmd" && deny "main でコミットしない。"
fi
exit 0
