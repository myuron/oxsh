---
name: implement-issue
description: oxsh の GitHub issue を 1 件、テスト駆動で実装して PR を作成する手順。途中で止めた（partial）作業の再開も含む。「issue #N を実装して」と頼まれたとき、または issue-implementer エージェントが使う。
argument-hint: [issue-number]
---

# issue を実装する

対象: $ARGUMENTS

## 手順

1. `gh issue view <N> --json number,title,body,state` で内容を取得する。closed なら `status: skipped`。
2. 依存の確認: `rg` で前提機能（`scripts/agent/deps.tsv` の依存 issue）が main にあるか確かめる。なければ実装せず `status: blocked` と `blocked_by` を報告する。
3. ブランチ: `git fetch origin` のあと、`git ls-remote --heads origin 'issue-<N>-*'` で既存ブランチを探す。
   - あれば `git switch -c <branch> --track origin/<branch>` で続きから作業し、`git merge origin/main` で最新化する。
   - なければ `git switch -c issue-<N>-<slug> origin/main`。
4. テストを先に書く: 受け入れ条件ごとに失敗するテストを書く。期待値は `scripts/agent/posix-compare.sh` で dash の挙動を確認する。
5. 実装: テストが通る最小の実装をし、整理する。issue の範囲外は実装しない（必要なら最小限のスタブにして notes に書く）。
6. チェック: `scripts/agent/check.sh` が exit 0 になるまで直す。同じ失敗を 3 回直せなければ、WIP をコミット・push して `status: failed`。
7. コミットして `git push -u origin HEAD`。PR がなければ `gh pr create --base main` で作る（本文に `Closes #<N>`、受け入れ条件のチェックリスト、チェック結果）。あれば push だけでよい。
8. 報告する。

## 途中で止めるとき

コンテキスト警告で終了を指示されたら、その時点の作業をコミット・push し（テストが失敗していてもよい。コミットメッセージに `wip` と書く）、PR は作らずに `status: partial` で報告する。

## 報告形式（これ以外の文章を付けない。4000 文字以内）

```
status: done | blocked | failed | skipped | partial
issue: #<N>
branch: <ブランチ名>
pr: <URL または none>
tests: <追加したテスト名と結果の要約>
blocked_by: <依存 issue 番号。なければ none>
notes: <仕様上の判断、dash との差異、残作業>
```
