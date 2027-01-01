#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build
c++ -std=c++20 -O2 tests/window.cpp -o build/window-check -lX11 -l:libXtst.so.6
xvfb-run -a -s '-screen 0 1440x900x24' bash -eu -c '
    dir=$(mktemp -d)
    mkdir "$dir/.icewm"
    printf "ShowTaskBar=0\nSmartPlacement=0\nCenterLarge=1\n" >"$dir/.icewm/preferences"
    HOME="$dir" icewm --replace >"$dir/icewm.log" 2>&1 &
    wm=$!
    cleanup() {
        if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; fi
        kill "$wm" 2>/dev/null || true
        wait || true
        rm -rf -- "$dir"
    }
    trap cleanup EXIT
    sleep 1
    kill -0 "$wm" || { cat "$dir/icewm.log"; exit 1; }
    cp tests/fixtures/library.json "$dir/lemon.json"
    unset WAYLAND_SOCKET
    bin=${LEMON_BIN:-target/debug/lemon}
    WAYLAND_DISPLAY="$dir/unavailable" SDL_VIDEO_DRIVER=wayland "$bin" --backend x11 --dir "$dir" &
    pid=$!
    sleep 2
    kill -0 "$pid"
    LEMON_TEST_XVFB=1 build/window-check
    wait "$pid"
    pid=
    "$bin" --dir "$dir" --profiles | grep -q "\"download_source\":\"bmclapi\""
    echo "ok  BMCLAPI preference survives restart"
'
