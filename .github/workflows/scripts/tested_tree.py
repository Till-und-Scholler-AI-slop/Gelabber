"""The tree a pull request's CI run passed, and its reuse on pushes (ci.yml).

A pull request's run tests the merge commit refs/pull/N/merge and records
its tree (`record`). When that pull request is merged into `main` and
`main` has not moved since the run, the merge commit on `main` has the same
tree, so CI on the push need not check it again: `find` prints the run
whose result stands for it. Anything else (no pull request, another tree,
fewer areas checked, an error) prints nothing: CI on `main` then checks
every area, and desktop-release.yml (`--candidate`) builds the packages.

`find --candidate` finds the same for a release tag, from a run that also
packaged the apps as the release ships them (desktop-native.yml `candidate`):
desktop-release.yml signs those instead of building again (GEL-358).

A push to a version branch still builds the desktop packages, but not the
areas in REUSABLE that the merged pull request's run passed on the same tree
(GEL-771): `passed` reads the changed paths from stdin and prints those areas.
It prints none when a path is a cache key input or the branch has lost an
area's caches, because only pushes save caches.

A pull request's run repeats an earlier green one when neither the merge's
tree nor the base commit changed, for example after an amended commit
message (GEL-772): `repeated` prints that run and copies its record, so a
later push still finds what was tested.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.parse import quote

ARTIFACT = 'tested-tree'
WORKFLOW = '.github/workflows/ci.yml'
# The areas a run must have checked to stand for a push, which checks all;
# with desktop-core, a run that skipped the media core's tests stands for
# none (GEL-559).
AREAS = ('backend', 'web', 'desktop', 'desktop-core', 'deploy')
# What the cache keys hash: lock files and manifests, the toolchain, the
# backend's build image and the libwebrtc build (ci.yml, desktop-native.yml).
CACHE_INPUTS = ('Cargo.lock', 'Cargo.toml', 'package-lock.json', 'rust-toolchain.toml')
CACHE_INPUT_PREFIXES = ('backend/media/Dockerfile', 'backend/build/', 'desktop/native/libwebrtc',
                        'desktop/native/scripts/build-libwebrtc', 'desktop/native/patches/', '.github/')

# How many of a branch's green runs `repeated` looks at: each costs a download.
RECENT = 5
# The areas a push to a version branch can leave out, with the key prefixes of
# the caches their jobs save.
REUSABLE = {'backend': ('v0-rust-lint-', 'v0-rust-native-debian-'), 'web': ('node-cache-',), 'deploy': ()}


def git(*args):
    return subprocess.check_output(('git', *args), text=True).strip()


def gh(*args):
    return subprocess.check_output(('gh', *args), text=True)


def record(areas, sha, tree, candidate=False, crates=None, target=None, base=None):
    """What a pull request's run passed, as stored in the artifact. `crates`:
    those whose tests ran (rust_tests.py), None for all. `target`: the branch
    it was to be merged into, which picks the upgrade test's release. `base`:
    that branch's commit it was merged with."""
    return {'schema': 1, 'sha': sha, 'tree': tree, 'target': target, 'base': base, 'candidate': candidate,
            'crates': 'all' if crates is None else sorted(crates),
            'areas': sorted(area for area, touched in areas.items()
                            if touched == 'true' and area != 'minio-build')}


def touches_cache_inputs(paths):
    """Whether a change alters what a cache key hashes."""
    return any(path.rsplit('/', 1)[-1] in CACHE_INPUTS or path.startswith(CACHE_INPUT_PREFIXES)
               for path in paths if path)


def merged_pull(pulls, sha, repo, base='main'):
    """The pull request from this repository whose merge into `base` made `sha`."""
    for pull in pulls:
        if (pull.get('merged_at') and pull.get('merge_commit_sha') == sha
                and pull['base']['ref'] == base
                and pull['head']['repo'] and pull['head']['repo']['full_name'] == repo):
            return pull
    return None


def candidate_runs(runs, pull, repo):
    """Successful CI runs of the pull request's last head, newest first."""
    found = [run for run in runs
             if run['path'] == WORKFLOW and run['event'] == 'pull_request'
             and run['status'] == 'completed' and run['conclusion'] == 'success'
             and run['head_sha'] == pull['head']['sha']
             and run['head_repository']['full_name'] == repo
             and run['repository']['full_name'] == repo]
    return sorted(found, key=lambda run: run['run_started_at'], reverse=True)


