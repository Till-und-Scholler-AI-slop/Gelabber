# Source this in every shell: . tools/env.sh
# Test verdicts are keyed on some BLOOD_* values, so one agent with another setting reruns everything once.
unset BLOOD_DAEMON BLOOD_JOBSERVER_SLOTS BLOOD_JOBSERVER BLOOD_TOOLCHAIN BLOOD_TOOLCHAIN_ACTIVE BLOOD_DB
export BLOOD_JOBS=4
# Many agents share the computer: only a test that hangs takes this long.
export BLOOD_TEST_TIMEOUT_MS=120000
# People work on the same computer, and landing is for everybody: both come before one agent's builds.
[ -n "${GELABBER_LANDING:-}" ] || renice 10 $$ > /dev/null 2>&1 || true
