#!/usr/bin/env bash
# Run after the regular executable and shared objects have been staged.
set -euo pipefail
trap 'echo "Portable check failed at line $LINENO: $BASH_COMMAND" >&2' ERR
version=$1 lib=$2 doc=$3 work=$4
export SDL_STATIC_LIB_DIR=/opt/sdl/lib
cargo build --locked --release --features static-sdl -j 4
arch=$(uname -m)
filters=()
if [[ $arch == x86_64 ]]; then filters=(--x86); fi
for variant in dynamic static; do
    name="cocktail-lemon-$version-linux-$arch-$variant"
    dir="$work/$name"
    mkdir "$dir"
    if [[ $variant == dynamic ]]; then
        cp -a "$lib/." "$dir/"
    else
        install -m755 "$CARGO_TARGET_DIR/release/lemon" "$dir/lemon"
    fi
    cp -a "$doc" "$dir/licenses"
    archive="/out/$name.tar.xz"
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" \
        -C "$work" -cf - "$name" | xz -T1 "${filters[@]}" --lzma2=preset=9e > "$archive"
    # Verify the archive as downloaded, relocated outside the build and staging trees.
    check=$(mktemp -d)
    tar -xJf "$archive" -C "$check"
    cd "$check/$name"
    [[ $(./lemon --version) == "lemon $version" ]]
    test -s licenses/copyright
    ldd "$PWD/lemon" | tee "$check/linked"
    if grep -E 'not found|/cache/|/src/|/opt/sdl/' "$check/linked"; then exit 1; fi
    if [[ $variant == static ]]; then
        if grep -E 'liblemon_ui|libtessel|libSDL3' "$check/linked"; then exit 1; fi
        [[ $(find . -type f -executable | wc -l) == 1 ]]
    else
        for library in liblemon_ui.so libtessel.so libSDL3.so.0 libSDL3_ttf.so.0; do
            grep -Fq "$library => $PWD/$library " "$check/linked"
        done
        test -s installer/libz.so.1
    fi
    bash /src/packaging/linux/window.sh "$PWD/lemon"
    stat -c "$variant %n %s bytes" ./lemon "$archive"
    # HMCL 3.17.3's published JAR. Compare full archives and the actual ELFs,
    # so moving libraries between the two cannot conceal a size regression.
    for artifact in ./lemon "$archive"; do
        if (( $(stat -c%s "$artifact") >= 11655810 )); then
            echo "Size limit exceeded: $variant $artifact" >&2
            exit 1
        fi
    done
    cd /src
done
