"""Which jobs of e2e-extended.yml a run starts, and what its issue says.

`plan <event>`: the `faults=` and `desktop=` lines for $GITHUB_OUTPUT. A push
starts the jobs its changes concern, counted from the last commit whose Quick
push run on the branch passed (`since`, GEL-583): GitHub cancels a pending
push run when a newer one queues, so the previous head alone loses the
cancelled run's changes. Only a run that recorded its plan (RECORD) counts,
as its success then stands for every area: the ones it ran, and the ones
unchanged since its own starting point. Anything else starts both: runs by
hand, release and hotfix pull requests, and pushes without such a run (a new
branch, only failed or cancelled runs, a force-push, an error). A push also
writes RECORD for the runs after it (GH_TOKEN, GITHUB_REPOSITORY,
GITHUB_REF_NAME and GITHUB_SHA from the environment). By hand, the changed
paths on stdin give the same lines, and `--all` starts both.

`result <plan> <faults> <desktop-live>`: the needed jobs' results give the
push run's outcome for its issue: `failure` when one failed or was cancelled
(a timeout; the job that reports does not run when the whole run was
cancelled), `success` when every needed job ran green, otherwise `other`:
a run that skipped a job says nothing about it, so it neither opens nor
closes the issue.

`nightly` pins the development branch and SHA. `outcome` evaluates the
selected suite. `report <outcome>` manages distinct Quick and Extended issues
through `gh` (GH_TOKEN, GITHUB_REPOSITORY, GITHUB_REF_NAME, GITHUB_SHA and
RUN_URL from the environment): `failure` comments on the open one or opens
it, `success` comments on it and closes it, `other` leaves it as it is.
"""
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from changes import WEB_UNIT_TESTS, touches  # noqa: E402
from mutation_web import newest_version_branch  # noqa: E402

WORKFLOW = ('.github/workflows/e2e-extended.yml', '.github/workflows/scripts/e2e_jobs.py',
            '.github/workflows/scripts/changes.py', '.github/workflows/scripts/apt-install.sh',
            # Both jobs start their databases, MinIO and browsers through these.
            '.github/workflows/scripts/start-databases.sh', '.github/workflows/scripts/pull-official-images.sh',
            '.github/workflows/scripts/start-minio.sh', '.github/workflows/scripts/playwright-browsers.sh',
            # The Postgres, Redis and MinIO both jobs start are pinned there.
            'deploy/compose/compose.yaml',
            # Both jobs' cargo builds follow it.
            'rust-toolchain.toml')
JOBS = {
    # The web client in browsers against the API and the SFU.
    'faults': ('backend/', 'web/',
               # Its fault runs, browser checks and PWA smoke.
               '.github/workflows/scripts/e2e-faults.sh', '.github/workflows/scripts/e2e-server-checks.sh',
               '.github/workflows/scripts/e2e-pwa-smoke.sh') + WORKFLOW,
    # The desktop app against the API and the SFU, on the parity stack: its
    # seed is a web script, the call's people use the web client, and every
    # request goes through Vite's proxy.
    'desktop': ('desktop/', 'backend/', 'web/',
                # It names the previous minor's release the app runs against.
                '.github/workflows/scripts/previous_release.sh') + WORKFLOW,
}
# Paths under a job's prefixes that it does not read: the desktop job serves
# the web client through Vite and never runs its unit tests (GEL-578).
NOT_READ = {'desktop': WEB_UNIT_TESTS}
# The artifact a push run's plan leaves for the push runs after it.
RECORD = 'quick-e2e-plan'
SELF = '.github/workflows/e2e-extended.yml'


def plan(paths):
    """The jobs the changed paths start."""
    return {job for job, prefixes in JOBS.items()
            if any(path and touches(path, prefixes) and not (job in NOT_READ and NOT_READ[job].fullmatch(path))
                   for path in paths)}


def pushed_paths(start):
    """The paths changed since the commit `start`, or None when it is unknown here."""
    if not re.fullmatch(r'[0-9a-f]{40}', start or ''):
        return None
    git = ['git', '-c', 'core.quotePath=false']
    if subprocess.run(git + ['fetch', '--quiet', '--depth=1', 'origin', start]).returncode != 0:
        return None
    if subprocess.run(git + ['cat-file', '-e', f'{start}^{{commit}}']).returncode != 0:
        return None
    diff = subprocess.run(git + ['diff', '--no-renames', '--name-only', start, 'HEAD'],
                          check=True, capture_output=True, text=True)
    return diff.stdout.splitlines()


def baseline(runs, repo, branch, sha, ancestor, recorded):
    """The head of the newest successful push run of this workflow on
    `branch` that is an ancestor of `sha` (`ancestor(commit)`) and recorded
    its plan (`recorded(run)`), or None."""
    for run in sorted(runs, key=lambda run: run['run_started_at'], reverse=True):
        if (run['path'] == SELF and run['event'] == 'push' and run['head_branch'] == branch
                and run['status'] == 'completed' and run['conclusion'] == 'success'
                and run['repository']['full_name'] == repo and run['head_sha'] != sha
                and ancestor(run['head_sha']) and recorded(run)):
            return run['head_sha']
    return None


def gh_json(*args):
    return json.loads(subprocess.check_output(['gh', *args], text=True))


