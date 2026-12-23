# Our Linux test machine: docker build -t blood-linux:0.0.20 tools/linux
# For another version change VERSION and both hashes (they stand in the release notes and in SHA256SUMS.txt).
FROM debian:trixie-slim
ENV VERSION=0.0.20
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends clang lld libc6-dev libgcc-14-dev libstdc++-14-dev ca-certificates git curl >/dev/null && rm -rf /var/lib/apt/lists/*
RUN set -eu; case $(dpkg --print-architecture) in \
      arm64) a=arm64 h=0a743a752bc9577bb88f3b4a73ca159025f5397d893754c868adaec1799b280c;; \
      amd64) a=x86_64 h=84c56ebaf9043debfb346ecb1e1463bfe58f95ad533884f2b26b890d7d7d91c7;; esac; \
    curl -fsSL -o /tmp/b.tgz "https://github.com/anomalyco/blood/releases/download/v$VERSION/blood-$VERSION-linux-$a.tar.gz"; \
    echo "$h  /tmp/b.tgz" | sha256sum -c -; mkdir -p /opt/blood; tar -xzf /tmp/b.tgz -C /opt/blood; rm /tmp/b.tgz; ln -s /opt/blood/blood /usr/local/bin/blood; blood --version
WORKDIR /w
