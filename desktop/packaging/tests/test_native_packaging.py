"""The app's packages against what the app says and what the Tauri app's
installs (up to 0.8) have: python3 -m unittest discover -s desktop/packaging/tests

The names only meet at run time (the desktop entry and the window's app id,
the installer and the Tauri app's folder and AppUserModelId, the pacman
package it upgrades), so a rename on one side is caught here rather than on
a user's desktop. makepkg is not needed; makensis compiles the installer
where it is installed (CI)."""
import importlib.util
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import unittest

# A missing tool skips a test here and fails it in CI, as everywhere (GEL-375).
_SPEC = importlib.util.spec_from_file_location(
    'prerequisites', Path(__file__).resolve().parents[3] / 'deploy/compose/tests/prerequisites.py')
prerequisites = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(prerequisites)

DESKTOP = Path(__file__).parents[2]
NATIVE = DESKTOP / 'packaging/native'
NSIS = NATIVE / 'windows/installer.nsi'
PKGBUILD = DESKTOP / 'packaging/arch/native/PKGBUILD'
ARCH = DESKTOP / 'packaging/arch'


def defines(text):
    return dict(re.findall(r'^!define (\w+) "([^"]*)"', text, re.M))


def bash_array(pkgbuild, name):
    """A PKGBUILD array as bash reads it."""
    out = subprocess.run(['bash', '-c', f'source "$1"; printf "%s\\n" "${{{name}[@]}}"', '_', pkgbuild],
                         capture_output=True, text=True, check=True)
    return out.stdout.splitlines()


class DesktopEntry(unittest.TestCase):
    def test_the_entry_is_named_after_the_windows_app_id(self):
        # Outside a Flatpak, whose own id test_flatpak.py checks.
        platform = (DESKTOP / 'ui/src/platform/mod.rs').read_text()
        app_id = re.search(r'pub fn app_id\(\) -> &\'static str \{\n.*?\} else \{\n\s*"([^"]+)"', platform,
                           re.S).group(1)
        entry = (NATIVE / f'{app_id}.desktop').read_text()
        self.assertIn(f'\nIcon={app_id}\n', entry)
        self.assertIn(f'\nStartupWMClass={app_id}\n', entry)
        self.assertIn('\nExec=gelabber %U\n', entry)
        # gelabber:// links (GEL-312): the scheme the app reads its links in.
        links = (DESKTOP / 'ui/src/links.rs').read_text()
        scheme = re.search(r'pub const SCHEME: &str = "([^"]+)";', links).group(1)
        self.assertIn(f'\nMimeType=x-scheme-handler/{scheme};\n', entry)


