#!/usr/bin/env bash
# Invoked by package.sh in the isolated Bookworm builder.
set -euo pipefail
cd /src
arch=$(uname -m)
debarch=$(dpkg --print-architecture)
case "$arch:$debarch" in
    x86_64:amd64|aarch64:arm64) ;;
    *) echo "Unsupported builder: $arch/$debarch" >&2; exit 1 ;;
esac
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["package"]["version"])')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Unsupported package version: $version" >&2; exit 1; }
if [[ -n ${LEMON_TAG:-} && "$LEMON_TAG" != "v$version" ]]; then
    echo "The release tag must match Cargo.toml (v$version)" >&2
    exit 1
fi

export TESSEL_LIB_DIR=/cache/native LEMON_BUNDLE=1
cmake -S . -B "$TESSEL_LIB_DIR" -G Ninja -DCMAKE_PREFIX_PATH=/opt/sdl \
    -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=OFF \
    -DCMAKE_BUILD_WITH_INSTALL_RPATH=ON '-DCMAKE_INSTALL_RPATH=$ORIGIN'
cmake --build "$TESSEL_LIB_DIR" --target lemon_ui lemon_native --parallel 4
# GNU ld on aarch64 resolves the indirect SDL dependencies at link time.
# Keep this builder path out of the executable's runtime search path.
cargo rustc --release --locked -j 4 --bin lemon -- -C link-arg=-Wl,-rpath-link,/opt/sdl/lib

# All four installer formats and the dynamic archive share this payload.
id=io.github.CocktailMC.Lemon
work=$(mktemp -d)
root=$work/root
lib=$root/usr/lib/cocktail-lemon
share=$root/usr/share
doc=$share/doc/cocktail-lemon
desktop=$share/applications/$id.desktop
mkdir -p "$root/usr/bin" "$lib/installer" "$doc/teakber/fonts" "$share/applications"
install -m755 "$CARGO_TARGET_DIR/release/lemon" "$lib/lemon"
ln -s ../lib/cocktail-lemon/lemon "$root/usr/bin/cocktail-lemon"
for name in liblemon_ui.so libtessel.so; do
    install -m755 "$TESSEL_LIB_DIR/$name" "$lib/$name"
done
for name in libSDL3.so.0 libSDL3_ttf.so.0; do
    install -m755 "/opt/sdl/lib/$name" "$lib/$name"
    patchelf --set-rpath '$ORIGIN' "$lib/$name"
done
install -m755 "$TESSEL_LIB_DIR/installer/libz.so.1" "$lib/installer/libz.so.1"
strip --strip-unneeded "$lib/lemon" "$lib/"*.so* "$lib/installer/libz.so.1"

# Render every PNG from the same embedded SVG as the native window.
XDG_DATA_HOME="$share" "$lib/lemon" --install-desktop
sed -e "s/@ID@/$id/g" -e 's/@EXEC@/cocktail-lemon/g' packaging/linux/lemon.desktop.in > "$desktop"
desktop-file-validate "$desktop"
install -m644 LICENSE NOTICE README.md /opt/sdl/licenses/*.txt "$doc/"
install -m644 teakber/fonts/OFL.txt "$doc/teakber/fonts/"
install -m644 "$TESSEL_LIB_DIR/_deps/installer_zlib-src/LICENSE" "$doc/zlib.txt"
python3 packaging/linux/notices.py > "$doc/copyright"
touch -d "@$SOURCE_DATE_EPOCH" "$doc/copyright"

bash packaging/linux/portable.sh "$version" "$lib" "$doc" "$work"
if [[ ${PORTABLE_ONLY:-0} == 1 ]]; then
    cd /out
    sha256sum ./*.tar.xz > SHA256SUMS
    exit 0
fi

deb=/out/cocktail-lemon_${version}-1_${debarch}.deb
rpm=/out/cocktail-lemon-$version-1.$arch.rpm
snap=/out/cocktail-lemon_${version}_${debarch}.snap
appimage=/out/Cocktail-Lemon-$version-$arch.AppImage

mkdir "$root/DEBIAN"
sed "s/@VERSION@/$version/g;s/@ARCH@/$debarch/g" packaging/linux/control.in > "$root/DEBIAN/control"
dpkg-deb --root-owner-group -Zxz --build "$root" "$deb"
rm -r "$root/DEBIAN"

rpmbuild -bb --define "_topdir $work/rpmbuild" --define "lemon_version $version" \
    --define "lemon_root $root" packaging/linux/cocktail-lemon.spec
cp "$work/rpmbuild/RPMS/$arch/$(basename "$rpm")" "$rpm"

mkdir -p "$root/meta/gui"
sed "s/@VERSION@/$version/g;s/@ARCH@/$debarch/g" packaging/linux/snap.yaml.in > "$root/meta/snap.yaml"
cp "$share/icons/hicolor/256x256/apps/$id.png" "$root/meta/gui/icon.png"
sed 's|^Icon=.*|Icon=${SNAP}/meta/gui/icon.png|' "$desktop" > "$root/meta/gui/$id.desktop"
snap pack --check-skeleton "$root"
snap pack --compression=xz --filename="$snap" "$root"
rm -r "$root/meta"

# Type 2 AppImage: the pinned ELF runtime followed by an AppDir SquashFS.
cp "$desktop" "$root/$id.desktop"
cp "$share/icons/hicolor/256x256/apps/$id.png" "$root/$id.png"
ln -s "$id.png" "$root/.DirIcon"
ln -s usr/lib/cocktail-lemon/lemon "$root/AppRun"
mksquashfs "$root" "$work/AppDir.squashfs" -noappend -all-root -no-progress -no-xattrs -comp zstd -Xcompression-level 17 -processors 4
cat /opt/appimage-runtime "$work/AppDir.squashfs" > "$appimage"
chmod 755 "$appimage"

bash packaging/linux/verify.sh "$version" "$deb" "$rpm" "$snap" "$appimage"
cd /out
sha256sum ./*.deb ./*.rpm ./*.snap ./*.AppImage ./*.tar.xz > SHA256SUMS
