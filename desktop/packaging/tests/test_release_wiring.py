"""How desktop-release.yml attaches the app to a release: python3 -m unittest
discover -s desktop/packaging/tests

Both uploads wait for the whole build of desktop-native.yml, the third-party
notices included, so no release goes out with notices that are out of date.
The pacman repository is built beside them (desktop-arch-repo.yml), so the
Windows app does not wait for its Arch container, and it is published only
after the tarball its PKGBUILD downloads is attached. The Flatpak
(desktop-flatpak.yml) is built beside it too, and nothing else waits for it.
The workflows are read as parsed data, with deploy/compose/tests/workflow_data.py
and the PyYAML its requirements.txt pins; their `if:`s are evaluated with
workflow_expressions.py."""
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
expressions = _module('workflow_expressions', ROOT / 'deploy/compose/tests/workflow_expressions.py')

RELEASE = 'desktop-release.yml'
BUILD = 'desktop-native.yml'
ARCH = 'desktop-arch-repo.yml'
FLATPAK = 'desktop-flatpak.yml'
PUBLISHED = 'https://till-und-scholler-ai-slop.github.io/Gelabber'
START = '.github/workflows/scripts/start-build-container.sh'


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
            'cargo build --locked --manifest-path desktop/Cargo.toml --workspace --bins --tests',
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
    WORKFLOW, JOB, SCRIPT, SITE = ARCH, 'arch-repo', 'desktop/packaging/arch/repo.sh', 'site'
    FILE, KEY = 'x86_64/gelabber.db', 'gelabber.asc'
    STEPS = ('Install, upgrade and remove like a user', 'The repository is as built')

    def run_steps(self, changes):
        """The exit code of the check, after a repo.sh test that writes to `changes`."""
        owner = job(self.WORKFLOW, self.JOB)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, text in {f'{self.SITE}/{self.FILE}': 'pkgrel 1\n', f'{self.SITE}/{self.KEY}': 'key\n',
                               'gelabber-native-linux-x64.tar.gz': '',
                               self.SCRIPT: f'#!/bin/sh\nset -e\necho "pkgrel 2" >> "{changes}/{self.FILE}"\n'}.items():
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(text)
            (root / self.SCRIPT).chmod(0o755)
            code = None
            for name in self.STEPS:
                result = subprocess.run(['bash', '-e', '-c', step(owner, name)['run']], cwd=root,
                                        capture_output=True, text=True, env={**os.environ, 'LC_ALL': 'C'})
                code = result.returncode
                if code:
                    break
            built = (root / self.SITE / self.FILE).read_text()
            return name, code, built

    def test_the_test_changes_a_copy_and_the_built_repository_goes_out(self):
        # repo.sh test is handed the copy as its site: "$2".
        name, code, built = self.run_steps('$2')
        self.assertEqual((name, code, built), (self.STEPS[-1], 0, 'pkgrel 1\n'))

    def test_a_test_that_changes_the_built_repository_stops_the_upload(self):
        name, code, built = self.run_steps(self.SITE)
        self.assertEqual((name, built), (self.STEPS[-1], 'pkgrel 1\npkgrel 2\n'))
        self.assertNotEqual(code, 0)


class UntouchedFlatpakRepository(UntouchedRepository):
    """The same for the Flatpak, whose update test commits a newer build."""
    WORKFLOW, JOB, SCRIPT, SITE = FLATPAK, 'flatpak', 'desktop/packaging/flatpak/repo.sh', 'flatpak'
    FILE, KEY = 'repo/summary', 'gelabber.flatpakref'
    STEPS = ('Install, update and remove like a user', 'The repository is as built')