class Installer(unittest.TestCase):
    def setUp(self):
        self.text = NSIS.read_text()
        self.defined = defines(self.text)

    def test_it_takes_the_tauri_apps_place(self):
        # The Tauri app's identifier, productName and publisher, which its
        # installs carry; the app keeps the identifier for its config folder.
        paths = (DESKTOP / 'ui/src/platform/paths.rs').read_text()
        identifier = re.search(r'pub const IDENTIFIER: &str = "([^"]+)";', paths).group(1)
        self.assertEqual(identifier, 'io.github.till-und-scholler-ai-slop.gelabber')
        self.assertEqual(self.defined['BUNDLEID'], identifier)
        self.assertEqual(self.defined['PRODUCTNAME'], 'Gelabber')
        self.assertEqual(self.defined['MANUFACTURER'], 'Gelabber')
        # Tauri's currentUser mode: the account's folder, no administrator.
        self.assertIn('InstallDir "$LOCALAPPDATA\\${PRODUCTNAME}"', self.text)
        self.assertIn('RequestExecutionLevel user', self.text)
        self.assertIn('Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${PRODUCTNAME}',
                      self.defined['UNINSTKEY'])
        self.assertIn('Delete "$INSTDIR\\${TAURIBINARY}"', self.text)
        self.assertEqual(self.defined['TAURIBINARY'], 'gelabber-desktop.exe')
        self.assertIn('!insertmacro CLOSE_ONE ${TAURIBINARY}', self.text)
        # The toasts' entry the app writes at every start goes with the app.
        self.assertEqual(self.defined['AUMIDKEY'], 'Software\\Classes\\AppUserModelId\\${BUNDLEID}')
        self.assertIn('DeleteRegKey HKCU "${AUMIDKEY}"', self.text)

    def test_it_registers_the_link_scheme_and_removes_it(self):
        # GEL-312: gelabber:// links start the app with the link as its one
        # argument, for this account only; the uninstaller takes it away.
        links = (DESKTOP / 'ui/src/links.rs').read_text()
        scheme = re.search(r'pub const SCHEME: &str = "([^"]+)";', links).group(1)
        self.assertEqual(self.defined['SCHEMEKEY'], f'Software\\Classes\\{scheme}')
        self.assertIn('WriteRegStr HKCU "${SCHEMEKEY}" "URL Protocol" ""', self.text)
        self.assertIn('WriteRegStr HKCU "${SCHEMEKEY}\\shell\\open\\command" "" '
                      '"$\\"$INSTDIR\\${MAINBINARY}$\\" $\\"%1$\\""', self.text)
        self.assertIn('DeleteRegKey HKCU "${SCHEMEKEY}"', self.text)

    def test_it_accepts_the_tauri_updaters_arguments(self):
        # tauri-plugin-updater runs an NSIS setup with /P /UPDATE /R /ARGS.
        for option in ('/P', '/UPDATE', '/R', '/ARGS'):
            with self.subTest(option=option):
                self.assertIn(f'${{GetOptions}} $R0 "{option}" $R1', self.text)

    def test_it_installs_what_the_build_script_stages(self):
        files = re.findall(r'^\s+File "\$\{SOURCE\}\\([^"]+)"', self.text, re.M)
        files = [f.replace('${MAINBINARY}', self.defined['MAINBINARY']) for f in files]
        self.assertEqual(sorted(files), sorted([
            'gelabber.exe', 'gelabber_media.dll', 'icon.png', 'icon.ico', 'README.txt',
            'THIRD-PARTY-NOTICES.txt']))
        script = (NATIVE / 'windows/stage-installer.ps1').read_text()
        for staged in ("'gelabber.exe'", "'gelabber_media.dll'", 'icon.ico', 'icon.png',
                       'THIRD-PARTY-NOTICES.txt', "'README.txt'"):
            with self.subTest(staged=staged):
                self.assertIn(staged, script)
        for removed in files + ['uninstall.exe', '${TAURIBINARY}']:
            name = removed if removed != self.defined['MAINBINARY'] else '${MAINBINARY}'
            with self.subTest(removed=removed):
                self.assertIn(f'Delete "$INSTDIR\\{name}"', self.text)

    def test_deleting_the_sign_in_deletes_its_credentials(self):
        # GEL-816: the cookies are in the Credential Manager, not in the
        # folders. That they go, and only they, is install-test.ps1's.
        session = (DESKTOP / 'ui/src/platform/session.rs').read_text()
        prefix = re.search(r'format!\("([^"{]+)\{origin\}"\)', session).group(1)
        self.assertEqual(self.defined['CREDENTIALS'], prefix)
        self.assertIn('CredEnumerateW(w "${CREDENTIALS}*"', self.text)
        # Only behind the question, which a silent run answers with no.
        before, asked = self.text.split('MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 '
                                        '"$(deleteData)" /SD IDNO IDNO keep\n')
        self.assertNotIn('Call un.DeleteCredentials', before)
        self.assertIn('Call un.DeleteCredentials', asked.split('keep:')[0])

    def test_only_cmd_expands_environment_variables(self):
        # nsExec starts programs directly: a %VAR% reaches them as it is.
        for line in re.findall(r'^\s*nsExec::\w+ (.*)$', self.text, re.M):
            if re.search(r'%\w+%', line):
                with self.subTest(line=line):
                    self.assertIn('cmd.exe', line)

    SETUP = 'gelabber-native-windows-x64-setup.exe'

    def compile(self, *options):
        """makensis on a stage of stand-ins: its result and the folder with the setup."""
        makensis = shutil.which('makensis') or prerequisites.missing('makensis (apt-get install nsis)')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        stage = Path(tmp.name)
        for name in ('gelabber.exe', 'gelabber_media.dll', 'README.txt', 'THIRD-PARTY-NOTICES.txt'):
            (stage / name).write_text(name)
        for name in ('icon.ico', 'icon.png'):
            shutil.copy(DESKTOP / 'packaging/icons' / name, stage / name)
        # The release's name: makensis warns about a bare setup.exe.
        result = subprocess.run([makensis, '-V2', '-WX', '-DVERSION=0.9.0-beta.1', '-DFILEVERSION=0.9.0.0',
                                 f'-DSOURCE={stage}', f'-DOUTFILE={stage / self.SETUP}', *options, str(NSIS)],
                                capture_output=True, text=True)
        return result, stage

    def test_makensis_compiles_it(self):
        # The installer is built after merge only; this compile runs on pull requests.
        result, stage = self.compile()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue((stage / self.SETUP).is_file())

    def test_it_hands_out_its_uninstaller_to_be_signed(self):
        with tempfile.TemporaryDirectory() as tmp:
            exported = Path(tmp) / 'uninstall.exe'
            result, _ = self.compile(f'-DUNINSTFINALIZE=cp "%1" "{exported.as_posix()}"')
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertEqual(exported.read_bytes()[:2], b'MZ')

    def test_the_uninstaller_handed_out_without_the_app_is_the_one_the_setup_holds(self):
        # stage-installer.ps1 exports it with EXPORT_UNINSTALLER, which packs
        # no app (GEL-586); build-installer.ps1 then puts the signed copy of
        # that file in place of the one the full build makes.
        with tempfile.TemporaryDirectory() as tmp:
            full, exported = Path(tmp) / 'full.exe', Path(tmp) / 'exported.exe'
            result, stage = self.compile(f'-DUNINSTFINALIZE=cp "%1" "{full.as_posix()}"')
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            with_app = (stage / self.SETUP).stat().st_size
            result, stage = self.compile(f'-DUNINSTFINALIZE=cp "%1" "{exported.as_posix()}"', '-DEXPORT_UNINSTALLER')
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertEqual(exported.read_bytes(), full.read_bytes())
            self.assertLess((stage / self.SETUP).stat().st_size, with_app)

    def test_it_takes_the_signed_uninstaller_back(self):
        # That the setup installs this file unchanged is install-test.ps1's.
        with tempfile.TemporaryDirectory() as tmp:
            # Larger than the uninstaller it replaces, as a signed one is.
            signed = Path(tmp) / 'signed.exe'
            signed.write_bytes(os.urandom(1 << 20))
            result, stage = self.compile(f'-DUNINSTFINALIZE=cp "{signed.as_posix()}" "%1"')
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertGreater((stage / self.SETUP).stat().st_size, 1 << 20)

    def test_a_failing_command_for_the_uninstaller_stops_the_build(self):
        # Otherwise the setup would carry the unsigned uninstaller.
        result, stage = self.compile('-DUNINSTFINALIZE=exit 1')
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertFalse((stage / self.SETUP).exists())


