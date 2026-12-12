"""Which jobs of e2e-extended.yml a run starts, and what its issue says.

`plan <event> <before>`: the `faults=` and `desktop=` lines for
$GITHUB_OUTPUT. A push starts the jobs its commits concern (the diff from
`before`, the commit the branch pointed at, fetched from origin); anything
else starts both: runs by hand, release and hotfix pull requests, and pushes
without a known starting point (a new branch, a commit origin no longer
has). By hand, the changed paths on stdin give the same lines, and `--all`
starts both.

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
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from changes import WEB_UNIT_TESTS, touches  # noqa: E402
from mutation_web import newest_version_branch  # noqa: E402

WORKFLOW = ('.github/workflows/e2e-extended.yml', '.github/workflows/scripts/e2e_jobs.py',
            '.github/workflows/scripts/changes.py', '.github/workflows/scripts/apt-install.sh',
            # Both jobs start their MinIO and browsers through these.
            '.github/workflows/scripts/start-minio.sh', '.github/workflows/scripts/playwright-browsers.sh',
            # The MinIO both jobs start is pinned there.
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


def plan(paths):
    """The jobs the changed paths start."""
    return {job for job, prefixes in JOBS.items()
            if any(path and touches(path, prefixes) and not (job in NOT_READ and NOT_READ[job].fullmatch(path))
                   for path in paths)}


def pushed_paths(before):
    """The paths changed since the commit `before`, or None when it is unknown here."""
    if not re.fullmatch(r'[0-9a-f]{40}', before) or before == '0' * 40:
        return None
    git = ['git', '-c', 'core.quotePath=false']
    if subprocess.run(git + ['fetch', '--quiet', '--depth=1', 'origin', before]).returncode != 0:
        return None
    if subprocess.run(git + ['cat-file', '-e', f'{before}^{{commit}}']).returncode != 0:
        return None
    diff = subprocess.run(git + ['diff', '--no-renames', '--name-only', before, 'HEAD'],
                          check=True, capture_output=True, text=True)
    return diff.stdout.splitlines()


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
    """Only a run that exercised both areas may close the suite's issue."""
    if env['QUICK'] == 'true':
        return result(env['PLAN'], env['SMOKE'], 'success' if env['BOTH'] == 'true' else 'skipped')
    return result(env['PLAN'], env['FAULTS'], env['DESKTOP'])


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
        event, before = argv[1:3]
        paths = pushed_paths(before) if event == 'push' else None
        jobs = set(JOBS) if paths is None else plan(paths)
    elif '--all' in argv:
        jobs = set(JOBS)
    else:
        jobs = plan(sys.stdin.read().splitlines())
    for job in JOBS:
        print(f'{job}={"true" if job in jobs else "false"}')
    print('jobs: ' + (', '.join(sorted(jobs)) or 'none'), file=sys.stderr)


if __name__ == '__main__':
    main(sys.argv[1:])
