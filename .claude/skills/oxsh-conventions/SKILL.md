---
name: oxsh-conventions
description: oxsh（Rust製POSIXシェル）の開発規約。環境、構成、コーディング・テスト規約、出力の扱い（コンテキスト節約）、完了前チェック、Git/PR 規約。oxsh のコードを書く・テストする・レビューする前に参照する。
user-invocable: false
---

# oxsh 開発規約

## 環境

- NixOS。`cargo` や `dash` が PATH にない場合は `nix develop -c <cmd>` で実行する（`scripts/agent/*.sh` は自動でそうする）。
- 参照シェルは **dash**。dash と POSIX.1-2017 XCU が食い違う場合は仕様を優先する。
- CI（`.github/workflows/ci.yml`）: fmt / clippy / test、`nix flake check`、`nix build`。

## 構成（既存の構成があればそれに従う）

`src/lexer.rs` / `src/parser/`（`ast.rs`）/ `src/expand/` / `src/exec/` / `src/builtins/mod.rs`（レジストリ）+ `src/builtins/<name>.rs`（1ファイル1組み込み）/ `tests/`（統合テスト）

- issue に関係ないファイルは触らない。共有ファイル（`mod.rs`、レジストリ、AST）は最小限の追記にとどめる。
- 1ファイル 600 行を超えそうなら分割する（読む側のコンテキストを節約するため）。

## コーディング

- テスト以外で `unwrap()` / `expect()` / `panic!` を使わない。エラーは `Result` で伝播し、`oxsh: <対象>: <内容>` を stderr に出して終了ステータスに変換する。
- `unsafe` は libc / nix 呼び出しの最小範囲に限定し、`// SAFETY:` を付ける。依存クレートは最小限（`nix`、`libc` は可）。追加したら PR 本文に理由を書く。

## テスト

- ユニットテストは各モジュールの `#[cfg(test)]`、統合テストは `tests/` で `oxsh -c '<script>'` の stdout・stderr・終了ステータスを検証する。テスト名に issue 番号を入れる（例: `issue_11_pipeline_exit_status`）。
- 期待値は推測で書かず、`scripts/agent/posix-compare.sh '<script>'` で dash の挙動を確かめてから書く。

## 出力の扱い（コンテキストを 40% 未満に保つ）

- ビルド・テストは `scripts/agent/check.sh` で実行する（fmt を自動適用し、要約と失敗箇所だけを出す）。`cargo` を直接実行して全ログを読まない。
- ファイルは全体を読まず、`rg -n` で場所を特定してから必要な範囲だけ読む。
- diff は `gh pr diff <N> --name-only` で一覧を見てから、必要なファイルだけ `gh pr diff <N> -- <path>` 相当（`git diff origin/main...HEAD -- <path>`）で読む。
- コンテキスト警告（フックからの通知）を受けたら、その指示に従う。

## 完了前チェック

`scripts/agent/check.sh` が exit 0 になること。

## Git / GitHub

- ブランチ: `issue-<番号>-<英語kebab短名>`。コミット: `<type>(<scope>): <要約> (#<番号>)`（type: feat / fix / test / refactor / docs / chore）。
- PR タイトルはコミットと同形式。本文に `Closes #<番号>`、受け入れ条件ごとの結果、チェック結果を書く。
- `main` へ直接 push しない。force push しない。issue を手動で閉じない。
- サブエージェントは PR をマージ・クローズしない。マージはオーケストレーターが issue-loop の条件を満たしたときだけ行う。
