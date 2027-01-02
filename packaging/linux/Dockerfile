FROM docker.io/library/rust:1.95-slim-bookworm

# Build against glibc 2.36 and GCC 12. The host supplies its own GPU driver.
RUN apt-get -o Acquire::Retries=3 update && DEBIAN_FRONTEND=noninteractive \
    apt-get install -y --no-install-recommends \
    ca-certificates curl g++ make cmake ninja-build pkg-config glslc libvulkan-dev \
    libfreetype-dev libharfbuzz-dev libwayland-dev wayland-protocols libxkbcommon-dev \
    libx11-dev libxext-dev libxcursor-dev libxi-dev libxfixes-dev libxrandr-dev \
    libxrender-dev libxss-dev libxtst-dev libegl-dev libdbus-1-dev \
    dpkg-dev rpm cpio squashfs-tools snapd patchelf desktop-file-utils \
    xz-utils fontconfig fonts-wqy-microhei mesa-vulkan-drivers xvfb xauth x11-utils \
    && rm -rf /var/lib/apt/lists/*

COPY dependencies.sh sdl-sources.sh /opt/
RUN bash /opt/dependencies.sh
