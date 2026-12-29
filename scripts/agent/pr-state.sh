#!/usr/bin/env bash
# PR の状態を1行で出力する。使い方: pr-state.sh <PR番号>
set -uo pipefail
gh pr view "$1" --json number,headRefName,mergeable,labels,statusCheckRollup --jq '
  (.statusCheckRollup // []) as $c |
  (if ($c|length)==0 then "pending"
   elif any($c[]; (.conclusion // .state) as $s | $s=="FAILURE" or $s=="ERROR" or $s=="CANCELLED" or $s=="TIMED_OUT") then "fail"
   elif any($c[]; (.status // "COMPLETED") != "COMPLETED") then "pending"
   else "pass" end) as $ci |
  "pr=#\(.number) branch=\(.headRefName) ci=\($ci) mergeable=\(.mergeable) labels=\([.labels[].name]|join(",")|if .=="" then "-" else . end)"'
