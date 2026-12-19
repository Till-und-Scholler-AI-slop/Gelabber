"""libwebrtc-fetch.sh (Linux) and libwebrtc-fetch.ps1 (Windows) take a stored
libwebrtc package only with the SHA-256 the repository lists
(desktop/native/scripts, GEL-470, GEL-649).

The real script runs from a copy of desktop/native with its own list of
SHA-256s, and a stand-in gh on PATH that serves the release's asset from a
file (or holds none): python3 -m unittest discover -s desktop/packaging/tests
"""
import gzip
import hashlib
import importlib.util
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
_SPEC = importlib.util.spec_from_file_location('prerequisites', ROOT / 'deploy/compose/tests/prerequisites.py')
prerequisites = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(prerequisites)
SCRIPTS = ROOT / 'desktop/native/scripts'

# gh release download libwebrtc-packages --repo R --pattern NAME --dir DIR
FAKE_GH = r'''#!/usr/bin/env python3
import os, shutil, sys
args = sys.argv[1:]
with open(os.environ['CALLS'], 'a') as calls:
    calls.write(' '.join(args) + '\n')
if args[:3] != ['release', 'download', 'libwebrtc-packages']:
    sys.exit(f'stand-in gh: unexpected call {args}')
asset = os.environ.get('ASSET', '')
if not asset:
    sys.exit('release asset not found')
pattern, directory = args[args.index('--pattern') + 1], args[args.index('--dir') + 1]
# Whatever gh prints must not reach $GITHUB_OUTPUT, which takes the script's stdout.
print(f'downloading {pattern}')
shutil.copy(asset, os.path.join(directory, pattern))
'''


class Fetch:
    """What both scripts do; a subclass names its package and runs its script."""

    def setUp(self):
        self.tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        native = self.tmp / 'desktop/native'
        (native / 'scripts').mkdir(parents=True)
        self.script = Path(shutil.copy(SCRIPTS / self.SCRIPT, native / 'scripts'))
        self.pins = native / 'libwebrtc-packages.sha256'
        bin_dir = self.tmp / 'bin'
        bin_dir.mkdir()
        (bin_dir / 'gh').write_text(FAKE_GH)
        (bin_dir / 'gh').chmod(0o755)
        self.calls = self.tmp / 'calls'
        self.calls.touch()
        self.package = self.tmp / 'package'
        self.env = dict(os.environ, PATH=f'{bin_dir}:{os.environ["PATH"]}',
                        CALLS=str(self.calls), GITHUB_REPOSITORY='owner/repo', ASSET='')

    def asset(self, files):
        """A package archive holding `files` (path: content)."""
        content = self.tmp / 'content'
        for name, text in files.items():
            (content / name).parent.mkdir(parents=True, exist_ok=True)
            (content / name).write_text(text)
        tar = self.tmp / 'asset.tar'
        with tarfile.open(tar, 'w') as archive:
            for name in files:
                archive.add(content / name, arcname=name)
        return self.compress(tar)

    def listed(self, sha256):
        self.pins.write_text(f'# SHA-256 of the stored packages\n{sha256}  {self.ASSET}\n')

    def run_script(self, or_build=False, asset=None):
        """The script's result; `stdout` is what a step appends to $GITHUB_OUTPUT."""
        return self.run_command(or_build, dict(self.env, ASSET=str(asset) if asset else ''))

    def left_in_package(self):
        return sorted(str(p.relative_to(self.package)) for p in self.package.rglob('*')) \
            if self.package.exists() else []

    def test_the_listed_package_is_unpacked(self):
        asset = self.asset({self.LIBRARY: 'archive', 'include/api.h': 'header'})
        self.listed(hashlib.sha256(asset.read_bytes()).hexdigest())
        result = self.run_script(asset=asset)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, 'found=true\n')
        self.assertEqual((self.package / self.LIBRARY).read_text(), 'archive')
        # The download is gone; only the package is left.
        self.assertEqual(self.left_in_package(), ['include', 'include/api.h', 'lib', self.LIBRARY])

    def test_a_package_with_another_sha256_is_refused(self):
        listed = self.asset({self.LIBRARY: 'the package that was stored'})
        self.listed(hashlib.sha256(listed.read_bytes()).hexdigest())
        replaced = self.asset({self.LIBRARY: 'a package someone put there since'})
        for or_build in (False, True):
            with self.subTest(or_build=or_build):
                result = self.run_script(or_build, asset=replaced)
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn('found=', result.stdout)
                self.assertIn('is not the one desktop/native/libwebrtc-packages.sha256 lists', result.stderr)
                self.assertEqual(self.left_in_package(), [])

    def test_a_package_without_the_library_is_refused(self):
        asset = self.asset({'include/api.h': 'header'})
        self.listed(hashlib.sha256(asset.read_bytes()).hexdigest())
        result = self.run_script(or_build=True, asset=asset)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn('found=', result.stdout)
        self.assertIn(f'holds no {self.LIBRARY}', result.stderr)

    def test_an_unlisted_package_is_not_downloaded(self):
        asset = self.asset({self.LIBRARY: 'archive'})
        self.pins.write_text(f'{hashlib.sha256(asset.read_bytes()).hexdigest()}  other-{self.ASSET}\n')
        result = self.run_script(asset=asset)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, '')
        self.assertIn(f'lists no {self.ASSET}', result.stderr)
        result = self.run_script(or_build=True, asset=asset)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, 'found=false\n')
        self.assertEqual(self.calls.read_text(), '')
        self.assertEqual(self.left_in_package(), [])

    def test_a_listed_package_missing_from_the_release(self):
        self.listed('0' * 64)
        result = self.run_script()
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, '')
        self.assertIn(f'holds no {self.ASSET}', result.stderr)
        result = self.run_script(or_build=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, 'found=false\n')
        self.assertEqual(self.left_in_package(), [])


