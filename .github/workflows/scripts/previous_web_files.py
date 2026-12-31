"""The entry script and stylesheet of the last releases, from their published
web images, for the differences the web image's build writes (GEL-1061):

    previous_web_files.py <folder>

writes <folder>/<release>/index-*.js and .css for the last RELEASES releases
before GELABBER_VERSION. GHCR_IMAGE names the web image. A release that cannot
be fetched is left out with a warning: its users then load the whole files.
"""
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile

RELEASES = 5
HTML = '/usr/share/nginx/html/assets'
CONFIG = '/etc/nginx/conf.d/default.conf'
ENTRY = re.compile(r'index-[^/]*\.(?:js|css)')


def run(*args):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, timeout=60).stdout


def copied(container, path):
    """The files at `path` in the container, by name."""
    with tarfile.open(fileobj=io.BytesIO(run('docker', 'cp', f'{container}:{path}', '-'))) as tar:
        return {Path(item.name).name: tar.extractfile(item).read() for item in tar if item.isfile()}


def entry_files(image):
    """The image's entry files; none when its browsers were not told to keep
    them, so that no one can offer them."""
    run('docker', 'pull', '--quiet', image)
    container = run('docker', 'create', image).decode().strip()
    try:
        if b'Use-As-Dictionary' not in b''.join(copied(container, CONFIG).values()):
            return {}
        return {name: body for name, body in copied(container, HTML).items() if ENTRY.fullmatch(name)}
    finally:
        run('docker', 'rm', container)


def main(folder):
    listed = json.loads(run('gh', 'release', 'list', '--exclude-drafts', '--exclude-pre-releases',
                            '--limit', str(RELEASES + 1), '--json', 'tagName'))
    tags = [item['tagName'] for item in listed if item['tagName'] != os.environ['GELABBER_VERSION']]
    for tag in tags[:RELEASES]:
        try:
            files = entry_files(f'{os.environ["GHCR_IMAGE"]}:{tag}')
        except (subprocess.SubprocessError, tarfile.TarError) as error:
            print(f'::warning::No differences to {tag}: {error}')
            continue
        for name, body in files.items():
            path = Path(folder, tag, name)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(body)
        print(f'{tag}: {", ".join(sorted(files)) or "browsers keep no dictionary of it"}')


if __name__ == '__main__':
    main(sys.argv[1])
