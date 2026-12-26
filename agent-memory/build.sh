#!/usr/bin/env bash
# Builds on Windows without Visual Studio, using Blood and llvm-mingw from the tools folder.
#   ./build.sh            check, test and build dist/agent-memory.exe
#   ./build.sh test -k x  run any other blood command with the same setup
set -euo pipefail
cd "$(dirname "$0")"
tools="${BUILD_TOOLS:-$(cygpath -u "$LOCALAPPDATA")/DevinRust/tools}"
mingw="$(ls -d "$tools"/llvm-mingw-*-x86_64 | tail -1)"
kit=.blood/link
if [ ! -f "$kit/lib/msvcrt.lib" ]; then
    mkdir -p "$kit/bin" "$kit/lib"
    cp "$mingw/bin/ld.lld.exe" "$kit/bin/lld-link.exe"
    cp "$mingw"/bin/lib*.dll "$kit/bin/"
    for n in kernel32 synchronization bcrypt ws2_32 ucrt advapi32 user32 shell32 ntdll; do
        cp "$mingw/x86_64-w64-mingw32/lib/lib$n.a" "$kit/lib/$n.lib"
    done
    cp "$mingw/x86_64-w64-mingw32/lib/libvcruntime140.a" "$kit/lib/vcruntime.lib"
    for n in oldnames legacy_stdio_definitions; do "$mingw/bin/llvm-ar.exe" rcs "$kit/lib/$n.lib"; done
    "$mingw/bin/clang.exe" --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c tools/crt.c -o "$kit/crt.obj"
    "$mingw/bin/clang.exe" --target=x86_64-pc-windows-msvc -c tools/chkstk.s -o "$kit/chkstk.obj"
    "$mingw/bin/llvm-ar.exe" rcs "$kit/lib/msvcrt.lib" "$kit/crt.obj" "$kit/chkstk.obj"
fi
export PATH="$PWD/$kit/bin:$tools/blood-0.0.22/bin:$PATH"
export BLOOD_CC="$(cygpath -w "$mingw/bin/clang.exe")" LIB="$(cygpath -w "$PWD/$kit/lib")"
if [ $# -gt 0 ]; then exec blood "$@"; fi
blood check
blood test
mkdir -p dist
blood build memory.main -o dist/agent-memory.exe
