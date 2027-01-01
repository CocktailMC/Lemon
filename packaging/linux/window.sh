#!/usr/bin/env bash
set -euo pipefail
work=$(mktemp -d)
id=io.github.CocktailMC.Lemon
# Exercise a native packaged window, including the bundled SDL video backend.
export HOME="$work/home" XDG_RUNTIME_DIR="$work/runtime"
mkdir -m700 "$HOME" "$XDG_RUNTIME_DIR"
cp /src/tests/fixtures/library.json "$HOME/lemon.json"
xvfb-run -a -s '-screen 0 1280x800x24' bash -eu -c '
    "$1" --backend x11 --dir "$HOME" &
    pid=$!
    trap "kill $pid 2>/dev/null || true; wait $pid 2>/dev/null || true" EXIT
    for i in {1..150}; do
        kill -0 "$pid"
        if xprop -name "Cocktail Lemon" WM_CLASS 2>/dev/null | grep -Fq "$2"; then
            echo "Verified packaged launcher window"
            exit 0
        fi
        sleep 0.1
    done
    exit 1
' bash "$1" "$id"