def stands_for(tested, tree, candidate=False):
    """Whether a run's record covers a push of `tree` (all areas, same tree),
    and with `candidate` also its release packages."""
    return (tested.get('schema') == 1 and tested.get('tree') == tree
            and set(AREAS) <= set(tested.get('areas', ()))
            # Records before GEL-771 name no crates.
            and tested.get('crates', 'all') == 'all'
            and (tested.get('candidate') is True or not candidate))


def records(repo, sha, base='main'):
    """The green runs of the pull request whose merge into `base` made `sha`,
    newest first: (run id, pull request number, record) for each."""
    pulls = json.loads(gh('api', f'repos/{repo}/commits/{sha}/pulls'))
    pull = merged_pull(pulls, sha, repo, base)
    if pull is None:
        print(f'{sha} is no merge of a pull request from {repo}', file=sys.stderr)
        return
    runs = json.loads(gh('api', '--paginate', '--slurp',
                         f'repos/{repo}/actions/runs?event=pull_request&status=success'
                         f'&head_sha={pull["head"]["sha"]}&per_page=100'))
    for run in candidate_runs([run for page in runs for run in page['workflow_runs']], pull, repo):
        tested = recorded(repo, run['id'])
        if tested:
            yield run['id'], pull['number'], tested


def recorded(repo, run):
    """The record of the run, or None when it left none."""
    with tempfile.TemporaryDirectory() as folder:
        try:
            gh('run', 'download', str(run), '--repo', repo, '--name', ARTIFACT, '--dir', folder)
        except subprocess.CalledProcessError:
            print(f'run {run} has no {ARTIFACT}', file=sys.stderr)
            return None
        return json.loads((Path(folder) / f'{ARTIFACT}.json').read_text())


def repeated(repo, branch, tree, target, base):
    """An earlier green run of the pull request branch with this tree on this
    commit `base` of the same `target` branch, as (run id, record), or None.
    The same diff started the same jobs."""
    runs = json.loads(gh('api', f'repos/{repo}/actions/workflows/ci.yml/runs?event=pull_request&status=success'
                               f'&branch={quote(branch, safe="")}&per_page={RECENT}'))['workflow_runs']
    for run in runs:
        if run['head_repository']['full_name'] != repo:
            continue
        tested = recorded(repo, run['id'])
        if (tested and tested.get('schema') == 1 and tested.get('tree') == tree and tested.get('base') == base
                and tested.get('target') == target and not tested.get('candidate')):
            return run['id'], tested
    return None


def find(repo, sha, tree, candidate=False):
    for run, number, tested in records(repo, sha):
        if stands_for(tested, tree, candidate):
            print(f'run {run} of #{number} passed tree {tree}', file=sys.stderr)
            return run
        print(f'run {run} of #{number} passed {tested.get("tree")} '
              f'with {tested.get("areas")} (candidate: {tested.get("candidate")}), '
              f'not {tree} with every area', file=sys.stderr)
    return None


def reusable(tested, tree, branch, crates, cache_keys):
    """The areas of REUSABLE a push of `tree` to `branch` need not run again.
    `crates`: those whose tests its changes need, None for all."""
    if tested.get('schema') != 1 or tested.get('tree') != tree:
        return set()
    areas = {area for area, prefixes in REUSABLE.items() if area in tested.get('areas', ())
             and all(any(key.startswith(prefix) for key in cache_keys) for prefix in prefixes)}
    ran = tested.get('crates', ())
    # A pull request retargeted after its run tested the upgrade from another release.
    if tested.get('target') != branch or ran != 'all' and (crates is None or not crates <= set(ran)):
        areas.discard('backend')
    return areas


def affected_crates(paths):
    """rust_tests.py's selection for the changed paths, None for all."""
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import rust_tests  # it loads this file
    return rust_tests.affected(paths, rust_tests.crates())


def passed(repo, branch, sha, tree, paths):
    """The areas a push to a version branch leaves out, see the docstring."""
    if touches_cache_inputs(paths):
        print('the push changes what a cache key hashes: no reuse', file=sys.stderr)
        return set()
    for run, number, tested in records(repo, sha, branch):
        if tested.get('tree') != tree:
            continue
        caches = json.loads(gh('api', f'repos/{repo}/actions/caches?ref=refs/heads/{branch}&per_page=100'))
        keys = [cache['key'] for cache in caches['actions_caches']]
        areas = reusable(tested, tree, branch, affected_crates(paths), keys)
        print(f'run {run} of #{number} passed this tree with {tested.get("areas")}; '
              f'not run again: {sorted(areas) or "none"}', file=sys.stderr)
        return areas
    return set()


