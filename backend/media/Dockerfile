# syntax=docker/dockerfile:1
FROM rust:1.100.0-slim-trixie@sha256:6f14b2b4b278ec0d50aa1d69541c304ce0f95e0f6268487aa9924af1c2e9aebe AS toolchain

# The pinned cargo-nextest of .github/workflows/scripts/install-nextest.sh,
# for the image's architecture: x86_64 in CI, aarch64 on Apple Silicon.
# Checked by sha256sum, not ADD --checksum: Docker's legacy builder, which
# builds where buildx is missing, ignores that flag.
FROM toolchain AS nextest
ADD https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.149/cargo-nextest-0.9.149-x86_64-unknown-linux-musl.tar.gz \
    /tmp/nextest/x86_64.tar.gz
ADD https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.149/cargo-nextest-0.9.149-aarch64-unknown-linux-musl.tar.gz \
    /tmp/nextest/aarch64.tar.gz
RUN cd /tmp/nextest \
    && printf '%s  %s\n' \
        d65c7f14bcb5c1566d1ecd534c5da8dedb81ba58586e478b0ab81c877d2bd8ad x86_64.tar.gz \
        533c9b431c2bb1dcb216e02e474263db0cdcd556373b72cc34830fb417058a6b aarch64.tar.gz \
    | sha256sum -c - \
    && tar -xzf "$(uname -m).tar.gz" --no-same-owner -C /usr/local/bin cargo-nextest \
    && cargo nextest --version

FROM toolchain AS base
COPY backend/build/debian-snapshot.sources /etc/apt/sources.list.d/debian.sources
COPY backend/build/rust-build-ca.sh /tmp/rust-build-ca.sh
# true trusts the chain crates.io presents (a TLS-inspecting proxy); never in CI.
ARG TRUST_PRESENTED_CRATES_CA=false
RUN sh /tmp/rust-build-ca.sh
ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
    SSL_CERT_DIR=/etc/ssl/certs \
    CURL_CA_BUNDLE=/etc/ssl/certs/ca-certificates.crt \
    CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt \
    CARGO_NET_RETRY=3
# The SDK's pinned planus code generator invokes rustfmt during compilation.
RUN rustup component add --toolchain 1.100.0 rustfmt && rustfmt --version
COPY backend/build/mediasoup-build-tools.py backend/build/mediasoup-build-tools.lock.json \
    backend/build/mediasoup-debian-build-tools.lock.tsv backend/build/install-mediasoup-debian-build-tools.sh \
    /opt/gelabber-native-bootstrap/
# Python and compiler packages are selected from Debian 13; native Python
# wheels are hash-verified, then all upstream pip calls use only that wheelhouse.
RUN sh /opt/gelabber-native-bootstrap/install-mediasoup-debian-build-tools.sh \
       /opt/gelabber-native-bootstrap/mediasoup-debian-build-tools.lock.tsv \
    && python3 /opt/gelabber-native-bootstrap/mediasoup-build-tools.py --destination /opt/gelabber-native-build \
    && rm -rf /var/lib/apt/lists/*
# Rust 1.100 links x86_64 with its own LLD, aarch64 with GNU ld. Both link
# with the toolchain's LLD here, without another Debian package.
RUN ln -s "$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/rust-lld" \
        /usr/local/bin/ld.lld \
    && ld.lld --version
# run-native-ci.sh runs the tests with it (`nextest run`, `nextest archive`).
COPY --from=nextest /usr/local/bin/cargo-nextest /usr/local/cargo/bin/cargo-nextest
# Meson builds the mediasoup worker on two cores; rustc uses all of them.
ENV PYTHON=/opt/gelabber-native-build/native-python \
    MEDIASOUP_BUILD_JOBS=2 \
    RUSTFLAGS="-C link-arg=-fuse-ld=lld" \
    PIP_NO_INDEX=1 \
    PIP_FIND_LINKS=/opt/gelabber-native-build/wheelhouse \
    PIP_CONSTRAINT=/opt/gelabber-native-build/constraints.txt \
    MESON_VERSION=1.12.0 \
    NINJA_VERSION=1.13.2
FROM base AS recipe
WORKDIR /input
COPY rust-toolchain.toml backend/Cargo.toml backend/Cargo.lock ./
COPY backend/api/Cargo.toml ./api/Cargo.toml
COPY backend/media/Cargo.toml ./media/Cargo.toml
COPY backend/shared/Cargo.toml ./shared/Cargo.toml
COPY backend/build/rust-deps-recipe.sh /tmp/rust-deps-recipe.sh
RUN sh /tmp/rust-deps-recipe.sh /input /recipe

FROM base AS dependencies
WORKDIR /src
# The recipe contents stay identical across source-only, version-only and
# test-only changes. Not --locked: the recipe has no dev-dependencies, so
# cargo drops them from its copy of the lock file; the build stage builds
# with --locked against the real one.
COPY --from=recipe /recipe/ ./
# The cache mount keeps this builder's last compiled dependencies, so a
# dependency change on a long-lived builder compiles only what it changes.
# The layer keeps its own copy for the build stage: CI's builders start empty.
RUN --mount=type=cache,id=gelabber-media-target,target=/cache/target,sharing=locked \
    cp -a /cache/target/. target/ \
    && cargo build --release -p gelabber-media \
    && cargo clean --release -p gelabber-api -p gelabber-media -p gelabber-shared \
    && find /cache/target -mindepth 1 -delete \
    && cp -a target/. /cache/target/

FROM dependencies AS build
# Restore all original manifests/versions; no placeholder artifact may survive.
COPY rust-toolchain.toml backend/Cargo.toml backend/Cargo.lock ./
COPY backend/api/Cargo.toml ./api/Cargo.toml
COPY backend/media ./media
COPY backend/shared ./shared
RUN cargo build --locked --release -p gelabber-media

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
# Bootstrap HTTPS APT with the untouched, digest-pinned public CA bundle.
# Build-time proxy certificates must never be copied into the runtime image.
COPY --from=toolchain /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY backend/build/debian-snapshot.sources /etc/apt/sources.list.d/debian.sources
ARG OCI_REVISION=unknown
ARG OCI_VERSION=unknown
ARG OCI_CREATED=unknown
ARG OCI_SOURCE=unknown
LABEL org.opencontainers.image.revision=$OCI_REVISION \
      org.opencontainers.image.version=$OCI_VERSION \
      org.opencontainers.image.created=$OCI_CREATED \
      org.opencontainers.image.source=$OCI_SOURCE
RUN apt-get -o Acquire::https::CaInfo=/etc/ssl/certs/ca-certificates.crt update \
    && apt-get -o Acquire::https::CaInfo=/etc/ssl/certs/ca-certificates.crt install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/gelabber-media /usr/local/bin/gelabber-media
EXPOSE 8081
# Host ICE UDP (published by Compose, not Caddy).
EXPOSE 10000/udp
USER nobody
CMD ["gelabber-media"]
