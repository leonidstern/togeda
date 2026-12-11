# A Linux box for building and running the Togeda app (crates/app with `native`) on a Mac or anywhere with Docker.
# The same packages as CI's linux-app job (.github/workflows/ci.yml). Software Vulkan (lavapipe) and Xvfb let the
# window run with no screen or GPU.
#   docker build -t togeda-linux tooling/linux
#   docker run --rm -it -v "$PWD":/src -v togeda-linux-target:/src/target togeda-linux
FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential clang cmake ninja-build pkg-config git curl ca-certificates \
      libfontconfig-dev libfreetype-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev libxcb1-dev \
      libvulkan1 mesa-vulkan-drivers libssl-dev libzstd-dev libasound2-dev \
      xvfb xauth xdotool imagemagick python3 \
    && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.0 --no-modify-path \
    && chmod -R a+w /usr/local/cargo /usr/local/rustup
WORKDIR /src
