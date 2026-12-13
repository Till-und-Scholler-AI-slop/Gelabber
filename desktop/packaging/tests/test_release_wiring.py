"""How desktop-release.yml attaches the app to a release: python3 -m unittest
discover -s desktop/packaging/tests

Both uploads wait for the whole build of desktop-native.yml, the third-party
notices included, so no release goes out with notices that are out of date.
The pacman repository is built beside them (desktop-arch-repo.yml), so the
Windows app does not wait for its Arch container, and it is published only
after the tarball its PKGBUILD downloads is attached. The workflows are read
as parsed data, with deploy/compose/tests/workflow_data.py and the PyYAML its
requirements.txt pins."""
import importlib.util
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]


def _module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# A missing tool skips a test here and fails it in CI, as everywhere (GEL-375).
prerequisites = _module('prerequisites', ROOT / 'deploy/compose/tests/prerequisites.py')
try:
    workflow_data = _module('workflow_data', ROOT / 'deploy/compose/tests/workflow_data.py')
except ImportError:
    workflow_data = None

RELEASE = 'desktop-release.yml'
BUILD = 'desktop-native.yml'
ARCH = 'desktop-arch-repo.yml'


def load(name):
    if workflow_data is None:
        prerequisites.missing('PyYAML (deploy/compose/tests/requirements.txt)')
    return workflow_data.load(name)


def job(name, job_id):
    return load(name)['jobs'][job_id]


def needs(name, job_id):
    value = job(name, job_id).get('needs', [])
    return {value} if isinstance(value, str) else set(value)


def scripts(step_owner):
    """The `run:` scripts of a job's steps, each ending in a newline."""
    return ''.join(f"{step['run'].rstrip()}\n" for step in step_owner.get('steps', []) if 'run' in step)


def artifacts(step_owner, action):
    """The artifact names of a job's upload- or download-artifact steps."""
    return [step['with']['name'] for step in step_owner.get('steps', [])
            if step.get('uses', '').startswith(f'actions/{action}-artifact@')]


def step(step_owner, name):
    found = [s for s in step_owner.get('steps', []) if s.get('name') == name]
    if len(found) != 1:
        raise AssertionError(f'{len(found)} steps named {name!r}')
    return found[0]


