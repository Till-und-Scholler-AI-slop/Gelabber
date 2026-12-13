"""The upgrade test's boundary: which release a server upgrades from, by
the event's refs (.github/workflows/scripts/previous_release.sh, GEL-413),
and ci.yml's step for the upgrade test (upgrade-from.sh beside it, GEL-471).

Each case runs the script in a clone of a scratch repository whose origin
holds the releases v0.13.0, v0.13.1 (migrations 1 to 3) and v0.14.0
(migration 4), the branches main and v0.14 at v0.14.0, and v0.15 one
migration further while its Cargo.toml still says 0.14.0.
"""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import workflow_data

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.github/workflows/scripts/previous_release.sh'
SCRIPT_PATH = '.github/workflows/scripts/previous_release.sh'
UPGRADE = ROOT / '.github/workflows/scripts/upgrade-from.sh'
UPGRADE_PATH = '.github/workflows/scripts/upgrade-from.sh'
MIGRATIONS = 'backend/api/migrations'


def git(cwd, *args):
    return subprocess.run(
        ['git', '-c', 'user.name=t', '-c', 'user.email=t@example.test', *args],
        cwd=cwd, check=True, capture_output=True, text=True,
    ).stdout


def commit(repo, version, migrations, message):
    (repo / 'backend').mkdir(exist_ok=True)
    (repo / 'backend/Cargo.toml').write_text(f'[workspace.package]\nversion = "{version}"\n')
    folder = repo / MIGRATIONS
    folder.mkdir(parents=True, exist_ok=True)
    for number in migrations:
        (folder / f'{number:04d}_step.sql').write_text(f'-- {number}\n')
    script = repo / SCRIPT_PATH
    script.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy(SCRIPT, script)
    git(repo, 'add', '-A')
    git(repo, 'commit', '-qm', message)


