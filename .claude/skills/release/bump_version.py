#!/usr/bin/env python3
"""Sets the release version in every file that carries it (SKILL.md, step 3).

  bump_version.py --check            prints each line's version; fails if a file drifted
  bump_version.py X.Y.Z --dry-run    prints the diff and writes nothing
  bump_version.py X.Y.Z              sets X.Y.Z in every file

Two lines carry versions: the server's (backend, the images compose.yaml
pins, the web) and the desktop app's, which may be a pre-release of the next
version (deploy/compose/tests/test_desktop_version.py). A release sets both.
A file whose version is not where SITES says, or a line whose files
disagree, stops the script before it writes anything. Its tests:
deploy/compose/tests/test_bump_version.py.
"""
import argparse
import dataclasses
import difflib
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
VERSION = r'(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?'


@dataclasses.dataclass(frozen=True)
class Site:
    path: str
    # A regular expression (multiline) with {version} where the version stands.
    pattern: str
    # Matches it must have; None: at least one (a workspace's crates in its Cargo.lock).
    count: int | None
    line: str

    def regex(self):
        return re.compile(self.pattern.replace('{version}', f'(?P<version>{VERSION})'), re.M)


# The workspace's own crates: no `source` line. Every one takes the
# workspace's version (version.workspace = true).
LOCKED_CRATE = r'^\[\[package\]\]\nname = "[^"]+"\nversion = "{version}"\n(?!source = )'
WORKSPACE = r'^\[workspace\.package\]\nversion = "{version}"$'

SITES = (
    Site('backend/Cargo.toml', WORKSPACE, 1, 'server'),
    Site('backend/Cargo.lock', LOCKED_CRATE, None, 'server'),
    # Image and pull_policy tag of api, media and web (test_compose_version.py).
    Site('deploy/compose/compose.yaml', r'gelabber/(?:api|media|web):v{version}\b', 6, 'server'),
    Site('deploy/README.md', r'^The Compose default is the published version `v{version}`\.', 1, 'server'),
    # The package's own version: the only key at the top level's indentation.
    Site('web/package.json', r'^  "version": "{version}",$', 1, 'server'),
    # The lock file's own version and its root package's.
    Site('web/package-lock.json', r'^( +)"name": "gelabber-web",\n\1"version": "{version}",$', 2, 'server'),
    Site('web/src/version.ts', r'^export const APP_VERSION = "{version}";$', 1, 'server'),
    Site('desktop/Cargo.toml', WORKSPACE, 1, 'desktop'),
    Site('desktop/Cargo.lock', LOCKED_CRATE, None, 'desktop'),
)


class Drift(Exception):
    """Files whose versions are not where SITES says, or disagree."""


def versions(texts):
    """{line: version} from {path: text}; Drift names every site that is off."""
    found, problems = {}, []
    for site in SITES:
        matches = [m.group('version') for m in site.regex().finditer(texts[site.path])]
        if not matches or (site.count is not None and len(matches) != site.count):
            expected = 'one or more' if site.count is None else str(site.count)
            problems.append(f'{site.path}: {len(matches)} versions where {expected} were expected')
            continue
        found.setdefault(site.line, {}).setdefault(site.path, set()).update(matches)
    for line, paths in found.items():
        if len(set().union(*paths.values())) > 1:
            listed = ', '.join(f'{path} {"/".join(sorted(seen))}' for path, seen in paths.items())
            problems.append(f'the {line} line disagrees: {listed}')
    if problems:
        raise Drift('\n'.join(problems))
    return {line: set().union(*paths.values()).pop() for line, paths in found.items()}


def order(version):
    """Sorts versions as releases follow each other: a pre-release before its release."""
    core, _, pre = version.partition('-')
    return tuple(int(part) for part in core.split('.')), pre == ''


def bumped(texts, new):
    """{path: new text} for every file that changes."""
    current = versions(texts)
    lower = [f'{line} is {old}' for line, old in current.items() if order(new) < order(old)]
    if lower:
        raise Drift(f'{new} is older than the current version: {", ".join(lower)}')
    out = dict(texts)
    for site in SITES:
        out[site.path] = site.regex().sub(
            lambda m: m.string[m.start():m.start('version')] + new + m.string[m.end('version'):m.end()],
            out[site.path])
    versions(out)
    return {path: text for path, text in out.items() if text != texts[path]}


def write_all(root, changed):
    """Writes every file or none: each goes to a temporary file first."""
    staged = []
    try:
        for path, text in changed.items():
            target = root / path
            fd, temp = tempfile.mkstemp(dir=target.parent, prefix=f'.{target.name}.')
            staged.append((temp, target))
            with os.fdopen(fd, 'w', newline='') as out:
                out.write(text)
            shutil.copymode(target, temp)
    except BaseException:
        for temp, _ in staged:
            os.unlink(temp)
        raise
    for temp, target in staged:
        os.replace(temp, target)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split('\n', 1)[0])
    parser.add_argument('version', nargs='?', help='the new version, X.Y.Z')
    parser.add_argument('--check', action='store_true', help='check that the files agree, change nothing')
    parser.add_argument('--dry-run', action='store_true', help='print the diff, write nothing')
    parser.add_argument('--root', type=Path, default=ROOT, help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    if args.check == bool(args.version):
        parser.error('give either --check or a version')
    if args.version and not re.fullmatch(VERSION, args.version):
        parser.error(f'{args.version!r} is not a version like 0.18.0')
    texts = {site.path: (args.root / site.path).read_text() for site in SITES}
    try:
        if args.check:
            for line, version in versions(texts).items():
                print(f'{line} {version}')
            return 0
        changed = bumped(texts, args.version)
    except Drift as drift:
        print(drift, file=sys.stderr)
        return 1
    if args.dry_run:
        for path, text in changed.items():
            sys.stdout.writelines(difflib.unified_diff(
                texts[path].splitlines(keepends=True), text.splitlines(keepends=True), f'a/{path}', f'b/{path}'))
        return 0
    write_all(args.root, changed)
    print(f'{args.version} in {len(changed)} files' if changed else f'every file already says {args.version}')
    for path in changed:
        print(f'  {path}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
