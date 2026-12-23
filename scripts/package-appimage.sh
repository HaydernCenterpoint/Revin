#!/usr/bin/env sh
# Repacks Revin-Linux.tar.gz from package-linux.sh as Revin-Linux.AppImage.
#   sh scripts/package-appimage.sh dist
# Run it on the oldest supported Ubuntu, because libraries of this system go into the file.
# Needs: curl patchelf file
set -e
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$(cd "${1:-dist}" && pwd)"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() {
    curl -fsSL --retry 3 -o "$work/$1" "$2"
    echo "$3  $work/$1" | sha256sum -c - >/dev/null
}

fetch appimagetool https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
fetch runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
chmod +x "$work/appimagetool"

app="$work/Revin.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/lib/xkb" "$app/usr/share/doc/revin"
tar -xzf "$out/Revin-Linux.tar.gz" -C "$app"
mv "$app/revin" "$app/usr/bin/"
mv "$app"/LICENSE-* "$app/usr/share/doc/revin/"

# glibc, ALSA, libxcb and the graphics drivers have to come from the user's system.
ldd "$app/usr/bin/revin" > "$work/libraries"
bundle() {
    path=$(awk -v name="$1" '$1 == name { print $3 }' "$work/libraries")
    install -m 644 "$path" "$2/$1"
    patchelf --set-rpath '$ORIGIN' "$2/$1"
}
for library in libssl.so.3 libcrypto.so.3; do bundle "$library" "$app/usr/lib"; done
for library in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do bundle "$library" "$app/usr/lib/xkb"; done
for package in libssl3 libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1; do
    install -m 644 "/usr/share/doc/$package/copyright" "$app/usr/share/doc/revin/LICENSE-$package.txt"
done
# Not LD_LIBRARY_PATH, which agents and terminals that Revin starts would inherit.
patchelf --set-rpath '$ORIGIN/../lib' "$app/usr/bin/revin"

# An inherited ARGV0 makes zsh start every program under the wrong name, which breaks rustup.
# The system's libxkbcommon comes first: an older one cannot read all of a newer Compose file,
# which accents need. Both of its libraries must have the same version, so it is all or nothing.
cat > "$app/AppRun" <<'APPRUN'
#!/bin/sh
here="${0%/*}"
unset ARGV0 APPDIR APPIMAGE OWD
if [ ! -e /usr/lib64/libxkbcommon-x11.so.0 ] && [ ! -e /usr/lib/x86_64-linux-gnu/libxkbcommon-x11.so.0 ]; then
    export LD_LIBRARY_PATH="$here/usr/lib/xkb${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
exec "$here/usr/bin/revin" "$@"
APPRUN
chmod 755 "$app/AppRun"

ARCH=x86_64 VERSION="$version" APPIMAGE_EXTRACT_AND_RUN=1 "$work/appimagetool" --no-appstream \
    --runtime-file "$work/runtime" "$app" "$out/Revin-Linux.AppImage"
