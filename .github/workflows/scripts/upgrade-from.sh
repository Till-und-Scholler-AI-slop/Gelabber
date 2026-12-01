#!/usr/bin/env bash
# The release the upgrade test (backend/api/tests/upgrade.rs, GEL-413)
# starts from, for ci.yml's rust job: previous_release.sh's boundary of the
# previous minor, fetched; the version line comes from BASE_REF and
# REF_NAME as there.
#
#   upgrade-from.sh
#
# Writes UPGRADE_FROM=<tag> and UPGRADE_FROM_MIGRATION=<number> to
# $GITHUB_ENV, or to stdout without it. Fails when this tree changed a
# migration that release or the line's own newest release shipped, or
# inserted one at or below theirs (previous_release.sh --check): servers
# refuse a changed released migration, run an inserted one out of order, and
# run the line's own newest release too, once it has one (GEL-444). When the
# release ends at this tree's newest migration, there is nothing to upgrade
# across: a notice says so, in $GITHUB_STEP_SUMMARY too when set.
set -euo pipefail
here="$(dirname "$0")"
root="$(cd "$here/../../.." && pwd)"
script="$here/previous_release.sh"
release=$(sh "$script" --fetch)
read -r tag migration <<<"$release"
printf 'UPGRADE_FROM=%s\nUPGRADE_FROM_MIGRATION=%s\n' "$tag" "$migration" >>"${GITHUB_ENV:-/dev/stdout}"
sh "$script" --check "$tag" "$migration"
own=$(sh "$script" --own --fetch)
if [ -n "$own" ]; then
  read -r own_tag own_migration <<<"$own"
  sh "$script" --check "$own_tag" "$own_migration"
fi
newest=$(find "$root/backend/api/migrations" -name '*.sql' \
  | sed -n 's#.*/0*\([0-9][0-9]*\)_[^/]*\.sql$#\1#p' | sort -n | tail -1)
if [ "$newest" -eq "$migration" ]; then
  note="$tag ends at migration $migration like this tree; no migration to upgrade across"
  echo "::notice title=Upgrade test::$note"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    echo "$note" >>"$GITHUB_STEP_SUMMARY"
  fi
fi
