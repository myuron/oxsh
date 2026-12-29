# shellcheck shell=bash
# 共通: リポジトリルートと、cargo/dash を devShell 経由で実行するラッパー
ROOT=$(git rev-parse --show-toplevel 2>/dev/null || pwd)
run() {
  if command -v cargo >/dev/null 2>&1; then "$@"; else nix develop "$ROOT" -c "$@" 2> >(grep -v "Git tree .* is dirty" >&2); fi
}
