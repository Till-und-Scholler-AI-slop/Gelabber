# The server with its web client. The context is the whole repository: the fonts are outside of blood/.
#   docker build -f blood/deploy/Dockerfile .
# The first stage alone is our Linux test machine:
#   docker build -t blood-linux:0.0.21 --target toolchain - < deploy/Dockerfile
# For another version of Blood change VERSION and both hashes (they stand in the release notes and in SHA256SUMS.txt).
ARG DEBIAN=debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
FROM ${DEBIAN} AS toolchain
ENV VERSION=0.0.21
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends clang lld libc6-dev libgcc-14-dev libstdc++-14-dev ca-certificates git curl cmake make xz-utils >/dev/null && rm -rf /var/lib/apt/lists/*
RUN set -eu; case $(dpkg --print-architecture) in \
      arm64) a=arm64 h=6b64e1616218c160e4d42788cf559bff881f454b457e60e7df96f60ffa298870;; \
      amd64) a=x86_64 h=d04da5052614a835d88a8b8f8e6a49d1a0351bdb8d20b0428f71d397247ab53c;; esac; \
    curl -fsSL -o /tmp/b.tgz "https://github.com/anomalyco/blood/releases/download/v$VERSION/blood-$VERSION-linux-$a.tar.gz"; \
    echo "$h  /tmp/b.tgz" | sha256sum -c -; mkdir -p /opt/blood; tar -xzf /tmp/b.tgz -C /opt/blood; rm /tmp/b.tgz; ln -s /opt/blood/blood /usr/local/bin/blood; blood --version
WORKDIR /w

FROM toolchain AS build
COPY blood/ blood/
COPY web/src/fonts/ web/src/fonts/
WORKDIR /w/blood
ENV BLOOD_WASM_LD=/usr/bin/wasm-ld
RUN blood pkg fetch && tools/native.sh && tools/build.sh gelabber.main && tools/web.sh demo && strip .out/gelabber

FROM ${DEBIAN}
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates >/dev/null && rm -rf /var/lib/apt/lists/* && \
    useradd --uid 1000 --no-create-home gelabber && install -d -o gelabber -m 700 /data /backups
COPY --from=build /w/blood/.out/gelabber /usr/local/bin/gelabber
COPY --from=build /w/blood/.out/web /srv/web
ENV GELABBER_ADDRESS=0.0.0.0:8080 GELABBER_DATA=/data GELABBER_WEB=/srv/web GELABBER_BACKUPS=/backups
USER gelabber
VOLUME ["/data", "/backups"]
EXPOSE 8080
# Bash opens the connection itself, so that the image needs no program for it.
HEALTHCHECK --interval=30s --start-interval=1s --start-period=60s --timeout=5s \
    CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/8080 && printf 'GET /ready HTTP/1.1\\r\\nHost: localhost\\r\\nConnection: close\\r\\n\\r\\n' >&3 && read -r _ code _ <&3 && [ \"$code\" = 200 ]"]
CMD ["gelabber"]
