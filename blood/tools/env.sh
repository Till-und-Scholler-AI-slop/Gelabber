# Source this in every shell: . tools/env.sh
# Test verdicts are keyed on some BLOOD_* values, so one agent with another setting reruns everything once.
unset BLOOD_DAEMON BLOOD_JOBSERVER_SLOTS BLOOD_JOBSERVER BLOOD_TOOLCHAIN BLOOD_TOOLCHAIN_ACTIVE BLOOD_DB
# A script that builds can be told to use a database of its own: tools/all.sh does.
# Since 0.0.23 Blood refuses a database inside of the checkout. Each worktree has its own here; tools/trim.sh keeps them small.
export GELABBER_STORES="${XDG_CACHE_HOME:-$HOME/.cache}/gelabber-blood/stores/$(basename "$(dirname "$PWD")")-$(pwd -P | cksum | cut -d' ' -f1)"
export BLOOD_DB="${GELABBER_DB:-$GELABBER_STORES/store-main}"
export BLOOD_JOBS="${GELABBER_JOBS:-4}"
# Many agents share the computer: only a test that hangs takes this long.
export BLOOD_TEST_TIMEOUT_MS=120000
# People work on the same computer, and landing is for everybody: both come before one agent's builds.
[ -n "${GELABBER_LANDING:-}" ] || renice 10 $$ > /dev/null 2>&1 || true
# Only a few commands that compile run at a time on this computer, see tools/bin/blood.
if [ -x tools/bin/blood ] && command -v python3 > /dev/null; then case ":$PATH:" in *":$PWD/tools/bin:"*) ;; *) PATH="$PWD/tools/bin:$PATH"; export PATH;; esac; fi
# A database that an older Blood made can bring refusals of the old packages with it, so each version starts anew.
if [ -f workspace.blood ]; then
    blood_pin=$(sed -n 's/.*toolchain: "\(.*\)".*/\1/p' workspace.blood)
    if [ "$(cat "$GELABBER_STORES/made-by" 2> /dev/null)" != "$blood_pin" ]; then rm -rf "$GELABBER_STORES"; mkdir -p "$GELABBER_STORES"; echo "$blood_pin" > "$GELABBER_STORES/made-by"; fi
fi