def since(repo, branch, sha):
    """Where a push's changes start: the head of the last Quick push run that
    passed and recorded its plan, or None."""
    runs = gh_json('api', f'repos/{repo}/actions/workflows/{Path(SELF).name}/runs'
                          f'?event=push&branch={branch}&status=success&per_page=20')['workflow_runs']

    def ancestor(commit):
        return gh_json('api', f'repos/{repo}/compare/{commit}...{sha}')['status'] in ('ahead', 'identical')

    def recorded(run):
        with tempfile.TemporaryDirectory() as folder:
            done = subprocess.run(['gh', 'run', 'download', str(run['id']), '--repo', repo, '--name', RECORD,
                                   '--dir', folder], capture_output=True, text=True)
            path = Path(folder) / f'{RECORD}.json'
            if done.returncode != 0 or not path.is_file():
                print(f'run {run["id"]} at {run["head_sha"]} recorded no plan', file=sys.stderr)
                return False
            record = json.loads(path.read_text())
        return record.get('schema') == 1 and record.get('sha') == run['head_sha']
    return baseline(runs, repo, branch, sha, ancestor, recorded)


def push_plan(env):
    """The jobs a push starts and the record it leaves (see the docstring)."""
    sha = env['GITHUB_SHA']
    try:
        start = since(env['GITHUB_REPOSITORY'], env['GITHUB_REF_NAME'], sha)
    except Exception as error:  # noqa: BLE001 - any doubt starts both
        print(f'::warning::no last green Quick push run found: {error}', file=sys.stderr)
        start = None
    paths = pushed_paths(start)
    if paths is None:
        start, jobs = None, set(JOBS)
        print('No green Quick push run to start from: both jobs run.', file=sys.stderr)
    else:
        jobs = plan(paths)
        print(f'The changes since {start}, the last green Quick push run.', file=sys.stderr)
    record = {'schema': 1, 'sha': sha, 'since': start, 'jobs': sorted(jobs)}
    Path(f'{RECORD}.json').write_text(json.dumps(record, indent=2) + '\n')
    return jobs


def result(*results):
    """The push run's outcome from the results of the jobs it needed."""
    if any(r in ('failure', 'cancelled') for r in results):
        return 'failure'
    return 'success' if all(r == 'success' for r in results) else 'other'


def nightly(refs):
    """Select the branch and its exact commit from the same origin snapshot."""
    branch = newest_version_branch(refs)
    sha = next(line.split()[0] for line in refs.splitlines() if line.endswith(f'\trefs/heads/{branch}'))
    return branch, sha


def outcome(env):
    """Only a run that exercised both areas may close the suite's issue; a
    failed build of the full suite fails it, though its tests then skip."""
    if env['QUICK'] == 'true':
        return result(env['PLAN'], env['SMOKE'], 'success' if env['BOTH'] == 'true' else 'skipped')
    return result(env['PLAN'], env['BACKEND_BUILD'], env['DESKTOP_BUILD'], env['FAULTS'],
                  env['SERVER_CHECKS'], env['PWA_SMOKE'], env['DESKTOP'])


def gh(repo, *args):
    """`gh <args> --repo <repo>`'s output; its errors reach the log."""
    return subprocess.run(['gh', *args, '--repo', repo], check=True, stdout=subprocess.PIPE,
                          text=True).stdout


def report(outcome, env=os.environ):
    """Opens, comments on or closes the branch's issue for the push run's outcome."""
    repo, run_url, sha = env['GITHUB_REPOSITORY'], env['RUN_URL'], env['GITHUB_SHA']
    sha = env.get('TEST_SHA') or sha
    branch = env.get('TEST_BRANCH') or env['GITHUB_REF_NAME']
    suite = 'Quick' if env.get('SUITE') == 'quick' else 'Extended'
    title = f"{suite} E2E fails on {branch}"
    # The search also finds other branches' titles that contain this one.
    found = json.loads(gh(repo, 'issue', 'list', '--state', 'open', '--search', f'in:title "{title}"',
                          '--json', 'number,title'))
    number = next((str(issue['number']) for issue in found if issue['title'] == title), None)
    if outcome == 'success' and number:
        print(f'Closing #{number}: {title}')
        gh(repo, 'issue', 'comment', number, '--body', f'Green again at {sha}: {run_url}')
        gh(repo, 'issue', 'close', number)
    elif outcome == 'failure':
        body = f"Run {run_url} failed at {sha}. Its reports are the run's artifacts."
        print(f'Commenting on #{number}: {title}' if number else f'Opening: {title}')
        if number:
            gh(repo, 'issue', 'comment', number, '--body', body)
        else:
            gh(repo, 'issue', 'create', '--title', title, '--body', body)


def main(argv):
    if argv[:1] == ['nightly']:
        refs = subprocess.check_output(['git', 'ls-remote', '--heads', 'origin', 'v*'], text=True)
        branch, sha = nightly(refs)
        print(f'branch={branch}\nsha={sha}')
        return
    if argv[:1] == ['outcome']:
        print(outcome(os.environ))
        return
    if argv[:1] == ['result']:
        print(result(*argv[1:]))
        return
    if argv[:1] == ['report']:
        report(argv[1])
        return
    if argv[:1] == ['plan']:
        jobs = push_plan(os.environ) if argv[1] == 'push' else set(JOBS)
    elif '--all' in argv:
        jobs = set(JOBS)
    else:
        jobs = plan(sys.stdin.read().splitlines())
    for job in JOBS:
        print(f'{job}={"true" if job in jobs else "false"}')
    print('jobs: ' + (', '.join(sorted(jobs)) or 'none'), file=sys.stderr)


if __name__ == '__main__':
    main(sys.argv[1:])
