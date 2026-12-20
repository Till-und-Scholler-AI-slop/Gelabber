"""The Flatpak (desktop/packaging/flatpak) against the app, the tarball it
repackages and the site it is published on: python3 -m unittest discover -s
desktop/packaging/tests

The app takes the Flatpak's id in its sandbox (desktop/ui/src/platform/mod.rs),
so the manifest, desktop entry and metainfo must carry the same one; the
permissions are the ones the manifest explains, without a home or host
folder. smoke.sh --flatpak and repo.sh carry-over run here with stand-ins
(a fake flatpak, a local HTTP server); that the Flatpak builds, installs,
starts and updates is repo.sh test's (desktop-flatpak.yml)."""
import contextlib
import functools
import hashlib
import http.server
import importlib.util
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import threading
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / 'desktop'
FLATPAK = DESKTOP / 'packaging/flatpak'
NATIVE = DESKTOP / 'packaging/native'
REPO_SH = FLATPAK / 'repo.sh'

_SPEC = importlib.util.spec_from_file_location('prerequisites', ROOT / 'deploy/compose/tests/prerequisites.py')
prerequisites = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(prerequisites)
try:
    import yaml
except ImportError:
    yaml = None

# What the app needs, each for the reason its comment in the manifest gives.
PERMISSIONS = [
    '--share=network', '--share=ipc', '--socket=wayland', '--socket=fallback-x11', '--socket=pulseaudio',
    '--filesystem=xdg-run/pipewire-0', '--device=all', '--talk-name=org.kde.StatusNotifierWatcher',
    '--talk-name=org.freedesktop.Notifications', '--talk-name=org.freedesktop.secrets',
]


def app_id():
    """The id the app takes in its sandbox."""
    text = (DESKTOP / 'ui/src/platform/mod.rs').read_text()
    return re.search(r'pub const FLATPAK_APP_ID: &str = "([^"]+)";', text).group(1)


def manifest():
    if yaml is None:
        prerequisites.missing('PyYAML (deploy/compose/tests/requirements.txt)')
    return yaml.safe_load((FLATPAK / f'{app_id()}.yml').read_text())


def module():
    modules = manifest()['modules']
    if len(modules) != 1:
        raise AssertionError(f'{len(modules)} modules')
    return modules[0]


class Manifest(unittest.TestCase):
    def test_manifest_and_metainfo_carry_the_apps_id(self):
        app = app_id()
        self.assertEqual(manifest()['id'], app)
        self.assertEqual(manifest()['command'], 'gelabber')
        metainfo = ET.parse(FLATPAK / f'{app}.metainfo.xml').getroot()
        self.assertEqual(metainfo.findtext('id'), app)
        self.assertEqual(metainfo.findtext('launchable[@type="desktop-id"]'), f'{app}.desktop')
        self.assertIn({'type': 'file', 'path': f'{app}.metainfo.xml'}, module()['sources'])
        # The release repo.sh fills in.
        release = metainfo.find('releases/release')
        self.assertEqual((release.get('version'), release.get('date'), release.get('type')),
                         ('@VERSION@', '@DATE@', '@TYPE@'))

    def test_the_runtime_is_a_pinned_freedesktop_branch(self):
        data = manifest()
        self.assertEqual((data['runtime'], data['sdk']), ('org.freedesktop.Platform', 'org.freedesktop.Sdk'))
        # A branch such as 26.08, never a moving name.
        self.assertRegex(data['runtime-version'], r'^\d{2}\.\d{2}$')

    def test_it_asks_for_exactly_the_permissions_the_app_needs(self):
        self.assertEqual(manifest()['finish-args'], PERMISSIONS)

    def test_no_home_or_host_folder(self):
        # Files go through the FileChooser portal.
        folders = [arg for arg in manifest()['finish-args'] if arg.startswith(('--filesystem', '--persist'))]
        self.assertEqual(folders, ['--filesystem=xdg-run/pipewire-0'])

    def test_every_permission_says_why(self):
        lines = (FLATPAK / f'{app_id()}.yml').read_text().split('\nfinish-args:\n', 1)[1].split('\nmodules:', 1)[0]
        lines = lines.splitlines()
        for index, line in enumerate(lines):
            if line.lstrip().startswith('- '):
                with self.subTest(permission=line.strip()):
                    self.assertTrue(index and lines[index - 1].lstrip().startswith('#'), 'no comment above it')

    def test_it_installs_what_the_tarball_holds(self):
        tarball = (NATIVE / 'tarball.sh').read_text()
        self.assertIn('name=gelabber-native-linux-x64\n', tarball)
        self.assertIn({'type': 'archive', 'path': 'gelabber-native-linux-x64.tar.gz'}, module()['sources'])
        commands = '\n'.join(module()['build-commands'])
        for name in ('gelabber', 'libgelabber_media.so', 'gelabber.desktop', 'gelabber.png', 'THIRD-PARTY-NOTICES.txt'):
            with self.subTest(name=name):
                self.assertRegex(commands, rf'(^|\s){re.escape(name)}(\s|$)')
                self.assertIn(name, tarball)
        # The core next to the binary, which finds it through its rpath $ORIGIN.
        self.assertIn('install -Dm755 -t /app/lib/gelabber gelabber libgelabber_media.so', commands)
        self.assertIn('ln -s ../lib/gelabber/gelabber /app/bin/gelabber', commands)

    def test_the_desktop_entry_and_icon_take_the_flatpaks_id(self):
        commands = '\n'.join(module()['build-commands'])
        self.assertIn('/app/share/icons/hicolor/256x256/apps/${FLATPAK_ID}.png', commands)
        self.assertIn('s/^Icon=.*/Icon=${FLATPAK_ID}/', commands)
        self.assertIn('s/^StartupWMClass=.*/StartupWMClass=${FLATPAK_ID}/', commands)
        self.assertIn('install -Dm644 -t /app/share/applications "${FLATPAK_ID}.desktop"', commands)
        entry = (NATIVE / 'gelabber.desktop').read_text()
        for key in ('Icon', 'StartupWMClass'):
            with self.subTest(key=key):
                self.assertEqual(len(re.findall(rf'^{key}=', entry, re.M)), 1)


