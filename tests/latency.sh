#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build
c++ -std=c++20 -O2 tests/dial_motion.cpp -o build/test-dial
build/test-dial
c++ -std=c++20 -O2 tests/latency.cpp -o build/ui-latency -lX11 -l:libXtst.so.6
xvfb-run -a -s '-screen 0 1280x800x24' bash -eu -c '
    dir=$(mktemp -d build/latency.XXXXXX)
    cp tests/fixtures/library.json "$dir/lemon.json"
    SDL_VIDEO_DRIVER=x11 "${LEMON_BIN:-target/debug/lemon}" --dir "$dir" &
    pid=$!
    cleanup() {
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        rm -rf -- "$dir"
    }
    trap cleanup EXIT
    footprint() {
        echo "$1 (KiB)"
        awk "/^(Rss|Pss|Pss_Anon|SwapPss):/" "/proc/$pid/smaps_rollup"
    }
    sleep 3
    kill -0 "$pid"
    footprint start
    LEMON_TEST_XVFB=1 build/ui-latency
    sleep 1
    footprint end
'
