---
name: implement-issue
description: oxsh の GitHub issue を 1 件、テスト駆動で実装して PR を作成する手順。「issue #N を実装して」と頼まれたとき、または issue-implementer エージェントが使う。
argument-hint: [issue-number]
---

# issue を実装する

対象 issue: $ARGUMENTS

規約は oxsh-conventions スキルに従う。

## 手順

1. **内容の取得**: `gh issue view <番号> --json number,title,body,state,labels`。closed なら何もせず `status: skipped` で報告する。
2. **重複の確認**: `gh pr list --state open --search "<番号> in:body"` などで、同じ issue の PR がないか確認する。あればその PR の状況を報告して終了する。
3. **依存の確認**: この機能が前提とする機能（例: パイプラインには単純コマンド実行が必要）がまだ `main` にない場合は、実装せずに `status: blocked` と依存 issue 番号を報告する。依存関係の目安は next-issue スキルの依存表を見る。
4. **ブランチ作成**: `git fetch origin` のあと `git switch -c issue-<番号>-<slug> origin/main`。同名ブランチがリモートにあれば、それを取り込んで続きから作業する。
5. **テストを先に書く**: 受け入れ条件ごとに、まず失敗するテストを書く。期待値は dash で実際に確認する。
6. **実装**: テストが通る最小の実装をし、そのあと整理する。issue の範囲外の機能は実装しない（必要なら最小限のスタブにとどめ、PR 本文に書く）。
7. **完了前チェック**: `cargo fmt --all -- --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test` がすべて通るまで直す。3 回直しても通らない場合は `status: failed` で原因を報告する。
8. **コミットと PR**: 規約の形式でコミットし、`git push -u origin HEAD`、`gh pr create --base main --title ... --body ...`。本文には `Closes #<番号>`、受け入れ条件ごとの結果（チェックリスト）、チェック結果を書く。
9. **報告**: 下の形式で報告する。

## 報告形式

```
status: done | blocked | failed | skipped
issue: #<番号>
branch: <ブランチ名>
pr: <PR の URL または none>
tests: <追加したテスト名と結果>
blocked_by: <依存 issue 番号の一覧。なければ none>
notes: <仕様上の判断、dash との差異、未対応事項>
```
