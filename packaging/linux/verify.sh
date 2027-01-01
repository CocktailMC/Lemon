#!/usr/bin/env bash
# Inspect the actual packages, outside the staging tree. No root, FUSE,
# system snapd service or access to the user's display or profiles required.
set -euo pipefail
trap 'echo "Packaging check failed at line $LINENO: $BASH_COMMAND" >&2' ERR
version=$1 deb=$2 rpm=$3 snap=$4 appimage=$5
work=$(mktemp -d)
cd "$work"
id=io.github.CocktailMC.Lemon
[[ $(dpkg-deb --field "$deb" Version) == "$version-1" ]]
[[ $(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$rpm") == "$version-1" ]]
dpkg-deb --extract "$deb" deb
mkdir rpm
(cd rpm && rpm2cpio "$rpm" | cpio -idm --quiet)
unsquashfs -quiet -no-progress -d snap "$snap"
snap pack --check-skeleton snap
"$appimage" --appimage-extract > /dev/null
[[ $("$appimage" --appimage-extract-and-run --version) == "lemon $version" ]]
XDG_DATA_HOME="$work/menu" "$appimage" --appimage-extract-and-run --install-desktop
grep -Fxq "Exec=\"$appimage\" --appimage-extract-and-run" "menu/applications/$id.desktop"
for pkg in deb rpm snap squashfs-root; do
    lib="$work/$pkg/usr/lib/cocktail-lemon"
    bin="$work/$pkg/usr/bin/cocktail-lemon"
    share="$work/$pkg/usr/share"
    [[ $("$bin" --version) == "lemon $version" ]]
    desktop-file-validate "$share/applications/$id.desktop"
    for file in "$lib/installer/libz.so.1" "$share/icons/hicolor/128x128/apps/$id.png" \
        "$share/doc/cocktail-lemon/"{LICENSE,NOTICE,copyright,teakber/fonts/OFL.txt}; do
        test -s "$file"
    done
    # Each shared object resolves its own direct children using RUNPATH.
    # ldd invokes the loader directly, so give it the resolved ELF path.
    ldd "$lib/lemon" > deps
    if grep -E 'not found|/cache/|/opt/sdl/|/src/' deps; then exit 1; fi
    for name in liblemon_ui.so libtessel.so libSDL3.so.0 libSDL3_ttf.so.0; do
        grep -Fq "$name => $lib/$name " deps
    done
    echo "Verified $pkg: $version"
done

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
' bash "$work/squashfs-root/AppRun" "$id"
