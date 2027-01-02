#!/usr/bin/env bash
# Run in COPR's network-enabled source chroot. Binary builds are offline.
set -euo pipefail
out=$(realpath -m "${1:-dist/copr}")
mkdir -p "$out"
cd "$(dirname "$0")/.."
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["package"]["version"])')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
epoch=$(git log -1 --format=%ct)
revision=$(git rev-parse --short=10 HEAD)
git submodule update --init -- vendor/Tessel
root="$work/cocktail-lemon-$version"
mkdir -p "$root/.cargo"
cp .copr/el-sdl.sh "$root/"
tar --exclude=.git -cf - Cargo.toml Cargo.lock build.rs CMakeLists.txt *.hpp teakber.cpp \
    LICENSE NOTICE README.md src teakber packaging/linux vendor/Tessel tests \
    | tar -xf - -C "$root"
(
    cd "$root"
    cargo vendor --locked --versioned-dirs crates > .cargo/config.toml
    test -s .cargo/config.toml
    cargo metadata --frozen --format-version 1 >/dev/null
    for url in https://github.com/madler/zlib/releases/download/v1.4/zlib-1.4.tar.gz \
               https://zlib.net/fossils/zlib-1.4.tar.gz; do
        curl --proto '=https' --proto-redir '=https' -fsSL --retry 3 --max-time 120 "$url" -o zlib.tar.gz && break
    done
    echo '02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584  zlib.tar.gz' | sha256sum -c -
    mkdir zlib
    tar -xzf zlib.tar.gz -C zlib --strip-components=1
    rm zlib.tar.gz

    # EL binary chroots lack some SDL3 and shader compiler packages.
    fetch() {
        curl --proto '=https' --proto-redir '=https' -fsSL --retry 4 --max-time 240 "$1" -o "$2"
        echo "$3  $2" | sha256sum -c -
    }
    source packaging/linux/sdl-sources.sh
    for name in SDL SDL_ttf; do
        mkdir "$name"
        tar -xzf "$name.tar.gz" --strip-components=1 -C "$name"
        rm "$name.tar.gz"
    done
    for stage in vert frag; do
        shader=vendor/Tessel/src/shaders/gui.$stage
        glslc -O -mfmt=num "$shader" -o "$shader.inc"
    done
)
tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner \
    -C "$work" -cf - "cocktail-lemon-$version" | gzip -n -1 > "$root.tar.gz"
sed -e "s/@VERSION@/$version/g" -e "s/@RELEASE@/2.$epoch.git$revision/g" \
    .copr/cocktail-lemon.spec.in > "$work/cocktail-lemon.spec"
rpmbuild -bs --define "_topdir $work/rpmbuild" --define "_sourcedir $work" \
    --define "_srcrpmdir $out" "$work/cocktail-lemon.spec"
