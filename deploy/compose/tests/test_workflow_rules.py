"""Rules every workflow follows (GEL-517, formerly prose in the CI rules
file): top-level `permissions`, a `timeout-minutes`
on every job that runs steps, and runners named by version, never `-latest`,
so that an image change is a reviewed change. Rust comes from
rust-toolchain.toml through the runner's rustup (GEL-545), as its only
toolchain. Dependabot's pull requests, which are never merged, start no
build or test (GEL-578). The images GitHub pulls for a job, its `container:` and
its `services:`, come from ghcr.io only (GEL-752, GEL-757)."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from test_changes import areas_outputs, areas_step
from test_e2e_jobs import e2e_jobs
import workflow_data
from workflow_expressions import condition, evaluate
import yaml

# An action that installs Rust: dtolnay/rust-toolchain, actions-rs/toolchain,
# actions-rust-lang/setup-rust-toolchain and the like.
RUST_ACTION = re.compile(r'rust-toolchain|setup-rust|actions-rs/')


def jobs():
    """(workflow, job id, job) for every job that runs steps itself."""
    return [(name, job_id, job) for name in workflow_data.names()
            for job_id, job in workflow_data.load(name).get('jobs', {}).items()
            if 'uses' not in job]


def limited_images(job):
    """The images of a job's `container:` and `services:` from a registry
    that limits the runners: every one but ghcr.io."""
    container = job.get('container')
    images = [container['image'] if isinstance(container, dict) else container] if container else []
    images += [service['image'] for service in job.get('services', {}).values()]
    return [image for image in images if not image.startswith('ghcr.io/')]


class WorkflowRulesTest(unittest.TestCase):
    def test_every_workflow_sets_top_level_permissions(self):
        missing = [name for name in workflow_data.names() if 'permissions' not in workflow_data.load(name)]
        self.assertEqual(missing, [], 'Set top-level `permissions` (by default `contents: read`); '
                                      'jobs add only what they need.')

    def test_every_job_sets_a_timeout(self):
        missing = [f'{name}: {job_id}' for name, job_id, job in jobs() if 'timeout-minutes' not in job]
        self.assertEqual(missing, [], 'Set `timeout-minutes` on every job.')

    def test_runners_are_named_by_version(self):
        latest = [f'{name}: {job_id}: {job["runs-on"]}' for name, job_id, job in jobs()
                  if re.search(r'-latest\b', str(job.get('runs-on', '')))]
        self.assertEqual(latest, [], 'Name runners by version (ubuntu-26.04), never -latest.')

    def test_containers_and_services_come_from_ghcr(self):
        # The runner pulls them before the first step, from the one registry
        # named: when that refuses, the job fails before any test (GEL-752)
        # or package (GEL-757).
        found = [f'{name}: {job_id}: {image}' for name, job_id, job in jobs() for image in limited_images(job)]
        self.assertEqual(found, [], 'Docker Hub and public.ecr.aws limit the runners. Start the image in a step that '
                                    'pulls with .github/workflows/scripts/pull-official-images.sh: a service as '
                                    'start-databases.sh does, the container of a job with start-build-container.sh.')

    def test_the_rule_reads_every_place_of_an_image(self):
        # No workflow has a `container:` of its own any more.
        ghcr, ecr = 'ghcr.io/${{ github.repository }}/ci:1', 'public.ecr.aws/docker/library/ubuntu:26.04'
        for job, expected in (({}, []),
                              ({'container': ecr}, [ecr]),
                              ({'container': 'ubuntu:26.04'}, ['ubuntu:26.04']),
                              ({'container': {'image': ecr, 'options': '--privileged'}}, [ecr]),
                              # Where it comes from cannot be read here.
                              ({'container': '${{ matrix.image }}'}, ['${{ matrix.image }}']),
                              ({'container': ghcr}, []),
                              ({'container': {'image': ghcr}}, []),
                              ({'services': {'redis': {'image': ecr}, 'minio': {'image': ghcr}}}, [ecr]),
                              ({'container': 'ubuntu:26.04', 'services': {'redis': {'image': ecr}}},
                               ['ubuntu:26.04', ecr])):
            with self.subTest(job=job):
                self.assertEqual(limited_images(job), expected)

    def test_rust_comes_from_rust_toolchain_toml(self):
        # An action's pin goes stale when its upstream branch is rebuilt, and
        # a version in a workflow drifts from the file.
        channel = re.search(r'^channel = "(.+)"$', (workflow_data.ROOT / 'rust-toolchain.toml').read_text(),
                            re.M).group(1)
        found = [f'{name}: {job_id}: {step.get("name", step.get("uses"))}'
                 for name, job_id, job in jobs() for step in job.get('steps', [])
                 if RUST_ACTION.search(step.get('uses', '')) or channel in str(step)]
        self.assertEqual(found, [], 'Install Rust with `.github/workflows/scripts/rust-toolchain.sh '
                                    '[component...]`; it takes the version from rust-toolchain.toml.')


# Notes the workflow it reads from stdin, if it is given the shellcheck that
# reads the scripts; fails on the one FAULTY names.
FAKE_ACTIONLINT = r'''#!/usr/bin/env python3
import json, os, sys
if sys.argv[-1] == '-' and '-shellcheck' in sys.argv:
    name = sys.argv[sys.argv.index('-stdin-filename') + 1]
    with open(os.environ['LOG'], 'a') as log:
        log.write(json.dumps([os.path.basename(name), sys.stdin.read()]) + '\n')
    sys.exit(os.path.basename(name) == os.environ['FAULTY'])
'''


def run_scripts(name, workflow):
    """(workflow file, shell, script) of every `run:` step; the shell is None
    where GitHub picks it."""
    def shell(owner):
        return owner.get('defaults', {}).get('run', {}).get('shell')
    return [(name, step.get('shell') or shell(job) or shell(workflow), step['run'])
            for job in workflow['jobs'].values() for step in job.get('steps', []) if 'run' in step]


class ActionlintShells(unittest.TestCase):
    """actionlint hands shellcheck the scripts of the shells it knows and
    leaves out the others without a word, such as those that `docker exec`
    runs in a container (GEL-757). ci.yml shows it these workflows again with
    bash in that place."""

    def lint(self, faulty=''):
        step = next(step for step in workflow_data.load('ci.yml')['jobs']['deploy']['steps']
                    if step.get('name') == 'Check workflows with actionlint')
        with tempfile.TemporaryDirectory() as tmp:
            tools, log = Path(tmp) / 'tools', Path(tmp) / 'log'
            tools.mkdir()
            for name, text in (('actionlint', FAKE_ACTIONLINT), ('shellcheck', '#!/bin/sh\n')):
                (tools / name).write_text(text)
                (tools / name).chmod(0o755)
            log.touch()
            result = subprocess.run(['bash', '-e', '-c', step['run']], cwd=workflow_data.ROOT, capture_output=True,
                                    text=True, env={**os.environ, 'RUNNER_TEMP': tmp, 'LOG': str(log),
                                                    'FAULTY': faulty})
            return result, [json.loads(line) for line in log.read_text().splitlines()]

    def test_the_scripts_of_every_custom_shell_are_checked_as_bash(self):
        custom = {(name, script) for name in workflow_data.names()
                  for _, shell, script in run_scripts(name, workflow_data.load(name)) if '{0}' in (shell or '')}
        self.assertTrue(custom)
        result, linted = self.lint()
        self.assertEqual(result.returncode, 0, result.stderr)
        checked = {(name, script) for name, text in linted
                   for _, shell, script in run_scripts(name, yaml.safe_load(text)) if shell == 'bash'}
        self.assertEqual(custom - checked, set())

    def test_a_fault_in_any_of_them_fails_the_step(self):
        linted = self.lint()[1]
        self.assertTrue(linted)
        for name, _ in linted:
            with self.subTest(workflow=name):
                self.assertNotEqual(self.lint(faulty=name)[0].returncode, 0)


# rustup as the runner has it: its own stable beside what is installed.
FAKE_RUSTUP = r'''#!/usr/bin/env python3
import os, sys
state = os.environ['STATE']
installed = open(state).read().split()
args = sys.argv[1:]
with open(os.environ['LOG'], 'a') as log:
    log.write(' '.join(args) + '\n')
pinned = os.environ['PINNED']
end = os.environ.get('END', '\n')
if args[:2] == ['toolchain', 'install'] and pinned not in installed:
    installed.append(pinned)
elif args[:2] == ['show', 'active-toolchain']:
    print(f"{pinned} (overridden by '{os.getcwd()}/rust-toolchain.toml')", end=end)
elif args[:2] == ['toolchain', 'list']:
    for name in installed:
        mark = ' (active, default)' if name == installed[0] else ''
        sys.stdout.write(name + mark + end)
elif args[:2] == ['toolchain', 'uninstall']:
    installed.remove(args[2])
open(state, 'w').write('\n'.join(installed))
'''


class RustToolchain(unittest.TestCase):
    """rust-toolchain.sh leaves the pinned toolchain as the only one:
    Swatinem/rust-cache hashes every installed toolchain into its key, so
    the runner image's stable (1.100.1 beside the pinned 1.100.0) changed
    every Rust cache's key with each image update (GEL-578)."""

    def run_script(self, installed, end='\n'):
        channel = re.search(r'^channel = "(.+)"$', (workflow_data.ROOT / 'rust-toolchain.toml').read_text(), re.M)[1]
        pinned = f'{channel}-x86_64-unknown-linux-gnu'
        with tempfile.TemporaryDirectory() as tmp:
            for name, text in (('rustup', FAKE_RUSTUP), ('rustc', '#!/bin/sh\necho "rustc stand-in"\n')):
                (Path(tmp) / name).write_text(text)
                (Path(tmp) / name).chmod(0o755)
            state, log = Path(tmp) / 'state', Path(tmp) / 'log'
            state.write_text('\n'.join(installed))
            env = {**os.environ, 'PATH': f'{tmp}{os.pathsep}{os.environ["PATH"]}', 'STATE': str(state),
                   'LOG': str(log), 'PINNED': pinned, 'END': end}
            env.pop('GITHUB_ENV', None)
            subprocess.run(['sh', str(workflow_data.ROOT / '.github/workflows/scripts/rust-toolchain.sh'), 'rustfmt'],
                           env=env, check=True, capture_output=True)
            return pinned, state.read_text().split(), log.read_text().splitlines()

    def test_only_the_pinned_toolchain_stays(self):
        for end in ('\n', '\r\n'):
            with self.subTest(end=repr(end)):
                pinned, left, calls = self.run_script(['stable-x86_64-unknown-linux-gnu',
                                                       '1.100.1-x86_64-unknown-linux-gnu'], end)
                self.assertEqual(left, [pinned])
                self.assertIn(f'default {pinned}', calls)
                self.assertLess(calls.index(f'default {pinned}'),
                                calls.index('toolchain uninstall stable-x86_64-unknown-linux-gnu'))

    def test_a_runner_with_only_the_pinned_one_keeps_it(self):
        pinned, left, calls = self.run_script([])
        self.assertEqual(left, [pinned])
        self.assertFalse([call for call in calls if 'uninstall' in call])


