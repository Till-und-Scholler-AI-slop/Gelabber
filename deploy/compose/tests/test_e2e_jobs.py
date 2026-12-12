"""Which jobs of e2e-extended.yml a push starts, and the outcome its issue
reports (.github/workflows/scripts/e2e_jobs.py, GEL-376)."""
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

import workflow_data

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


class PushPlan(unittest.TestCase):
    """`plan <event> <before>` in a shallow clone of the pushed branch, as the
    runner's checkout has it, against an origin that holds `before`."""

    def setUp(self):
        tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.env = dict(os.environ, GIT_AUTHOR_NAME='t', GIT_AUTHOR_EMAIL='t@example.test',
                        GIT_COMMITTER_NAME='t', GIT_COMMITTER_EMAIL='t@example.test',
                        GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM='1')
        work, origin, self.clone = tmp / 'work', tmp / 'origin.git', tmp / 'clone'
        self.git('init', '--quiet', '--initial-branch=v0.14', str(work))
        self.commits = []
        for path in ('web/src/main.tsx', 'desktop/client/src/lib.rs'):
            (work / path).parent.mkdir(parents=True, exist_ok=True)
            (work / path).write_text(path)
            self.git('-C', str(work), 'add', path)
            self.git('-C', str(work), 'commit', '--quiet', '-m', path)
            self.commits.append(self.git('-C', str(work), 'rev-parse', 'HEAD').strip())
        self.git('clone', '--quiet', '--bare', str(work), str(origin))
        self.git('clone', '--quiet', '--depth=1', f'file://{origin}', str(self.clone))

    def git(self, *args):
        return subprocess.run(['git', *args], env=self.env, check=True,
                              capture_output=True, text=True).stdout

    def plan(self, event, before):
        out = subprocess.run([sys.executable, str(SCRIPT), 'plan', event, before], cwd=self.clone,
                             env=self.env, capture_output=True, text=True, check=True).stdout
        return out.split()

    def test_a_push_starts_the_jobs_its_commits_concern(self):
        self.assertEqual(self.plan('push', self.commits[0]), ['faults=false', 'desktop=true'])

    def test_without_a_known_starting_point_both_run(self):
        for event, before in (('push', '0' * 40), ('push', 'f' * 40), ('push', ''), ('push', 'HEAD'),
                              ('workflow_dispatch', self.commits[0]),
                              ('pull_request', self.commits[0])):
            with self.subTest(event=event, before=before):
                self.assertEqual(self.plan(event, before), ['faults=true', 'desktop=true'])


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

    def test_the_issue_job_reads_the_outcome(self):
        jobs = workflow_data.load('e2e-extended.yml')['jobs']
        self.assertEqual(set(jobs['outcome']['needs']), {'plan', 'quick', 'faults', 'desktop-live'})
        # It only reads, so every planned run shows it; only the issue is
        # for pushes. A pull request that plans nothing (Dependabot's) starts
        # no runner for it (GEL-578).
        self.assertEqual(jobs['outcome']['if'], "${{ !cancelled() && needs.plan.result != 'skipped' }}")
        self.assertEqual(jobs['report']['needs'], 'outcome')
        step = next(step for step in jobs['report']['steps'] if 'run' in step)
        self.assertEqual(step['env']['RESULT'], '${{ needs.outcome.outputs.result }}')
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
        env = dict(PLAN='success', QUICK='true', BOTH='true', SMOKE='success',
                   FAULTS='skipped', DESKTOP='skipped')
        for change, expected in [
                ({}, 'success'), (dict(BOTH='false'), 'other'), (dict(SMOKE='failure'), 'failure'),
                (dict(SMOKE='cancelled'), 'failure'), (dict(PLAN='failure'), 'failure'),
                (dict(QUICK='false'), 'other'),
                (dict(QUICK='false', FAULTS='success', DESKTOP='success', SMOKE='skipped'), 'success'),
                (dict(QUICK='false', FAULTS='failure', DESKTOP='success'), 'failure')]:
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
        for job in ['faults', 'desktop-live']:
            self.assertIn("needs.plan.outputs.quick != 'true'", jobs[job]['if'])
            self.assertEqual(jobs[job]['steps'][0]['with']['ref'], '${{ needs.plan.outputs.sha }}')
        self.assertIn("needs.plan.outputs.quick == 'true'", jobs['quick']['if'])
        steps = jobs['quick']['steps']
        browser = next(s for s in steps if 'fault-run.mjs' in s.get('run', ''))
        self.assertEqual(browser['env']['GELABBER_E2E_PROFILE'], 'core')
        self.assertIn("needs.plan.outputs.faults == 'true'", browser['if'])
        native = next(s for s in steps if '--client-only' in s.get('run', ''))
        self.assertIn("needs.plan.outputs.desktop == 'true'", native['if'])

    def test_client_only_still_fails_on_an_empty_or_failed_binary(self):
        tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        cargo = tmp / 'cargo'
        cargo.write_text("""#!/bin/sh
echo "$*" >> "$CALLS"
echo "running $COUNT tests"
echo "test result: ok. $COUNT passed, 0 filtered out"
exit "$STATUS"
""")
        cargo.chmod(0o755)
        calls = tmp / 'calls'
        script = workflow_data.ROOT / 'desktop/live-tests.sh'
        for flags, count, status, expected in [
                (['--client-only'], 5, 0, 0), (['--client-only'], 0, 0, 1),
                (['--client-only'], 5, 1, 1), ([], 5, 0, 0)]:
            with self.subTest(flags=flags, count=count, status=status):
                calls.write_text('')
                env = dict(os.environ, PATH=f'{tmp}:{os.environ["PATH"]}', CALLS=str(calls),
                           COUNT=str(count), STATUS=str(status), GELABBER_TEST_SERVER='http://localhost')
                run = subprocess.run([script, *flags], env=env, capture_output=True, text=True)
                self.assertEqual(run.returncode, expected, run.stderr)
                packages = [line.split(' -p ')[1].split()[0] for line in calls.read_text().splitlines()]
                self.assertEqual(packages, ['gelabber-client'] if flags else
                                 ['gelabber-client', 'gelabber-ui', 'gelabber-ui', 'gelabber-call'])


if __name__ == '__main__':
    unittest.main()