@prerequisites.requires(shutil.which('zstd'), 'zstd')
class LinuxPackage(Fetch, unittest.TestCase):
    SCRIPT = 'libwebrtc-fetch.sh'
    KEY = 'libwebrtc-linux-x64-0123abcd'
    ASSET = f'{KEY}.tar.zst'
    LIBRARY = 'lib/libwebrtc.a'

    def compress(self, tar):
        subprocess.run(['zstd', '-q', '-f', str(tar), '-o', f'{tar}.zst'], check=True)
        return Path(f'{tar}.zst')

    def run_command(self, or_build, env):
        return subprocess.run(['bash', str(self.script), *(['--or-build'] if or_build else []),
                               self.KEY, str(self.package)],
                              env=env, capture_output=True, text=True, timeout=60)


@prerequisites.requires(shutil.which('pwsh'), 'pwsh')
class WindowsPackage(Fetch, unittest.TestCase):
    SCRIPT = 'libwebrtc-fetch.ps1'
    KEY = 'libwebrtc-windows-x64-0123abcd'
    ASSET = f'{KEY}.tar.gz'
    LIBRARY = 'lib/webrtc.lib'

    def compress(self, tar):
        packed = Path(f'{tar}.gz')
        packed.write_bytes(gzip.compress(tar.read_bytes()))
        return packed

    def run_command(self, or_build, env):
        # As GitHub runs a pwsh step: it ends with the last program's exit code.
        output = self.tmp / 'output'
        output.write_text('')
        step = ("$ErrorActionPreference = 'stop'\n"
                f"& $env:SCRIPT {'-OrBuild' if or_build else ''} -Key $env:KEY -Package $env:PACKAGE >> $env:GITHUB_OUTPUT\n"
                'if (Test-Path -LiteralPath variable:\\LASTEXITCODE) { exit $LASTEXITCODE }')
        env = dict(env, SCRIPT=str(self.script), KEY=self.KEY, PACKAGE=str(self.package), GITHUB_OUTPUT=str(output),
                   NO_COLOR='1', POWERSHELL_TELEMETRY_OPTOUT='1')
        result = subprocess.run(['pwsh', '-NoProfile', '-NonInteractive', '-Command', step],
                                env=env, capture_output=True, text=True, timeout=60)
        result.stdout = output.read_text()
        # PowerShell wraps the messages of its errors.
        result.stderr = re.sub(r'\s*\n\s*\|?\s*', ' ', result.stderr)
        return result


if __name__ == '__main__':
    unittest.main()