def started(name, context, outputs=None):
    """The jobs of a run of the workflow `name` that start: each job's `if:`
    evaluated in the order of `needs`, with GitHub's implicit success() and
    the given `outputs` of the jobs that ran. A context path that is not in
    `context` fails the test rather than guessing."""
    jobs = workflow_data.load(name)['jobs']
    results = {}

    def needs(job):
        value = job.get('needs', [])
        return [value] if isinstance(value, str) else value

    def lookup(path):
        found = re.fullmatch(r'needs\.([\w-]+)\.(?:result|outputs\.([\w-]+))', path)
        if found:
            job, output = found.groups()
            if output is None:
                return results[job]
            return (outputs or {}).get(job, {}).get(output, '') if results[job] == 'success' else ''
        return context[path]

    while len(results) < len(jobs):
        job_id = next(job_id for job_id, job in jobs.items()
                      if job_id not in results and all(need in results for need in needs(job)))
        ok = all(results[need] == 'success' for need in needs(jobs[job_id]))
        runs = condition(jobs[job_id].get('if'), lookup, ok, {'fromJSON': json.loads})
        results[job_id] = 'success' if runs else 'skipped'
    return {job_id for job_id, result in results.items() if result == 'success'}


def pull_request(author, head, base, repository='Till-und-Scholler-AI-slop/Gelabber'):
    return {'github.event_name': 'pull_request', 'github.ref': 'refs/pull/1/merge',
            'github.event.pull_request.user.login': author,
            'github.head_ref': head, 'github.base_ref': base, 'github.repository': repository,
            'github.event.pull_request.head.repo.full_name': repository}


