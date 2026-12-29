---
name: posix-check
description: oxsh の挙動を POSIX 仕様と参照シェル（dash）と比べて検証する手順。実装した機能が POSIX 準拠かを確かめるとき、仕様の解釈に迷ったとき、エッジケースを洗い出すときに使う。
argument-hint: [機能名 または issue-number]
---

# POSIX 準拠の確認

対象: $ARGUMENTS

## 手順

1. **仕様の確認**: 対象 issue の「仕様参照」にある POSIX.1-2017 XCU の節を読む（https://pubs.opengroup.org/onlinepubs/9699919799/utilities/V3_chap02.html 、組み込みは https://pubs.opengroup.org/onlinepubs/9699919799/utilities/<name>.html ）。
2. **ケースの洗い出し**: 正常系に加え、次の観点でケースを作る。
   - 空文字列・未設定変数・空白や改行を含む値
   - クォートの有無（`"$x"` と `$x`）
   - エラー時の stderr と終了ステータス
   - 他の機能との組み合わせ（パイプライン内、サブシェル内、関数内、リダイレクト付き）
   - 対話・非対話の違いが仕様にある場合はその両方
3. **比較実行**: 各ケースを dash と oxsh の両方で実行し、stdout・stderr・終了ステータスを比べる。

```sh
nix develop -c dash -c '<script>'; echo "exit=$?"
./target/debug/oxsh -c '<script>'; echo "exit=$?"
```

   エラーメッセージの文言はシェルごとに違ってよい。比べるのは「stderr に出るかどうか」と終了ステータス。
4. **判定**: 差異ごとに、POSIX 上 oxsh が誤りか、実装定義（unspecified / implementation-defined）で許容されるかを判断する。

## 報告形式

```
target: <機能 / issue 番号>
cases: <実行したケース数>
mismatches:
  - script: '<script>'
    dash: <stdout / stderr有無 / exit>
    oxsh: <stdout / stderr有無 / exit>
    verdict: bug | implementation-defined | dash-specific
    spec: <根拠となる節>
suggested_tests: <統合テストに追加すべきケース>
```
