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