class ArchPackage(unittest.TestCase):
    def test_the_package_takes_over_the_tauri_packages_name(self):
        # Same name, newer version: pacman -Syu upgrades a Tauri install.
        self.assertEqual(bash_array(PKGBUILD, 'pkgname'), ['gelabber-desktop'])
        self.assertEqual(bash_array(PKGBUILD, 'replaces'), ['gelabber-desktop-native'])
        conflicts = bash_array(PKGBUILD, 'conflicts')
        for name in ('gelabber-desktop-native', 'gelabber-desktop-bin', 'gelabber-desktop-git'):
            with self.subTest(name=name):
                self.assertIn(name, conflicts)
        self.assertNotIn('gelabber-desktop', conflicts)
        # The Tauri package's command stays, next to the app's own.
        package = PKGBUILD.read_text().split('package() {', 1)[1]
        for command in ('gelabber', 'gelabber-desktop'):
            with self.subTest(command=command):
                self.assertIn(f'ln -s /opt/gelabber/gelabber "${{pkgdir}}/usr/bin/{command}"', package)
        update = (DESKTOP / 'ui/src/platform/update.rs').read_text()
        self.assertIn('const PACMAN_PACKAGE: &str = "gelabber-desktop";', update)

    def test_the_srcinfo_lists_what_the_pkgbuild_does(self):
        # The release builds the package only if makepkg --printsrcinfo gives
        # the committed .SRCINFO; pull requests do not build it (v0.27.0).
        srcinfo = {}
        for line in (ARCH / 'native/.SRCINFO').read_text().splitlines():
            key, sep, value = line.strip().partition(' = ')
            if sep:
                srcinfo.setdefault(key, []).append(value)
        for name in ('arch', 'license', 'depends', 'optdepends', 'makedepends', 'conflicts', 'provides',
                     'replaces', 'options'):
            with self.subTest(name=name):
                self.assertEqual(srcinfo.get(name, []), [v for v in bash_array(PKGBUILD, name) if v])

    def test_no_web_view_or_gtk_dependency(self):
        depends = bash_array(PKGBUILD, 'depends')
        for package in ('webkit2gtk-4.1', 'libsoup3', 'gtk3'):
            with self.subTest(package=package):
                self.assertNotIn(package, depends)

    def test_the_package_installs_what_the_tarball_holds(self):
        script = (NATIVE / 'tarball.sh').read_text()
        package = PKGBUILD.read_text().split('package() {', 1)[1]
        for name in ('gelabber', 'libgelabber_media.so', 'README.txt', 'THIRD-PARTY-NOTICES.txt',
                     'gelabber.desktop', 'gelabber.png'):
            with self.subTest(name=name):
                self.assertRegex(package, rf'install -D?m\d+ {re.escape(name)} ')
        self.assertIn('name=gelabber-native-linux-x64', script)
        self.assertIn('cd gelabber-native-linux-x64', package)


