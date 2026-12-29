#!/usr/bin/env bash
# dash と oxsh で同じスクリプトを実行し、stdout / stderr の有無 / 終了ステータスを比較する。
# 使い方: posix-compare.sh 'script' ['script' ...]
#         posix-compare.sh -f cases.txt   (ケースは "%%" だけの行で区切る)
# 一致したケースは数だけ、不一致は要点だけを出力する。
set -uo pipefail
. "$(dirname "$0")/lib.sh"
cd "$ROOT"
cases=()
if [ "${1:-}" = "-f" ]; then
  buf=""
  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$line" = "%%" ]; then cases+=("$buf"); buf=""; else buf+="$line"$'\n'; fi
  done <"$2"
  [ -n "$buf" ] && cases+=("$buf")
else
  cases=("$@")
fi
[ "${#cases[@]}" -eq 0 ] && { echo "usage: $0 'script' ... | -f file" >&2; exit 2; }
run cargo build -q 2>&1 | tail -n 30
OXSH="$ROOT/target/debug/oxsh"
[ -x "$OXSH" ] || { echo "build failed: $OXSH not found"; exit 2; }
DASH=$(command -v dash || run sh -c 'command -v dash')
[ -x "$DASH" ] || { echo "dash not found"; exit 2; }
one() { # $1=shell $2=script $3=outprefix
  local d; d=$(mktemp -d); ( cd "$d" && timeout 5 "$1" -c "$2" >"$3.out" 2>"$3.err" </dev/null ); echo $? >"$3.code"; rm -rf "$d"
}
short() { head -c 200 "$1" | awk '{printf "%s\\n", $0}'; }
tmp=$(mktemp -d); mism=0; i=0
for s in "${cases[@]}"; do
  i=$((i+1))
  one "$DASH" "$s" "$tmp/d"; one "$OXSH" "$s" "$tmp/o"
  de=$([ -s "$tmp/d.err" ] && echo yes || echo no); oe=$([ -s "$tmp/o.err" ] && echo yes || echo no)
  if cmp -s "$tmp/d.out" "$tmp/o.out" && [ "$(cat "$tmp/d.code")" = "$(cat "$tmp/o.code")" ] && [ "$de" = "$oe" ]; then continue; fi
  mism=$((mism+1))
  echo "MISMATCH #$i: $(printf '%s' "$s" | head -c 200 | awk '{printf "%s\\n", $0}')"
  echo "  dash: exit=$(cat "$tmp/d.code") stderr=$de stdout=$(short "$tmp/d.out")"
  echo "  oxsh: exit=$(cat "$tmp/o.code") stderr=$oe stdout=$(short "$tmp/o.out")"
  [ "$oe" = yes ] && echo "  oxsh stderr: $(short "$tmp/o.err")"
done
rm -rf "$tmp"
echo "cases=$i mismatches=$mism"
[ "$mism" -eq 0 ]
