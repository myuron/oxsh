#!/usr/bin/env bash
# PostToolUse: 直近の API 使用量からコンテキスト使用率を求め、閾値を超えたら作業を区切るよう指示する。
# 上限 40%。25% / 32% / 37% で段階的に警告する（同じ段階では1回だけ）。
input=$(cat)
tp=$(jq -r '.transcript_path // empty' <<<"$input")
aid=$(jq -r '.agent_id // empty' <<<"$input")
sid=$(jq -r '.session_id // "x"' <<<"$input")
size=$(jq -r '.context_window.context_window_size // 1000000' <<<"$input")
f="$tp"
if [ -n "$aid" ] && [ -f "${tp%.jsonl}/subagents/agent-$aid.jsonl" ]; then f="${tp%.jsonl}/subagents/agent-$aid.jsonl"; fi
[ -f "$f" ] || exit 0
used=$(tail -n 400 "$f" | jq -R -r 'fromjson? | select(.type=="assistant") | .message.usage | select(.) | ((.input_tokens//0)+(.cache_creation_input_tokens//0)+(.cache_read_input_tokens//0)+(.output_tokens//0))' 2>/dev/null | tail -n1)
[ -n "$used" ] || exit 0
pct=$(( used * 100 / size ))
level=0
[ "$pct" -ge 25 ] && level=1
[ "$pct" -ge 32 ] && level=2
[ "$pct" -ge 37 ] && level=3
st="${TMPDIR:-/tmp}/oxsh-ctx"; mkdir -p "$st"; sf="$st/$sid-${aid:-main}"
prev=$(cat "$sf" 2>/dev/null || echo 0)
echo "$level" >"$sf"
[ "$level" -gt "$prev" ] || exit 0
if [ -n "$aid" ]; then
  case $level in
    1) msg="コンテキスト使用率 ${pct}%（上限40%）。以降はファイル全体の読み込みや長いログ出力を避け、rg -n と範囲指定の読み込みに絞ること。";;
    2) msg="コンテキスト使用率 ${pct}%（上限40%）。いまの作業単位を終えたら、WIP をコミットして push し、報告形式の status を partial にして残作業を notes に書き、終了すること。";;
    3) msg="コンテキスト使用率 ${pct}%（上限40%）。新しい作業を始めず、直ちに WIP をコミットして push し、status: partial で報告して終了すること。";;
  esac
else
  case $level in
    1) msg="コンテキスト使用率 ${pct}%（上限40%）。オーケストレーターは報告以外の長い出力を読まないこと。";;
    2) msg="コンテキスト使用率 ${pct}%（上限40%）。調査や確認もサブエージェントに任せ、自分では出力を読まないこと。";;
    3) msg="コンテキスト使用率 ${pct}%（上限40%）。まもなく自動コンパクションされる。状態は GitHub にあり scripts/agent/workflow-status.sh で再取得できるので、そのまま続行してよい。";;
  esac
fi
jq -n --arg m "$msg" '{hookSpecificOutput:{hookEventName:"PostToolUse",additionalContext:$m}}'
