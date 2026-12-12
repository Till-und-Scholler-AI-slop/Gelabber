# syntax=docker/dockerfile:1
# GEL-589 measurement (docs/v0.18-ci-images-measurement.md): Playwright's browsers with their system packages.
ARG NODE_VERSION=26.13.1
FROM node:${NODE_VERSION}-trixie-slim AS node

FROM ubuntu:26.04
ARG PLAYWRIGHT_VERSION=1.65.1
ENV PLAYWRIGHT_BROWSERS_PATH=/ms-playwright DEBIAN_FRONTEND=noninteractive
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
 && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
 && apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates git curl postgresql-client pulseaudio pulseaudio-utils \
 && npx -y "playwright@${PLAYWRIGHT_VERSION}" install --with-deps chromium firefox \
 && rm -rf /var/lib/apt/lists/* /root/.npm
