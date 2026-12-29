---
name: posix-check
description: oxsh の挙動を POSIX 仕様と dash と比べて検証する手順。実装した機能の準拠確認、仕様の解釈、エッジケースの洗い出しに使う。
argument-hint: [機能名 または issue-number]
---

# POSIX 準拠の確認

対象: $ARGUMENTS

1. 仕様: issue の「仕様参照」の節を読む。シェル言語は https://pubs.opengroup.org/onlinepubs/9699919799/utilities/V3_chap02.html 、組み込みは `.../utilities/<name>.html`。ページ全体を読まず、該当節だけを確認する。
2. ケースの洗い出し: 正常系に加え、空文字列・未設定変数・空白や改行を含む値、クォートの有無、エラー時の stderr と終了ステータス、他機能との組み合わせ（パイプライン・サブシェル・関数・リダイレクト）。
3. 比較: ケースを `%%` だけの行で区切ったファイルに書き、`scripts/agent/posix-compare.sh -f <file>` で実行する（ファイルはスクラッチ領域か `/tmp` に置き、リポジトリに入れない）。出力は不一致だけなので、そのまま判定に使う。
4. 判定: エラーメッセージの文言の違いは問わない。不一致ごとに、oxsh の誤り（bug）か、仕様上の実装定義（implementation-defined）か、dash 固有（dash-specific）かを判断する。

## 報告形式

```
target: <機能 / issue 番号>
cases: <ケース数>
mismatches:
  - script: '<script>'
    dash: <stdout / stderr有無 / exit>
    oxsh: <stdout / stderr有無 / exit>
    verdict: bug | implementation-defined | dash-specific
    spec: <根拠の節>
suggested_tests: <統合テストに追加すべきケース>
```
