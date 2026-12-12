#!/usr/bin/env bash
# The owned fault runs of e2e-extended.yml's `faults` jobs
# (web/scripts/e2e/fault-run.mjs): the fault profiles in Chromium and
# Firefox, the scenarios without faults (core, media, access) in Chromium.
# Every run happens even after one failed; the script fails when any did.
#
#   e2e-faults.sh [<browser> [<profile>...]]
#                    after web/scripts/e2e/ci-fault-prepare.mjs, which sets
#                    GELABBER_E2E_MEDIA_FAULT_ENV and GELABBER_E2E_MEDIA_MANIFEST
#
# Without arguments it runs every browser's profiles; with a browser, that
# browser's profiles, or only those named. Each `faults` job runs one shard
# of them (GEL-584). A profile the browser does not run is an error.
#
# The reports go to /tmp/gelabber-e2e/<browser>-<profile>.json. The core
# profiles run without the SFU: they get no media env or manifest.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"

profiles_of() {
  case "$1" in
    chromium) echo core-faults media-faults core media access ;;
    firefox) echo core-faults media-faults ;;
    *) return 1 ;;
  esac
}

runs=()
if [ "$#" -eq 0 ]; then
  for engine in chromium firefox; do
    for profile in $(profiles_of "$engine"); do
      runs+=("$engine/$profile")
    done
  done
else
  engine=$1
  shift
  if ! known=$(profiles_of "$engine"); then
    echo "e2e-faults.sh: no browser $engine (chromium, firefox)" >&2
    exit 2
  fi
  [ "$#" -gt 0 ] || set -- $known
  for profile in "$@"; do
    case " $known " in
      *" $profile "*) runs+=("$engine/$profile") ;;
      *)
        echo "e2e-faults.sh: $engine runs no profile $profile ($known)" >&2
        exit 2
        ;;
    esac
  done
fi

failed=0
for run in "${runs[@]}"; do
  engine=${run%/*}
  profile=${run#*/}
  owned_media_env="$GELABBER_E2E_MEDIA_FAULT_ENV"
  owned_media_manifest="$GELABBER_E2E_MEDIA_MANIFEST"
  case "$profile" in
    core | core-faults)
      owned_media_env=
      owned_media_manifest=
      ;;
  esac
  if ! GELABBER_E2E_MEDIA_FAULT_ENV="$owned_media_env" \
    GELABBER_E2E_MEDIA_MANIFEST="$owned_media_manifest" \
    GELABBER_E2E_BROWSER="$engine" GELABBER_E2E_PROFILE="$profile" \
    GELABBER_E2E_REPORT="/tmp/gelabber-e2e/${engine}-${profile}.json" \
    node web/scripts/e2e/fault-run.mjs; then
    failed=1
  fi
done
exit "$failed"
