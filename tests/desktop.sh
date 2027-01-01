#!/usr/bin/env bash
# Verify per-user registration and desktop fallback without touching the real menu.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$(mktemp -d)
trap 'rm -rf -- "$dir"' EXIT
export XDG_DATA_HOME="$dir/data"
app_id=io.github.CocktailMC.Lemon
target/debug/lemon --install-desktop
desktop-file-validate "$XDG_DATA_HOME/applications/$app_id.desktop"
test -s "$XDG_DATA_HOME/icons/hicolor/scalable/apps/$app_id.svg"
test -s "$XDG_DATA_HOME/icons/hicolor/48x48/apps/$app_id.png"
cp tests/fixtures/library.json "$dir/lemon.json"
xvfb-run -a -s '-screen 0 1280x800x24' bash -eu -c '
    dir=$1
    unset SDL_VIDEO_DRIVER WAYLAND_SOCKET
    export XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY="$dir/unavailable"
    target/debug/lemon --backend auto --dir "$dir" &
    pid=$!
    cleanup() {
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    }
    trap cleanup EXIT
    for i in {1..80}; do
        kill -0 "$pid"
        if xprop -name "Cocktail Lemon" WM_CLASS 2>/dev/null | grep -Fq "$2"; then
            echo "ok  auto falls back to X11 with the Lemon WM_CLASS"
            exit 0
        fi
        sleep 0.1
    done
    exit 1
' bash "$dir" "$app_id"
