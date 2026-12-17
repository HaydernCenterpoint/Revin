#!/usr/bin/env sh
# Builds Devin Rust on macOS and Linux, like build.cmd does on Windows.
#   ./build.sh                     run the app
#   ./build.sh build --release     build target/release/devin-rust
#   ./build.sh test                run the tests
# Linux needs: pkg-config libasound2-dev libssl-dev libgtk-3-dev libxkbcommon-dev libwayland-dev
set -e
cd "$(dirname "$0")"
if [ "$#" -eq 0 ]; then
  exec cargo run --locked
fi
exec cargo "$@"
