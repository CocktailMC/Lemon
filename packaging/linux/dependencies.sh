#!/usr/bin/env bash
# Run inside the build image. Pin all non-distribution downloads.
set -euo pipefail
mkdir -p /opt/sdl/licenses
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
fetch() {
    curl --proto '=https' --proto-redir '=https' -fsSL --retry 4 --connect-timeout 15 --max-time 240 "$1" -o "$2"
    echo "$3  $2" | sha256sum --check
}

arch=$(uname -m)
case "$arch" in
    x86_64) hash=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
    aarch64) hash=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
    *) exit 1 ;;
esac
fetch "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch" /opt/appimage-runtime "$hash"
source /opt/sdl-sources.sh
build_sdl() {
    local name=$1
    shift
    mkdir "$name"
    tar -xzf "$name.tar.gz" --strip-components=1 -C "$name"
    cmake -S "$name" -B "$name-build" -G Ninja -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX=/opt/sdl -DCMAKE_INSTALL_LIBDIR=lib \
        -DCMAKE_PREFIX_PATH=/opt/sdl -DBUILD_SHARED_LIBS=ON \
        -DCMAKE_C_FLAGS_RELEASE="-Os -DNDEBUG -ffunction-sections -fdata-sections" "$@"
    cmake --build "$name-build" --parallel 4
    cmake --install "$name-build" --strip
    install -m644 "$name/LICENSE.txt" "/opt/sdl/licenses/$name.txt"
}
build_sdl SDL -DSDL_TEST_LIBRARY=OFF -DSDL_TESTS=OFF -DSDL_STATIC=ON -DSDL_STATIC_PIC=ON \
    -DSDL_X11=ON -DSDL_WAYLAND=ON -DSDL_VULKAN=ON -DSDL_AUDIO=OFF \
    -DSDL_HAPTIC=OFF -DSDL_JOYSTICK=OFF -DSDL_SENSOR=OFF -DSDL_CAMERA=OFF -DSDL_GPU=OFF
for driver in X11 WAYLAND; do
    grep -q "^#define SDL_VIDEO_DRIVER_$driver 1" SDL-build/include-config-*/build_config/SDL_build_config.h
done
build_sdl SDL_ttf -DSDLTTF_SAMPLES=OFF -DSDLTTF_PLUTOSVG=OFF -DSDLTTF_VENDORED=OFF
cmake -S SDL_ttf -B SDL_ttf-static -G Ninja -DCMAKE_BUILD_TYPE=MinSizeRel \
    -DCMAKE_PREFIX_PATH=/opt/sdl -DBUILD_SHARED_LIBS=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
    -DSDLTTF_SAMPLES=OFF -DSDLTTF_PLUTOSVG=OFF -DSDLTTF_VENDORED=OFF
cmake --build SDL_ttf-static --target SDL3_ttf-static --parallel 4
install -m644 SDL_ttf-static/libSDL3_ttf.a /opt/sdl/lib/
test -s /opt/sdl/lib/libSDL3.a
