#!/usr/bin/env bash
# Builds RSCode (https://github.com/rokartur/rscode) from source into Devin Rust's IDE runtime folder.
set -euo pipefail

SOURCE_DIR="${1:-${TMPDIR:-/tmp}/rscode-source}"
if [[ "$(uname -s)" == "Darwin" ]]; then
  OUT_DIR="${2:-$HOME/Library/Application Support/DevinRust/rscode}"
else
  OUT_DIR="${2:-${XDG_DATA_HOME:-$HOME/.local/share}/DevinRust/rscode}"
fi

if [[ ! -d "$SOURCE_DIR/.git" ]]; then
  git clone --depth 1 https://github.com/rokartur/rscode.git "$SOURCE_DIR"
else
  git -C "$SOURCE_DIR" pull --ff-only
fi

if [[ ! -d "$SOURCE_DIR/upstream/.git" ]]; then
  git clone --branch 1.151.0 --depth 1 https://github.com/microsoft/vscode "$SOURCE_DIR/upstream"
fi
(cd "$SOURCE_DIR/upstream" && npx -y pnpm@12.26.0 install && npx -y pnpm@12.26.0 run compile)
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
if [[ -f "$SCRIPT_DIR/../assets/rscode-devin-ai/letterpress.svg" ]]; then
  cp -f "$SCRIPT_DIR/../assets/rscode-devin-ai/letterpress.svg" "$SOURCE_DIR/native/crates/app/src/workbench/letterpress.svg"
fi
(cd "$SOURCE_DIR" && bun port/tools/build/build-exthost)
(cd "$SOURCE_DIR/native" && cargo gc build --release -p app)

mkdir -p "$OUT_DIR"
cp -f "$SOURCE_DIR/native/target/release/rscode" "$OUT_DIR/rscode"
echo "Installed source-built RSCode into $OUT_DIR"
