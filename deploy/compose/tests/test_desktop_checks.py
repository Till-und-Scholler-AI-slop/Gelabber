"""desktop/checks.sh, the desktop checks the pre-push hook runs (GEL-548):
the full set where the native media core builds, and on macOS, which has
none, every check that does not link it, saying what it left out. On
macOS lint also runs clippy for Windows and Linux (GEL-549)."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / 'desktop/checks.sh'
LINKS_CORE = ('gelabber-media-core', 'gelabber', 'gelabber-parity')
CROSS_TARGETS = ('x86_64-pc-windows-gnu', 'x86_64-unknown-linux-gnu')
# The crates desktop-native.yml lints on Windows without the core.
CROSS_PACKAGES = ('gelabber', 'gelabber-ui', 'gelabber-call', 'gelabber-client', 'gelabber-i18n')

# Records each call (the program, its arguments and the core directory it
# was given) and fails one whose arguments hold $FAIL_ON.
CARGO = """#!/usr/bin/env python3
import json, os, sys
with open(os.environ['CALLS'], 'a') as out:
    out.write(json.dumps({'program': os.path.basename(sys.argv[0]), 'args': sys.argv[1:],
                          'wrapper': os.environ.get('RUSTC_WRAPPER'), 'core': os.environ.get('GELABBER_MEDIA_LIB_DIR')}) + '\\n')
sys.exit(1 if os.environ.get('FAIL_ON') in sys.argv[1:] else 0)
"""


class Checks(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        bin_dir = self.dir / 'bin'
        bin_dir.mkdir()
        self.bin = bin_dir
        self.sysroot = self.dir / 'sysroot'
        self.install_tools()

    def install_tools(self):
        """Every tool the checks call, and the cross targets in the toolchain."""
        self.tool('cargo', CARGO)
        self.tool('cargo-zigbuild', CARGO)
        self.tool('zig', '#!/bin/sh\n')
        self.tool('rustc', f'#!/bin/sh\necho {self.sysroot}\n')
        for target in ('aarch64-apple-darwin', *CROSS_TARGETS):
            (self.sysroot / 'lib/rustlib' / target).mkdir(parents=True, exist_ok=True)

    def tool(self, name, script):
        (self.bin / name).write_text(script)
        (self.bin / name).chmod(0o755)

    def tearDown(self):
        self.tmp.cleanup()

    def run_step(self, system, step, fail_on=''):
        (self.bin / 'uname').write_text(f'#!/bin/sh\necho {system}\n')
        (self.bin / 'uname').chmod(0o755)
        # Only the system's own tools besides the stubs, so a zig installed here does not count.
        env = {**os.environ, 'PATH': f'{self.bin}:/usr/bin:/bin', 'CALLS': str(self.dir / 'calls'),
               'FAIL_ON': fail_on}
        env.pop('GELABBER_MEDIA_LIB_DIR', None)
        (self.dir / 'calls').unlink(missing_ok=True)
        result = subprocess.run(['bash', str(SCRIPT), step], cwd=self.dir, env=env, capture_output=True, text=True)
        calls = self.dir / 'calls'
        recorded = [json.loads(line) for line in calls.read_text().splitlines()] if calls.exists() else []
        return result, recorded

    def notes(self, result):
        return [line for line in result.stdout.splitlines() if line.startswith('pre-push: ')]

    def test_uses_available_cache_without_requiring_it(self):
        self.tool('sccache', '#!/bin/sh\n')
        result, calls = self.run_step('Linux', 'lint')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls[1]['wrapper'], os.environ.get('RUSTC_WRAPPER', 'sccache'))

    def test_macos_lints_every_crate_against_an_empty_core(self):
        result, calls = self.run_step('Darwin', 'lint')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([(call['program'], call['args'][0]) for call in calls[:2]], [('cargo', 'fmt'), ('cargo', 'clippy')])
        clippy = calls[1]
        self.assertNotIn('--exclude', clippy['args'])
        self.assertNotIn('-p', clippy['args'])
        self.assertTrue(Path(clippy['core']).is_dir())
        self.assertEqual(list(Path(clippy['core']).iterdir()), [])
        self.assertEqual(self.notes(result), [])

    def test_macos_lint_also_runs_clippy_for_windows_and_linux_on_the_crates_ci_lints_without_the_core(self):
        result, calls = self.run_step('Darwin', 'lint')
        self.assertEqual(result.returncode, 0, result.stderr)
        cross = calls[2:]
        self.assertEqual([call['program'] for call in cross], ['cargo-zigbuild'] * len(CROSS_TARGETS))
        for target, call in zip(CROSS_TARGETS, cross):
            args = call['args']
            self.assertEqual(args[0], 'clippy')
            self.assertEqual(args[args.index('--target') + 1], target)
            self.assertEqual({args[i + 1] for i, arg in enumerate(args) if arg == '-p'}, set(CROSS_PACKAGES))
            self.assertEqual(args[-3:], ['--', '-D', 'warnings'])
            self.assertIn('--all-targets', args)
            self.assertEqual(list(Path(call['core']).iterdir()), [])

    def test_macos_lint_fails_with_the_install_command_for_each_missing_cross_tool(self):
        cases = {
            'zig': ('brew install zig',),
            'cargo-zigbuild': ('cargo install --locked cargo-zigbuild',),
            'x86_64-pc-windows-gnu': ('rustup target add x86_64-pc-windows-gnu',),
            'all': ('brew install zig', 'cargo install --locked cargo-zigbuild',
                    'rustup target add x86_64-pc-windows-gnu x86_64-unknown-linux-gnu'),
        }
        for missing, install in cases.items():
            with self.subTest(missing):
                self.install_tools()
                for name in (('zig', 'cargo-zigbuild', *CROSS_TARGETS) if missing == 'all' else (missing,)):
                    if name in CROSS_TARGETS:
                        (self.sysroot / 'lib/rustlib' / name).rmdir()
                    else:
                        (self.bin / name).unlink()
                result, calls = self.run_step('Darwin', 'lint')
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(calls, [])
                lines = result.stderr.splitlines()
                self.assertEqual(len(lines), 1, result.stderr)
                self.assertTrue(lines[0].startswith('pre-push: '))
                self.assertTrue(lines[0].endswith(': ' + ' && '.join(install)), lines[0])

    def test_linux_lint_runs_no_cross_target_clippy_and_needs_no_cross_tools(self):
        (self.bin / 'zig').unlink()
        result, calls = self.run_step('Linux', 'lint')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([(call['program'], call['args'][0]) for call in calls], [('cargo', 'fmt'), ('cargo', 'clippy')])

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
        self.assertTrue(any('package(gelabber-media-core) | (package(gelabber-call) & test(/^media::/))' in call['args'] for call in tests))
        self.assertTrue(all('--exclude' not in call['args'] and call['core'] is None for call in tests))
        result, builds = self.run_step('Linux', 'build')
        self.assertEqual([call['args'] for call in builds], [ ['build', '--locked', '--manifest-path', 'desktop/Cargo.toml', '-p', 'gelabber']])
        self.assertEqual(self.notes(result), [])

    def test_a_failing_check_fails_its_step_on_macos(self):
        for step, command in (('lint', 'clippy'), ('lint', 'x86_64-pc-windows-gnu'), ('test', 'nextest')):
            with self.subTest(command):
                result, calls = self.run_step('Darwin', step, fail_on=command)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(command, calls[-1]['args'])


if __name__ == '__main__':
    unittest.main()
