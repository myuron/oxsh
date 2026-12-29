#!/usr/bin/env bash
# fmt(自動適用) / clippy / test を実行し、要約と失敗箇所だけを出力する
set -uo pipefail
. "$(dirname "$0")/lib.sh"
cd "$ROOT"
log=$(mktemp -d)
fail=0
if run cargo fmt --all >"$log/fmt" 2>&1; then echo "fmt: ok (applied)"; else echo "fmt: FAIL"; tail -n 20 "$log/fmt"; fail=1; fi
if run cargo clippy --all-targets --locked -q -- -D warnings >"$log/clippy" 2>&1; then
  echo "clippy: ok"
else
  echo "clippy: FAIL"; grep -E '^(error|warning)' -A8 "$log/clippy" | head -n 80; fail=1
fi
if run cargo test --locked -q >"$log/test" 2>&1; then
  n=$(grep -Eo '[0-9]+ passed' "$log/test" | awk '{s+=$1} END{print s+0}')
  echo "test: ok ($n passed)"
else
  echo "test: FAIL"
  grep -E "^error|panicked at|FAILED|^---- " "$log/test" | head -n 40
  echo "--- tail ---"; tail -n 25 "$log/test"
  fail=1
fi
echo "full logs: $log"
exit $fail