class FakeFlatpak:
    """A `flatpak` on PATH that logs its arguments and runs the shell code in
    $FAKE_APP as the app would."""

    def __init__(self, test):
        tmp = tempfile.TemporaryDirectory()
        test.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.home = self.root / 'home'
        self.home.mkdir()
        bin_dir = self.root / 'bin'
        bin_dir.mkdir()
        (bin_dir / 'flatpak').write_text('#!/bin/sh\necho "$*" >> "$LOG"\nsh -c "$FAKE_APP"\n')
        (bin_dir / 'flatpak').chmod(0o755)
        self.log = self.root / 'log'
        self.env = {**os.environ, 'HOME': str(self.home), 'LOG': str(self.log), 'DISPLAY': ':99',
                    'PATH': f'{bin_dir}{os.pathsep}{os.environ["PATH"]}'}

    def smoke(self, app_code, app='io.example.App'):
        if not shutil.which('timeout'):
            prerequisites.missing('timeout (coreutils)')
        return subprocess.run(['bash', NATIVE / 'smoke.sh', '--flatpak', app, '3'], capture_output=True, text=True,
                              env={**self.env, 'FAKE_APP': app_code})


class FlatpakSmoke(unittest.TestCase):
    """smoke.sh --flatpak, which repo.sh test runs on the installed app."""
    OK = 'echo "gelabber smoke: ok on setup screen"'

    def test_it_starts_the_installed_app_and_cleans_up(self):
        fake = FakeFlatpak(self)
        result = fake.smoke(f'mkdir -p "$HOME/.var/app/io.example.App/config"; {self.OK}')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(fake.log.read_text(), 'run --env=GELABBER_SMOKE=3 --env=RUST_LOG=info io.example.App\n')
        self.assertFalse((fake.home / '.var/app/io.example.App').exists())

    def test_settings_written_without_a_change_fail(self):
        fake = FakeFlatpak(self)
        result = fake.smoke('d="$HOME/.var/app/io.example.App/config/x"; mkdir -p "$d"; echo {} > "$d/settings.json"; '
                            + self.OK)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('settings.json was written without a change', result.stderr)

    def test_an_app_that_does_not_reach_its_setup_screen_fails(self):
        result = FakeFlatpak(self).smoke('echo starting; exit 0')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('did not reach its setup screen', result.stderr)

    def test_it_never_touches_a_users_settings(self):
        fake = FakeFlatpak(self)
        settings = fake.home / '.var/app/io.example.App/config/settings.json'
        settings.parent.mkdir(parents=True)
        settings.write_text('{"server": "mine"}')
        result = fake.smoke(self.OK)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(settings.read_text(), '{"server": "mine"}')
        self.assertFalse(fake.log.exists())


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


