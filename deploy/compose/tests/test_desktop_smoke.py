"""The Linux app launches under Xvfb even when the media core tests are off."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from workflow_data import load


class LinuxSmoke(unittest.TestCase):
    def test_x11_keyboard_runtime_is_installed_in_both_modes(self):
        steps = load('desktop-native.yml')['jobs']['core-linux']['steps']
        setup = next(step['run'] for step in steps if step.get('name') == 'Build and test tools')
        with tempfile.TemporaryDirectory() as tmp:
            installer = Path(tmp) / '.github/workflows/scripts/apt-install.sh'
            installer.parent.mkdir(parents=True)
            installer.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\n')
            installer.chmod(0o755)
            for core in ('false', 'true'):
                with self.subTest(core_tests=core):
                    result = subprocess.run(['bash', '-c', setup], cwd=tmp, check=True,
                                            env=dict(os.environ, CORE_TESTS=core), capture_output=True, text=True)
                    self.assertIn('libxkbcommon-x11-0', result.stdout.splitlines())

    def test_release_smoke_launches_the_unpacked_app_with_its_own_core(self):
        steps = load('desktop-native.yml')['jobs']['core-linux']['steps']
        smoke = next(step['run'] for step in steps if step.get('name') == 'Native app smoke test')
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script = root / 'desktop/packaging/native/smoke.sh'
            script.parent.mkdir(parents=True)
            script.write_text('#!/bin/sh\nset -eu\ntest -z "${LD_LIBRARY_PATH:-}"\nexec "$1"\n')
            script.chmod(0o755)
            package = root / 'gelabber-native-linux-x64'
            package.mkdir()
            binary = package / 'gelabber'
            binary.write_text('#!/bin/sh\ncat "$(dirname "$0")/libgelabber_media.so"\n')
            binary.chmod(0o755)
            core = package / 'libgelabber_media.so'
            core.write_text('packaged core')
            subprocess.run(['tar', '-czf', package.name + '.tar.gz', package.name], cwd=root, check=True)
            core.unlink()
            binary.unlink()
            package.rmdir()
            result = subprocess.run(['bash', '-c', smoke], cwd=root, capture_output=True, text=True,
                                    env=dict(os.environ, PACKAGED='true', LD_LIBRARY_PATH='/build/core'))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, 'packaged core')
