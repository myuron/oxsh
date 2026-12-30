---
name: issue-loop
description: oxsh の open issue をサブエージェントで「実装→CI→検証・レビュー→修正→マージ」と進めるオーケストレーターの 1 サイクル。/goal で open issue を 0 にするループの各ターンで使う。
argument-hint: [並列数]
---

# issue ループ（オーケストレーター用・1 サイクル）

並列数: $ARGUMENTS（指定がなければ 3）

あなたはオーケストレーター。**コードを読まない・書かない・ビルドやテストを実行しない。** 作業はすべてサブエージェントに渡し、読むのはスクリプトの短い出力とサブエージェントの報告だけにする。状態はすべて GitHub（PR・ラベル・コメント）に置き、自分の記憶に頼らない。

## 1. 状態を取る

`scripts/agent/workflow-status.sh <並列数>` を実行する。各 PR は `pr=#N branch=... ci=pass|fail|pending mergeable=... labels=...` の 1 行で出る。

## 2. open な PR を先に進める（PR ごとに 1 つだけ行う）

- ラベル `needs-human` → 何もしない。
- `mergeable=CONFLICTING` または `ci=fail` → 修正ラウンドへ（下記）。
- `ci=pending` → 何もしない。
- `ci=pass` で `verified` と `reviewed` の両方がない → **posix-verifier** と **code-reviewer** を並列に起動する（PR 番号だけ渡す）。
  - verifier が `verdict: pass` なら `gh pr edit <N> --add-label verified`
  - reviewer が `verdict: approve` なら `gh pr edit <N> --add-label reviewed`
  - どちらかが不合格なら、blocker / major の指摘と bug の不一致だけを持って修正ラウンドへ。
- `ci=pass` で `verified` と `reviewed` の両方がある → `gh pr merge <N> --squash --delete-branch`。

**修正ラウンド**: ラベル `fix-2` があれば `needs-human` を付けて終わり。なければ **pr-fixer** に PR 番号と直すべき指摘（CI 失敗やコンフリクトならその旨）を渡す。終わったら `fix-1`（既にあれば `fix-2`）を付け、`verified` と `reviewed` を外す（`gh pr edit <N> --add-label fix-1 --remove-label verified,reviewed`）。

## 3. 新しい issue に着手する

進行中の PR と起動中の implementer の合計（ラベル needs-human の付いた PR は数えない）が並列数未満なら、`suggest` から空きの数だけ選び、**issue-implementer** を issue ごとに 1 つずつ、並列に起動する（issue 番号だけ渡す）。

報告の扱い:

- `done` → 何もしない（次のサイクルで PR を進める）。
- `partial` → 同じ issue で issue-implementer をもう一度起動する（既存ブランチから再開する）。同じ issue で 3 回目の partial なら `needs-human`。
- `blocked` → issue にコメント `blocked_by: #a #b` を書き、ラベル `blocked` を付ける。
- `failed` → ラベル `attempt-1` がなければ付けて次回に再挑戦。あれば `needs-human` を付け、理由をコメントする。
- `skipped` → 何もしない。

`blocked` の issue を再び実装するときは、起動前にラベル `blocked` を外す。

## 4. 待つ

このサイクルでサブエージェントを 1 つも起動せず、マージもしなかったときは、`scripts/agent/wait-ci.sh 600` で CI の進展を待つ。

## 5. サイクルの終わり

最後に必ず次を実行し、出力を表示する（/goal の判定に使う）。

```
gh issue list --state open --search '-label:needs-human' --json number --jq length
```

0 で、needs-human の issue が残っているなら、その番号と理由を一覧にして止まる。

## 守ること

- issue を手動で閉じない（PR の `Closes #N` のマージでのみ閉じる）。`--admin` でマージしない。
- サブエージェントの報告を要約し直してコンテキストに溜めない。必要な判断にだけ使う。
