#!/usr/bin/env bash
# PreCompact: 要約に残すものを指示する（stdout がコンパクションの指示になる）
cat <<'EOF'
要約には次だけを残すこと:
- ユーザーの指示と現在の /goal の条件
- オーケストレーターの場合: 進行中の PR 番号と段階（実装中 / CI 待ち / 検証・レビュー中 / 修正 n 回目）、起動中のサブエージェントと担当 issue、needs-human にした issue と理由
- サブエージェントの場合: 担当 issue、ブランチ名、満たした受け入れ条件、残作業、直近の失敗内容
ログ、diff、テスト出力、ファイルの中身は捨ててよい。状態は GitHub にあり scripts/agent/workflow-status.sh で再取得できる。
EOF
