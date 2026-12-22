#!/usr/bin/env sh
# Packs a release binary with its desktop entry and the licenses into Revin-Linux.tar.gz.
#   sh scripts/package-linux.sh target/release/revin dist
set -e
root="$(dirname "$0")/.."
out="${2:-dist}"
stage="$out/revin-linux"
mkdir -p "$stage"
cp "${1:-target/release/revin}" "$stage/revin"
cp "$root/scripts/revin.desktop" "$stage/"
cp "$root/assets/models/LICENSE" "$stage/LICENSE-models.txt"
cp "$root/assets/FLUENT-ICONS-LICENSE" "$stage/LICENSE-fluent-icons.txt"
cp "$root/assets/LUCIDE-ANIMATED-LICENSE" "$stage/LICENSE-lucide-animated.txt"
cp "$root/assets/MATERIAL-ICON-THEME-LICENSE" "$stage/LICENSE-material-icon-theme.txt"
tar -czf "$out/Revin-Linux.tar.gz" -C "$stage" .
rm -r "$stage"
