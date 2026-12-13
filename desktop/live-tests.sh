#!/usr/bin/env bash
# The desktop tests against a seeded stack (web/scripts/parity/seed.mjs,
# desktop/README.md "Tests"): the client's, the session keeper's, and a call
# with Chromium people (web/scripts/parity/call.mjs). GELABBER_TEST_SERVER
# names the stack's web origin. Pushes run the client only. Full runs include media.
#
#   live-tests.sh [--client-only]   builds the test binaries and runs them
#   live-tests.sh --build <dir>     only builds them, into <dir>, with the
#                                   media core they load (e2e-extended.yml)
#   GELABBER_LIVE_TEST_BINARIES=<dir> live-tests.sh [--client-only]
#                                   runs the binaries of --build <dir>
#
# One cargo call builds every binary: separate calls resolve the features of
# the media crates apart, so tract and deep_filter built twice (GEL-583).
# Each binary runs in its package's directory, as cargo test runs it.
set -uo pipefail
desktop="$(cd "$(dirname "$0")" && pwd)"
mode=${1:-}
case "$mode" in
  --build) bins=${2:?usage: live-tests.sh --build <dir>} ;;
  '' | --client-only) : "${GELABBER_TEST_SERVER:?the web origin of the seeded stack, e.g. http://127.0.0.1:5180}" ;;
  *) echo "usage: live-tests.sh [--client-only | --build <dir>]" >&2; exit 2 ;;
esac
out=$(mktemp)
trap 'rm -f "$out"' EXIT

# The binaries as <package directory>.<target>, the lib's unit tests as lib.
targets=(client.live)
packages=(-p gelabber-client --test live)
if [ "$mode" != --client-only ]; then
  targets+=(ui.lib call.live)
  packages=(-p gelabber-client -p gelabber-ui -p gelabber-call --lib --test live
            --features 'gelabber-ui/media,gelabber-call/media')
fi

# Builds the targets and links (or copies) them into $1, with the shared
# libraries the build scripts built and link them with (the media core).
build() {
  mkdir -p "$1"
  cargo test --locked --manifest-path "$desktop/Cargo.toml" --no-run \
    --message-format=json-render-diagnostics "${packages[@]}" >"$out" || exit 1
  python3 - "$out" "$1" "${targets[@]}" <<'PY' || exit 1
import json, os, shutil, sys
from pathlib import Path

messages, into, wanted = sys.argv[1], Path(sys.argv[2]), set(sys.argv[3:])


def place(source, name):
    (into / name).unlink(missing_ok=True)
    try:
        os.link(source, into / name)
    except OSError:
        shutil.copy2(source, into / name)


found = set()
for line in open(messages):
    message = json.loads(line) if line.startswith('{') else {}
    if message.get('reason') == 'compiler-artifact' and message.get('executable') and message['profile']['test']:
        target = message['target']
        name = f"{Path(message['manifest_path']).parent.name}.{target['name'] if 'test' in target['kind'] else 'lib'}"
        if name in wanted:
            place(message['executable'], name)
            found.add(name)
    elif message.get('reason') == 'build-script-executed' and message.get('out_dir'):
        # Only what a build script built (the media core), not the system's.
        folders = [Path(path.split('=', 1)[-1]) for path in message['linked_paths']]
        for lib in (lib.split('=', 1)[1] for lib in message['linked_libs'] if lib.startswith('dylib=')):
            for folder in (folder for folder in folders if folder.is_relative_to(message['out_dir'])):
                for library in folder.glob(f'lib{lib}.so*'):
                    place(library, library.name)
missing = sorted(wanted - found)
if missing:
    sys.exit(f'live-tests.sh: cargo built no {", ".join(missing)}')
PY
}

if [ "$mode" = --build ]; then
  build "$bins"
  exit 0
fi
bins=${GELABBER_LIVE_TEST_BINARIES:-}
if [ -z "$bins" ]; then
  bins="$desktop/target/live-tests"
  build "$bins"
fi
bins=$(cd "$bins" && pwd) || exit 1
# The loader finds the media core there: its build script's rpath reaches
# only its own crate's binaries, and cargo test put the core's directory on
# this path itself.
export LD_LIBRARY_PATH="$bins${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
status=0

# Runs one test binary's ignored tests. A test binary passes when nothing
# matches, so a renamed test, or one that lost its #[ignore], would leave
# this green with nothing run: it fails when no test ran, and with `whole`
# when a test of the binary was left out (one without #[ignore]).
live() {
  local whole=$1 target=$2
  shift 2
  (cd "$desktop/${target%%.*}" && exec "$bins/$target" "$@") 2>&1 | tee "$out" || status=1
  if ! grep -Eq '^running [1-9][0-9]* tests?$' "$out"; then
    echo "live-tests.sh: no test ran for: $target $*" >&2
    status=1
  elif [ "$whole" = whole ] && ! grep -Eq '^test result: .* 0 filtered out' "$out"; then
    echo "live-tests.sh: a test without #[ignore] was left out for: $target $*" >&2
    status=1
  fi
}

# One at a time: they share the seeded people.
live whole client.live --ignored --test-threads=1
if [ "$mode" = --client-only ]; then
  exit "$status"
fi
live part ui.lib platform::session::tests::signed_in_after_a_restart --ignored --exact
live part ui.lib screens::voice::tests::live --ignored --test-threads=1
live whole call.live --ignored --nocapture
exit "$status"