def ci_outputs(context, diff):
    """The changes job's outputs: ci.yml's Areas step for this pull request."""
    expression = areas_step()['env']['NEVER_MERGED']
    never_merged = 'true' if evaluate(expression, lambda path: context[path]) else 'false'
    out, _ = areas_outputs({'NEVER_MERGED': never_merged}, diff)
    return {'changes': out}


class NeverMerged(unittest.TestCase):
    """Dependabot's weekly pull requests to main are never merged
    (.github/dependabot.yml): three took 155 runner minutes, 45 of them on
    Windows. They start no build, test, E2E or mutation job (GEL-578)."""

    DEPENDABOT = pull_request('dependabot[bot]', 'dependabot/npm_and_yarn/npm-0123', 'main')
    # Everything a weekly npm and cargo update touches, Stryker's set-up too.
    DIFF = ['web/package.json', 'web/package-lock.json', 'web/scripts/mutation/package-lock.json',
            'backend/Cargo.lock', 'desktop/Cargo.lock']
    # Read the branch rules and pass ci-ok: no build or test.
    BOOKKEEPING = {'changes', 'pr-rules', 'ci-ok'}

    def test_ci_runs_only_its_bookkeeping(self):
        ran = started('ci.yml', self.DEPENDABOT, ci_outputs(self.DEPENDABOT, self.DIFF))
        self.assertEqual(ran, self.BOOKKEEPING)

    def test_extended_e2e_and_mutation_start_no_job(self):
        for name in ('e2e-extended.yml', 'mutation-web.yml'):
            with self.subTest(workflow=name):
                self.assertEqual(started(name, self.DEPENDABOT), set())

    def test_other_pull_requests_still_run_their_jobs(self):
        work = pull_request('rafiistcool', 'chore/gel-578-x', 'v0.18')
        ran = started('ci.yml', work, ci_outputs(work, self.DIFF))
        self.assertLessEqual({'lint', 'rust-build', 'rust-test', 'web-lint-build', 'web-test', 'web-checks', 'desktop', 'deploy',
                             'images', 'ci-ok'}, ran)
        self.assertEqual(started('mutation-web.yml', work), {'mutate'})
        # Dependabot's base is main; another base is someone's pull request.
        moved = pull_request('dependabot[bot]', 'dependabot/cargo/x', 'v0.18')
        self.assertLessEqual({'lint', 'rust-build', 'rust-test', 'web-lint-build', 'web-test', 'web-checks'},
                             started('ci.yml', moved, ci_outputs(moved, self.DIFF)))
        release = pull_request('rafiistcool', 'release/v0.18.0', 'main')
        plan = {'plan': {'faults': 'true', 'desktop': 'true'}}
        self.assertEqual(started('e2e-extended.yml', release, plan),
                         {'plan', 'build-backend', 'build-desktop-tests', 'faults', 'server-checks', 'pwa-smoke',
                          'desktop-live', 'outcome'})


