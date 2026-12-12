"""Which Actions caches are superseded, and their deletion (cache-cleanup.yml).

The repository's caches share a 10 GB quota. rust-cache, web-lint-build's npm
cache, the libwebrtc jobs and the Windows core (desktop-native.yml) save a
new entry whenever their key changes and never delete the old one; GitHub
then evicts by least recent use, whatever that hits.
This script keeps, on `main` and each version branch in use, the newest entry
of each kind, and deletes the older generations and every entry of pull
requests. The development line (the newest `v*` branch) is always in use; an
older version branch is while one of its caches was saved or read within
IN_USE, so a patch release on it keeps its caches (GEL-478). Any other
branch (a run by hand) keeps a cache while it was used within IN_USE
(GEL-578). If the kept caches exceed BUDGET, those of the other branches and
older version branches go first, least recently used first.

A kind is a key without its hash parts: the generations of one cache differ
only in those. Keys of other families are left alone: nothing here tells
their generations apart.
"""
from datetime import datetime, timedelta, timezone
import json
import os
import re
import subprocess
import sys

FAMILIES = ('v0-rust-', 'node-cache-', 'libwebrtc-', 'media-core-')
HASH = re.compile(r'^[0-9a-f]{8,}$')
VERSION_BRANCH = re.compile(r'^refs/heads/v(\d+)\.(\d+)$')
# A weekend between two pushes keeps a branch in use.
IN_USE = timedelta(days=4)
# Of the 10 GB quota, room for the new generations one push saves before the
# cleanup after it deletes the old ones.
BUDGET = 8 * 10**9


def kind(key):
    """The key without its hash parts, or None for a key of another family."""
    if not key.startswith(FAMILIES):
        return None
    return '-'.join(part for part in key.split('-') if not HASH.match(part))


def development_line(branches):
    """The newest version branch among the branch names, or None."""
    versions = [(int(found.group(1)), int(found.group(2)), name) for name in branches
                if (found := VERSION_BRANCH.match(f'refs/heads/{name}'))]
    return max(versions)[2] if versions else None


def used(cache):
    """When the cache was last saved or read."""
    return datetime.fromisoformat(cache.get('last_accessed_at') or cache['created_at'])


def superseded(caches, development, now):
    """The caches to delete: (id, key, ref, size, reason) for each."""
    always = {'refs/heads/main'}
    if development:
        always.add(f'refs/heads/{development}')
    doomed = []
    newest = {}
    last_use = {}
    # The kept caches that give way first over BUDGET.
    older = []
    for cache in caches:
        ref, family = cache['ref'], kind(cache['key'])
        if family is None:
            continue
        if ref.startswith('refs/pull/'):
            doomed.append((cache, 'pull requests only read caches'))
        elif ref in always or VERSION_BRANCH.match(ref):
            newest.setdefault((ref, family), []).append(cache)
            last_use[ref] = max(last_use.get(ref, used(cache)), used(cache))
        elif ref.startswith('refs/heads/'):
            if now - used(cache) > IN_USE:
                doomed.append((cache, f'{ref} is no version branch, and the cache is unused '
                                      f'since {used(cache):%Y-%m-%d}'))
            else:
                older.append(cache)
    idle = {ref for ref, last in last_use.items() if ref not in always and now - last > IN_USE}
    for (ref, family), generations in newest.items():
        if ref in idle:
            doomed.extend((cache, f'{ref} is older than the development line and unused '
                                  f'since {last_use[ref]:%Y-%m-%d}') for cache in generations)
            continue
        generations.sort(key=lambda cache: cache['created_at'], reverse=True)
        for cache in generations[1:]:
            doomed.append((cache, f'{generations[0]["key"]} on {ref} is newer'))
        if ref not in always:
            older.append(generations[0])
    gone = {cache['id'] for cache, _ in doomed}
    total = sum(cache['size_in_bytes'] for cache in caches if cache['id'] not in gone)
    for cache in sorted(older, key=used):
        if total <= BUDGET:
            break
        doomed.append((cache, f'{cache["ref"]} is neither main nor the development line, and the '
                              f'kept caches exceed {BUDGET / 1e9:.0f} GB'))
        total -= cache['size_in_bytes']
    return [(cache['id'], cache['key'], cache['ref'], cache['size_in_bytes'], reason)
            for cache, reason in doomed]


def gh(*args):
    return subprocess.check_output(('gh', 'api', *args), text=True)


def listed(path):
    """Every item of a paginated list endpoint."""
    pages = gh('--paginate', '--slurp', path)
    return json.loads(pages)


def main(argv):
    repo = os.environ['GITHUB_REPOSITORY']
    dry_run = '--dry-run' in argv
    caches = [cache for page in listed(f'repos/{repo}/actions/caches?per_page=100')
              for cache in page['actions_caches']]
    branches = [branch['name'] for page in listed(f'repos/{repo}/branches?per_page=100') for branch in page]
    development = development_line(branches)
    doomed = superseded(caches, development, datetime.now(timezone.utc))
    total = sum(cache['size_in_bytes'] for cache in caches)
    freed = sum(size for _, _, _, size, _ in doomed)
    print(f'development line: {development}; {len(caches)} caches, {total / 1e9:.1f} GB')
    for cache_id, key, ref, size, reason in doomed:
        print(f'delete {key} ({ref}, {size / 1e9:.2f} GB): {reason}')
        if not dry_run:
            gh('--method', 'DELETE', f'repos/{repo}/actions/caches/{cache_id}')
    print(f'{"would free" if dry_run else "freed"} {freed / 1e9:.1f} GB')


if __name__ == '__main__':
    main(sys.argv[1:])
