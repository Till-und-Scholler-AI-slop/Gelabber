---
name: test-services
disable-model-invocation: true
description: Start Postgres, Redis and MinIO with the right environment before running the backend (Rust) tests or the API locally. Use when backend tests cannot connect to a service or a task needs the API running.
---

# Test services

From the repository root, in the same shell command as the tests:

```sh
eval "$(.claude/skills/test-services/services.sh)" && cd backend && cargo nextest run --locked -p gelabber-api
```

The script starts whatever is not running yet (Postgres, Redis, and MinIO
from the deployment's pinned image through Docker) and prints the
`export` lines from `backend/api/.env.example`. Environment variables, and in
some sandboxes the services themselves, do not outlive one command, so chain
them with `&&` instead of starting them in an earlier call.

- The database role needs `CREATEDB` for `sqlx::test`. Where it is missing:
  `CREATE ROLE gelabber LOGIN CREATEDB PASSWORD 'gelabber'` and
  `createdb -O gelabber gelabber` as the `postgres` user.
- Without MinIO the storage and avatar tests fail; the rest run.
- One Postgres server per run: when another run (a second worktree, another
  agent) may test at the same time, give this one its own server, for
  example `docker run -d --name gelabber-test-postgres-<port> -p 127.0.0.1:<port>:5432 -e POSTGRES_USER=gelabber -e POSTGRES_PASSWORD=gelabber postgres:19.0-alpine3.24`
  (the image of `deploy/compose/compose.yaml`), wait until it accepts
  connections (`until docker exec gelabber-test-postgres-<port> pg_isready -q -U gelabber; do sleep 1; done`;
  tests started earlier fail with "connection refused"), and export
  `DATABASE_URL=postgres://gelabber:gelabber@127.0.0.1:<port>/gelabber`
  after the script's lines, in the same command:
  `eval "$(.claude/skills/test-services/services.sh)" && export DATABASE_URL=… && cd backend && cargo nextest run --locked -p gelabber-api`.
  Remove the container afterwards. `#[sqlx::test]`
  names each test's database after the test's path alone, and database names
  hold for the whole server: the second run of a test drops the database the
  first run is still using. Another database in `DATABASE_URL` on the same
  server does not prevent that; it only holds sqlx's list of test databases.
- Run the tests with nextest, as CI does: install it once with
  `sh .github/workflows/scripts/install-nextest.sh`. Plain `cargo test`
  works too but runs only three tests of a binary at a time
  (`backend/.cargo/config.toml`, GEL-429; `--test-threads` overrides it):
  sqlx's harness shares 20 connections among the tests of a binary, each
  test keeps up to 5 until it ends, and one that waits 30 s fails with
  `PoolTimedOut`. nextest runs each test in its own process and is not
  limited.
- CI runs the tests in the native toolchain image
  (`backend/build/run-native-ci.sh`).
  Running nextest or `cargo test` directly on the host works for `gelabber-api` and
  `gelabber-shared`. `gelabber-media` builds mediasoup's worker, which
  downloads sources from github.com; where that is blocked, type-check it
  with `DOCS_RS=1 cargo clippy -p gelabber-media --tests -- -D warnings` and
  leave its tests to CI.