def variables_read(script):
    """The upper-case variables a step's script reads, itself or through the
    packaging scripts it calls."""
    texts = [script]
    todo = [ROOT / path for path in re.findall(r'desktop/packaging/[\w./-]+\.sh', script)]
    seen = set()
    while todo:
        path = todo.pop().resolve()
        if path not in seen:
            seen.add(path)
            texts.append(path.read_text())
            todo += [path.parent / called for called in re.findall(r'\$here/([\w./-]+\.sh)', texts[-1])]
    return set(re.findall(r'\$\{?([A-Z][A-Z0-9_]*)', '\n'.join(texts)))


class BuildContainer(unittest.TestCase):
    """Both package jobs work as root in the container that a step starts
    (start-build-container.sh, GEL-757). A `run:` gets there only through its
    shell, and sees only the variables that shell names. No pull request runs
    these jobs, and a missing name shows only in a release."""
    KEY = 'ARCH_REPO_GPG_KEY'
    # What runs on the runner itself.
    HOST = {'Start the Arch container', 'Start the Ubuntu container'}

    def runs(self, name, job_id):
        """(step, its shell) for every `run:` of the job."""
        spec = job(name, job_id)
        default = spec.get('defaults', {}).get('run', {}).get('shell')
        return [(s, s.get('shell', default)) for s in spec['steps'] if 'run' in s]

    def test_every_step_runs_in_the_container_with_the_variables_it_reads(self):
        container = re.search(r'--name (\S+)', (ROOT / START).read_text()).group(1)
        for name, job_id in ((ARCH, 'arch-repo'), (FLATPAK, 'flatpak')):
            owner = {**load(name).get('env', {}), **job(name, job_id)['env']}
            for spec, shell in self.runs(name, job_id):
                with self.subTest(workflow=name, step=spec['name']):
                    if spec['name'] in self.HOST:
                        self.assertEqual(shell, 'bash')
                        continue
                    # `sh -e`, as the runner runs a step of a job in a container.
                    inside = re.fullmatch(rf'docker exec((?: -e \w+)*) {container} sh -e \{{0\}}', shell or '')
                    self.assertTrue(inside, f'runs on the runner: {shell}')
                    given = {*owner, *spec.get('env', {})}
                    needed = {read for read in variables_read(spec['run'])
                              if read in given or read == 'CI' or read.startswith(('GITHUB_', 'RUNNER_'))}
                    if 'repo.sh build ' not in spec['run']:
                        # repo.sh test takes the key the build left in the container.
                        needed.discard(self.KEY)
                    self.assertEqual(set(inside.group(1).split(' -e ')[1:]), needed)

    def test_the_container_starts_after_the_checkout_and_before_its_steps(self):
        for name, job_id in ((ARCH, 'arch-repo'), (FLATPAK, 'flatpak')):
            with self.subTest(workflow=name):
                steps = job(name, job_id)['steps']
                start = next(index for index, s in enumerate(steps) if START in s.get('run', ''))
                self.assertEqual([s.get('uses', '').split('@')[0] for s in steps[:start]], ['actions/checkout'])

    def test_the_arch_container_is_not_privileged(self):
        self.assertEqual(step(job(ARCH, 'arch-repo'), 'Start the Arch container')['run'],
                         f'{START} archlinux:base-devel')


def ancestors(name, job_id):
    """Every job `job_id` waits for, directly or not."""
    found, todo = set(), list(needs(name, job_id))
    while todo:
        current = todo.pop()
        if current not in found:
            found.add(current)
            todo += needs(name, current)
    return found


