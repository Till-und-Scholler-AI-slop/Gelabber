"""playwright-browsers.sh installs the browsers' system packages through
apt-install.sh, then the browsers (.github/workflows/scripts, GEL-470).

The real script runs from a copy of .github/workflows/scripts with a
stand-in apt-install.sh beside it and a stand-in npx on PATH. Like
Playwright's, the stand-in's `install-deps --dry-run` lists the missing
packages and exits 1, or says all are installed and exits 0; after the
first install, it lists STILL_MISSING, after the second THEN_MISSING.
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
if args[:3] == ['playwright', 'install-deps', '--dry-run']:
    installs = sum(line.startswith('apt-install.sh') for line in open(os.environ['CALLS']))
    missing = os.environ[('MISSING', 'STILL_MISSING', 'THEN_MISSING')[min(installs, 2)]].split()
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
    def run_script(self, *browsers, missing=(), still_missing=(), then_missing=None, broken=False):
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
                   MISSING=' '.join(missing), STILL_MISSING=' '.join(still_missing),
                   THEN_MISSING=' '.join(still_missing if then_missing is None else then_missing),
                   BROKEN='1' if broken else '')
        result = subprocess.run(['bash', str(scripts / 'playwright-browsers.sh'), *browsers],
                                env=env, capture_output=True, text=True, timeout=60)
        return result, calls.read_text().splitlines()

    def test_missing_packages_go_through_apt_install(self):
        result, calls = self.run_script('chromium', 'firefox', missing=['libnss3', 'fonts-unifont'])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(calls, ['npx playwright install-deps --dry-run chromium firefox',
                                 'apt-install.sh fonts-unifont libnss3',
                                 'npx playwright install-deps --dry-run chromium firefox',
                                 'npx playwright install chromium firefox'])

    def test_packages_the_updated_lists_add_are_installed_too(self):
        """The runner image's package lists are older than the archive until
        apt-install.sh updates them; then installed packages that have a
        newer version are listed too (GEL-580: dbus, libasound2t64, ...)."""
        result, calls = self.run_script('chromium-headless-shell', missing=['fonts-unifont'],
                                        still_missing=['dbus', 'libgbm1'], then_missing=[])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(calls, ['npx playwright install-deps --dry-run chromium-headless-shell',
                                 'apt-install.sh fonts-unifont',
                                 'npx playwright install-deps --dry-run chromium-headless-shell',
                                 'apt-install.sh dbus libgbm1',
                                 'npx playwright install-deps --dry-run chromium-headless-shell',
                                 'npx playwright install chromium-headless-shell'])

    def test_a_package_still_missing_after_the_install_fails(self):
        result, calls = self.run_script('chromium', missing=['libnss3', 'fonts-unifont'],
                                        still_missing=['libnss3'])
        self.assertEqual(result.returncode, 1)
        self.assertIn('  libnss3', result.stdout)
        self.assertNotIn('npx playwright install chromium', calls)

    def test_with_every_package_there_only_the_browsers_install(self):
        result, calls = self.run_script('chromium')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(calls, ['npx playwright install-deps --dry-run chromium',
                                 'npx playwright install chromium'])

    def test_a_failing_dry_run_stops_before_any_install(self):
        result, calls = self.run_script('chromium', broken=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn('apt-get install -s exited with code 100', result.stderr)
        self.assertEqual(calls, ['npx playwright install-deps --dry-run chromium'])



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
