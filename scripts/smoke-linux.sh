#!/usr/bin/env bash
# Start the real app on an isolated desktop with no real credentials or project.
set -euo pipefail
binary="$(realpath "${1:?Pass the Devin Rust desktop binary}")"
tmp="$(mktemp -d)"
pid=
cleanup() {
    if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
    rm -rf -- "$tmp"
}
trap cleanup EXIT
mkdir -p "$tmp/config" "$tmp/data" "$tmp/project" "$tmp/no-tools"
# A minimal PATH prevents finding Devin; it also keeps this offline smoke test
# from discovering or starting configured MCP servers or Git commands.
(
    cd "$tmp/project"
    exec env -i HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" \
        DISPLAY="${DISPLAY:?Run under Xvfb or an X11 display}" XAUTHORITY="${XAUTHORITY:-}" \
        WINIT_UNIX_BACKEND=x11 PATH="$tmp/no-tools" LIBGL_ALWAYS_SOFTWARE=1 "$binary"
) >"$tmp/app.log" 2>&1 &
pid=$!
for ((i = 0; i < 100; i++)); do
    if ! kill -0 "$pid" 2>/dev/null; then cat "$tmp/app.log" >&2; exit 1; fi
    if xwininfo -root -tree 2>/dev/null | grep -F '"Devin Rust"' >/dev/null; then
        printf '%s\n' "Devin Rust opened its desktop window."
        exit 0
    fi
    sleep 0.15
done
cat "$tmp/app.log" >&2
printf '%s\n' "Devin Rust did not open its desktop window." >&2
exit 1