def release_run(variables, failing=()):
    """{job: result} of desktop-release.yml dispatched for a release with the
    repository variables `variables`, where the jobs in `failing` fail and
    all others that run succeed. A job runs when its `if:` holds, with
    success() true when all it needs succeeded, as on GitHub."""
    jobs = dict(load(RELEASE)['jobs'])
    results, outputs = {}, {}
    while jobs:
        ready = [job_id for job_id, spec in jobs.items() if all(need in results for need in needs(RELEASE, job_id))]
        if not ready:
            raise AssertionError(f'circular needs among {sorted(jobs)}')
        for job_id in ready:
            spec = jobs.pop(job_id)
            direct = needs(RELEASE, job_id)

            def lookup(path, direct=direct, job_id=job_id):
                parts = path.split('.')
                if parts[0] == 'vars':
                    return variables.get(parts[1], '')
                # release.yml dispatches it on the tag.
                if path in ('github.event_name', 'github.event.release.tag_name'):
                    return {'github.event_name': 'workflow_dispatch', 'github.event.release.tag_name': ''}[path]
                if parts[0] == 'needs' and parts[1] in direct and parts[2] == 'result':
                    return results[parts[1]]
                if parts[0] == 'needs' and parts[1] in direct and parts[2] == 'outputs':
                    return outputs.get(parts[1], {}).get(parts[3], '')
                raise ValueError(f'{job_id}: cannot tell {path}')

            status_ok = all(results[need] == 'success' for need in direct)
            if not expressions.condition(spec.get('if'), lookup, status_ok):
                results[job_id] = 'skipped'
                continue
            results[job_id] = 'failure' if job_id in failing else 'success'
            if job_id == 'flatpak-pages':
                # What its step "Put the site together" says (FlatpakSite).
                outputs[job_id] = {'flatpak': 'new' if results['flatpak'] == 'success' else 'carried'}
    return results


PUBLISHING = ('arch-repo-pages', 'arch-repo-publish', 'flatpak-pages', 'flatpak-publish', 'flatpak-release-asset')


