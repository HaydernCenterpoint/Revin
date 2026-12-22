#!/usr/bin/env sh
# Wraps a release binary into "Revin.app" so macOS can launch it from Finder and asks
# for microphone access (voice calls) with a proper explanation.
#   ./scripts/macos-app.sh target/release/revin dist
set -e
binary="${1:-target/release/revin}"
out="${2:-dist}"
app="$out/Revin.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$(dirname "$0")/../Cargo.toml" | head -n 1)

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/revin"
cp "$(dirname "$0")/../assets/models/LICENSE" "$app/Contents/Resources/LICENSE-models.txt"
cp "$(dirname "$0")/../assets/FLUENT-ICONS-LICENSE" "$app/Contents/Resources/LICENSE-fluent-icons.txt"
cp "$(dirname "$0")/../assets/LUCIDE-ANIMATED-LICENSE" "$app/Contents/Resources/LICENSE-lucide-animated.txt"
cp "$(dirname "$0")/../assets/MATERIAL-ICON-THEME-LICENSE" "$app/Contents/Resources/LICENSE-material-icon-theme.txt"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Revin</string>
  <key>CFBundleDisplayName</key><string>Revin</string>
  <key>CFBundleIdentifier</key><string>com.haydern.revin</string>
  <key>CFBundleExecutable</key><string>revin</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Revin uses the microphone for voice calls with Devin.</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
# Ad-hoc signature so Apple Silicon Macs run it; the app is not notarized.
codesign --force --deep --sign - "$app"
codesign --verify --strict "$app"
echo "Built $app"
