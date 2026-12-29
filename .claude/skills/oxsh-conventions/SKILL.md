---
name: oxsh-conventions
description: oxsh（Rust製POSIXシェル）の開発規約。環境、ディレクトリ構成、コーディング・テスト規約、完了前チェック、ブランチ・コミット・PRの規約。oxshのコードを書く・テストする・レビューする前に必ず参照する。
user-invocable: false
---

# oxsh 開発規約

## 環境

- ホストは NixOS。開発ツールは flake の devShell にある。`cargo` や `dash` が PATH にない場合は `nix develop -c cargo ...` / `nix develop -c dash ...` で実行する。
- CI（`.github/workflows/ci.yml`）は `nix develop -c` 経由で fmt / clippy / test を、加えて `nix flake check` と `nix build` を実行する。
- POSIX 挙動の参照シェルは **dash** を正とする（`nix develop -c dash -c '...'`）。補助として `bash --posix -c '...'` を使ってよい。両者が食い違う場合は POSIX.1-2017 XCU の記述を優先する。
- 仕様: https://pubs.opengroup.org/onlinepubs/9699919799/utilities/V3_chap02.html

## ディレクトリ構成（目安）

既存の構成があればそれに従う。なければ以下を目安にする。

```
src/main.rs            起動・オプション解析
src/lexer.rs           字句解析
src/parser/            構文解析（ast.rs に AST 定義）
src/expand/            展開（param, tilde, command_subst, arith, field_split, glob, quote_removal）
src/exec/              実行（simple, pipeline, redirect, job, signal）
src/builtins/mod.rs    組み込みレジストリ（名前→関数、特殊組み込みかどうか）
src/builtins/<name>.rs 1ファイル1組み込み
tests/                 統合テスト
```

- 並列開発での衝突を避けるため、issue に関係ないファイルは触らない。共有ファイル（`mod.rs`、組み込みレジストリ、AST）への変更は最小限の追記にとどめる。
- 無関係なリファクタはしない。必要なら別 issue を提案する。

## コーディング

- `unwrap()` / `expect()` / `panic!` はテスト以外で使わない。エラーは `Result` で伝播し、シェルとしてエラーメッセージと終了ステータスに変換する。
- `unsafe` は libc / nix 呼び出しの最小範囲に限定し、`// SAFETY:` コメントを付ける。
- 依存クレートは最小限（`nix`、`libc` は可）。追加した場合は PR 本文に理由を書く。
- エラーメッセージは `oxsh: <対象>: <内容>` の形式で stderr に出す。

## テスト

- ユニットテスト: 各モジュールの `#[cfg(test)] mod tests`。
- 統合テスト: `tests/` 以下で、ビルドした `oxsh` に `-c '<script>'` を渡し、stdout・stderr・終了ステータスを検証する。テスト名かコメントに issue 番号を入れる（例: `fn issue_11_pipeline_exit_status()`）。
- 期待値は推測で書かず、dash で実際に実行して確認する。
- issue の受け入れ条件 1 つにつき、少なくとも 1 つのテストを書く。

## 完了前チェック（すべて通ること）

```
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Git / GitHub

- ブランチ名: `issue-<番号>-<英語kebab-caseの短名>`（例: `issue-11-pipeline`）
- コミットメッセージ: `<type>(<scope>): <要約> (#<番号>)`。type は feat / fix / test / refactor / docs / chore。
- PR タイトルはコミットと同形式。本文には `Closes #<番号>`、受け入れ条件ごとの結果、実行したチェックの結果を書く。
- `main` へ直接 push しない。PR のマージはしない（人間が行う）。