class FlatpakWiring(unittest.TestCase):
    def test_the_flatpak_is_built_where_the_pacman_repository_is(self):
        build, release = job(BUILD, 'flatpak'), job(RELEASE, 'flatpak')
        self.assertEqual(build['uses'], f'./.github/workflows/{FLATPAK}')
        # After merge only, as the pacman repository: never for pull requests.
        self.assertEqual(build['if'], job(BUILD, 'arch-repo')['if'])
        self.assertEqual(needs(BUILD, 'flatpak'), needs(BUILD, 'arch-repo'))
        self.assertEqual(release['uses'], f'./.github/workflows/{FLATPAK}')
        self.assertEqual(needs(RELEASE, 'flatpak'), {'build'})
        self.assertEqual(release['with'], job(RELEASE, 'arch-repo')['with'])
        # The pacman repository's key signs it.
        self.assertEqual(release['secrets'], {'ARCH_REPO_GPG_KEY': '${{ secrets.ARCH_REPO_GPG_KEY }}'})

    def test_the_flatpak_job_builds_once_and_installs_like_a_user(self):
        flatpak = job(FLATPAK, 'flatpak')
        self.assertEqual(artifacts(flatpak, 'download'), ['gelabber-native-linux-x64'])
        runs = scripts(flatpak)
        self.assertEqual(runs.count('repo.sh build '), 1)
        self.assertIn('desktop/packaging/flatpak/repo.sh build "$version" gelabber-native-linux-x64.tar.gz flatpak\n',
                      runs)
        self.assertIn('desktop/packaging/flatpak/repo.sh test flatpak-test gelabber-native-linux-x64.tar.gz\n',
                      step(flatpak, 'Install, update and remove like a user')['run'])
        self.assertEqual(artifacts(flatpak, 'upload'), ['flatpak-repo'])
        self.assertEqual(step(flatpak, 'Upload the repository')['with']['path'], 'flatpak')
        # bwrap needs namespaces in the container.
        self.assertEqual(step(flatpak, 'Start the Ubuntu container')['run'], f'{START} ubuntu:26.04 --privileged')
        self.assertEqual(flatpak['env']['ARCH_REPO_GPG_KEY'],
                         "${{ inputs.release_tag != '' && secrets.ARCH_REPO_GPG_KEY || '' }}")

    def test_nothing_of_the_release_waits_for_the_flatpak(self):
        self.assertIn('flatpak', load(RELEASE)['jobs'])
        for job_id in ('mark-latest', 'release-asset', 'release-asset-windows', 'arch-repo', 'arch-repo-pages',
                       'arch-repo-publish', 'libwebrtc-store'):
            with self.subTest(job=job_id):
                self.assertNotIn('flatpak', ancestors(RELEASE, job_id))

    def test_with_flatpak_publish_off_a_failed_flatpak_changes_nothing_else(self):
        for variables in ({'ARCH_REPO_PUBLISH': 'true'}, {}):
            with self.subTest(variables=variables):
                built = release_run(variables)
                failed = release_run(variables, failing={'flatpak'})
                self.assertEqual(failed.pop('flatpak'), 'failure')
                built.pop('flatpak')
                self.assertEqual(failed, built)
                ran = {job_id for job_id in PUBLISHING if built[job_id] != 'skipped'}
                expected = {'arch-repo-pages', 'arch-repo-publish'} if variables else set()
                self.assertEqual(ran, expected)
                self.assertEqual(built['mark-latest'], 'success')

    def test_with_flatpak_publish_on_the_site_carries_both(self):
        on = {'ARCH_REPO_PUBLISH': 'true', 'FLATPAK_PUBLISH': 'true'}
        for failing, expected in (
                # A new Flatpak: published, and its .flatpakref goes to the release.
                ((), {'flatpak-pages', 'flatpak-publish', 'flatpak-release-asset'}),
                # The published one carried over: the pacman repository still goes out.
                ({'flatpak'}, {'flatpak-pages', 'flatpak-publish'}),
                # Without the pacman repository nothing is published.
                ({'arch-repo'}, set()),
                ({'release-asset'}, set()),
                ({'flatpak-publish'}, {'flatpak-pages', 'flatpak-publish'})):
            with self.subTest(failing=failing):
                results = release_run(on, failing=set(failing))
                self.assertEqual({job_id for job_id in PUBLISHING if results[job_id] != 'skipped'}, expected)
        # The pacman repository's own publication needs ARCH_REPO_PUBLISH as before.
        results = release_run({'FLATPAK_PUBLISH': 'true'})
        self.assertEqual({job_id for job_id in PUBLISHING if results[job_id] != 'skipped'}, set())

    def test_the_flatpak_pages_artifact_is_uploaded_a_job_before_the_deployment(self):
        self.assertEqual(needs(RELEASE, 'flatpak-pages'), {'arch-repo', 'release-asset', 'flatpak'})
        uses = lambda job_id: [s.get('uses', '') for s in job(RELEASE, job_id)['steps']]
        self.assertTrue(any(u.startswith('actions/upload-pages-artifact@') for u in uses('flatpak-pages')))
        self.assertFalse(any('upload-pages-artifact' in u for u in uses('flatpak-publish')))
        self.assertEqual([s.get('with', {}).get('artifact_name') for s in job(RELEASE, 'flatpak-publish')['steps']],
                         ['${{ needs.flatpak-pages.outputs.artifact }}'])
        self.assertEqual(job(RELEASE, 'flatpak-publish')['environment']['name'], 'github-pages')

    def test_only_the_published_flatpak_attaches_its_ref(self):
        uploads = {job_id: scripts(spec).split('gh release upload', 1)[1] for job_id, spec in load(RELEASE)['jobs'].items()
                   if 'gh release upload' in scripts(spec)}
        self.assertEqual([job_id for job_id, upload in uploads.items() if '.flatpakref' in upload],
                         ['flatpak-release-asset'])
        asset = job(RELEASE, 'flatpak-release-asset')
        self.assertEqual(artifacts(asset, 'download'), ['flatpak-repo'])
        self.assertIn(f"grep -qx 'Url={PUBLISHED}/flatpak/repo/' flatpak/gelabber.flatpakref",
                      scripts(asset))
        self.assertIn('gh release upload "$TAG" flatpak/gelabber.flatpakref', scripts(asset))