class ArchInstallScript(unittest.TestCase):
    """install.sh pins the key and address the README gives users; repo.sh
    test runs it against a test build's own key, so a typo here would only
    show on a user's machine."""

    def setUp(self):
        self.script = (ARCH / 'install.sh').read_text()
        self.readme = (ARCH / 'README.md').read_text()

    def setting(self, name):
        return re.search(rf'^{name}=(\S+)$', self.script, re.M).group(1)

    def test_it_pins_the_published_key(self):
        published = re.search(r'^Signing key fingerprint: `([0-9A-F]{40})`$', self.readme, re.M).group(1)
        self.assertEqual(self.setting('fingerprint'), published)
        self.assertIn(f'pacman-key --lsign-key {published}', self.readme)

    def test_it_adds_the_repository_the_readme_gives(self):
        server = re.search(r'^#    Server = (\S+)/\$arch$', self.readme, re.M).group(1)
        self.assertEqual(self.setting('repo_url'), server)
        self.assertIn(f'curl -fsSL {server}/install.sh | sudo sh', self.readme)
        self.assertIn('SigLevel = Required DatabaseRequired', self.script)
        self.assertIn('pacman -Syu --needed "$@" gelabber-desktop', self.script)

    def test_it_is_posix_sh(self):
        subprocess.run(['sh', '-n', ARCH / 'install.sh'], check=True)
        self.assertTrue(self.script.startswith('#!/bin/sh\n'))
        self.assertNotIn('local ', self.script)


