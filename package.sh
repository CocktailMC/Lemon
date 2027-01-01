#!/usr/bin/env bash
# Build all four Linux packages without installing packaging tools on the host.
set -euo pipefail
cd "$(dirname "$0")"
if [[ $(uname -m) != x86_64 ]]; then
    echo 'Linux packaging currently requires an x86_64 builder.' >&2
    exit 1
fi
engine=${CONTAINER_ENGINE:-}
if [[ -z "$engine" ]]; then
    if command -v podman >/dev/null; then engine=podman; else engine=docker; fi
fi
command -v "$engine" >/dev/null || { echo 'Install Podman or Docker first.' >&2; exit 1; }
git submodule update --init -- vendor/Tessel
image=localhost/cocktail-lemon-tools:bookworm
"$engine" build -t "$image" packaging/linux
mkdir -p build/packages/cache dist
work=$(mktemp -d "$PWD/build/packages/job.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/src" "$work/out"
# Do not send the user's game files, .git credentials or host build tree.
tar --exclude=.git -cf - Cargo.toml Cargo.lock build.rs CMakeLists.txt *.hpp teakber.cpp \
    LICENSE NOTICE README.md src teakber packaging/linux vendor/Tessel tests/fixtures/library.json \
    | tar -xf - -C "$work/src"
"$engine" run --rm -v "$work/src:/src:ro,Z" -v "$work/out:/out:Z" \
    -v "$PWD/build/packages/cache:/cache:Z" -w /src \
    -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target \
    -e LEMON_TAG="${LEMON_TAG:-}" \
    -e SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
    "$image" bash packaging/linux/build.sh
cp -R "$work/out/." dist/
(cd dist && sha256sum --check SHA256SUMS)
