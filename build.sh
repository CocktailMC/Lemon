#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")"
git submodule update --init vendor/Tessel
cmake -S . -B build/lemon -DBUILD_TESTING=OFF -DCMAKE_BUILD_TYPE=Release "$@"
cmake --build build/lemon --target lemon_ui lemon_native -j 3
cargo build --locked
