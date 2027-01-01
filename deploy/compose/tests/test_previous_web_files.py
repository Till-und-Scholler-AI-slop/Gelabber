"""previous_web_files.py against a stand-in for docker and gh: which releases'
entry files the web image's build gets, and that a missing one stops nothing."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from workflow_data import load

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.github/workflows/scripts/previous_web_files.py'

# `images` maps a tag to the files in its image; a tag without one is unknown
# to the registry.
STAND_IN = '''#!/usr/bin/env python3
import io, json, os, sys, tarfile
state = json.load(open(os.environ['STATE']))
name, args = os.path.basename(sys.argv[0]), sys.argv[1:]
if name == 'gh':
    print(json.dumps([{'tagName': tag} for tag in state['releases']]))
elif args[0] == 'pull':
    sys.exit(args[-1].split(':')[1] not in state['images'])
elif args[0] == 'create':
    print(args[-1].split(':')[1])
elif args[0] == 'cp':
    tag, path = args[1].split(':')
    with tarfile.open(fileobj=sys.stdout.buffer, mode='w|') as tar:
        for file, text in state['images'][tag].items():
            if file.startswith(path):
                item = tarfile.TarInfo(os.path.relpath(file, os.path.dirname(path)))
                item.size = len(text)
                tar.addfile(item, io.BytesIO(text.encode()))
'''
ASSETS = '/usr/share/nginx/html/assets'
CONFIG = '/etc/nginx/conf.d/default.conf'


def image(tag, config='add_header Use-As-Dictionary x;'):
    return {CONFIG: config, f'{ASSETS}/index-{tag}.js': f'js {tag}', f'{ASSETS}/index-{tag}.css': f'css {tag}',
            f'{ASSETS}/index-{tag}.js.gz': 'gz', f'{ASSETS}/pdf-{tag}.js': 'pdf'}


class PreviousWebFilesTest(unittest.TestCase):
    def fetch(self, releases, images, version='v0.35.0'):
        """The run and the files it wrote, by path."""
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            for name in ('docker', 'gh'):
                (root / name).write_text(STAND_IN)
                (root / name).chmod(0o755)
            (root / 'state.json').write_text(json.dumps({'releases': releases, 'images': images}))
            out = root / 'out'
            out.mkdir()
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(out)], text=True, capture_output=True, timeout=60,
                env={**os.environ, 'PATH': f'{root}{os.pathsep}{os.environ["PATH"]}', 'STATE': str(root / 'state.json'),
                     'GHCR_IMAGE': 'ghcr.io/example/web', 'GELABBER_VERSION': version})
            return result, {str(path.relative_to(out)): path.read_text() for path in out.rglob('*') if path.is_file()}

    def test_takes_the_entry_files_of_the_last_five_other_releases(self):
        tags = [f'v0.{minor}.0' for minor in range(35, 28, -1)]
        result, files = self.fetch(tags[:6], {tag: image(tag) for tag in tags})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(files, {f'{tag}/index-{tag}.{kind}': f'{kind} {tag}'
                                 for tag in tags[1:6] for kind in ('js', 'css')})

    def test_a_missing_image_drops_only_that_release(self):
        result, files = self.fetch(['v0.34.0', 'v0.33.0'], {'v0.33.0': image('v0.33.0')})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual({path.split('/')[0] for path in files}, {'v0.33.0'})
        self.assertIn('::warning::No differences to v0.34.0', result.stdout)

    def test_leaves_out_a_release_whose_files_no_browser_offers(self):
        result, files = self.fetch(['v0.33.0'], {'v0.33.0': image('v0.33.0', 'gzip on;')})
        self.assertEqual((result.returncode, files), (0, {}), result.stderr)

    def test_the_publishing_build_goes_on_without_them(self):
        steps = load('publish-images.yml')['jobs']['publish']['steps']
        fetch, = (step for step in steps if 'previous_web_files.py' in step.get('run', ''))
        self.assertTrue(fetch['continue-on-error'])
        self.assertLessEqual(fetch['timeout-minutes'], 5)
        # The folder the build reads exists even when the fetch fails.
        self.assertTrue(fetch['run'].startswith('mkdir -p previous-web\n'))


if __name__ == '__main__':
    unittest.main()