class ReleaseWiring(unittest.TestCase):
    def test_the_build_holds_the_notices_and_both_apps(self):
        self.assertEqual(job(RELEASE, 'build')['uses'], f'./.github/workflows/{BUILD}')
        for job_id in ('notices', 'core-windows', 'prebuilt'):
            with self.subTest(job=job_id):
                self.assertIn(job_id, load(BUILD)['jobs'])

    def test_uploads_wait_for_the_build(self):
        for job_id in ('release-asset', 'release-asset-windows'):
            with self.subTest(job=job_id):
                self.assertIn('build', needs(RELEASE, job_id))

    def test_the_windows_app_does_not_wait_for_the_pacman_repository(self):
        # The release builds the repository in a job of its own after `build`;
        # `build` itself skips it in a release (test_desktop_native_modes.py, deploy).
        self.assertEqual(needs(RELEASE, 'release-asset-windows'), {'build'})
        arch = job(RELEASE, 'arch-repo')
        self.assertEqual(arch['uses'], f'./.github/workflows/{ARCH}')
        self.assertEqual(needs(RELEASE, 'arch-repo'), {'build'})
        self.assertEqual(arch['with'], {'release_tag': '${{ github.event.release.tag_name || inputs.release_tag }}'})
        self.assertEqual(arch['secrets'], {'ARCH_REPO_GPG_KEY': '${{ secrets.ARCH_REPO_GPG_KEY }}'})
        self.assertEqual(job(BUILD, 'arch-repo')['uses'], f'./.github/workflows/{ARCH}')
        self.assertNotIn('ARCH_REPO_GPG_KEY', job(RELEASE, 'build')['secrets'])

    def test_the_repository_is_published_after_the_tarball(self):
        self.assertIn('release-asset', needs(RELEASE, 'arch-repo-publish'))
        self.assertIn('release-asset', needs(RELEASE, 'arch-repo-pages'))
        # The artifact it publishes is the release's own repository.
        self.assertIn('arch-repo', needs(RELEASE, 'arch-repo-pages'))
        self.assertEqual(artifacts(job(RELEASE, 'arch-repo-pages'), 'download'), ['arch-repo'])
        self.assertEqual(artifacts(job(ARCH, 'arch-repo'), 'upload'), ['arch-repo'])

    def test_the_pages_artifact_is_uploaded_a_job_before_the_deployment(self):
        # Right after an upload in the same job, deploy-pages often finds no
        # artifact (actions/deploy-pages#451, GEL-73).
        self.assertIn('arch-repo-pages', needs(RELEASE, 'arch-repo-publish'))
        uses = lambda job_id: [s.get('uses', '') for s in job(RELEASE, job_id)['steps']]
        self.assertTrue(any(u.startswith('actions/upload-pages-artifact@') for u in uses('arch-repo-pages')))
        self.assertFalse(any('upload-pages-artifact' in u for u in uses('arch-repo-publish')))
        self.assertIn('${{ needs.arch-repo-pages.outputs.artifact }}',
                      [s.get('with', {}).get('artifact_name') for s in job(RELEASE, 'arch-repo-publish')['steps']])

    def test_the_release_becomes_latest_only_once_both_apps_are_attached(self):
        # The apps' updater and the web's download links read releases/latest/download.
        # The pacman repository is built and tested first too, as when `build` held it.
        self.assertEqual(needs(RELEASE, 'mark-latest'), {'release-asset', 'release-asset-windows', 'arch-repo'})
        mark = scripts(job(RELEASE, 'mark-latest'))
        self.assertIn('gh release edit "$TAG" --latest', mark)
        self.assertIn('sort -V', mark)
        # That image_set.py creates the release with --latest=false is
        # test_image_set.py's (deploy), which runs when image_set.py changes.


