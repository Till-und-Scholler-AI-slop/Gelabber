"""desktop/checks.sh, the desktop checks the pre-push hook runs (GEL-548):
the full set where the native media core builds, and on macOS, which has
none, every check that does not link it, saying what it left out."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / 'desktop/checks.sh'
LINKS_CORE = ('gelabber-media-core', 'gelabber', 'gelabber-parity')

# Records each call (its arguments and the core directory it was given) and
# fails one whose arguments hold $FAIL_ON.
CARGO = """#!/usr/bin/env python3
import json, os, sys
with open(os.environ['CALLS'], 'a') as out:
    out.write(json.dumps({'args': sys.argv[1:], 'core': os.environ.get('GELABBER_MEDIA_LIB_DIR')}) + '\\n')
sys.exit(1 if os.environ.get('FAIL_ON') in sys.argv[1:] else 0)
"""


class Checks(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        bin_dir = self.dir / 'bin'
        bin_dir.mkdir()
        (bin_dir / 'cargo').write_text(CARGO)
        (bin_dir / 'cargo').chmod(0o755)
        self.bin = bin_dir

    def tearDown(self):
        self.tmp.cleanup()

    def run_step(self, system, step, fail_on=''):
        (self.bin / 'uname').write_text(f'#!/bin/sh\necho {system}\n')
        (self.bin / 'uname').chmod(0o755)
        env = {**os.environ, 'PATH': f'{self.bin}:{os.environ["PATH"]}', 'CALLS': str(self.dir / 'calls'),
               'FAIL_ON': fail_on}
        env.pop('GELABBER_MEDIA_LIB_DIR', None)
        (self.dir / 'calls').unlink(missing_ok=True)
        result = subprocess.run(['bash', str(SCRIPT), step], cwd=self.dir, env=env, capture_output=True, text=True)
        calls = self.dir / 'calls'
        recorded = [json.loads(line) for line in calls.read_text().splitlines()] if calls.exists() else []
        return result, recorded

    def notes(self, result):
        return [line for line in result.stdout.splitlines() if line.startswith('pre-push: ')]

    def test_macos_lints_every_crate_against_an_empty_core(self):
        result, calls = self.run_step('Darwin', 'lint')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([call['args'][0] for call in calls], ['fmt', 'clippy'])
        clippy = calls[1]
        self.assertNotIn('--exclude', clippy['args'])
        self.assertNotIn('-p', clippy['args'])
        self.assertTrue(Path(clippy['core']).is_dir())
        self.assertEqual(list(Path(clippy['core']).iterdir()), [])
        self.assertEqual(self.notes(result), [])

    def test_macos_tests_every_crate_that_does_not_link_the_core_and_says_which_it_left_out(self):
        result, calls = self.run_step('Darwin', 'test')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([call['args'][:2] for call in calls], [['nextest', 'run'], ['test', '--locked']])
        for call in calls:
            self.assertIn('--workspace', call['args'])
            excluded = {call['args'][i + 1] for i, arg in enumerate(call['args']) if arg == '--exclude'}
            self.assertEqual(excluded, set(LINKS_CORE))
        [note] = self.notes(result)
        for package in LINKS_CORE:
            self.assertIn(package, note)
        self.assertIn('CI runs it', note)

    def test_macos_does_not_build_the_app_and_says_so(self):
        result, calls = self.run_step('Darwin', 'build')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls, [])
        [note] = self.notes(result)
        self.assertIn('cargo build -p gelabber', note)

    def test_linux_runs_the_media_core_tests_and_builds_the_app(self):
        _, tests = self.run_step('Linux', 'test')
        self.assertIn(['--profile', 'ci-media'], [call['args'][2:4] for call in tests])
        self.assertTrue(any('package(gelabber-media-core) | package(gelabber-call)' in call['args'] for call in tests))
        self.assertTrue(all('--exclude' not in call['args'] and call['core'] is None for call in tests))
        result, builds = self.run_step('Linux', 'build')
        self.assertEqual([call['args'] for call in builds], [ ['build', '--locked', '--manifest-path', 'desktop/Cargo.toml', '-p', 'gelabber']])
        self.assertEqual(self.notes(result), [])

    def test_a_failing_check_fails_its_step_on_macos(self):
        for step, command in (('lint', 'clippy'), ('test', 'nextest')):
            with self.subTest(step):
                result, calls = self.run_step('Darwin', step, fail_on=command)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(calls[-1]['args'][0], command)


if __name__ == '__main__':
    unittest.main()