class PreviousRelease(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        base = Path(cls.tmp.name)
        origin = base / 'origin.git'
        git(base, 'init', '-q', '--bare', str(origin))
        work = base / 'work'
        git(base, 'init', '-q', '-b', 'main', str(work))
        git(work, 'remote', 'add', 'origin', str(origin))
        commit(work, '0.13.0', [1, 2], 'v0.13.0')
        git(work, 'tag', 'v0.13.0')
        commit(work, '0.13.1', [3], 'v0.13.1')
        git(work, 'tag', 'v0.13.1')
        commit(work, '0.14.0', [4], 'v0.14.0')
        git(work, 'tag', 'v0.14.0')
        git(work, 'branch', 'v0.14')
        git(work, 'switch', '-qc', 'v0.15')
        commit(work, '0.14.0', [5], 'on v0.15')
        git(work, 'push', '-q', 'origin', 'main', 'v0.14', 'v0.15', '--tags')
        cls.full = base / 'full'
        git(base, 'clone', '-q', str(origin), str(cls.full))
        git(cls.full, 'switch', '-q', 'v0.15')
        cls.origin = origin
        cls.base = base

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def run_script(self, checkout, *args, base_ref='', ref_name=''):
        env = {**os.environ, 'BASE_REF': base_ref, 'REF_NAME': ref_name}
        return subprocess.run(
            ['sh', str(checkout / SCRIPT_PATH), *args],
            cwd=self.base, env=env, capture_output=True, text=True,
        )

    def boundary(self, base_ref='', ref_name=''):
        done = self.run_script(self.full, base_ref=base_ref, ref_name=ref_name)
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout.strip()

    def test_each_event_upgrades_from_the_previous_minor_of_its_line(self):
        cases = [
            ('pull request to v0.14', 'v0.14', '7/merge', 'v0.13.1 3'),
            ('pull request to v0.15, Cargo still 0.14.0', 'v0.15', '8/merge', 'v0.14.0 4'),
            ('release pull request to main', 'main', '9/merge', 'v0.13.1 3'),
            ('hotfix pull request to main', 'main', '10/merge', 'v0.13.1 3'),
            ('push to main', '', 'main', 'v0.13.1 3'),
            ('push to v0.14', '', 'v0.14', 'v0.13.1 3'),
            ('push to v0.15', '', 'v0.15', 'v0.14.0 4'),
            ('run by hand on a feature branch', '', 'fix/gel-1-thing', 'v0.14.0 4'),
            ('run by hand on a release branch', '', 'release/v0.14.1', 'v0.13.1 3'),
            ('no refs, checked out v0.15', '', '', 'v0.14.0 4'),
        ]
        for name, base_ref, ref_name, expected in cases:
            with self.subTest(name):
                self.assertEqual(self.boundary(base_ref, ref_name), expected)

    def test_local_feature_branch_uses_the_fetched_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            trace = Path(tmp) / 'git.log'
            env = dict(os.environ, CI='', GITHUB_ACTIONS='', BASE_REF='', REF_NAME='fix/local', GIT_TRACE=str(trace))
            result = subprocess.run(['sh', str(self.full / SCRIPT_PATH)], env=env, text=True, capture_output=True)
            self.assertEqual(result.stdout.strip(), 'v0.14.0 4', result.stderr)
            self.assertNotIn('ls-remote', trace.read_text())

    def test_a_shallow_checkout_needs_the_tags_fetched(self):
        shallow = self.base / 'shallow'
        git(self.base, 'clone', '-q', '--depth=1', '--no-tags', '--branch', 'v0.14',
            f'file://{self.origin}', str(shallow))
        without = self.run_script(shallow, ref_name='v0.14')
        self.assertEqual(without.returncode, 1)
        self.assertIn('no tag v0.13.* in this checkout', without.stderr)
        fetched = self.run_script(shallow, '--fetch', ref_name='v0.14')
        self.assertEqual(fetched.returncode, 0, fetched.stderr)
        self.assertEqual(fetched.stdout.strip(), 'v0.13.1 3')

    def test_a_pre_release_is_no_release(self):
        # Servers run releases; git's version sort ranks v0.13.2-rc.1 above v0.13.1
        # (and above v0.13.2).
        origin = self.base / 'origin-pre.git'
        git(self.base, 'clone', '-q', '--bare', str(self.origin), str(origin))
        work = self.base / 'work-pre'
        git(self.base, 'clone', '-q', str(origin), str(work))
        git(work, 'switch', '-q', 'v0.14')
        commit(work, '0.13.2', [6], 'v0.13.2-rc.1')
        git(work, 'tag', 'v0.13.2-rc.1')
        commit(work, '0.14.1', [7], 'v0.14.1-rc.1')
        git(work, 'tag', 'v0.14.1-rc.1')
        git(work, 'push', '-q', 'origin', '--tags')
        shallow = self.base / 'shallow-pre'
        git(self.base, 'clone', '-q', '--depth=1', '--no-tags', '--branch', 'v0.14',
            f'file://{origin}', str(shallow))
        for checkout, fetch in ((work, ()), (shallow, ('--fetch',))):
            for args, expected in (((), 'v0.13.1 3'), (('--own',), 'v0.14.0 4')):
                with self.subTest(checkout=checkout.name, args=args):
                    done = self.run_script(checkout, *args, *fetch, ref_name='v0.14')
                    self.assertEqual((done.returncode, done.stdout.strip()), (0, expected), done.stderr)

    def test_a_line_whose_previous_minor_has_no_release_says_so(self):
        done = self.run_script(self.full, '--fetch', ref_name='v0.16')
        self.assertEqual(done.returncode, 1)
        self.assertIn('v0.16 follows v0.15, which has no release yet', done.stderr)

    def test_the_check_refuses_changed_and_inserted_released_migrations(self):
        repo = self.base / 'check'
        git(self.base, 'clone', '-q', str(self.origin), str(repo))
        git(repo, 'switch', '-q', 'v0.14')

        def check():
            return self.run_script(repo, '--check', 'v0.13.1', '3')

        self.assertEqual(check().returncode, 0, check().stderr)
        later = repo / MIGRATIONS / '0006_later.sql'
        later.write_text('-- later\n')
        git(repo, 'add', '-A')
        git(repo, 'commit', '-qm', 'a later migration')
        self.assertEqual(check().returncode, 0, check().stderr)

        inserted = repo / MIGRATIONS / '0002_inserted.sql'
        inserted.write_text('-- inserted\n')
        git(repo, 'add', '-A')
        git(repo, 'commit', '-qm', 'inserted below the boundary')
        done = check()
        self.assertEqual(done.returncode, 1)
        self.assertIn('0002_inserted.sql', done.stderr)
        git(repo, 'revert', '--no-edit', 'HEAD')

        (repo / MIGRATIONS / '0001_step.sql').write_text('-- edited\n')
        git(repo, 'commit', '-qam', 'edited a released migration')
        done = check()
        self.assertEqual(done.returncode, 1)
        self.assertIn('0001_step.sql', done.stderr)


    def test_own_names_the_lines_newest_release_or_nothing(self):
        cases = [('v0.14 has released v0.14.0', 'v0.14', 'v0.14.0 4'),
                 ('v0.15 has no release yet', 'v0.15', '')]
        for name, ref_name, expected in cases:
            with self.subTest(name):
                done = self.run_script(self.full, '--own', ref_name=ref_name)
                self.assertEqual((done.returncode, done.stdout.strip()), (0, expected), done.stderr)
        shallow = self.base / 'shallow-own'
        git(self.base, 'clone', '-q', '--depth=1', '--no-tags', '--branch', 'v0.14',
            f'file://{self.origin}', str(shallow))
        fetched = self.run_script(shallow, '--own', '--fetch', ref_name='v0.14')
        self.assertEqual((fetched.returncode, fetched.stdout.strip()), (0, 'v0.14.0 4'), fetched.stderr)

    def upgrade_from(self, repo, ref_name):
        """upgrade-from.sh, which ci.yml's step runs, in `repo` for a push to `ref_name`."""
        script = repo / UPGRADE_PATH
        shutil.copy(UPGRADE, script)
        self.env_file = self.base / f'{repo.name}.env'
        self.summary = self.base / f'{repo.name}.summary'
        env = {**os.environ, 'BASE_REF': '', 'REF_NAME': ref_name,
               'GITHUB_ENV': str(self.env_file), 'GITHUB_STEP_SUMMARY': str(self.summary)}
        return subprocess.run(['bash', str(script)], cwd=self.base, env=env, capture_output=True, text=True)

    def fresh(self, name, branch):
        repo = self.base / name
        git(self.base, 'clone', '-q', str(self.origin), str(repo))
        git(repo, 'switch', '-q', branch)
        return repo

    def test_ci_runs_upgrade_from_for_the_upgrade_test(self):
        step = next(step for step in workflow_data.load('ci.yml')['jobs']['rust-build']['steps']
                    if step.get('name') == 'Previous release for the upgrade test')
        self.assertEqual(step['run'], UPGRADE_PATH)
        self.assertEqual(step['env'], {'BASE_REF': '${{ github.base_ref }}', 'REF_NAME': '${{ github.ref_name }}'})

    def test_upgrade_from_names_the_release_for_the_upgrade_test(self):
        done = self.upgrade_from(self.fresh('upgrade-v0.15', 'v0.15'), 'v0.15')
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.env_file.read_text(), 'UPGRADE_FROM=v0.14.0\nUPGRADE_FROM_MIGRATION=4\n')
        # v0.15 adds migration 5: there is something to upgrade across.
        self.assertNotIn('::notice', done.stdout)
        self.assertFalse(self.summary.exists())

    def test_upgrade_from_says_when_there_is_no_migration_to_upgrade_across(self):
        repo = self.fresh('upgrade-none', 'v0.14')
        git(repo, 'switch', '-qc', 'fix/nothing-new', 'v0.14.0')
        done = self.upgrade_from(repo, 'v0.15')
        self.assertEqual(done.returncode, 0, done.stderr)
        note = 'v0.14.0 ends at migration 4 like this tree; no migration to upgrade across'
        self.assertIn(f'::notice title=Upgrade test::{note}', done.stdout)
        self.assertEqual(self.summary.read_text(), f'{note}\n')

    def test_upgrade_from_by_hand_prints_the_release(self):
        repo = self.fresh('upgrade-by-hand', 'v0.15')
        script = repo / UPGRADE_PATH
        shutil.copy(UPGRADE, script)
        env = {key: value for key, value in os.environ.items() if not key.startswith('GITHUB_')}
        done = subprocess.run(['bash', str(script)], cwd=repo, env={**env, 'REF_NAME': 'v0.15'},
                              capture_output=True, text=True)
        self.assertEqual((done.returncode, done.stdout), (0, 'UPGRADE_FROM=v0.14.0\nUPGRADE_FROM_MIGRATION=4\n'),
                         done.stderr)

    def test_upgrade_from_refuses_a_changed_migration_of_the_previous_release(self):
        repo = self.fresh('upgrade-changed', 'v0.15')
        (repo / MIGRATIONS / '0003_step.sql').write_text('-- edited\n')
        git(repo, 'commit', '-qam', 'edited a migration v0.13.1 and v0.14.0 shipped')
        done = self.upgrade_from(repo, 'v0.15')
        self.assertNotEqual(done.returncode, 0)
        self.assertIn('released migrations changed since v0.14.0', done.stderr)

    def test_ci_checks_the_migrations_against_the_lines_own_release(self):
        """GEL-444: servers already run v0.14.0; its migration 4 is released."""
        fresh = self.fresh

        changes = {
            'edited': lambda repo: (repo / MIGRATIONS / '0004_step.sql').write_text('-- edited\n'),
            'deleted': lambda repo: (repo / MIGRATIONS / '0004_step.sql').unlink(),
            'inserted below it': lambda repo: (repo / MIGRATIONS / '0004_inserted.sql').write_text('-- in\n'),
        }
        for name, change in changes.items():
            with self.subTest(name):
                repo = fresh(f'own-{name.replace(" ", "-")}', 'v0.14')
                change(repo)
                git(repo, 'add', '-A')
                git(repo, 'commit', '-qm', name)
                done = self.upgrade_from(repo, 'v0.14')
                self.assertNotEqual(done.returncode, 0, done.stdout)
                self.assertIn('since v0.14.0' if name != 'inserted below it' else "v0.14.0's 4", done.stderr)
        with self.subTest('a new migration above it'):
            repo = fresh('own-above', 'v0.14')
            (repo / MIGRATIONS / '0005_new.sql').write_text('-- new\n')
            git(repo, 'add', '-A')
            git(repo, 'commit', '-qm', 'new')
            done = self.upgrade_from(repo, 'v0.14')
            self.assertEqual(done.returncode, 0, done.stderr)
        with self.subTest('a line without a release of its own'):
            done = self.upgrade_from(fresh('own-none', 'v0.15'), 'v0.15')
            self.assertEqual(done.returncode, 0, done.stderr)

if __name__ == '__main__':
    unittest.main()
