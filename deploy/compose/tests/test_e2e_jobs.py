"""Which jobs of e2e-extended.yml a push starts, and the outcome its issue
reports (.github/workflows/scripts/e2e_jobs.py, GEL-376)."""
import importlib.util
import json
import os
from pathlib import Path
import random
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

from test_caches import caches
import workflow_data
from workflow_expressions import evaluate

SCRIPT = workflow_data.ROOT / '.github/workflows/scripts/e2e_jobs.py'


def load():
    spec = importlib.util.spec_from_file_location('e2e_jobs', SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


e2e_jobs = load()


class Plan(unittest.TestCase):
    def test_each_change_starts_the_jobs_it_concerns(self):
        both, faults, desktop = {'faults', 'desktop'}, {'faults'}, {'desktop'}
        for path, expected in (
                ('backend/api/src/main.rs', both),
                ('web/src/main.tsx', both),
                ('rust-toolchain.toml', both),
                ('web/scripts/parity/seed.mjs', both),
                ('web/package-lock.json', both),
                ('desktop/client/src/lib.rs', desktop),
                ('desktop/client/tests/fixtures/me.json', desktop),
                ('.github/workflows/e2e-extended.yml', both),
                ('.github/workflows/scripts/e2e_jobs.py', both),
                ('.github/workflows/scripts/apt-install.sh', both),
                ('.github/workflows/scripts/start-minio.sh', both),
                ('.github/workflows/scripts/playwright-browsers.sh', both),
                ('.github/workflows/scripts/previous_release.sh', desktop),
                ('.github/workflows/scripts/e2e-faults.sh', faults),
                ('.github/workflows/scripts/e2e-server-checks.sh', faults),
                ('.github/workflows/scripts/e2e-pwa-smoke.sh', faults),
                ('.github/workflows/scripts/upgrade-from.sh', set()),
                ('deploy/compose/compose.yaml', both),
                ('docs/README.md', set()),
                ('deploy/backup.sh', set()),
                ('.github/workflows/ci.yml', set())):
            with self.subTest(path=path):
                self.assertEqual(e2e_jobs.plan([path]), expected)

    def test_web_unit_tests_leave_the_desktop_app_alone(self):
        # GEL-578: the desktop job serves the client through Vite and runs
        # none of its unit tests.
        for path in ('web/src/account/uploadQuota.test.tsx', 'web/src/components/AppShell.browser.test.tsx',
                     'web/src/voice/inputGate.test.mjs'):
            with self.subTest(path=path):
                self.assertTrue((workflow_data.ROOT / path).is_file())
                self.assertEqual(e2e_jobs.plan([path]), {'faults'})
        for path in ('web/src/voice/testTiming.ts', 'web/src/voice/MicrophoneTest.tsx', 'web/vitest.config.ts'):
            with self.subTest(path=path):
                self.assertEqual(e2e_jobs.plan([path]), {'faults', 'desktop'})
        self.assertEqual(e2e_jobs.plan(['web/src/account/uploadQuota.test.tsx', 'web/src/main.tsx']),
                         {'faults', 'desktop'})

    def test_a_desktop_only_push_leaves_the_browsers_alone(self):
        self.assertEqual(e2e_jobs.plan(['desktop/ui/src/app.rs', 'desktop/README.md']), {'desktop'})

    def test_all_starts_both(self):
        out = subprocess.run([sys.executable, str(SCRIPT), '--all'], input='',
                             capture_output=True, text=True, check=True).stdout
        self.assertEqual(out.split(), ['faults=true', 'desktop=true'])

    def test_paths_on_stdin_give_the_outputs(self):
        out = subprocess.run([sys.executable, str(SCRIPT)], input='desktop/README.md\n',
                             capture_output=True, text=True, check=True).stdout
        self.assertEqual(out.split(), ['faults=false', 'desktop=true'])

    def test_every_path_that_starts_a_job_starts_the_workflow(self):
        paths = workflow_data.load('e2e-extended.yml')['on']['push']['paths']
        listed = {path.removesuffix('**') for path in paths}
        for prefix in {p for prefixes in e2e_jobs.JOBS.values() for p in prefixes}:
            with self.subTest(prefix=prefix):
                self.assertTrue(any(prefix.startswith(p) for p in listed), prefix)


# `gh` as the push plan asks it: the workflow's runs (RUNS, filtered by the
# query as GitHub does), whether a commit is an ancestor (git in WORK), and
# the plan a run recorded (RECORDS, by run id).
PLAN_GH = r"""#!/usr/bin/env python3
import json, os, subprocess, sys
from pathlib import Path
from urllib.parse import parse_qs, urlsplit
args = sys.argv[1:]
if os.environ.get('GH_BROKEN'):
    sys.exit('gh: HTTP 502')
if args[0] == 'api' and '/actions/workflows/e2e-extended.yml/runs?' in args[1]:
    query = {name: value[0] for name, value in parse_qs(urlsplit(args[1]).query).items()}
    print(json.dumps({'workflow_runs': [
        run for run in json.loads(os.environ['RUNS'])
        if run['event'] == query['event'] and run['head_branch'] == query['branch']
        and run['conclusion'] == query['status']]}))
elif args[0] == 'api' and '/compare/' in args[1]:
    base, head = args[1].split('/compare/')[1].split('...')
    known = subprocess.run(['git', '-C', os.environ['WORK'], 'merge-base', '--is-ancestor', base, head],
                           capture_output=True).returncode == 0
    print(json.dumps({'status': 'identical' if base == head else 'ahead' if known else 'diverged'}))
elif args[:2] == ['run', 'download'] and args[args.index('--name') + 1] == 'quick-e2e-plan':
    record = json.loads(os.environ['RECORDS']).get(args[2])
    if record is None:
        sys.exit('no valid artifacts found to download')
    Path(args[args.index('--dir') + 1], 'quick-e2e-plan.json').write_text(json.dumps(record))
else:
    sys.exit(f'stand-in gh: unexpected {args}')
"""


class PushPlan(unittest.TestCase):
    """`plan push` in a shallow clone of the pushed branch, as the runner's
    checkout has it, against an origin with the branch's history and a
    stand-in gh for the runs before it (GEL-583)."""

    def setUp(self):
        self.tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.env = dict(os.environ, GIT_AUTHOR_NAME='t', GIT_AUTHOR_EMAIL='t@example.test',
                        GIT_COMMITTER_NAME='t', GIT_COMMITTER_EMAIL='t@example.test',
                        GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM='1')
        self.work = self.tmp / 'work'
        self.git('init', '--quiet', '--initial-branch=v0.18', str(self.work))
        (self.tmp / 'bin').mkdir()
        (self.tmp / 'bin/gh').write_text(PLAN_GH)
        (self.tmp / 'bin/gh').chmod(0o755)

    def git(self, *args):
        return subprocess.run(['git', *args], env=self.env, check=True,
                              capture_output=True, text=True).stdout.strip()

    def commit(self, path):
        """A commit on v0.18 that changes `path`."""
        (self.work / path).parent.mkdir(parents=True, exist_ok=True)
        with (self.work / path).open('a') as file:
            file.write('change\n')
        self.git('-C', str(self.work), 'add', path)
        self.git('-C', str(self.work), 'commit', '--quiet', '-m', path)
        return self.git('-C', str(self.work), 'rev-parse', 'HEAD')

    def plan(self, runs, recorded=(), event='push', wrong=None, **env):
        """The plan of a push of v0.18's head after `runs`: (id, head, conclusion)
        each, newest last; `recorded` are the ids whose plan job left a record,
        `wrong` maps ids to the commit their record names instead."""
        origin, clone = self.tmp / 'origin.git', self.tmp / 'clone'
        shutil.rmtree(origin, ignore_errors=True)
        shutil.rmtree(clone, ignore_errors=True)
        self.git('clone', '--quiet', '--bare', str(self.work), str(origin))
        self.git('clone', '--quiet', '--depth=1', f'file://{origin}', str(clone))
        sha = self.git('-C', str(clone), 'rev-parse', 'HEAD')
        listed = [{'id': number, 'path': '.github/workflows/e2e-extended.yml', 'event': 'push',
                   'head_branch': 'v0.18', 'status': 'completed', 'conclusion': conclusion, 'head_sha': head,
                   'run_started_at': f'2026-12-12T19:{minute:02}:00Z', 'repository': {'full_name': 'owner/repo'}}
                  for minute, (number, head, conclusion) in enumerate(runs)]
        records = {str(number): {'schema': 1, 'sha': (wrong or {}).get(number, head), 'since': None,
                                 'jobs': ['desktop', 'faults']}
                   for number, head, _ in runs if number in recorded}
        env = dict(self.env, PATH=f'{self.tmp / "bin"}:{os.environ["PATH"]}', WORK=str(self.work),
                   RUNS=json.dumps(listed), RECORDS=json.dumps(records), GITHUB_REPOSITORY='owner/repo',
                   GITHUB_REF_NAME='v0.18', GITHUB_SHA=sha, **env)
        done = subprocess.run([sys.executable, str(SCRIPT), 'plan', event], cwd=clone, env=env,
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        record = clone / 'quick-e2e-plan.json'
        self.record = json.loads(record.read_text()) if record.exists() else None
        return {line.split('=')[0] for line in done.stdout.split() if line.endswith('=true')}

    def test_a_cancelled_pending_push_hands_its_changes_to_the_next(self):
        # v0.18, 2026-12-12: 7ae05d53 ran, 0be9362a (web) was cancelled while
        # pending, 9f7ce122 changed only desktop/. Its diff from the previous
        # head, 0be9362a, missed the web changes.
        self.commit('README.md')
        running = self.commit('backend/api/src/main.rs')
        cancelled = self.commit('web/src/main.tsx')
        self.commit('desktop/client/src/lib.rs')
        runs = [(1, running, 'success'), (2, cancelled, 'cancelled')]
        self.assertEqual(self.plan(runs, recorded={1}), {'faults', 'desktop'})
        self.assertEqual(self.record['since'], running)

    def test_a_genuine_desktop_only_push_stays_fast(self):
        self.commit('web/src/main.tsx')
        green = self.commit('web/src/App.tsx')
        self.commit('desktop/client/src/lib.rs')
        self.assertEqual(self.plan([(1, green, 'success')], recorded={1}), {'desktop'})
        self.assertEqual(self.record, {'schema': 1, 'sha': self.record['sha'], 'since': green, 'jobs': ['desktop']})

    def test_the_newest_green_run_is_the_start(self):
        older = self.commit('web/src/main.tsx')
        newer = self.commit('web/src/App.tsx')
        self.commit('desktop/ui/src/app.rs')
        self.assertEqual(self.plan([(1, older, 'success'), (2, newer, 'success')], recorded={1, 2}),
                         {'desktop'})

    def test_a_failed_run_hands_its_changes_to_the_next(self):
        green = self.commit('README.md')
        red = self.commit('web/src/main.tsx')
        self.commit('desktop/client/src/lib.rs')
        self.assertEqual(self.plan([(1, green, 'success'), (2, red, 'failure')], recorded={1, 2}),
                         {'faults', 'desktop'})
        self.assertEqual(self.record['since'], green)

    def test_without_a_green_recorded_run_on_an_ancestor_both_run(self):
        base = self.commit('README.md')
        self.git('-C', str(self.work), 'checkout', '--quiet', '-b', 'gone')
        gone = self.commit('desktop/ui/src/app.rs')
        self.git('-C', str(self.work), 'checkout', '--quiet', 'v0.18')
        self.commit('desktop/client/src/lib.rs')
        for name, runs, recorded in (
                ('no run', [], set()),
                ('only failed and cancelled runs', [(1, base, 'failure'), (2, base, 'cancelled')], {1, 2}),
                # A run of the rule before GEL-583 checked only its own diff.
                ('a green run without a record', [(1, base, 'success')], set()),
                # A force-push left it behind; its tree is no starting point.
                ('a green run of an unrelated commit', [(1, gone, 'success')], {1})):
            with self.subTest(name):
                self.assertEqual(self.plan(runs, recorded=recorded), {'faults', 'desktop'})
                self.assertIsNone(self.record['since'])

    def test_a_record_of_another_commit_does_not_count(self):
        base = self.commit('README.md')
        other = self.commit('web/src/main.tsx')
        self.commit('desktop/client/src/lib.rs')
        runs = [(1, base, 'success'), (2, other, 'success')]
        self.assertEqual(self.plan(runs, recorded={1, 2}), {'desktop'})
        # Run 2's artifact names run 1's commit: it is no plan of run 2.
        self.assertEqual(self.plan(runs, recorded={1, 2}, wrong={2: base}), {'faults', 'desktop'})
        self.assertEqual(self.record['since'], base)

    def test_an_error_of_gh_runs_both(self):
        green = self.commit('README.md')
        self.commit('desktop/client/src/lib.rs')
        self.assertEqual(self.plan([(1, green, 'success')], recorded={1}, GH_BROKEN='1'), {'faults', 'desktop'})
        self.assertIsNone(self.record['since'])

    def test_other_events_run_both_and_record_nothing(self):
        green = self.commit('README.md')
        self.commit('desktop/client/src/lib.rs')
        for event in ('workflow_dispatch', 'pull_request', 'schedule'):
            with self.subTest(event=event):
                self.assertEqual(self.plan([(1, green, 'success')], recorded={1}, event=event),
                                 {'faults', 'desktop'})
                self.assertIsNone(self.record)


class Queue(unittest.TestCase):
    """Pushes to one branch through the workflow's concurrency group, as
    GitHub runs it: a run in progress is cancelled only with
    cancel-in-progress, and a new push replaces the pending one. Each run
    plans with the real baseline() and plan() when it starts. Under rapid
    merges no run may wait on others for long, and no changed area may go
    untested (GEL-583)."""

    PATHS = ('web/src/main.tsx', 'desktop/ui/src/app.rs', 'backend/api/src/main.rs',
             'web/src/account/uploadQuota.test.tsx')
    LENGTH = 5  # ticks a run takes

    def cancels_in_progress(self):
        expression = workflow_data.load('e2e-extended.yml')['concurrency']['cancel-in-progress']
        return bool(evaluate(str(expression), {'github.event_name': 'push'}.__getitem__))

    def simulate(self, ticks, rng):
        """The runs of pushes at `ticks`: [push, jobs, conclusion, end tick]."""
        paths = [rng.choice(self.PATHS) for _ in ticks]
        sha = [f'{index + 1:040x}' for index in range(len(ticks))]
        cancel = self.cancels_in_progress()
        runs, running, pending = [], None, None

        def start(index, tick):
            done = [{'path': '.github/workflows/e2e-extended.yml', 'event': 'push', 'head_branch': 'v0.18',
                     'status': 'completed', 'conclusion': run[2], 'head_sha': sha[run[0]],
                     'run_started_at': f'{run[3]:06}', 'repository': {'full_name': 'o/r'}} for run in runs]
            since = e2e_jobs.baseline(done, 'o/r', 'v0.18', sha[index], lambda commit: commit < sha[index],
                                      lambda run: True)
            jobs = (set(e2e_jobs.JOBS) if since is None
                    else e2e_jobs.plan(paths[sha.index(since) + 1:index + 1]))
            return [index, jobs, None, tick + self.LENGTH]

        for tick in range(max(ticks) + 50 * self.LENGTH):
            if running and running[3] == tick:
                running[2] = 'failure' if rng.random() < 0.1 else 'success'
                runs.append(running)
                running, pending = (start(pending, tick), None) if pending is not None else (None, None)
            for index in [index for index, at in enumerate(ticks) if at == tick]:
                if running and cancel:
                    runs.append(running[:2] + ['cancelled', tick])
                    running = None
                if running is None:
                    running = start(index, tick)
                else:
                    pending = index
        return paths, runs

    def test_rapid_merges_neither_starve_the_queue_nor_drop_an_area(self):
        rng = random.Random(583)
        for trial in range(100):
            # A merge every 1 to 4 ticks, against runs of 5.
            ticks = []
            for _ in range(30):
                ticks.append((ticks[-1] if ticks else 0) + rng.randint(1, 4))
            paths, runs = self.simulate(ticks, rng)
            with self.subTest(trial=trial):
                finished = [run for run in runs if run[2] != 'cancelled']
                # Forward progress: a run of each push or a later one finishes
                # within the run before it and its own.
                for index, tick in enumerate(ticks):
                    first = min(run[3] for run in finished if run[0] >= index)
                    self.assertLessEqual(first - tick, 2 * self.LENGTH, f'push {index} waited')
                # Every area a push changed ran at that push or a later one.
                for index, path in enumerate(paths):
                    for job in e2e_jobs.plan([path]):
                        self.assertTrue(any(run[0] >= index and job in run[1] for run in finished),
                                        f'{job} of push {index} ({path}) never ran')


class Outcome(unittest.TestCase):
    def test_the_decision_table(self):
        for plan, faults, desktop, expected in (
                ('success', 'success', 'success', 'success'),
                # A skipped job says nothing about itself: the issue stays.
                ('success', 'skipped', 'success', 'other'),
                ('success', 'success', 'skipped', 'other'),
                ('success', 'failure', 'success', 'failure'),
                ('success', 'skipped', 'failure', 'failure'),
                # A job past its timeout-minutes is cancelled: it fails the run.
                ('success', 'success', 'cancelled', 'failure'),
                ('success', 'cancelled', 'skipped', 'failure'),
                ('failure', 'skipped', 'skipped', 'failure'),
                ('success', 'skipped', 'skipped', 'other')):
            with self.subTest(results=(plan, faults, desktop)):
                self.assertEqual(e2e_jobs.result(plan, faults, desktop), expected)

    def test_the_closing_job_takes_every_job_into_account(self):
        jobs = workflow_data.load('e2e-extended.yml')['jobs']
        tests = set(jobs) - {'outcome', 'report'}
        for closing in ('outcome', 'report'):
            with self.subTest(job=closing):
                # Every job of the run, each shard's matrix included (GEL-584).
                self.assertEqual(set(jobs[closing]['needs']), tests)
                result = next(step for step in jobs[closing]['steps'] if step.get('id') == 'result')
                self.assertEqual({value for value in result['env'].values() if value.endswith('.result }}')},
                                 {f'${{{{ needs.{job}.result }}}}' for job in tests})
                self.assertIn('e2e_jobs.py outcome', result['run'])
        # `outcome` only reads, so pull requests and runs by hand show it;
        # the issue is for pushes and the nightly run (test_workflow_rules.py
        # starts each event's jobs).
        self.assertNotIn('permissions', jobs['outcome'])
        self.assertEqual(jobs['report']['permissions'], {'contents': 'read', 'issues': 'write'})
        step = jobs['report']['steps'][-1]
        self.assertEqual(step['env']['RESULT'], '${{ steps.result.outputs.result }}')
        self.assertEqual(step['run'], 'python3 .github/workflows/scripts/e2e_jobs.py report "$RESULT"')


# `gh issue list` answers from ISSUES (JSON) as gh does: only the --state
# asked for (gh's default is open), only titles containing the
# `in:title "<phrase>"` search, only the --json fields. Every other call is
# recorded.
FAKE_GH = r'''#!/usr/bin/env python3
import json, os, re, sys
args = sys.argv[1:]
if args[:2] == ['issue', 'list']:
    flags = dict(zip(args[2::2], args[3::2]))
    state = flags.get('--state', 'open')
    phrase = re.fullmatch(r'in:title "([^"]*)"', flags.get('--search', ''))
    if state not in ('open', 'closed', 'all') or not phrase or '--json' not in flags:
        sys.exit(f'stand-in gh: unexpected issue list {args}')
    fields = flags['--json'].split(',')
    print(json.dumps([{field: issue[field] for field in fields}
                      for issue in json.loads(os.environ['ISSUES'])
                      if state in ('all', issue['state'])
                      and phrase[1].lower() in issue['title'].lower()]))
    sys.exit(0)
with open(os.environ['CALLS'], 'a') as calls:
    calls.write(json.dumps(args) + '\n')
'''


class Report(unittest.TestCase):
    """`report <outcome>` with a stand-in gh: what it does to the branch's
    issue, without writing a real one."""

    def report(self, outcome, *issues, **job):
        tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (tmp / 'gh').write_text(FAKE_GH)
        (tmp / 'gh').chmod(0o755)
        calls = tmp / 'calls'
        calls.touch()
        # (number, title) is an open issue; a third item is its state.
        issues = [{'number': issue[0], 'title': issue[1], 'state': (issue[2:] or ('open',))[0]}
                  for issue in issues]
        env = dict(os.environ, PATH=f'{tmp}:{os.environ["PATH"]}', CALLS=str(calls),
                   ISSUES=json.dumps(issues), GITHUB_REPOSITORY='owner/repo',
                   GITHUB_REF_NAME='v0.14', GITHUB_SHA='abc123', RUN_URL='https://example.test/run/1')
        env.update(job)
        done = subprocess.run([sys.executable, str(SCRIPT), 'report', outcome], env=env,
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        return [json.loads(line) for line in calls.read_text().splitlines()]

    OPEN = (7, 'Extended E2E fails on v0.14')
    RED = "Run https://example.test/run/1 failed at abc123. Its reports are the run's artifacts."

    def test_a_quick_run_cannot_close_a_full_failure(self):
        self.assertEqual(self.report('success', self.OPEN, SUITE='quick'), [])
        self.assertIn('Quick E2E fails on v0.14', self.report('failure', self.OPEN, SUITE='quick')[0])

    def test_the_nightly_issue_names_the_tested_commit_and_branch(self):
        calls = self.report('failure', TEST_BRANCH='v0.20', TEST_SHA='123abc')
        self.assertIn('Extended E2E fails on v0.20', calls[0])
        self.assertIn('123abc', calls[0][calls[0].index('--body') + 1])

    def test_a_red_push_run_opens_the_branchs_issue(self):
        self.assertEqual(self.report('failure'), [
            ['issue', 'create', '--title', 'Extended E2E fails on v0.14', '--body', self.RED,
             '--repo', 'owner/repo']])

    def test_a_red_push_run_comments_on_the_open_issue(self):
        self.assertEqual(self.report('failure', self.OPEN), [
            ['issue', 'comment', '7', '--body', self.RED, '--repo', 'owner/repo']])

    def test_a_green_push_run_closes_the_open_issue_with_a_comment(self):
        self.assertEqual(self.report('success', self.OPEN), [
            ['issue', 'comment', '7', '--body', 'Green again at abc123: https://example.test/run/1',
             '--repo', 'owner/repo'],
            ['issue', 'close', '7', '--repo', 'owner/repo']])

    def test_a_green_push_run_without_an_issue_does_nothing(self):
        self.assertEqual(self.report('success'), [])

    def test_a_run_that_skipped_a_job_leaves_the_issue(self):
        self.assertEqual(self.report('other', self.OPEN), [])

    def test_only_the_branchs_own_title_counts(self):
        # The search also finds v0.14.1's issue: v0.14 gets its own.
        other = (8, 'Extended E2E fails on v0.14.1')
        self.assertEqual(self.report('success', other), [])
        self.assertEqual(self.report('failure', other)[0][:2], ['issue', 'create'])

    def test_a_closed_issue_is_not_the_branchs_issue(self):
        # A red run after a fixed one opens a new issue, rather than comment
        # on the closed one nobody watches; a green run leaves it closed.
        closed = (6, 'Extended E2E fails on v0.14', 'closed')
        self.assertEqual(self.report('failure', closed), [
            ['issue', 'create', '--title', 'Extended E2E fails on v0.14', '--body', self.RED,
             '--repo', 'owner/repo']])
        self.assertEqual(self.report('success', closed), [])
        self.assertEqual(self.report('failure', closed, self.OPEN)[0][:3], ['issue', 'comment', '7'])


class PreviousMinor(unittest.TestCase):
    def test_the_desktop_tests_also_run_against_the_previous_minor(self):
        # The app supports servers of its own and the previous minor (GEL-436).
        job = workflow_data.load('e2e-extended.yml')['jobs']['desktop-live']
        self.assertEqual(job['strategy']['matrix']['server'], ['this tree', 'previous minor'])
        self.assertIs(job['strategy']['fail-fast'], False)

    def test_the_previous_release_follows_the_one_rule(self):
        # previous_release.sh decides it for the upgrade test too; no second rule.
        steps = workflow_data.load('e2e-extended.yml')['jobs']['desktop-live']['steps']
        step = next(s for s in steps if s.get('id') == 'previous')
        self.assertIn('.github/workflows/scripts/previous_release.sh --fetch', step['run'])
        self.assertNotIn('git tag', step['run'])

    def test_the_stack_starts_the_release_that_step_names(self):
        # Without the tag, live-stack.sh starts this tree's servers: both legs
        # would test the same thing, and stay green.
        steps = workflow_data.load('e2e-extended.yml')['jobs']['desktop-live']['steps']
        previous = next(s for s in steps if s.get('id') == 'previous')
        self.assertIn('echo "tag=$tag" >> "$GITHUB_OUTPUT"', previous['run'])
        stack = next(s for s in steps if 'desktop/live-stack.sh' in s.get('run', ''))
        self.assertEqual(stack['env']['PREVIOUS'], '${{ steps.previous.outputs.tag }}')
        self.assertIn('"$PREVIOUS" "$RUNNER_TEMP/previous/web"', stack['run'])


class Libwebrtc(unittest.TestCase):
    def test_desktop_live_looks_for_the_package_desktop_native_builds(self):
        # desktop-native.yml stores the package under this key; desktop-live
        # fetches it, so a key input changed in one place only finds nothing.
        def key(workflow):
            text = (workflow_data.WORKFLOWS / workflow).read_text()
            return re.findall(r'key=libwebrtc-linux-x64-\$\{\{ hashFiles\([^)]*\) \}\}', text)

        native, live = key('desktop-native.yml'), key('e2e-extended.yml')
        self.assertEqual(len(live), 1)
        self.assertIn(live[0], native)


class QuickChecks(unittest.TestCase):
    def test_only_complete_runs_of_the_selected_suite_clear_its_issue(self):
        env = dict(PLAN='success', QUICK='true', BOTH='true', SMOKE='success', BACKEND_BUILD='skipped',
                   DESKTOP_BUILD='skipped', FAULTS='skipped', SERVER_CHECKS='skipped', PWA_SMOKE='skipped',
                   DESKTOP='skipped')
        full = dict(QUICK='false', SMOKE='skipped', BACKEND_BUILD='success', DESKTOP_BUILD='success',
                    SERVER_CHECKS='success', PWA_SMOKE='success')
        for change, expected in [
                ({}, 'success'), (dict(BOTH='false'), 'other'), (dict(SMOKE='failure'), 'failure'),
                (dict(SMOKE='cancelled'), 'failure'), (dict(PLAN='failure'), 'failure'),
                (dict(QUICK='false'), 'other'),
                (full | dict(FAULTS='success', DESKTOP='success'), 'success'),
                (full | dict(FAULTS='failure', DESKTOP='success'), 'failure'),
                (full | dict(FAULTS='success', SERVER_CHECKS='failure', DESKTOP='success'), 'failure'),
                (full | dict(FAULTS='success', PWA_SMOKE='cancelled', DESKTOP='success'), 'failure'),
                (full | dict(FAULTS='success', PWA_SMOKE='skipped', DESKTOP='success'), 'other'),
                # A failed build skips the tests it feeds; the run fails.
                (full | dict(BACKEND_BUILD='failure'), 'failure'),
                (full | dict(DESKTOP_BUILD='failure', FAULTS='success'), 'failure')]:
            with self.subTest(change=change):
                self.assertEqual(e2e_jobs.outcome(env | change), expected)

    def test_nightly_pins_the_highest_version_once(self):
        refs = '\n'.join(f"{sha * 40}\trefs/heads/{name}" for sha, name in
                         [('a', 'v0.10'), ('b', 'v0.9'), ('c', 'v0.11-work')])
        self.assertEqual(e2e_jobs.nightly(refs), ('v0.10', 'a' * 40))

    def test_pushes_and_opt_in_dispatches_take_the_short_path(self):
        workflow = workflow_data.load('e2e-extended.yml')
        self.assertFalse(workflow['on']['workflow_dispatch']['inputs']['quick']['default'])
        self.assertTrue(workflow['on']['schedule'])
        jobs = workflow['jobs']
        self.assertEqual(jobs['plan']['outputs']['quick'],
                         "${{ github.event_name == 'push' || inputs.quick == true }}")
        for job in ['faults', 'server-checks', 'pwa-smoke', 'desktop-live']:
            self.assertIn("needs.plan.outputs.quick != 'true'", jobs[job]['if'])
            self.assertEqual(jobs[job]['steps'][0]['with']['ref'], '${{ needs.plan.outputs.sha }}')
        self.assertIn("needs.plan.outputs.quick == 'true'", jobs['quick']['if'])
        steps = jobs['quick']['steps']
        browser = next(s for s in steps if 'fault-run.mjs' in s.get('run', ''))
        self.assertEqual(browser['env']['GELABBER_E2E_PROFILE'], 'core')
        self.assertIn("needs.plan.outputs.faults == 'true'", browser['if'])
        native = next(s for s in steps if '--client-only' in s.get('run', ''))
        self.assertIn("needs.plan.outputs.desktop == 'true'", native['if'])



class BuildOnce(unittest.TestCase):
    """The full suite compiles its Rust once, in two build jobs, and its test
    jobs run what those upload (GEL-583)."""

    def setUp(self):
        self.jobs = workflow_data.load('e2e-extended.yml')['jobs']

    def runs(self, job):
        return '\n'.join(str(step.get('run', '')) for step in self.jobs[job]['steps'])

    def test_the_test_jobs_compile_nothing(self):
        for job in ('faults', 'server-checks', 'pwa-smoke', 'desktop-live'):
            with self.subTest(job=job):
                for tool in ('cargo ', 'rust-toolchain.sh', 'mediasoup-build-tools.py', 'rust-cache'):
                    self.assertNotIn(tool, self.runs(job) + str(self.jobs[job]['steps']))

    def test_each_build_job_compiles_once_cached_and_without_debug_info(self):
        backend = [line for line in self.runs('build-backend').splitlines() if 'cargo ' in line]
        self.assertEqual(len(backend), 1)
        self.assertIn('-p gelabber-api -p gelabber-media', backend[0])
        self.assertEqual([line for line in self.runs('build-desktop-tests').splitlines() if 'cargo ' in line], [])
        self.assertIn('desktop/live-tests.sh --build', self.runs('build-desktop-tests'))
        for job in ('build-backend', 'build-desktop-tests'):
            with self.subTest(job=job):
                self.assertEqual(self.jobs[job]['env']['CARGO_PROFILE_DEV_DEBUG'], '0')
                self.assertNotIn('CARGO_BUILD_JOBS', self.runs(job))
                cache = [step for step in self.jobs[job]['steps']
                         if step.get('uses', '').startswith('Swatinem/rust-cache@')]
                self.assertEqual(len(cache), 1)
                # rust-cache's keys start v0-rust-: caches.py prunes their old generations.
                self.assertIsNotNone(caches.kind(f"v0-rust-{cache[0]['with']['shared-key']}-Linux-x64-0123abcd"))
                # Pull requests only read caches (caches.py deletes theirs).
                self.assertTrue(workflow_data.skips({'if': cache[0]['with']['save-if']}, 'pull_request'))

    def test_the_test_jobs_run_what_the_build_jobs_upload(self):
        uploaded = {step['with']['name']: job for job in ('build-backend', 'build-desktop-tests')
                    for step in self.jobs[job]['steps'] if step.get('uses', '').startswith('actions/upload-artifact@')}
        for job in ('faults', 'server-checks', 'desktop-live'):
            with self.subTest(job=job):
                needs = set(self.jobs[job]['needs'])
                for step in self.jobs[job]['steps']:
                    if step.get('uses', '').startswith('actions/download-artifact@'):
                        self.assertIn(uploaded[step['with']['name']], needs)
        # live-tests.sh runs the binaries where they land.
        download = next(step for step in self.jobs['desktop-live']['steps']
                        if step.get('with', {}).get('name') == 'desktop-live-tests')
        self.assertEqual(download['with']['path'], '${{ env.GELABBER_LIVE_TEST_BINARIES }}')

    def test_the_previous_minor_installs_only_its_own_web_client(self):
        # live-stack.sh takes Vite, the seed, call.mjs and Chromium from the
        # previous minor's web/, so that leg needs nothing of this tree's.
        steps = self.jobs['desktop-live']['steps']
        installs = [step for step in steps if 'npm ci' in step.get('run', '') or 'playwright' in step.get('run', '')]
        self.assertEqual(len(installs), 1)
        web = installs[0]['env']['WEB']
        lookup = {'runner.temp': '/tmp/runner', 'github.workspace': '/work'}
        for server, expected in (('previous minor', '/tmp/runner/previous/web'), ('this tree', '/work/web')):
            with self.subTest(server=server):
                self.assertEqual(evaluate(web, dict(lookup, **{'matrix.server': server}).__getitem__), expected)
        self.assertIn('npm ci --prefix "$WEB"', installs[0]['run'])
        self.assertIn('playwright-browsers.sh --web "$WEB" chromium', installs[0]['run'])
        backend = [step for step in steps if step.get('with', {}).get('name') == 'backend-binaries']
        self.assertEqual([step['if'] for step in backend], ["matrix.server == 'this tree'"])

    def test_postgres_runs_in_memory_without_fsync(self):
        for job in ('quick', 'faults', 'server-checks', 'desktop-live'):
            with self.subTest(job=job):
                postgres = self.jobs[job]['services']['postgres']
                self.assertIn('--tmpfs /var/lib/postgresql', postgres['options'])
                self.assertEqual(postgres['env']['POSTGRES_INITDB_ARGS'],
                                 '-c fsync=off -c synchronous_commit=off -c full_page_writes=off')

    def test_the_push_plan_is_recorded_for_the_next_push(self):
        plan = self.jobs['plan']
        self.assertEqual(plan['permissions'], {'actions': 'read', 'contents': 'read'})
        record = next(step for step in plan['steps'] if step.get('uses', '').startswith('actions/upload-artifact@'))
        self.assertEqual(record['with']['name'], e2e_jobs.RECORD)
        self.assertEqual(record['with']['path'], f'{e2e_jobs.RECORD}.json')
        self.assertTrue(workflow_data.skips(record, 'schedule'))
        self.assertFalse(workflow_data.skips(record, 'push'))


# A test binary: records how it ran, and reports like libtest.
LIVE_BINARY = '''#!/bin/sh
echo "$(basename "$0") $* (in $(basename "$PWD"))" >> "$CALLS"
echo "${LD_LIBRARY_PATH%%:*}" >> "$CALLS.libraries"
echo "running $COUNT tests"
echo "test result: ok. $COUNT passed; 0 failed; 0 ignored; 0 measured; $FILTERED filtered out"
exit "$STATUS"
'''
# `cargo test --no-run --message-format=json-render-diagnostics` as cargo
# answers it: a test binary per package and target asked for, and with the
# media features the media core's build script, whose library lies in its
# OUT_DIR, beside a system library it also names.
LIVE_CARGO = r'''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
args = sys.argv[1:]
with open(os.environ['CALLS'], 'a') as calls:
    calls.write('cargo ' + ' '.join(args) + '\n')
if '--no-run' not in args:
    sys.exit('stand-in cargo: the live tests run without cargo')
desktop, target = Path(os.environ['DESKTOP']), Path(os.environ['TARGET'])
targets = {'gelabber-client': ['lib', 'live'], 'gelabber-ui': ['lib'], 'gelabber-call': ['lib', 'live']}
for package in (args[i + 1] for i, arg in enumerate(args) if arg == '-p'):
    folder = package.removeprefix('gelabber-')
    for name in targets[package]:
        if (name == 'lib' and '--lib' in args) or (name != 'lib' and name in args):
            if os.environ.get('MISSING') == f'{folder}.{name}':
                continue
            executable = target / f'{name}-{folder}-0123abcd'
            executable.write_text(os.environ['BINARY'])
            executable.chmod(0o755)
            print(json.dumps({'reason': 'compiler-artifact', 'manifest_path': str(desktop / folder / 'Cargo.toml'),
                              'target': {'name': name if name != 'lib' else f'gelabber_{folder}',
                                         'kind': ['test'] if name != 'lib' else ['lib']},
                              'profile': {'test': True}, 'executable': str(executable)}))
if any('media' in arg for arg in args):
    (target / 'out/build').mkdir(parents=True, exist_ok=True)
    (target / 'out/build/libgelabber_media.so').write_text('core')
    (target / 'system').mkdir(exist_ok=True)
    (target / 'system/libasound.so').write_text('system')
    print(json.dumps({'reason': 'build-script-executed', 'out_dir': str(target / 'out'),
                      'linked_libs': ['dylib=gelabber_media', 'dylib=asound'],
                      'linked_paths': [f'native={target / "out/build"}', f'native={target / "system"}']}))
print(json.dumps({'reason': 'build-finished', 'success': True}))
'''


class LiveTests(unittest.TestCase):
    """desktop/live-tests.sh from a scratch desktop/, with a stand-in cargo
    and stand-in test binaries that record how they ran (GEL-583)."""

    def setUp(self):
        tmp = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.desktop, self.target, self.calls = tmp / 'desktop', tmp / 'target', tmp / 'calls'
        for folder in ('client', 'ui', 'call'):
            (self.desktop / folder).mkdir(parents=True)
        self.target.mkdir()
        shutil.copy(workflow_data.ROOT / 'desktop/live-tests.sh', self.desktop)
        (tmp / 'bin').mkdir()
        (tmp / 'bin/cargo').write_text(LIVE_CARGO)
        (tmp / 'bin/cargo').chmod(0o755)
        self.env = dict(os.environ, PATH=f'{tmp / "bin"}:{os.environ["PATH"]}', CALLS=str(self.calls),
                        DESKTOP=str(self.desktop), TARGET=str(self.target), BINARY=LIVE_BINARY,
                        COUNT='5', FILTERED='0', STATUS='0', GELABBER_TEST_SERVER='http://127.0.0.1:5180')

    def run_script(self, *args, **env):
        self.calls.write_text('')
        done = subprocess.run([str(self.desktop / 'live-tests.sh'), *args], env=dict(self.env, **env),
                              capture_output=True, text=True, timeout=60)
        return done, self.calls.read_text().splitlines()

    def test_one_cargo_call_builds_every_binary_then_each_runs_in_its_package(self):
        done, calls = self.run_script()
        self.assertEqual(done.returncode, 0, done.stderr)
        # One call: separate ones built tract and deep_filter once per feature set.
        cargo = [call for call in calls if call.startswith('cargo ')]
        self.assertEqual(len(cargo), 1, cargo)
        for words in ('-p gelabber-client -p gelabber-ui -p gelabber-call', '--lib --test live',
                      '--features gelabber-ui/media,gelabber-call/media', '--no-run', '--locked'):
            self.assertIn(words, cargo[0])
        self.assertEqual(calls[1:], [
            'client.live --ignored --test-threads=1 (in client)',
            'ui.lib platform::session::tests::signed_in_after_a_restart --ignored --exact (in ui)',
            'ui.lib screens::voice::tests::live --ignored --test-threads=1 (in ui)',
            'call.live --ignored --nocapture (in call)'])

    def test_client_only_builds_and_runs_the_client(self):
        done, calls = self.run_script('--client-only')
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(len(calls), 2)
        self.assertIn('-p gelabber-client --test live', calls[0])
        self.assertNotIn('media', calls[0])
        self.assertEqual(calls[1], 'client.live --ignored --test-threads=1 (in client)')

    def test_built_binaries_run_without_cargo(self):
        # e2e-extended.yml: build-desktop-tests builds, both desktop-live legs run.
        built = self.desktop.parent / 'built'
        done, calls = self.run_script('--build', str(built), GELABBER_TEST_SERVER='')
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual([call.split()[0] for call in calls], ['cargo'])
        # The media core beside the binaries ($ORIGIN), not the system's libraries.
        self.assertEqual(sorted(path.name for path in built.iterdir()),
                         ['call.live', 'client.live', 'libgelabber_media.so', 'ui.lib'])
        libraries = Path(f'{self.calls}.libraries')
        libraries.unlink(missing_ok=True)
        done, calls = self.run_script(GELABBER_LIVE_TEST_BINARIES=str(built), LD_LIBRARY_PATH='/opt/other')
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(len(calls), 4)
        self.assertFalse(any(call.startswith('cargo') for call in calls), calls)
        # The core's build script sets no rpath for these binaries; cargo test
        # put its directory on the loader's path (desktop-live, 2026-12-12).
        self.assertEqual(set(libraries.read_text().split()), {str(built)})

    def test_a_binary_cargo_did_not_build_fails_the_build(self):
        done, _ = self.run_script('--build', str(self.desktop.parent / 'built'), MISSING='ui.lib')
        self.assertEqual(done.returncode, 1)
        self.assertIn('cargo built no ui.lib', done.stderr)

    def test_an_empty_failed_or_partial_binary_fails(self):
        for flags, env, expected in [
                (['--client-only'], {}, 0), (['--client-only'], {'COUNT': '0'}, 1),
                (['--client-only'], {'STATUS': '1'}, 1), (['--client-only'], {'FILTERED': '1'}, 1),
                ([], {'COUNT': '0'}, 1), ([], {'STATUS': '1'}, 1)]:
            with self.subTest(flags=flags, env=env):
                done, calls = self.run_script(*flags, **env)
                self.assertEqual(done.returncode, expected, done.stderr)
                # A failure does not stop the binaries after it.
                self.assertEqual(len(calls), 2 if flags else 5)


if __name__ == '__main__':
    unittest.main()
