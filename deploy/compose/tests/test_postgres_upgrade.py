"""postgres-upgrade.sh stops nothing when there is nothing to upgrade: with
compose.yaml still on the old major, or the new cluster already in place.

A fake docker on PATH answers the script's questions. PostgresUpgradeRerun
gives it a volume in a folder, so that a second run finds what the first one
left. The full dump and restore runs against real containers
(deploy/README.md, "PostgreSQL major upgrade").
"""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / 'postgres-upgrade.sh'

# `config --images` lists every service's image, or the named services' only;
# the observability overlay's postgres-monitor-init runs the postgres image
# too. `run` refuses an image reference with a line break, as Docker does.
FAKE_DOCKER = """#!/bin/sh
printf '%s\\n' "$*" >> "$DOCKER_LOG"
for last; do :; done
case "$1 $2" in
  'compose config')
    if [ "$last" = postgres ]; then echo "$COMPOSE_POSTGRES"
    else printf '%s\\n' caddy:2 "$COMPOSE_POSTGRES" redis:8 $EXTRA_IMAGES; fi ;;
  'compose ps') echo postgres-id ;;
  'inspect --format') echo gelabber_postgres_data ;;
  'run --rm')
    for arg; do case "$arg" in postgres:*'
'*) echo 'docker: invalid reference format' >&2; exit 125 ;; esac; done
    echo "$VOLUME_STATE" ;;
  *) ;;
esac
"""

# Keeps the volume in $VOLUME: the script's own commands run on it, and a new
# server writes PG_VERSION into its PGDATA. RESTORE=fail makes pg_restore fail.
VOLUME_DOCKER = """#!/bin/sh
for last; do :; done
case "$1 $2" in
  'compose config') echo postgres:19.0-alpine3.24 ;;
  'compose ps') echo postgres-id ;;
  'inspect --format') echo gelabber_postgres_data ;;
  'compose run')
    for arg; do case "$arg" in PGDATA=*) data=${arg#PGDATA=} ;; esac; done
    data=${data#/upgrade/}
    data="$VOLUME/${data#/var/lib/postgresql/}"
    mkdir -p "$data" && echo 19 > "$data/PG_VERSION" ;;
  'run --rm')
    while [ "$1" != -c ] && [ "$1" != -euc ]; do shift; done
    flags=$1; script=$(printf '%s' "$2" | sed "s|/var/lib/postgresql|$VOLUME|g"); shift 2
    sh "$flags" "$script" "$@" ;;
  logs*) echo 'database system is ready to accept connections' ;;
  exec*)
    case "$*" in
      *pg_restore*) [ "$RESTORE" != fail ] ;;
      *printenv*) echo gelabber ;;
      *psql*) cat >/dev/null; echo 'public.users|3' ;;
      *) echo dump ;;
    esac ;;
  *) ;;
esac
"""


class PostgresUpgradeRerun(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.volume = self.tmp / 'volume'
        self.cluster('18')
        fake = self.tmp / 'docker'
        fake.write_text(VOLUME_DOCKER)
        fake.chmod(0o755)

    def cluster(self, major):
        data = self.volume / major / 'docker'
        data.mkdir(parents=True)
        (data / 'PG_VERSION').write_text(f'{major}\n')
        (data / 'rows').write_text('kept')
        return data

    def upgrade(self, restore='ok'):
        env = dict(os.environ, PATH=f'{self.tmp}:{os.environ["PATH"]}', VOLUME=str(self.volume),
                   RESTORE=restore)
        return subprocess.run(['sh', str(SCRIPT)], env=env, cwd=self.tmp, capture_output=True,
                              text=True, timeout=30)

    def assert_old_cluster_kept(self):
        self.assertEqual((self.volume / '18/docker/rows').read_text(), 'kept')

    def test_a_failed_upgrade_is_done_again(self):
        failed = self.upgrade(restore='fail')
        self.assertNotEqual(failed.returncode, 0)
        self.assertFalse((self.volume / '19/docker').exists(),
                         'the postgres service would start on an incomplete cluster')
        # Folder names have a resolution of one second.
        for run in (self.tmp / 'backups').iterdir():
            run.rename(run.with_name('20260101T000000Z-postgres-18-to-19'))
        again = self.upgrade()
        self.assertEqual(again.returncode, 0, again.stderr)
        self.assertRegex(again.stdout, r'Done: +1 tables')
        self.assertTrue((self.volume / '19/docker/PG_VERSION').exists())
        self.assert_old_cluster_kept()

    def test_a_finished_upgrade_is_left_alone(self):
        self.assertEqual(self.upgrade().returncode, 0)
        written = self.volume / '19/docker/written-since'
        written.write_text('new')
        again = self.upgrade()
        self.assertEqual(again.returncode, 0, again.stderr)
        self.assertIn('Nothing to do', again.stdout)
        self.assertEqual(written.read_text(), 'new')
        self.assert_old_cluster_kept()

    def test_an_empty_folder_of_an_early_start_does_not_matter(self):
        """The image creates 19/docker before it refuses to start."""
        (self.volume / '19/docker').mkdir(parents=True)
        result = self.upgrade()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.volume / '19/docker/PG_VERSION').exists())

    def test_an_incomplete_cluster_of_an_older_script_is_reported_and_kept(self):
        """Before v0.34 a failed run left its cluster in 19/docker."""
        new = self.cluster('19')
        dump = self.tmp / 'backups/20260101T000000Z-postgres-18-to-19'
        dump.mkdir(parents=True)
        result = self.upgrade()
        self.assertEqual(result.returncode, 1)
        self.assertIn('did not finish', result.stderr)
        self.assertEqual((new / 'rows').read_text(), 'kept')

        # A later run that finished settles it.
        done = self.tmp / 'backups/20260102T000000Z-postgres-18-to-19'
        done.mkdir()
        (done / 'SHA256SUMS').write_text('sum')
        self.assertIn('Nothing to do', self.upgrade().stdout)


