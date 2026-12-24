# Builds the desktop program for every Linux since glibc 2.31:
#   docker build -t blood-linux-release:0.0.21 packaging/linux
# The start is the same as in deploy/Dockerfile and tools/linux/Dockerfile.desk, on an older Debian.
FROM debian:bullseye-slim
ENV VERSION=0.0.21 WGPU=29.0.1.1 DEBIAN=20260901T000000Z
RUN printf "deb [check-valid-until=no] http://snapshot.debian.org/archive/%s\n" "debian/$DEBIAN bullseye main" "debian-security/$DEBIAN bullseye-security main" > /etc/apt/sources.list; \
    apt-get update -qq && apt-get install -y -qq --no-install-recommends clang-19 lld-19 libc6-dev libgcc-10-dev libstdc++-10-dev ca-certificates git curl unzip patchelf python3 \
      libwayland-dev libfreetype-dev libharfbuzz-dev libfontconfig-dev libxkbcommon-dev libxcb1-dev libxcb-randr0-dev libpulse-dev \
      libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev >/dev/null && rm -rf /var/lib/apt/lists/*
# A computer with an arm64 processor also builds the archive for x64.
RUN [ "$(uname -m)" = x86_64 ] || { dpkg --add-architecture amd64; apt-get update -qq; \
    apt-get install -y -qq --no-install-recommends libc6-dev:amd64 libgcc-10-dev:amd64 libstdc++-10-dev:amd64 \
      libwayland-dev:amd64 libfreetype-dev:amd64 libharfbuzz-dev:amd64 libfontconfig-dev:amd64 libxkbcommon-dev:amd64 libxcb1-dev:amd64 libxcb-randr0-dev:amd64 \
      libglib2.0-dev:amd64 >/dev/null; rm -rf /var/lib/apt/lists/*; }
# For tools/native.sh. ngtcp2 wants a newer cmake than this Debian has.
RUN echo "deb [check-valid-until=no] http://snapshot.debian.org/archive/debian/20240301T000000Z bullseye-backports main" > /etc/apt/sources.list.d/backports.list; \
    apt-get update -qq && apt-get install -y -qq --no-install-recommends make xz-utils >/dev/null && apt-get install -y -qq --no-install-recommends -t bullseye-backports cmake >/dev/null && rm -rf /var/lib/apt/lists/*
RUN ln -s /usr/bin/clang-19 /usr/local/bin/clang; ln -s /usr/bin/ld.lld-19 /usr/local/bin/ld.lld
RUN for d in /usr/include/*-linux-gnu; do cp -rL $d/asm $d/asm.real && rm -r $d/asm && mv $d/asm.real $d/asm; done
RUN set -eu; case $(uname -m) in \
      aarch64) a=arm64 h=6b64e1616218c160e4d42788cf559bff881f454b457e60e7df96f60ffa298870 w=015fcdf1dbae82e614a783cc38017e5399ae0927a889fe9b69c9b664bc61b47a;; \
      x86_64) a=x86_64 h=d04da5052614a835d88a8b8f8e6a49d1a0351bdb8d20b0428f71d397247ab53c w=95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a;; esac; \
    curl -fsSL -o /tmp/b.tgz "https://github.com/anomalyco/blood/releases/download/v$VERSION/blood-$VERSION-linux-$a.tar.gz"; \
    curl -fsSL -o /tmp/w.zip "https://github.com/gfx-rs/wgpu-native/releases/download/v$WGPU/wgpu-linux-$(uname -m)-release.zip"; \
    printf '%s\n' "$h  /tmp/b.tgz" "$w  /tmp/w.zip" | sha256sum -c -; \
    mkdir -p /opt/blood /tmp/w; tar -xzf /tmp/b.tgz -C /opt/blood; ln -s /opt/blood/blood /usr/local/bin/blood; \
    cd /tmp/w; unzip -q ../w.zip; cp -r include/* /usr/local/include/; cp lib/*.so /usr/local/lib/; ldconfig; rm -r /tmp/w /tmp/w.zip /tmp/b.tgz; blood --version; \
    [ "$(uname -m)" = x86_64 ] || { curl -fsSL -o /tmp/w.zip "https://github.com/gfx-rs/wgpu-native/releases/download/v$WGPU/wgpu-linux-x86_64-release.zip"; \
      echo "95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a  /tmp/w.zip" | sha256sum -c -; unzip -q -j /tmp/w.zip 'lib/*.so' -d /usr/local/lib/x86_64-linux-gnu; rm /tmp/w.zip; }
WORKDIR /w