class NativeWiring(unittest.TestCase):
    """The native app's assets go out under their own names; the update
    manifest names its installer."""

    def test_the_build_makes_the_native_artifacts(self):
        linux, windows = job(BUILD, 'core-linux'), job(BUILD, 'core-windows')
        self.assertIn('gelabber-native-linux-x64', artifacts(linux, 'upload'))
        self.assertIn('desktop/packaging/native/tarball.sh', scripts(linux))
        self.assertIn('gelabber-native-windows-x64', artifacts(windows, 'upload'))
        self.assertEqual(step(windows, 'Native installer')['run'], './desktop/packaging/native/windows/build-installer.ps1')
        installer = (ROOT / 'desktop/packaging/native/windows/build-installer.ps1').read_text()
        self.assertIn('desktop\\packaging\\native\\windows\\installer.nsi', installer)
        # In which modes they are made (never for a pull request but a
        # release candidate): deploy/compose/tests/test_desktop_native_modes.py.

    def smoke_test(self, package):
        """What core-linux's smoke test builds and starts, as lines of
        `cargo ...` and `smoke.sh ...`, with the input package."""
        smoke = step(job(BUILD, 'core-linux'), 'Native app smoke test')
        self.assertEqual(smoke['env']['PACKAGED'], '${{ inputs.package }}')
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for path, name in (('bin/cargo', 'cargo'), ('desktop/packaging/native/smoke.sh', 'smoke.sh')):
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text(f'#!/bin/sh\necho "{name} $*" >> "$LOG"\n')
                (root / path).chmod(0o755)
            if package:
                # Supply the archive from the preceding packaging step. Only
                # its extracted binary can record this invocation.
                name = 'gelabber-native-linux-x64'
                binary = root / 'gelabber'
                binary.write_text('#!/bin/sh\necho "packaged $*" >> "$LOG"\n')
                binary.chmod(0o755)
                with tarfile.open(root / f'{name}.tar.gz', 'w:gz') as archive:
                    archive.add(binary, arcname=f'{name}/gelabber')
                binary.unlink()
                (root / 'desktop/packaging/native/smoke.sh').write_text(
                    '#!/bin/sh\necho smoke.sh >> "$LOG"\nexec "$@"\n')
            env = {**os.environ, 'PATH': f'{root / "bin"}{os.pathsep}{os.environ["PATH"]}',
                   'LOG': str(root / 'log'), 'PACKAGED': 'true' if package else 'false'}
            subprocess.run(['bash', '-c', smoke['run']], cwd=root, env=env, check=True)
            return (root / 'log').read_text().splitlines()

    def test_pull_requests_build_and_start_the_native_app(self):
        linux, windows = job(BUILD, 'core-linux'), job(BUILD, 'core-windows')
        self.assertEqual(self.smoke_test(package=False), [
            'cargo build --locked --manifest-path desktop/Cargo.toml -p gelabber',
            'smoke.sh desktop/target/debug/gelabber 10'])
        self.assertEqual(step(windows, 'Native app smoke test')['run'], './desktop/packaging/native/windows/smoke.ps1')
        self.assertRegex(scripts(windows), r'cargo build --release [^\n]*-p gelabber\n')
        for owner in (linux, windows):
            self.assertNotIn('pull_request', str(step(owner, 'Native app smoke test').get('if', '')))

    def test_a_packaging_run_starts_the_release_build_it_packed(self):
        # Not a second build of the app in debug (GEL-586).
        self.assertEqual(self.smoke_test(package=True), ['smoke.sh', 'packaged 10'])
        names = [step['name'] for step in job(BUILD, 'core-linux')['steps']]
        self.assertLess(names.index('Package the native app'), names.index('Native app smoke test'))
        self.assertIn('cargo build --release', (ROOT / 'desktop/packaging/native/tarball.sh').read_text())

    def test_the_release_uploads_the_native_assets_and_their_manifests(self):
        linux, windows = job(RELEASE, 'release-asset'), job(RELEASE, 'release-asset-windows')
        self.assertEqual(artifacts(linux, 'download'), ['gelabber-native-linux-x64'])
        self.assertIn('gelabber-native-linux-x64.tar.gz', scripts(linux).split('gh release upload', 1)[1])
        self.assertEqual(artifacts(windows, 'download'), ['gelabber-native-windows-x64'])
        self.assertIn('setup=gelabber-native-windows-x64-setup.exe\n', scripts(windows))
        upload = scripts(windows).split('gh release upload', 1)[1]
        for asset in ('"$setup"', '"$setup.sha256"', '"$setup.sig"', 'latest-native.json'):
            with self.subTest(asset=asset):
                self.assertRegex(upload, rf'(^|\s){re.escape(asset)}(\s|$)')
        # latest.json was the Tauri apps' manifest (0.8); none are left.
        self.assertNotIn('latest.json', upload.replace('latest-native.json', ''))
        # No Tauri app any more: no asset of its own.
        for owner in (linux, windows):
            self.assertNotIn('gelabber-desktop-', str(owner))

    def test_the_manifest_names_the_native_installer(self):
        windows = scripts(job(RELEASE, 'release-asset-windows'))
        self.assertIn('--rawfile signature "$setup.sig"', windows)
        self.assertIn('/releases/download/${TAG}/$setup"', windows)
        self.assertEqual(windows.count('> latest-native.json\n'), 1)

    def test_the_native_app_reads_the_manifest_the_release_writes(self):
        update = (ROOT / 'desktop/ui/src/platform/update.rs').read_text()
        self.assertIn('pub const MANIFEST: &str = "latest-native.json";', update)
        endpoint = re.search(r'const ENDPOINT: &str =\s*"([^"]+)";', update).group(1)
        self.assertTrue(endpoint.endswith('/releases/latest/download/latest-native.json'), endpoint)
        self.assertIn('latest-native.json', scripts(job(RELEASE, 'release-asset-windows')))

    def test_the_pacman_repository_carries_the_native_package(self):
        arch = job(ARCH, 'arch-repo')
        self.assertEqual(artifacts(arch, 'download'), ['gelabber-native-linux-x64'])
        runs = scripts(arch)
        # Built and signed once, for the test and the release alike.
        self.assertEqual(runs.count('repo.sh build '), 1)
        self.assertEqual(runs.count('repo.sh build "$version" gelabber-native-linux-x64.tar.gz site $url\n'), 1)
        # A user's install from the repository, then upgrade and removal; no Tauri package any more.
        self.assertIn('desktop/packaging/arch/repo.sh test site-test gelabber-native-linux-x64.tar.gz\n',
                      step(arch, 'Install, upgrade and remove like a user')['run'])
        self.assertEqual(step(arch, 'Upload the repository')['with']['path'], 'site')
        self.assertNotIn('tauri', str(arch).lower())


