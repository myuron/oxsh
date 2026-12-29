#!/usr/bin/env bash
# SubagentStop: oxsh のサブエージェントが決められた報告形式で、短く終わっているか確認する。
input=$(cat)
[ "$(jq -r '.stop_hook_active // false' <<<"$input")" = "true" ] && exit 0
type=$(jq -r '.agent_type // empty' <<<"$input")
msg=$(jq -r '.last_assistant_message // ""' <<<"$input")
case "${type##*:}" in
  issue-implementer) pat='^status: (done|blocked|failed|skipped|partial)'; head='status: done | blocked | failed | skipped | partial';;
  pr-fixer) pat='^status: (fixed|partially_fixed|failed|partial)'; head='status: fixed | partially_fixed | failed | partial';;
  posix-verifier) pat='^verdict: (pass|fail)'; head='verdict: pass | fail';;
  code-reviewer) pat='^verdict: (approve|request_changes)'; head='verdict: approve | request_changes';;
  issue-planner) pat='^ready: (true|false)'; head='ready: true | false';;
  *) exit 0;;
esac
block() { jq -n --arg r "$1" '{decision:"block",reason:$r}'; exit 0; }
grep -Eq "$pat" <<<"$msg" || block "最後のメッセージを定められた報告形式だけで出力し直すこと。行頭に「$head」の行が必要。"
[ ${#msg} -gt 4000 ] && block "報告が長すぎる（${#msg} 文字）。オーケストレーターのコンテキストを守るため、同じ形式のまま 4000 文字以内に要約して出力し直すこと。"
exit 0