def fake_command(folder, name, code):
    path = Path(folder) / name
    path.write_text(code)
    path.chmod(0o755)


# xdg-mime and update-desktop-database as their real ones write: the
# scheme's default in $XDG_CONFIG_HOME/mimeapps.list, the cache of what each
# entry opens next to the entries.
XDG_MIME = r'''#!/bin/sh
set -eu
[ "$1" = default ]
list="${XDG_CONFIG_HOME:-$HOME/.config}/mimeapps.list"
mkdir -p "$(dirname "$list")"
touch "$list"
grep -qx '\[Default Applications\]' "$list" || echo '[Default Applications]' >> "$list"
awk -v line="$3=$2" -v key="$3=" '
  /^\[/ { s = ($0 == "[Default Applications]") }
  s && index($0, key) == 1 { next }
  { print }
  $0 == "[Default Applications]" { print line }' "$list" > "$list.new"
mv "$list.new" "$list"
'''
UPDATE_DESKTOP_DATABASE = r'''#!/bin/sh
set -eu
cd "$1"
{ echo '[MIME Cache]'
  for entry in *.desktop; do
    [ -f "$entry" ] || continue
    sed -n 's/^MimeType=//p' "$entry" | tr ';' '\n' | sed -n "s|^\(..*\)$|\1=$entry;|p"
  done; } > mimeinfo.cache
'''


def desktop_exec(value):
    """The program of an Exec= value as the desktop entry specification
    reads it: string escapes, then one quoted argument."""
    value = re.sub(r'\\(.)', lambda m: {'s': ' ', 'n': '\n', 't': '\t', 'r': '\r'}.get(m.group(1), m.group(1)), value)
    match = re.fullmatch(r'"((?:[^"\\]|\\.)*)" %U', value)
    return re.sub(r'\\(.)', r'\1', match.group(1)).replace('%%', '%')


