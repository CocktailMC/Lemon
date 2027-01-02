#!/usr/bin/env bash
# Build private static SDL libraries for EL. Keep system font and Vulkan libraries.
set -euo pipefail
prefix=$1
jobs=$2
build_sdl() {
    local name=$1
    shift
    cmake -S "$name" -B "$name-build" -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_LIBDIR=lib \
        -DCMAKE_PREFIX_PATH="$prefix" -DBUILD_SHARED_LIBS=OFF \
        -DCMAKE_POSITION_INDEPENDENT_CODE=ON "$@"
    cmake --build "$name-build" --parallel "$jobs"
    cmake --install "$name-build"
}
build_sdl SDL -DSDL_SHARED=OFF -DSDL_STATIC=ON -DSDL_STATIC_PIC=ON \
    -DSDL_X11_XSCRNSAVER=OFF -DSDL_TEST_LIBRARY=OFF -DSDL_TESTS=OFF -DSDL_X11=ON -DSDL_WAYLAND=ON \
    -DSDL_VULKAN=ON -DSDL_AUDIO=OFF -DSDL_HAPTIC=OFF -DSDL_JOYSTICK=OFF \
    -DSDL_SENSOR=OFF -DSDL_CAMERA=OFF -DSDL_GPU=OFF
for driver in X11 WAYLAND; do
    grep -q "^#define SDL_VIDEO_DRIVER_$driver 1" SDL-build/include-config-*/build_config/SDL_build_config.h
done
build_sdl SDL_ttf -DSDLTTF_SAMPLES=OFF -DSDLTTF_PLUTOSVG=OFF -DSDLTTF_VENDORED=OFF
