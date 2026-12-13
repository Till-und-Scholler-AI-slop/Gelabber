"""The release's version bump (.claude/skills/release/bump_version.py).

Step 3 of the release skill runs it. It runs here on copies of the
repository's own files, so a file whose version moves, or a version the
script stops finding, fails here before a release finds it.
"""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.claude/skills/release/bump_version.py'
FILES = ('backend/Cargo.toml', 'backend/Cargo.lock', 'deploy/compose/compose.yaml', 'deploy/README.md',
         'web/package.json', 'web/package-lock.json', 'web/src/version.ts', 'desktop/Cargo.toml',
         'desktop/Cargo.lock')
# Far from every version in the files, so turning it back finds only what the script wrote.
NEW = '9.87.0'


def run(*args, root=ROOT):
    return subprocess.run([sys.executable, str(SCRIPT), *args, '--root', str(root)],
                          capture_output=True, text=True)


def workspace_version(root, workspace):
    return tomllib.loads((root / workspace / 'Cargo.toml').read_text())['workspace']['package']['version']


def local_crates(root, workspace):
    """{name: version} of the workspace's own crates in its Cargo.lock."""
    lock = tomllib.loads((root / workspace / 'Cargo.lock').read_text())
    return {package['name']: package['version'] for package in lock['package'] if 'source' not in package}


class BumpVersion(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root)
        for path in FILES:
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / path, self.root / path)
        self.before = {path: (self.root / path).read_text() for path in FILES}

    def unchanged(self):
        return {path: (self.root / path).read_text() for path in FILES} == self.before

    def test_the_repository_files_agree(self):
        result = run('--check')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, f'server {workspace_version(ROOT, "backend")}\n'
                                        f'desktop {workspace_version(ROOT, "desktop")}\n')

    def test_a_bump_sets_the_version_everywhere_and_changes_nothing_else(self):
        result = run(NEW, root=self.root)
        self.assertEqual(result.returncode, 0, result.stderr)
        for workspace in ('backend', 'desktop'):
            with self.subTest(workspace=workspace):
                self.assertEqual(workspace_version(self.root, workspace), NEW)
                crates = local_crates(self.root, workspace)
                self.assertTrue(crates)
                self.assertEqual(set(crates.values()), {NEW})
        compose = (self.root / 'deploy/compose/compose.yaml').read_text()
        for image in ('api', 'media', 'web'):
            self.assertIn(f'/gelabber/{image}:v{NEW}}}\n', compose)
            self.assertIn(f'- gelabber/{image}:v{NEW}\n', compose)
        web = json.loads((self.root / 'web/package.json').read_text())
        lock = json.loads((self.root / 'web/package-lock.json').read_text())
        self.assertEqual((web['version'], lock['version'], lock['packages']['']['version']), (NEW, NEW, NEW))
        self.assertIn(f'export const APP_VERSION = "{NEW}";', (self.root / 'web/src/version.ts').read_text())
        self.assertIn(f'The Compose default is the published version `v{NEW}`.',
                      (self.root / 'deploy/README.md').read_text())
        # Every change is the version: turned back, each file is as it was.
        for path in FILES:
            old = workspace_version(ROOT, 'desktop' if path.startswith('desktop/') else 'backend')
            with self.subTest(path=path):
                after = (self.root / path).read_text()
                self.assertNotEqual(after, self.before[path])
                self.assertEqual(after.replace(NEW, old), self.before[path])
        self.assertEqual(run('--check', root=self.root).stdout, f'server {NEW}\ndesktop {NEW}\n')

    def test_a_second_bump_changes_nothing(self):
        self.assertEqual(run(NEW, root=self.root).returncode, 0)
        bumped = {path: (self.root / path).read_text() for path in FILES}
        result = run(NEW, root=self.root)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f'every file already says {NEW}', result.stdout)
        self.assertEqual({path: (self.root / path).read_text() for path in FILES}, bumped)

    def test_a_dry_run_shows_the_diff_and_writes_nothing(self):
        result = run(NEW, '--dry-run', root=self.root)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(self.unchanged())
        self.assertEqual(re.findall(r'^\+\+\+ b/(\S+)$', result.stdout, re.M), list(FILES))
        self.assertIn(f'+export const APP_VERSION = "{NEW}";\n', result.stdout)

    def test_a_file_that_drifted_stops_it_before_any_write(self):
        version_ts = self.root / 'web/src/version.ts'
        for name, text in (('another version', re.sub(r'"[^"]+";', '"0.1.0";', self.before['web/src/version.ts'])),
                           ('the version moved', self.before['web/src/version.ts'].replace('APP_VERSION', 'VERSION'))):
            with self.subTest(drift=name):
                version_ts.write_text(text)
                for args in ((NEW,), ('--check',)):
                    result = run(*args, root=self.root)
                    self.assertEqual(result.returncode, 1)
                    self.assertIn('web/src/version.ts', result.stderr)
                self.assertEqual((self.root / 'backend/Cargo.toml').read_text(), self.before['backend/Cargo.toml'])

    def test_a_new_image_pin_is_drift(self):
        compose = self.root / 'deploy/compose/compose.yaml'
        compose.write_text(compose.read_text() + f'\n# gelabber/web:v{workspace_version(ROOT, "backend")}\n')
        result = run(NEW, root=self.root)
        self.assertEqual(result.returncode, 1)
        self.assertIn('deploy/compose/compose.yaml: 7 versions where 6 were expected', result.stderr)

    def test_an_older_version_or_no_version_is_refused(self):
        for args in (('0.0.1',), ('0.18',), ()):
            with self.subTest(args=args):
                self.assertNotEqual(run(*args, root=self.root).returncode, 0)
        self.assertTrue(self.unchanged())


if __name__ == '__main__':
    unittest.main()
