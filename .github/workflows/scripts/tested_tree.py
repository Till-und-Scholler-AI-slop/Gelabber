"""The tree a pull request's CI run passed, and its reuse on `main` (ci.yml).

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
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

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


def git(*args):
    return subprocess.check_output(('git', *args), text=True).strip()


def gh(*args):
    return subprocess.check_output(('gh', *args), text=True)


def record(areas, sha, tree, candidate=False):
    """What a pull request's run passed, as stored in the artifact."""
    return {'schema': 1, 'sha': sha, 'tree': tree, 'candidate': candidate,
            'areas': sorted(area for area, touched in areas.items()
                            if touched == 'true' and area != 'minio-build')}


def touches_cache_inputs(paths):
    """Whether a change alters what a cache key hashes."""
    return any(path.rsplit('/', 1)[-1] in CACHE_INPUTS or path.startswith(CACHE_INPUT_PREFIXES)
               for path in paths if path)


def merged_pull(pulls, sha, repo):
    """The pull request from this repository whose merge into main made `sha`."""
    for pull in pulls:
        if (pull.get('merged_at') and pull.get('merge_commit_sha') == sha
                and pull['base']['ref'] == 'main'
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
            and (tested.get('candidate') is True or not candidate))


def find(repo, sha, tree, candidate=False):
    pulls = json.loads(gh('api', f'repos/{repo}/commits/{sha}/pulls'))
    pull = merged_pull(pulls, sha, repo)
    if pull is None:
        print(f'{sha} is no merge of a pull request from {repo}', file=sys.stderr)
        return None
    runs = json.loads(gh('api', '--paginate', '--slurp',
                         f'repos/{repo}/actions/runs?event=pull_request&status=success'
                         f'&head_sha={pull["head"]["sha"]}&per_page=100'))
    for run in candidate_runs([run for page in runs for run in page['workflow_runs']], pull, repo):
        with tempfile.TemporaryDirectory() as folder:
            try:
                gh('run', 'download', str(run['id']), '--repo', repo, '--name', ARTIFACT, '--dir', folder)
            except subprocess.CalledProcessError:
                print(f'run {run["id"]} has no {ARTIFACT}', file=sys.stderr)
                continue
            tested = json.loads((Path(folder) / f'{ARTIFACT}.json').read_text())
        if stands_for(tested, tree, candidate):
            print(f'run {run["id"]} of #{pull["number"]} passed tree {tree}', file=sys.stderr)
            return run['id']
        print(f'run {run["id"]} of #{pull["number"]} passed {tested.get("tree")} '
              f'with {tested.get("areas")} (candidate: {tested.get("candidate")}), '
              f'not {tree} with every area', file=sys.stderr)
    return None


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
        record_ = record(json.loads(os.environ['AREAS']), os.environ['GITHUB_SHA'], git('rev-parse', 'HEAD^{tree}'),
                         os.environ.get('CANDIDATE') == 'true')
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
        sys.exit('usage: tested_tree.py record|find|since')


if __name__ == '__main__':
    main(sys.argv[1:])