def last_good(runs, repo, sha, ancestor):
    """The head of the newest successful push run on this branch that is an
    ancestor of `sha` (`ancestor(commit)`), or None."""
    for run in sorted(runs, key=lambda run: run['run_started_at'], reverse=True):
        if (run['path'] == WORKFLOW and run['event'] == 'push' and run['status'] == 'completed'
                and run['conclusion'] == 'success' and run['repository']['full_name'] == repo
                and run['head_sha'] != sha and ancestor(run['head_sha'])):
            return run['head_sha']
    return None


def since(repo, branch, sha, before):
    """Where a push's changes start: the last commit whose push run passed.
    GitHub cancels a pending push run when a newer one queues (GEL-363), so
    the previous head alone can leave a push's changes unchecked."""
    runs = json.loads(gh('api', f'repos/{repo}/actions/workflows/ci.yml/runs?event=push&status=success'
                               f'&branch={branch}&per_page=20'))['workflow_runs']

    def ancestor(commit):
        compare = json.loads(gh('api', f'repos/{repo}/compare/{commit}...{sha}'))
        return compare['status'] in ('ahead', 'identical')
    return last_good(runs, repo, sha, ancestor) or before


def main(argv):
    if argv[:1] == ['record']:
        crates = None
        if os.environ.get('GITHUB_BASE_REF') != 'main':
            # As rust-build selects them (ci.yml): all when it cannot read the manifests.
            try:
                crates = affected_crates(git('diff', '-z', '--no-renames', '--name-only', 'HEAD^1', 'HEAD').split('\0'))
            except (OSError, KeyError, TypeError, ValueError) as error:
                print(f'cannot place the changes ({error}): all tests', file=sys.stderr)
        record_ = record(json.loads(os.environ['AREAS']), os.environ['GITHUB_SHA'], git('rev-parse', 'HEAD^{tree}'),
                         os.environ.get('CANDIDATE') == 'true', crates, os.environ.get('GITHUB_BASE_REF'),
                         git('rev-parse', 'HEAD^1'))
        Path(f'{ARTIFACT}.json').write_text(json.dumps(record_, indent=2) + '\n')
        print(json.dumps(record_))
    elif argv[:1] == ['find']:
        try:
            run = find(os.environ['GITHUB_REPOSITORY'], os.environ['GITHUB_SHA'], git('rev-parse', 'HEAD^{tree}'),
                       '--candidate' in argv)
        except Exception as error:  # noqa: BLE001 - any doubt means no reuse
            print(f'::warning::no reuse: {error}', file=sys.stderr)
            run = None
        print(f'run={run or ""}')
    elif argv[:1] == ['repeated']:
        try:
            found = repeated(os.environ['GITHUB_REPOSITORY'], os.environ['GITHUB_HEAD_REF'],
                             git('rev-parse', 'HEAD^{tree}'), os.environ['GITHUB_BASE_REF'], git('rev-parse', 'HEAD^1'))
        except Exception as error:  # noqa: BLE001 - any doubt means no reuse
            print(f'::warning::no reuse: {error}', file=sys.stderr)
            found = None
        if found:
            Path(f'{ARTIFACT}.json').write_text(json.dumps(found[1], indent=2) + '\n')
        print(f'run={found[0] if found else ""}')
    elif argv[:1] == ['passed']:
        try:
            areas = passed(os.environ['GITHUB_REPOSITORY'], os.environ['GITHUB_REF_NAME'], os.environ['GITHUB_SHA'],
                           git('rev-parse', 'HEAD^{tree}'), sys.stdin.read().splitlines())
        except Exception as error:  # noqa: BLE001 - any doubt means no reuse
            print(f'::warning::no reuse: {error}', file=sys.stderr)
            areas = set()
        print(','.join(sorted(areas)))
    elif argv[:1] == ['since']:
        before = os.environ.get('BEFORE', '')
        try:
            start = since(os.environ['GITHUB_REPOSITORY'], os.environ['GITHUB_REF_NAME'],
                          os.environ['GITHUB_SHA'], before)
        except Exception as error:  # noqa: BLE001 - the previous head as before GEL-363
            print(f'::warning::no last successful push run found: {error}', file=sys.stderr)
            start = before
        print(f'since={start}')
    else:
        sys.exit('usage: tested_tree.py record|find|passed|repeated|since')


if __name__ == '__main__':
    main(sys.argv[1:])
