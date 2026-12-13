#!/bin/bash
# Prepares a Claude Code cloud container for Gelabber work: the Node version
# web/package.json asks for, web dependencies and Chromium, the Rust
# toolchain with fmt and clippy, backend crates, and the test database. The
# environment's setup script runs it from the repository root; it is safe to
# run again.
set -euo pipefail
cd "$(dirname "$0")/.."

setup_node() (
  # Node: the minimum of web/package.json "engines", ahead of the image's Node.
  node_version=$(python3 -c 'import json,re; print(re.sub(r"[^0-9.]", "", json.load(open("web/package.json"))["engines"]["node"]))')
  node_dir=/opt/node-v$node_version
  if [ ! -x "$node_dir/bin/node" ]; then
    download=$(mktemp -d)
    tarball=node-v$node_version-linux-x64.tar.xz
    curl -fsSL "https://nodejs.org/dist/v$node_version/$tarball" -o "$download/$tarball"
    # The release's published checksums, not only HTTPS.
    curl -fsSL "https://nodejs.org/dist/v$node_version/SHASUMS256.txt" -o "$download/SHASUMS256.txt"
    (cd "$download" && grep " $tarball\$" SHASUMS256.txt | sha256sum --check --quiet)
    mkdir -p "$node_dir"
    tar -xJf "$download/$tarball" -C "$node_dir" --strip-components=1
    rm -rf "$download"
  fi
  mkdir -p "$HOME/.local/bin"
  for tool in node npm npx; do ln -sf "$node_dir/bin/$tool" "$HOME/.local/bin/$tool"; done
  export PATH="$HOME/.local/bin:$PATH"
  (cd web && npm ci --no-audit --no-fund)
  # npm test mounts components in Chromium (*.browser.test.tsx).
  (cd web && npx playwright install --with-deps chromium-headless-shell)
)

setup_rust() (
  # Rust: rust-toolchain.toml picks the version; CI's lint job uses fmt and clippy.
  rustup component add rustfmt clippy
  cargo fetch --locked --manifest-path backend/Cargo.toml
)

setup_postgres() (
  # Test database as in backend/api/.env.example; sqlx::test needs CREATEDB.
  pg_ctlcluster 19 main start || pg_ctlcluster 19 main status
  export PGCLUSTER=19/main
  su -m postgres -c "psql -tAc \"SELECT 1 FROM pg_roles WHERE rolname = 'gelabber'\"" | grep -q 1 \
    || su -m postgres -c "psql -c \"CREATE ROLE gelabber LOGIN CREATEDB PASSWORD 'gelabber'\""
  su -m postgres -c "psql -tAc \"SELECT 1 FROM pg_database WHERE datname = 'gelabber'\"" | grep -q 1 \
    || su -m postgres -c "createdb -O gelabber gelabber"
)

setup_node & node_pid=$!
setup_rust & rust_pid=$!
setup_postgres & postgres_pid=$!
status=0
for pid in "$node_pid" "$rust_pid" "$postgres_pid"; do
  wait "$pid" || status=$?
done
exit "$status"
