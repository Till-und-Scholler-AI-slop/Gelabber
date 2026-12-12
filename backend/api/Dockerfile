# syntax=docker/dockerfile:1
FROM rust:1.100.0-slim-trixie@sha256:6f14b2b4b278ec0d50aa1d69541c304ce0f95e0f6268487aa9924af1c2e9aebe AS toolchain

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
    CARGO_NET_RETRY=3 \
    RUSTFLAGS="-C link-arg=-fuse-ld=lld"
# Rust 1.100 links x86_64 with its own LLD, aarch64 with GNU ld. Both link
# with the toolchain's LLD here, without another Debian package.
RUN ln -s "$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/rust-lld" \
        /usr/local/bin/ld.lld \
    && ld.lld --version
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
# The recipe contents stay identical across source-only and version-only changes.
COPY --from=recipe /recipe/ ./
RUN cargo build --locked --release -p gelabber-api \
    && cargo clean --locked --release -p gelabber-api -p gelabber-media -p gelabber-shared

FROM dependencies AS build
# Restore all original manifests/versions; no placeholder artifact may survive.
COPY rust-toolchain.toml backend/Cargo.toml backend/Cargo.lock ./
COPY backend/media/Cargo.toml ./media/Cargo.toml
COPY backend/api ./api
COPY backend/shared ./shared
RUN cargo build --locked --release -p gelabber-api

FROM debian:trixie-slim@sha256:a72b4433de1cf7d6bae0c4cee74d0547f58601a643b3375f070c51600d63b6b2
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
COPY --from=build /src/target/release/gelabber-api /usr/local/bin/gelabber-api
EXPOSE 8080
USER nobody
CMD ["gelabber-api"]
