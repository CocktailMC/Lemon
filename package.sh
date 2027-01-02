#!/usr/bin/env bash
# Build portable archives and, by default, all four Linux installer formats.
set -euo pipefail
cd "$(dirname "$0")"
case "$*" in
    "") portable_only=0 ;;
    --bare) portable_only=1 ;;
    *) echo "Usage: ./package.sh [--bare]" >&2; exit 2 ;;
esac
arch=$(uname -m)
if [[ $arch != x86_64 && $arch != aarch64 ]]; then
    echo 'Linux packaging currently requires an x86_64 or aarch64 builder.' >&2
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
# Each run relabels its private cache mount on SELinux hosts. Do not let a
# second builder change the label while the first one is still compiling.
exec 9>build/packages/cache.lock
flock 9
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
    -e PORTABLE_ONLY="$portable_only" \
    -e SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
    "$image" bash packaging/linux/build.sh
out=dist
if [[ $portable_only == 1 ]]; then out=dist/bare; fi
if [[ $arch == aarch64 ]]; then out="$out/$arch"; fi
mkdir -p "$out"
cp -R "$work/out/." "$out/"
(cd "$out" && sha256sum --check SHA256SUMS)
