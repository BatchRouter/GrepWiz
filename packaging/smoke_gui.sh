#!/usr/bin/env bash
set -euo pipefail

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -m 700 "$scratch/runtime"
cp "$1" "$scratch/grepwiz-desktop"

# Without -noreset, Xvfb restarts after each xdotool call and can cut off the starting app.
env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
    XDG_CACHE_HOME="$scratch/cache" XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data" \
    XDG_RUNTIME_DIR="$scratch/runtime" XDG_STATE_HOME="$scratch/state" WINIT_UNIX_BACKEND=x11 \
    LIBGL_ALWAYS_SOFTWARE=1 dbus-run-session -- xvfb-run -a -s "-screen 0 1280x920x24 -noreset -nolisten tcp" bash -se -- "$1" "$scratch/grepwiz-desktop" <<'SMOKE'
open_window() (
    "$@" &
    app=$!
    trap 'kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true' EXIT
    for ((attempt = 0; attempt < 120; attempt++)); do
        kill -0 "$app"
        if xdotool search --all --onlyvisible --pid "$app" --name . >/dev/null 2>&1; then
            printf '%s opened its desktop window.\n' "$1"
            exit 0
        fi
        sleep 0.25
    done
    printf 'Timed out waiting for a desktop window from %s.\n' "$1" >&2
    exit 1
)
open_window "$1" desktop
open_window "$2"
SMOKE