@contextlib.contextmanager
def serving(folder):
    """An HTTP server on 127.0.0.1 for `folder`; yields its address."""
    server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), functools.partial(QuietHandler, directory=folder))
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f'http://127.0.0.1:{server.server_address[1]}'
    finally:
        server.shutdown()
        server.server_close()


class CarryOver(unittest.TestCase):
    """repo.sh carry-over, with which the release keeps the published Flatpak
    when a new one was not built (desktop-release.yml, flatpak-pages)."""
    FILES = {'repo/config': b'[core]\nmode=archive-z2\n', 'repo/summary': b'summary',
             'repo/objects/ab/cdef.filez': bytes(range(256)), 'gelabber.flatpakref': b'[Flatpak Ref]\n',
             # OSTree names its delta indexes in base64.
             'repo/delta-indexes/jY/e5KP4Pl3P+Ue+WeOU2rY.index': b'index'}

    def setUp(self):
        for tool in ('curl', 'sha256sum'):
            if not shutil.which(tool):
                prerequisites.missing(tool)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.site = self.root / 'site'

    def publish(self, files, listed=None):
        folder = self.site / 'flatpak'
        for name, data in files.items():
            (folder / name).parent.mkdir(parents=True, exist_ok=True)
            (folder / name).write_bytes(data)
        listed = files if listed is None else listed
        (folder / 'files.sha256').write_text(
            ''.join(f'{hashlib.sha256(data).hexdigest()}  {name}\n' for name, data in sorted(listed.items())))

    def carry_over(self, path='flatpak'):
        out = self.root / 'out'
        with serving(self.site) as address:
            result = subprocess.run(['bash', REPO_SH, 'carry-over', f'{address}/{path}', out],
                                    capture_output=True, text=True)
        return result, out

    def files(self, folder):
        return {str(path.relative_to(folder)): path.read_bytes() for path in folder.rglob('*') if path.is_file()}

    def test_it_copies_every_listed_file(self):
        self.publish(self.FILES)
        result, out = self.carry_over()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.files(out), self.files(self.site / 'flatpak'))

    def test_nothing_published_yet_is_no_error(self):
        self.site.mkdir()
        result, out = self.carry_over()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(out.exists())

    def test_a_file_that_differs_from_the_list_fails(self):
        self.publish({**self.FILES, 'repo/summary': b'changed'}, listed=self.FILES)
        result, out = self.carry_over()
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(out.exists())

    def test_a_listed_file_that_is_missing_fails(self):
        self.publish(self.FILES, listed={**self.FILES, 'repo/deltas/gone': b'x'})
        result, out = self.carry_over()
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(out.exists())

    def test_a_list_that_points_elsewhere_is_refused(self):
        for name in ('../secret', '/etc/passwd', 'repo/../../x'):
            with self.subTest(name=name):
                shutil.rmtree(self.site, ignore_errors=True)
                self.publish(self.FILES)
                with (self.site / 'flatpak/files.sha256').open('a') as listing:
                    listing.write(f'{"0" * 64}  {name}\n')
                result, out = self.carry_over()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('files.sha256 lists', result.stderr)
                self.assertFalse(out.exists())


class RepoScript(unittest.TestCase):
    def test_the_repository_lives_on_the_pacman_repositorys_site(self):
        # One GitHub Pages site: the pacman repository at its root.
        script = REPO_SH.read_text()
        arch = (DESKTOP / 'packaging/arch/install.sh').read_text()
        site = re.search(r'^repo_url=(\S+)$', arch, re.M).group(1)
        self.assertIn(f'\npublished={site}/flatpak\n', script)
        self.assertIn(f'\napp={app_id()}\n', script)

    def test_the_ref_brings_flathub_for_the_runtime_and_the_key(self):
        script = REPO_SH.read_text()
        ref = script.split('<<REF\n', 1)[1].split('\nREF\n', 1)[0]
        for line in ('[Flatpak Ref]', 'Name=$app', 'Branch=stable', 'Title=Gelabber', 'Url=$url/repo/',
                     'GPGKey=$key', 'Homepage=$homepage', 'IsRuntime=false',
                     'RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo'):
            with self.subTest(line=line):
                self.assertIn(line, ref.splitlines())
        self.assertIn('--default-branch=stable', script)
        self.assertIn('--gpg-sign="$fpr"', script)


if __name__ == '__main__':
    unittest.main()