class UntouchedRepository(unittest.TestCase):
    """The upgrade test adds a newer pkgrel to the repository it installs
    from; the repository that is uploaded is the one built and signed before
    it. The job's two steps run here with a repo.sh that changes a site."""
    STEPS = ('Install, upgrade and remove like a user', 'The repository is as built')

    def run_steps(self, changes):
        """The exit code of the check, after a repo.sh test that writes to `changes`."""
        arch = job(ARCH, 'arch-repo')
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, text in {'site/x86_64/gelabber.db': 'pkgrel 1\n', 'site/gelabber.asc': 'key\n',
                               'gelabber-native-linux-x64.tar.gz': '',
                               'desktop/packaging/arch/repo.sh':
                                   f'#!/bin/sh\nset -e\necho "pkgrel 2" >> "{changes}/x86_64/gelabber.db"\n'}.items():
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(text)
            (root / 'desktop/packaging/arch/repo.sh').chmod(0o755)
            code = None
            for name in self.STEPS:
                result = subprocess.run(['bash', '-e', '-c', step(arch, name)['run']], cwd=root,
                                        capture_output=True, text=True, env={**os.environ, 'LC_ALL': 'C'})
                code = result.returncode
                if code:
                    break
            built = (root / 'site/x86_64/gelabber.db').read_text()
            return name, code, built

    def test_the_test_changes_a_copy_and_the_built_repository_goes_out(self):
        # repo.sh test is handed the copy as its site: "$2".
        name, code, built = self.run_steps('$2')
        self.assertEqual((name, code, built), (self.STEPS[-1], 0, 'pkgrel 1\n'))

    def test_a_test_that_changes_the_built_repository_stops_the_upload(self):
        name, code, built = self.run_steps('site')
        self.assertEqual((name, built), (self.STEPS[-1], 'pkgrel 1\npkgrel 2\n'))
        self.assertNotEqual(code, 0)


class LintPins(unittest.TestCase):
    def test_lint_sh_and_the_deploy_job_pin_the_same_shellcheck(self):
        # Two pins, one tool: a script that passes one shellcheck could fail the other.
        lint = (ROOT / 'desktop/packaging/lint.sh').read_text()
        pinned = dict(re.findall(r'^(SHELLCHECK_(?:VERSION|SHA256))=(\S+)$', lint, re.M))
        steps = [s for s in job('ci.yml', 'deploy')['steps'] if 'SHELLCHECK_VERSION' in s.get('env', {})]
        self.assertEqual(len(steps), 1)
        env = steps[0]['env']
        self.assertEqual(pinned, {'SHELLCHECK_VERSION': str(env['SHELLCHECK_VERSION']),
                                  'SHELLCHECK_SHA256': env['SHELLCHECK_SHA256']})


if __name__ == '__main__':
    unittest.main()