class FlatpakSite(unittest.TestCase):
    """flatpak-pages' steps "Put the site together" and "The pacman repository
    is as built", run on stand-in artifacts with a repo.sh that records its
    carry-over."""
    PACMAN = {'x86_64/gelabber.db': 'db', 'gelabber.asc': 'key', 'install.sh': '#!/bin/sh\n',
              'native/PKGBUILD': 'pkgbuild'}

    def run_steps(self, result, carried=True, change=None, pacman=None):
        spec = job(RELEASE, 'flatpak-pages')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        files = {**{f'arch/{name}': text for name, text in (pacman or self.PACMAN).items()},
                 'flatpak-new/repo/summary': 'new', 'flatpak-new/gelabber.flatpakref': 'ref'}
        for name, text in files.items():
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(text)
        script = root / 'desktop/packaging/flatpak/repo.sh'
        script.parent.mkdir(parents=True)
        made = 'mkdir -p "$3/repo" && echo old > "$3/repo/summary"\n' if carried else ''
        script.write_text(f'#!/bin/sh\necho "$*" > "{root}/carry-over"\n{made}{change or ""}')
        script.chmod(0o755)
        output = root / 'output'
        output.write_text('')
        env = {**os.environ, 'FLATPAK': result, 'GITHUB_OUTPUT': str(output), 'LC_ALL': 'C'}
        codes = []
        for name in ('Put the site together', 'The pacman repository is as built'):
            run = subprocess.run(['bash', '-e', '-c', step(spec, name)['run']], cwd=root, env=env,
                                 capture_output=True, text=True)
            codes.append(run.returncode)
            if run.returncode:
                break
        state = dict(line.split('=', 1) for line in output.read_text().splitlines())
        site = {str(p.relative_to(root / 'site')): p.read_text() for p in (root / 'site').rglob('*') if p.is_file()} \
            if (root / 'site').exists() else {}
        carry = (root / 'carry-over').read_text() if (root / 'carry-over').exists() else None
        return codes, state.get('flatpak'), site, carry

    def test_a_new_flatpak_goes_under_flatpak(self):
        codes, state, site, carry = self.run_steps('success')
        self.assertEqual((codes, state, carry), ([0, 0], 'new', None))
        self.assertEqual(site, {**self.PACMAN, 'flatpak/repo/summary': 'new', 'flatpak/gelabber.flatpakref': 'ref'})

    def test_without_a_new_flatpak_the_published_one_is_carried_over(self):
        for result in ('failure', 'skipped', 'cancelled'):
            with self.subTest(result=result):
                codes, state, site, carry = self.run_steps(result)
                self.assertEqual((codes, state), ([0, 0], 'carried'))
                self.assertEqual(carry, f'carry-over {PUBLISHED}/flatpak site/flatpak\n')
                self.assertEqual(site, {**self.PACMAN, 'flatpak/repo/summary': 'old\n'})

    def test_with_nothing_published_yet_the_site_has_no_flatpak(self):
        codes, state, site, _ = self.run_steps('failure', carried=False)
        self.assertEqual((codes, state, site), ([0, 0], 'none', self.PACMAN))

    def test_a_changed_pacman_file_stops_the_publication(self):
        for change in ('echo changed > site/install.sh\n', 'echo new > site/x86_64/other.pkg.tar.zst\n',
                       'rm site/gelabber.asc\n'):
            with self.subTest(change=change):
                codes, _, _, _ = self.run_steps('failure', change=change)
                self.assertEqual(codes[0], 0)
                self.assertNotEqual(codes[-1], 0)

    def test_a_pacman_repository_with_a_flatpak_folder_is_refused(self):
        codes, _, _, _ = self.run_steps('success', pacman={**self.PACMAN, 'flatpak/x': 'x'})
        self.assertNotEqual(codes, [0, 0])

    def test_the_carried_address_is_the_one_repo_sh_publishes(self):
        script = (ROOT / 'desktop/packaging/flatpak/repo.sh').read_text()
        self.assertIn(f'\npublished={PUBLISHED}/flatpak\n', script)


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