class TarballInstallScript(unittest.TestCase):
    """install.sh in the tarball (GEL-249): the launcher entry, its icon and
    the gelabber:// scheme for the user who runs it, run in a temporary home
    with xdg-mime and update-desktop-database on PATH."""
    SETTINGS = '.config/io.github.till-und-scholler-ai-slop.gelabber/desktop.json'

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        # Resolved: install.sh writes the folder's physical path.
        self.root = Path(tmp.name).resolve()
        self.home = self.root / 'home'
        (self.home / Path(self.SETTINGS).parent).mkdir(parents=True)
        (self.home / self.SETTINGS).write_text('{"server": "https://example.org"}')
        # An unpacked tarball where people put things: spaces and the
        # characters Exec= has to escape.
        self.unpacked = self.root / 'my apps/$x"q%\\b/gelabber-native-linux-x64'
        self.unpacked.mkdir(parents=True)
        shutil.copy(NATIVE / 'install.sh', self.unpacked)
        shutil.copy(NATIVE / 'gelabber.desktop', self.unpacked)
        shutil.copy(DESKTOP / 'packaging/icons/icon.png', self.unpacked / 'gelabber.png')
        fake_command(self.unpacked, 'gelabber', '#!/bin/sh\n')
        self.bin = self.root / 'bin'
        self.bin.mkdir()
        fake_command(self.bin, 'xdg-mime', XDG_MIME)
        fake_command(self.bin, 'update-desktop-database', UPDATE_DESKTOP_DATABASE)
        self.env = {'HOME': str(self.home), 'PATH': f'{self.bin}{os.pathsep}/usr/bin:/bin', 'LC_ALL': 'C'}

    def install(self, *arguments, **env):
        return subprocess.run(['sh', self.unpacked / 'install.sh', *arguments], capture_output=True, text=True,
                              cwd=self.root, env={**self.env, **env})

    def files(self, folder=None):
        folder = folder or self.home
        return {str(path.relative_to(folder)): path.read_bytes() for path in folder.rglob('*') if path.is_file()}

    def test_it_adds_the_entry_the_icon_and_the_link_scheme(self):
        result = self.install()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        entry = (self.home / '.local/share/applications/gelabber.desktop').read_text()
        shipped = (NATIVE / 'gelabber.desktop').read_text()
        value = re.search(r'^Exec=(.*)$', entry, re.M).group(1)
        self.assertEqual(desktop_exec(value), str(self.unpacked / 'gelabber'))
        self.assertTrue(desktop_exec(value).startswith('/'))
        # The rest of the entry as shipped.
        self.assertEqual(re.sub(r'^Exec=.*$', '', entry, flags=re.M), re.sub(r'^Exec=.*$', '', shipped, flags=re.M))
        self.assertEqual((self.home / '.local/share/icons/hicolor/256x256/apps/gelabber.png').read_bytes(),
                         (DESKTOP / 'packaging/icons/icon.png').read_bytes())
        self.assertIn('x-scheme-handler/gelabber=gelabber.desktop\n', (self.home / '.config/mimeapps.list').read_text())
        self.assertIn('x-scheme-handler/gelabber=gelabber.desktop;',
                      (self.home / '.local/share/applications/mimeinfo.cache').read_text())

    def test_a_second_run_changes_nothing(self):
        self.assertEqual(self.install().returncode, 0)
        first = self.files()
        result = self.install()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.files(), first)

    def test_remove_takes_back_everything_but_the_settings(self):
        before = self.files()
        self.assertEqual(self.install().returncode, 0)
        result = self.install('--remove')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.files(), before)
        # Folders: the settings' and the XDG data folder ~/.local/share.
        folders = {str(path.relative_to(self.home)) for path in self.home.rglob('*') if path.is_dir()}
        self.assertEqual(folders, {'.config', str(Path(self.SETTINGS).parent), '.local', '.local/share'})

    def test_remove_keeps_other_apps_and_links(self):
        mimeapps = self.home / '.config/mimeapps.list'
        mimeapps.write_text('[Default Applications]\nx-scheme-handler/https=firefox.desktop\n'
                            '[Added Associations]\nx-scheme-handler/gelabber=gelabber.desktop;other.desktop;\n')
        self.assertEqual(self.install().returncode, 0)
        self.assertEqual(self.install('--remove').returncode, 0)
        self.assertEqual(mimeapps.read_text(), '[Default Applications]\nx-scheme-handler/https=firefox.desktop\n'
                                               '[Added Associations]\nx-scheme-handler/gelabber=other.desktop;\n')

    def test_it_follows_the_xdg_folders(self):
        data, config = self.root / 'data', self.root / 'config'
        result = self.install(XDG_DATA_HOME=str(data), XDG_CONFIG_HOME=str(config))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(sorted(self.files(data)), ['applications/gelabber.desktop', 'applications/mimeinfo.cache',
                                                     'icons/hicolor/256x256/apps/gelabber.png'])
        self.assertEqual(sorted(self.files(config)), ['mimeapps.list'])
        self.assertEqual(sorted(self.files()), [self.SETTINGS])

    def test_it_refuses_root(self):
        fake_command(self.bin, 'id', '#!/bin/sh\necho 0\n')
        result = self.install()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('not as root', result.stderr)
        self.assertEqual(sorted(self.files()), [self.SETTINGS])

    def test_the_tarball_ships_it(self):
        tar = shutil.which('tar')
        version = subprocess.run([tar, '--version'], capture_output=True, text=True).stdout if tar else ''
        if 'GNU tar' not in version or not shutil.which('sha256sum'):
            prerequisites.missing('GNU tar and sha256sum')
        # tarball.sh with stand-ins for the core's and the binary's checks.
        native = self.root / 'repo/desktop/packaging/native'
        native.mkdir(parents=True)
        for name in ('tarball.sh', 'README.txt', 'gelabber.desktop', 'install.sh', 'THIRD-PARTY-NOTICES.txt'):
            shutil.copy(NATIVE / name, native)
        for name in ('check-core.sh', 'check-glibc.sh'):
            fake_command(native, name, '#!/bin/sh\n')
        (self.root / 'repo/desktop/packaging/icons').mkdir()
        shutil.copy(DESKTOP / 'packaging/icons/icon.png', self.root / 'repo/desktop/packaging/icons')
        fake_command(self.bin, 'strip', '#!/bin/sh\ncp "$4" "$3"\n')
        fake_command(self.bin, 'readelf', "#!/bin/sh\necho ' 0x1d (RUNPATH) Library runpath: [$ORIGIN]'\n")
        fake_command(self.root, 'gelabber', '#!/bin/sh\n')
        (self.root / 'libgelabber_media.so').write_text('core')
        result = subprocess.run(['bash', native / 'tarball.sh', '--binary', self.root / 'gelabber',
                                 self.root / 'libgelabber_media.so', self.root / 'out'],
                                capture_output=True, text=True, env={**os.environ, 'PATH': f'{self.bin}:{os.environ["PATH"]}'})
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        with tarfile.open(self.root / 'out/gelabber-native-linux-x64.tar.gz') as archive:
            member = archive.getmember('gelabber-native-linux-x64/install.sh')
            self.assertEqual(member.mode & 0o777, 0o755)
            self.assertEqual(archive.extractfile(member).read(), (NATIVE / 'install.sh').read_bytes())


