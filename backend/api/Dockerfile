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
# The recipe contents stay identical across source-only, version-only and
# test-only changes. Not --locked: the recipe has no dev-dependencies, so
# cargo drops them from its copy of the lock file; the build stage builds
# with --locked against the real one.
COPY --from=recipe /recipe/ ./
# The cache mount keeps this builder's last compiled dependencies, so a
# dependency change on a long-lived builder compiles only what it changes.
# The layer keeps its own copy for the build stage: CI's builders start empty.
RUN --mount=type=cache,id=gelabber-api-target,target=/cache/target,sharing=locked \
    cp -a /cache/target/. target/ \
    && cargo build --release -p gelabber-api \
    && cargo clean --release -p gelabber-api -p gelabber-media -p gelabber-shared \
    && find /cache/target -mindepth 1 -delete \
    && cp -a target/. /cache/target/

FROM dependencies AS build
# Restore all original manifests/versions; no placeholder artifact may survive.
COPY rust-toolchain.toml backend/Cargo.toml backend/Cargo.lock ./
COPY backend/media/Cargo.toml ./media/Cargo.toml
COPY backend/api ./api
COPY backend/shared ./shared
RUN cargo build --locked --release -p gelabber-api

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
COPY --from=build /src/target/release/gelabber-api /usr/local/bin/gelabber-api
EXPOSE 8080
USER nobody
CMD ["gelabber-api"]
