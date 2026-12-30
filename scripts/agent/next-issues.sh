#!/usr/bin/env bash
# 着手可能な issue を deps.tsv と GitHub の状態から計算する。
# 使い方: next-issues.sh [提案数=3]
# 除外: 進行中 PR があるもの / ラベル needs-human / ラベル blocked（blocked_by の issue がすべて閉じていれば再び候補）
set -uo pipefail
. "$(dirname "$0")/lib.sh"
K=${1:-3}
DEPS="$(dirname "$0")/deps.tsv"
issues=$(gh issue list --state open --limit 500 --json number,labels --jq '.[] | "\(.number) \([.labels[].name] | join(","))"')
prs=$(gh pr list --state open --limit 200 --json number,headRefName,labels --jq '.[] | "\(.number) \(.headRefName) \([.labels[].name] | join(","))"')
declare -A open lab dep area prog parked
while read -r n l; do [ -n "$n" ] && { open[$n]=1; lab[$n]=",$l,"; }; done <<<"$issues"
while read -r p b l; do
  [[ "$b" =~ ^issue-([0-9]+)- ]] || continue
  prog[${BASH_REMATCH[1]}]=$p
  [[ ",$l," == *,needs-human,* ]] && parked[${BASH_REMATCH[1]}]=1
done <<<"$prs"
while IFS=$'\t' read -r n a d; do [[ "$n" =~ ^[0-9]+$ ]] || continue; area[$n]=$a; dep[$n]=$d; done <"$DEPS"
# needs-human の付いた PR は並列の枠に数えず、その area も空いているものとして扱う
busy=","; for n in "${!prog[@]}"; do [ -n "${parked[$n]:-}" ] && continue; busy+="${area[$n]:-?},"; done
ready=(); blocked=(); human=(); unknown=()
for n in $(printf '%s\n' "${!open[@]}" | sort -n); do
  [ -n "${prog[$n]:-}" ] && continue
  [[ "${lab[$n]}" == *,needs-human,* ]] && { human+=("$n"); continue; }
  if [ -z "${area[$n]:-}" ]; then unknown+=("$n"); continue; fi
  ds="${dep[$n]}"
  if [[ "${lab[$n]}" == *,blocked,* ]]; then
    extra=$(gh issue view "$n" --json comments --jq '[.comments[].body | select(test("blocked_by:"))] | last // ""' | grep -Eo '#[0-9]+' | tr -d '#' | paste -sd, -)
    [ -n "$extra" ] && ds="$ds,$extra"
  fi
  ok=1
  for d in ${ds//,/ }; do [ "$d" = "-" ] && continue; [ -n "${open[$d]:-}" ] && { ok=0; break; }; done
  if [ $ok -eq 1 ]; then ready+=("$n"); else blocked+=("$n"); fi
done
suggest=(); used="$busy"
for n in "${ready[@]}"; do
  [ ${#suggest[@]} -ge "$K" ] && break
  [[ "$used" == *",${area[$n]},"* ]] && continue
  suggest+=("$n"); used+="${area[$n]},"
done
inprog=""; for n in $(printf '%s\n' "${!prog[@]}" | sort -n); do inprog+="#$n:PR${prog[$n]} "; done
echo "open: ${#open[@]}"
echo "in_progress: ${inprog:-none}"
echo "ready: ${ready[*]:-none}"
echo "suggest: ${suggest[*]:-none}"
echo "waiting_deps: ${#blocked[@]}"
echo "needs_human: ${human[*]:-none}"
[ ${#unknown[@]} -gt 0 ] && echo "not_in_deps_tsv: ${unknown[*]} (タイトルから依存を判断して deps.tsv に追記すること)"
exit 0
