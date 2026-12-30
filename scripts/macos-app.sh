#!/usr/bin/env sh
# Wraps a release binary into "Revin.app" so macOS can launch it from Finder and asks
# for microphone access (voice calls) with a proper explanation.
#   ./scripts/macos-app.sh target/release/revin dist
# With a name as the third argument it also makes dist/<name>.zip and dist/<name>.dmg.
set -e
root="$(dirname "$0")/.."
binary="${1:-target/release/revin}"
out="${2:-dist}"
name="$3"
app="$out/Revin.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/revin"
cp "$root/assets/models/LICENSE" "$app/Contents/Resources/LICENSE-models.txt"
cp "$root/assets/FLUENT-ICONS-LICENSE" "$app/Contents/Resources/LICENSE-fluent-icons.txt"
cp "$root/assets/LUCIDE-ANIMATED-LICENSE" "$app/Contents/Resources/LICENSE-lucide-animated.txt"
cp "$root/assets/MATERIAL-ICON-THEME-LICENSE" "$app/Contents/Resources/LICENSE-material-icon-theme.txt"
cp "$root/assets/TONAL-LICENSE" "$app/Contents/Resources/LICENSE-tonal.txt"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
icons="$work/revin.iconset"
mkdir "$icons"
for size in 16 32 128 256; do
    sips -z $size $size "$root/assets/revin.png" --out "$icons/icon_${size}x${size}.png" >/dev/null
done
for size in 16 128; do
    double=$((size * 2))
    sips -z $double $double "$root/assets/revin.png" --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/revin.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Revin</string>
  <key>CFBundleDisplayName</key><string>Revin</string>
  <key>CFBundleIdentifier</key><string>com.haydern.revin</string>
  <key>CFBundleExecutable</key><string>revin</string>
  <key>CFBundleIconFile</key><string>revin</string>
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

if [ -n "$name" ]; then
    ditto -c -k --keepParent "$app" "$out/$name.zip"
    mkdir "$work/disk"
    ditto "$app" "$work/disk/Revin.app"
    ln -s /Applications "$work/disk/Applications"
    # The disk image tool is sometimes busy on shared machines.
    for try in 1 2 3 4 5; do
        hdiutil create -volname Revin -srcfolder "$work/disk" -ov -format UDZO "$out/$name.dmg" && break
        [ "$try" = 5 ] && exit 1
        sleep 5
    done
    echo "Built $out/$name.zip and $out/$name.dmg"
fi
