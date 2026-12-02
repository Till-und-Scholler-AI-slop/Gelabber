#!/usr/bin/env bash
# The owned fault runs of e2e-extended.yml's `faults` job
# (web/scripts/e2e/fault-run.mjs): the fault profiles in Chromium and
# Firefox, the scenarios without faults (core, media, access) in Chromium.
# Every run happens even after one failed; the script fails when any did.
#
#   e2e-faults.sh    after web/scripts/e2e/ci-fault-prepare.mjs, which sets
#                    GELABBER_E2E_MEDIA_FAULT_ENV and GELABBER_E2E_MEDIA_MANIFEST
#
# The reports go to /tmp/gelabber-e2e/<browser>-<profile>.json. The core
# profiles run without the SFU: they get no media env or manifest.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
failed=0
for engine in chromium firefox; do
  profiles=(core-faults media-faults)
  if [ "$engine" = chromium ]; then
    profiles+=(core media access)
  fi
  for profile in "${profiles[@]}"; do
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
done
exit "$failed"
