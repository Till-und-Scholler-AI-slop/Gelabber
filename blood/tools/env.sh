# Source this in every shell: . tools/env.sh
# Test verdicts are keyed on some BLOOD_* values, so one agent with another setting reruns everything once.
unset BLOOD_DAEMON BLOOD_JOBSERVER_SLOTS BLOOD_JOBSERVER BLOOD_TOOLCHAIN BLOOD_TOOLCHAIN_ACTIVE BLOOD_DB
export BLOOD_JOBS=4