class Scripts(unittest.TestCase):
    # That each shell script parses is shellcheck's (lint.sh, notices job).
    def test_the_tarball_refuses_a_missing_core(self):
        with tempfile.TemporaryDirectory() as tmp:
            result = subprocess.run(['bash', NATIVE / 'tarball.sh', Path(tmp) / 'nothing.so', tmp],
                                    capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('no media core', result.stderr)



class CoreCheck(unittest.TestCase):
    """check-core.sh, which the Linux job runs on the core of every build and
    tarball.sh on the core it packages, on small libraries built here."""

    def library(self, source):
        compiler = shutil.which('cc')
        if not compiler or not shutil.which('nm') or not shutil.which('readelf'):
            prerequisites.missing('cc, nm or readelf')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        # libc's puts, so that the library has a dependency to list, as the core has.
        (Path(tmp.name) / 'core.c').write_text('#include <stdio.h>\nint gm_log(void) { return puts("x"); }\n' + source)
        lib = Path(tmp.name) / 'libgelabber_media.so'
        subprocess.run([compiler, '-shared', '-fPIC', '-o', lib, Path(tmp.name) / 'core.c'], check=True)
        return lib

    def check(self, lib, *options):
        return subprocess.run(['bash', NATIVE / 'check-core.sh', *options, lib], capture_output=True, text=True)

    def test_a_core_that_exports_gm_only_passes_and_is_measured(self):
        lib = self.library('int gm_version(void) { return 1; }\n')
        with tempfile.NamedTemporaryFile('r') as summary:
            result = self.check(lib, '--summary', summary.name)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn('| libgelabber_media.so (stripped) |', summary.read())
        self.assertIn('gm_version', result.stdout)

    def test_another_export_fails(self):
        result = self.check(self.library('int gm_version(void) { return 1; }\nint other(void) { return 2; }\n'))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('only gm_* symbols may be exported', result.stdout)

    def test_a_name_of_h264_code_fails(self):
        source = 'int gm_version(void) { return 1; }\n__attribute__((visibility("hidden"))) int WelsInitEncoderExt(void) { return 0; }\n'
        result = self.check(self.library(source))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('the core carries H264 code of OpenH264 or FFmpeg', result.stdout)



class OldestGlibc(unittest.TestCase):
    """check-glibc.sh, with which tarball.sh refuses a package that would not
    start on glibc 2.31 (GEL-649). The libraries here only name the version a
    symbol comes from, so any machine can build them."""

    def library(self, symbol):
        compiler = shutil.which('cc')
        if not compiler or not shutil.which('readelf'):
            prerequisites.missing('cc or readelf')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        folder = Path(tmp.name)
        name, version = symbol.split('@')
        (folder / 'libc.c').write_text(f'void {name}(void) {{}}\n')
        (folder / 'libc.map').write_text(f'{version} {{ global: {name}; }};\n')
        (folder / 'app.c').write_text(f'void {name}(void);\nvoid app(void) {{ {name}(); }}\n')
        stub, app = folder / 'libstub.so', folder / 'libapp.so'
        build = [compiler, '-shared', '-fPIC', '-nostdlib']
        subprocess.run([*build, f'-Wl,--version-script={folder / "libc.map"}', '-o', stub, folder / 'libc.c'], check=True)
        subprocess.run([*build, '-o', app, folder / 'app.c', stub], check=True)
        return app

    def check(self, *files):
        return subprocess.run(['bash', NATIVE / 'check-glibc.sh', *files], capture_output=True, text=True)

    def test_symbols_up_to_2_31_pass(self):
        for symbol in ('gelabber_a@GLIBC_2.2.5', 'gelabber_b@GLIBC_2.4', 'gelabber_c@GLIBC_2.31'):
            with self.subTest(symbol=symbol):
                result = self.check(self.library(symbol))
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_newer_symbol_fails_and_is_named(self):
        for symbol in ('gelabber_a@GLIBC_2.32', 'gelabber_b@GLIBC_2.43', 'gelabber_c@GLIBC_3.0'):
            with self.subTest(symbol=symbol):
                result = self.check(self.library('gelabber_old@GLIBC_2.31'), self.library(symbol))
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(symbol, result.stderr)
                self.assertNotIn('gelabber_old', result.stderr)


class VersionScript(unittest.TestCase):
    """version.sh, from which the workflows and the Windows scripts take the
    app's version (desktop-native.yml, release.yml)."""
    SCRIPT = NATIVE / 'version.sh'

    def version(self):
        text = (DESKTOP / 'Cargo.toml').read_text()
        return re.search(r'^\[workspace\.package\]\n(?:.*\n)*?version = "([^"]+)"', text, re.M).group(1)

    def run_script(self, *arguments):
        return subprocess.run(['bash', self.SCRIPT, *map(str, arguments)], capture_output=True, text=True)

    def test_it_reads_the_workspace_version(self):
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, self.version() + '\n')

    def test_a_windows_checkout_reads_the_same(self):
        text = (DESKTOP / 'Cargo.toml').read_text()
        with tempfile.TemporaryDirectory() as tmp:
            manifest = Path(tmp) / 'Cargo.toml'
            manifest.write_bytes(text.replace('\n', '\r\n').encode())
            self.assertEqual(self.run_script(manifest).stdout, self.version() + '\n')

    def test_a_release_must_carry_its_tag(self):
        version = self.version()
        self.assertEqual(self.run_script('--tag', f'v{version}').returncode, 0)
        self.assertEqual(self.run_script('--tag', '').returncode, 0)
        for tag in (version, f'v{version}.1', 'v0.0.1'):
            with self.subTest(tag=tag):
                result = self.run_script('--tag', tag)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f'release {tag}: desktop/Cargo.toml, and with it the app, says {version}',
                              result.stderr)

    def test_the_windows_scripts_take_it_from_the_workflow(self):
        for path in sorted((NATIVE / 'windows').glob('*.ps1')):
            with self.subTest(script=path.name):
                self.assertNotRegex(path.read_text(), r'Cargo\.toml')


if __name__ == '__main__':
    unittest.main()
