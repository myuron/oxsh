---
name: next-issue
description: oxsh の open issue、進行中の PR、依存関係から、次に着手できる issue と並列に進めてよい組み合わせを出す。「次に何をやる？」と聞かれたときや、ループでタスクを選ぶときに使う。
argument-hint: [提案数]
---

# 次に着手する issue を選ぶ

`scripts/agent/next-issues.sh $ARGUMENTS` を実行し、その出力をそのまま使う。自分で issue 一覧を全件読まない。

出力の意味:

- `ready`: 依存がすべて閉じていて、進行中の PR がなく、needs-human でない issue
- `suggest`: ready のうち、互いに、また進行中の PR とも `area` が重ならないもの（並列実行してよい）
- `in_progress`: issue と PR の対応
- `needs_human`: ループでは扱わない issue
- `not_in_deps_tsv`: 依存表にない issue。タイトルから依存と area を判断し、`scripts/agent/deps.tsv` に追記する PR を作る

依存表は `scripts/agent/deps.tsv`（`issue<TAB>area<TAB>依存`）。実装中に依存の誤りが分かったら、issue にコメント `blocked_by: #a #b` を書き、ラベル `blocked` を付ける。次回からスクリプトがその依存も考慮する。