class PostgresUpgrade(unittest.TestCase):
    def run_script(self, compose_postgres, volume_state, extra_images=''):
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / 'docker'
            fake.write_text(FAKE_DOCKER)
            fake.chmod(0o755)
            log = Path(tmp) / 'log'
            env = dict(os.environ, PATH=f'{tmp}:{os.environ["PATH"]}', DOCKER_LOG=str(log),
                       COMPOSE_POSTGRES=compose_postgres, VOLUME_STATE=volume_state,
                       EXTRA_IMAGES=extra_images)
            result = subprocess.run(['sh', str(SCRIPT)], env=env, cwd=tmp, capture_output=True,
                                    text=True, timeout=30)
            calls = log.read_text().splitlines() if log.exists() else []
        return result, calls

    def test_parallel_restore_reads_the_dump_by_filename(self):
        script = SCRIPT.read_text()
        self.assertIn('"$work:/restore:ro"', script)
        self.assertIn('pg_restore -j 4 -U "$user" --no-owner --exit-on-error -d "$db" /restore/database.pgdump', script)

    def test_same_major_stops_nothing(self):
        result, calls = self.run_script('postgres:18.6-alpine3.24', 'old')
        self.assertEqual(result.returncode, 1)
        self.assertIn('still names PostgreSQL 18', result.stderr)
        self.assertFalse([call for call in calls if ' stop ' in f' {call} '], calls)

    def test_upgraded_volume_is_left_alone(self):
        result, calls = self.run_script('postgres:19.0-alpine3.24', 'new')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('Nothing to do', result.stdout)
        self.assertFalse([call for call in calls if ' stop ' in f' {call} '], calls)

    def test_observability_overlay_does_not_confuse_the_image(self):
        """COMPOSE_FILE with compose.observability.yaml names the postgres
        image twice (GEL-187)."""
        result, calls = self.run_script('postgres:19.0-alpine3.24', 'new',
                                        extra_images='postgres:19.0-alpine3.24')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('Nothing to do', result.stdout)

    def test_volume_without_a_cluster_stops_nothing(self):
        result, calls = self.run_script('postgres:19.0-alpine3.24', 'none')
        self.assertEqual(result.returncode, 1)
        self.assertIn('holds no PostgreSQL 18 cluster', result.stderr)
        self.assertFalse([call for call in calls if ' stop ' in f' {call} '], calls)

    def test_default_old_image_is_the_major_before_compose(self):
        """A later major update has to move the script's default along."""
        compose = (ROOT / 'compose/compose.yaml').read_text()
        new = int(re.search(r'image: postgres:(\d+)\.', compose).group(1))
        old = int(re.search(r'GELABBER_POSTGRES_OLD_IMAGE:-postgres:(\d+)\.',
                            SCRIPT.read_text()).group(1))
        self.assertEqual(old, new - 1)


if __name__ == '__main__':
    unittest.main()
