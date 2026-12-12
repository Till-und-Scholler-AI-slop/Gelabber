"""playwright-browsers.sh installs the browsers' system packages through
apt-install.sh, then the browsers (.github/workflows/scripts, GEL-470).

The real script runs from a copy of .github/workflows/scripts with a
stand-in apt-install.sh beside it and a stand-in npx on PATH. Like
Playwright's, the stand-in's `install-deps --dry-run` lists the missing
packages and exits 1, or says all are installed and exits 0; after the
install, it lists what is still missing (STILL_MISSING).
"""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import workflow_data

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.github/workflows/scripts/playwright-browsers.sh'

# npx playwright install-deps --dry-run <browser>... | npx playwright install <browser>...
FAKE_NPX = r'''#!/usr/bin/env python3
import os, sys
args = sys.argv[1:]
with open(os.environ['CALLS'], 'a') as calls:
    calls.write('npx ' + ' '.join(args) + '\n')
with open(os.environ['CALLS'] + '.where', 'a') as where:
    where.write(os.getcwd() + '\n')
if args[:3] == ['playwright', 'install-deps', '--dry-run']:
    # apt's lists are fresh after apt-install.sh, which fetches them. Fresh
    # ones also hold newer versions of installed packages (UPGRADES), which
    # apt-get install -s, and so the dry run, then lists until installed.
    apt = [line.split()[1:] for line in open(os.environ['CALLS']) if line.startswith('apt-install.sh')]
    installed = {package for packages in apt for package in packages if package != '--update'}
    missing = os.environ['STILL_MISSING' if installed else 'MISSING'].split()
    if apt:
        missing += [package for package in os.environ['UPGRADES'].split() if package not in installed]
    if os.environ.get('BROKEN'):
        print('Error: apt-get install -s exited with code 100', file=sys.stderr)
        sys.exit(1)
    if not missing:
        print('All system dependencies are installed.')
        sys.exit(0)
    print(f'Missing system dependencies ({len(missing)}):')
    print('\n'.join(f'  {p}' for p in sorted(missing)))
    sys.exit(1)
if args[:2] == ['playwright', 'install']:
    sys.exit(0)
sys.exit(f'stand-in npx: unexpected call {args}')
'''
FAKE_APT_INSTALL = '#!/bin/sh\necho "apt-install.sh $*" >> "$CALLS"\n'


class PlaywrightBrowsers(unittest.TestCase):
    def run_script(self, *browsers, missing=(), still_missing=(), broken=False, upgrades=()):
        tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        scripts = tmp / '.github/workflows/scripts'
        scripts.mkdir(parents=True)
        (tmp / 'web').mkdir()
        shutil.copy(SCRIPT, scripts)
        (scripts / 'apt-install.sh').write_text(FAKE_APT_INSTALL)
        (scripts / 'apt-install.sh').chmod(0o755)
        bin_dir = tmp / 'bin'
        bin_dir.mkdir()
        (bin_dir / 'npx').write_text(FAKE_NPX)
        (bin_dir / 'npx').chmod(0o755)
        calls = tmp / 'calls'
        calls.touch()
        env = dict(os.environ, PATH=f'{bin_dir}:{os.environ["PATH"]}', CALLS=str(calls),
                   MISSING=' '.join(missing), STILL_MISSING=' '.join(still_missing), UPGRADES=' '.join(upgrades),
                   BROKEN='1' if broken else '')
        result = subprocess.run(['bash', str(scripts / 'playwright-browsers.sh'), *browsers],
                                env=env, capture_output=True, text=True, timeout=60, cwd=tmp)
        # The directories npx ran in.
        self.root = tmp.resolve()
        self.where = {Path(line).resolve() for line in Path(f'{calls}.where').read_text().splitlines()}
        return result, calls.read_text().splitlines()

    def test_missing_packages_go_through_apt_install(self):
        result, calls = self.run_script('chromium', 'firefox', missing=['libnss3', 'fonts-unifont'])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(calls, ['apt-install.sh --update', 'npx playwright install-deps --dry-run chromium firefox',
                                 'apt-install.sh fonts-unifont libnss3',
                                 'npx playwright install-deps --dry-run chromium firefox',
                                 'npx playwright install chromium firefox'])

    def test_the_dry_run_reads_the_lists_the_install_reads(self):
        # desktop-live, 2026-12-12: the dry run on the image's lists named only
        # fonts; the install fetched fresh ones, and the check after it found
        # 18 installed packages with newer versions "missing" (GEL-583).
        result, calls = self.run_script('chromium', missing=['fonts-unifont'], upgrades=['libgbm1', 'dbus'])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('apt-install.sh dbus fonts-unifont libgbm1', calls)

    def test_it_runs_the_playwright_of_web_by_default(self):
        result, _ = self.run_script('chromium', missing=['libnss3'])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.where, {self.root / 'web'})

    def test_another_web_client_brings_its_own_playwright(self):
        # desktop-live's previous minor leg: that release's Chromium and its
        # packages, nothing of this tree's web/ (GEL-583).
        tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        result, calls = self.run_script('--web', str(tmp), 'chromium', missing=['libnss3'])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(calls, ['apt-install.sh --update', 'npx playwright install-deps --dry-run chromium',
                                 'apt-install.sh libnss3', 'npx playwright install-deps --dry-run chromium',
                                 'npx playwright install chromium'])
        self.assertEqual(self.where, {tmp.resolve()})

    def test_a_package_still_missing_after_the_install_fails(self):
        result, calls = self.run_script('chromium', missing=['libnss3', 'fonts-unifont'],
                                        still_missing=['libnss3'])
        self.assertEqual(result.returncode, 1)
        self.assertIn('  libnss3', result.stdout)
        self.assertNotIn('npx playwright install chromium', calls)

    def test_with_every_package_there_only_the_browsers_install(self):
        result, calls = self.run_script('chromium')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(calls, ['apt-install.sh --update', 'npx playwright install-deps --dry-run chromium',
                                 'npx playwright install-deps --dry-run chromium',
                                 'npx playwright install chromium'])

    def test_a_failing_dry_run_stops_before_any_install(self):
        result, calls = self.run_script('chromium', broken=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn('apt-get install -s exited with code 100', result.stderr)
        self.assertEqual(calls, ['apt-install.sh --update', 'npx playwright install-deps --dry-run chromium'])


class Workflows(unittest.TestCase):
    def test_no_workflow_installs_browsers_with_deps(self):
        """--with-deps reads every apt source the runner lists, and one
        broken third-party source fails the job (GEL-404); the script reads
        only Ubuntu's."""
        for name in workflow_data.names():
            for job_id, step, script in workflow_data.scripts(workflow_data.load(name)):
                with self.subTest(workflow=name, job=job_id, step=step):
                    self.assertNotRegex(script, r'playwright\s+install\b.*--with-deps')


if __name__ == '__main__':
    unittest.main()
