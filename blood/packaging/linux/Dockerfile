# Builds the desktop program for every Linux since glibc 2.31:
#   docker build -t blood-linux-release:0.0.21 -f packaging/linux/Dockerfile tools/linux
# The start is the same as in tools/linux/Dockerfile and Dockerfile.desk, on an older Debian.
FROM debian:bullseye-slim
ENV VERSION=0.0.21 WGPU=29.0.1.1 DEBIAN=20260901T000000Z
RUN printf "deb [check-valid-until=no] http://snapshot.debian.org/archive/%s\n" "debian/$DEBIAN bullseye main" "debian-security/$DEBIAN bullseye-security main" > /etc/apt/sources.list; \
    apt-get update -qq && apt-get install -y -qq --no-install-recommends clang-19 lld-19 libc6-dev libgcc-10-dev libstdc++-10-dev ca-certificates git curl unzip patchelf python3 \
      libwayland-dev libfreetype-dev libharfbuzz-dev libfontconfig-dev libxkbcommon-dev libxcb1-dev libxcb-randr0-dev >/dev/null && rm -rf /var/lib/apt/lists/*
RUN ln -s /usr/bin/clang-19 /usr/local/bin/clang; ln -s /usr/bin/ld.lld-19 /usr/local/bin/ld.lld
RUN cd /usr/include/$(uname -m)-linux-gnu && cp -rL asm asm.real && rm -r asm && mv asm.real asm
RUN set -eu; case $(uname -m) in \
      aarch64) a=arm64 h=6b64e1616218c160e4d42788cf559bff881f454b457e60e7df96f60ffa298870 w=015fcdf1dbae82e614a783cc38017e5399ae0927a889fe9b69c9b664bc61b47a;; \
      x86_64) a=x86_64 h=d04da5052614a835d88a8b8f8e6a49d1a0351bdb8d20b0428f71d397247ab53c w=95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a;; esac; \
    curl -fsSL -o /tmp/b.tgz "https://github.com/anomalyco/blood/releases/download/v$VERSION/blood-$VERSION-linux-$a.tar.gz"; \
    curl -fsSL -o /tmp/w.zip "https://github.com/gfx-rs/wgpu-native/releases/download/v$WGPU/wgpu-linux-$(uname -m)-release.zip"; \
    printf '%s\n' "$h  /tmp/b.tgz" "$w  /tmp/w.zip" | sha256sum -c -; \
    mkdir -p /opt/blood /tmp/w; tar -xzf /tmp/b.tgz -C /opt/blood; ln -s /opt/blood/blood /usr/local/bin/blood; \
    cd /tmp/w; unzip -q ../w.zip; cp -r include/* /usr/local/include/; cp lib/*.so /usr/local/lib/; ldconfig; rm -r /tmp/w /tmp/w.zip /tmp/b.tgz; blood --version
WORKDIR /w
