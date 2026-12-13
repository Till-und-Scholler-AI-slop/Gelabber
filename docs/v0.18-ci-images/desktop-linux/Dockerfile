# syntax=docker/dockerfile:1
# GEL-589 measurement (docs/v0.18-ci-images-measurement.md): core-linux's build and test packages.
FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates git curl jq sudo build-essential cmake lld \
    ninja-build python3-venv xvfb xauth mesa-vulkan-drivers gdb pipewire wireplumber pipewire-pulse \
    pulseaudio-utils xdg-desktop-portal libpipewire-0.3-dev gstreamer1.0-plugins-base \
    gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly gstreamer1.0-libav python3-gi \
 && rm -rf /var/lib/apt/lists/*