class ExtendedE2EPaths(unittest.TestCase):
    """The outcome gate and e2e_jobs.py's NOT_READ (GEL-578) keep the quick
    push path, desktop-only included, and the full nightly and release
    path of #1567."""

    def run_for(self, event, paths, quick):
        jobs = e2e_jobs.plan(paths) if paths is not None else set(e2e_jobs.JOBS)
        context = {'github.event_name': event, 'github.head_ref': ''}
        plan = {'plan': {'quick': quick, 'faults': str('faults' in jobs).lower(),
                         'desktop': str('desktop' in jobs).lower()}}
        return started('e2e-extended.yml', context, plan)

    def test_a_push_runs_the_quick_checks(self):
        for paths in (['desktop/ui/src/app.rs'], ['web/src/account/uploadQuota.test.tsx'], ['backend/api/src/main.rs']):
            with self.subTest(paths=paths):
                self.assertEqual(self.run_for('push', paths, 'true'), {'plan', 'quick', 'report'})

    def test_a_push_that_concerns_neither_job_runs_none(self):
        self.assertEqual(self.run_for('push', ['AGENTS.md'], 'true'), {'plan', 'report'})

    def test_the_nightly_run_runs_the_full_matrix(self):
        # The build jobs belong to it alone; a push builds in its quick job (GEL-583).
        self.assertEqual(self.run_for('schedule', None, 'false'),
                         {'plan', 'build-backend', 'build-desktop-tests', 'faults', 'server-checks', 'pwa-smoke',
                          'desktop-live', 'report'})

    def test_runs_by_hand_show_the_outcome_and_touch_no_issue(self):
        # One closing job per run; only `report` may write issues (GEL-584).
        for quick, expected in (('false', {'plan', 'build-backend', 'build-desktop-tests', 'faults',
                                           'server-checks', 'pwa-smoke', 'desktop-live', 'outcome'}),
                                ('true', {'plan', 'quick', 'outcome'})):
            with self.subTest(quick=quick):
                self.assertEqual(self.run_for('workflow_dispatch', None, quick), expected)


class CacheCleanup(unittest.TestCase):
    def test_it_follows_only_the_ci_runs_of_pushes(self):
        """Pushes save caches. Every pull request's CI run started a
        skipped cleanup run: 18 of 30 (GEL-578)."""
        cleanup = workflow_data.load('cache-cleanup.yml')
        ci = workflow_data.load('ci.yml')
        self.assertEqual(cleanup['on']['workflow_run']['workflows'], [ci['name']])
        self.assertEqual(cleanup['on']['workflow_run']['branches'], ci['on']['push']['branches'])
        self.assertNotIn('branches', ci['on']['pull_request'] or {})


if __name__ == '__main__':
    unittest.main()
