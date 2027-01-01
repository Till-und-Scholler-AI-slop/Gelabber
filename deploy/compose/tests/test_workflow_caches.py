"""Caches that hand a build output from one job to another (GEL-394).

The libwebrtc jobs of desktop-native.yml look the package up, fetch or build
it on a miss, and save it under its key; the core jobs restore that key. So
the save must run for every event the core jobs run for, pull requests
included, or a pull request that changes the key can never pass. The entry
can be gone before a core job reads it (cache-cleanup.yml deletes those of
pull requests), so the core jobs then fetch the stored package (GEL-649).
"""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
import unittest

import yaml

import workflow_data
from workflow_expressions import condition, evaluate

ROOT = Path(__file__).resolve().parents[3]
# Inside a called workflow, github.event_name is the caller's event.
EVENTS = ('pull_request', 'push', 'release', 'workflow_dispatch')


def excludes(condition, event):
    """Whether an `if:` names `event` as one it does not run for. Only
    github.event_name is read; any other github context fails the test,
    rather than passing a condition that may well skip pull requests."""
    text = str(condition or '')
    unknown = sorted(set(re.findall(r'\bgithub\.[\w.-]+', text)) - {'github.event_name'})
    if unknown:
        raise AssertionError(f'{text!r} reads {unknown}; this test cannot tell which events '
                             'that skips: teach excludes() or write it with github.event_name')
    return (re.search(rf"github\.event_name\s*!=\s*'{event}'", text) is not None
            or re.search(r"github\.event_name\s*==\s*'(?!" + event + r"')[\w-]+'", text) is not None)


class HandOver(unittest.TestCase):
    def handed_over(self):
        """(job id, index of the step) for each restore of a cache another job saves."""
        jobs = workflow_data.load('desktop-native.yml')['jobs']
        found = [(job_id, index) for job_id, job in jobs.items() for index, step in enumerate(job.get('steps', []))
                 if step.get('uses', '').startswith('actions/cache/restore@')
                 and step['with']['key'].startswith('${{ needs.')]
        self.assertEqual([job_id for job_id, _ in found], ['core-linux', 'app-tests-linux', 'core-windows'])
        return jobs, found

    def test_every_required_cache_is_saved_for_the_events_that_need_it(self):
        jobs, required = self.handed_over()
        for job_id, index in required:
            step = jobs[job_id]['steps'][index]
            with self.subTest(job=job_id):
                producer, output = re.fullmatch(r'\$\{\{ needs\.([\w-]+)\.outputs\.([\w-]+) \}\}',
                                                step['with']['key']).groups()
                self.assertIn(producer, jobs[job_id]['needs'] if isinstance(jobs[job_id]['needs'], list)
                              else [jobs[job_id]['needs']])
                key = jobs[producer]['outputs'][output]
                saves = [save for save in jobs[producer]['steps']
                         if re.match(r'actions/cache(?:/save)?@', save.get('uses', ''))
                         and (save.get('with') or {}).get('key') == key]
                self.assertEqual(len(saves), 1, f'{producer} saves {key} once')
                for event in (event for event in EVENTS if not excludes(jobs[job_id].get('if'), event)):
                    with self.subTest(job=job_id, event=event):
                        self.assertFalse(excludes(saves[0].get('if'), event),
                                         f'{job_id} restores {key} for {event}, but {producer} '
                                         'does not save it then')

    def test_a_cache_deleted_since_is_replaced_by_the_stored_package(self):
        jobs, required = self.handed_over()
        for job_id, index in required:
            restore, fetch = jobs[job_id]['steps'][index:index + 2]
            with self.subTest(job=job_id):
                self.assertIsNot(restore['with'].get('fail-on-cache-miss', False), True)
                self.assertIn('scripts/libwebrtc-fetch.', fetch['run'])
                self.assertIn(restore['with']['path'], fetch['run'])
                self.assertEqual(fetch['env']['KEY'], restore['with']['key'])
                # Nothing builds it here: a package that is nowhere fails the job.
                self.assertNotRegex(fetch['run'], '(?i)-or-?build')
                for outcome, hit, fetches in (('success', '', True), ('success', 'true', False), ('skipped', '', False)):
                    state = {f'steps.{restore["id"]}.outcome': outcome,
                             f'steps.{restore["id"]}.outputs.cache-hit': hit}
                    with self.subTest(outcome=outcome, hit=hit):
                        self.assertIs(bool(condition(fetch['if'], state.__getitem__)), fetches)


def hashed_environment(job, index, env_vars):
    """What sets, before the job's step `index`, the variables
    Swatinem/rust-cache hashes into its key: those starting with CARGO, CC,
    CFLAGS, CXX, CMAKE or RUST, and those its `env-vars` input names
    (src/config.ts at the pinned commit). It also hashes `rustc -vV` of each
    installed toolchain, which rust-toolchain.sh's components do not change."""
    hashed = re.compile(r'\b(?:CARGO|CC|CFLAGS|CXX|CMAKE|RUST|' + '|'.join(env_vars.split()) + r')\w*\s*[=:]')
    found = {f'job env {name}={value}' for name, value in (job.get('env') or {}).items() if hashed.match(name + '=')}
    for step in job['steps'][:index]:
        lines = [line.strip() for line in str(step.get('run', '')).splitlines()]
        for line in lines:
            if 'rust-toolchain.sh' in line:
                found.add(line.split()[0])
            elif 'GITHUB_ENV' in line and (hashed.search(line) or re.search(r'\.env\b', line)):
                found.add(line)
                for variable in set(re.findall(r'\$(\w+)', line)) - {'env'}:
                    found.update(other for other in lines if re.match(rf'\${variable}\s*=', other))
    return found


class BuildProfiles(unittest.TestCase):
    """rust-cache's key leaves out the root manifest of a workspace, where
    Cargo reads the profiles. After a change to them the old cache would match
    in full, none of its dependencies would fit, and no push would save a new
    one (GEL-906). So the steps that cache backend/ name its profiles in a
    variable that rust-cache hashes."""

    def test_the_backend_caches_name_their_build_profiles(self):
        profiles = tomllib.loads((ROOT / 'backend/Cargo.toml').read_text())['profile']
        expected = hashlib.sha256(json.dumps(profiles, sort_keys=True).encode()).hexdigest()[:12]
        steps = [(f'{name}: {job_id}', step) for name in workflow_data.names()
                 for job_id, job in workflow_data.load(name)['jobs'].items() for step in job.get('steps', [])
                 if step.get('uses', '').startswith('Swatinem/rust-cache@')
                 and re.search(r'^\s*backend\b', step['with'].get('workspaces', ''), re.M)]
        self.assertTrue(steps, 'no job caches backend/')
        for where, step in steps:
            with self.subTest(job=where):
                self.assertEqual((step.get('env') or {}).get('RUST_CACHE_PROFILES'), expected,
                                 f"the profiles in backend/Cargo.toml changed: set RUST_CACHE_PROFILES to '{expected}'")


class SharedRustCache(unittest.TestCase):
    """Jobs that name one Rust cache by `shared-key` (GEL-558): one writes it,
    the others only read it. A reader finds it only if its key comes out the
    same, so a change to one job's cache inputs or build environment has to
    go to the others too."""

    def test_one_job_writes_the_cache_the_others_restore(self):
        jobs = yaml.safe_load((ROOT / '.github/workflows/desktop-native.yml').read_text())['jobs']
        shared = {}
        for job_id, job in jobs.items():
            for index, step in enumerate(job.get('steps', [])):
                if step.get('uses', '').startswith('Swatinem/rust-cache@') and 'shared-key' in step.get('with', {}):
                    shared.setdefault(step['with']['shared-key'], []).append((job_id, job, index))
        groups = [group for group in shared.values() if len(group) > 1]
        self.assertTrue(groups, 'no two jobs share a Rust cache')
        for group in groups:
            inputs = [{name: value for name, value in job['steps'][index]['with'].items() if name != 'save-if'}
                      for _, job, index in group]
            writers = [job_id for job_id, job, index in group
                       if job['steps'][index]['with'].get('save-if') is not False]
            self.assertEqual(len(writers), 1, f'{[job_id for job_id, *_ in group]}: one job saves, not {writers}')
            environments = [hashed_environment(job, index, inputs[0].get('env-vars', ''))
                            for _, job, index in group]
            for (job_id, *_), job_inputs, environment in zip(group, inputs, environments):
                with self.subTest(job=job_id):
                    self.assertEqual(job_inputs, inputs[0])
                    self.assertEqual(environment, environments[0])

    def test_the_writer_builds_what_a_reader_tests(self):
        """rust-cache keeps the dependencies its writer compiled. A reader's
        test build has dev-dependencies and a feature set of its own, so the
        writer makes the same build on the pushes that save; otherwise the
        next lock file leaves the reader compiling them in every run."""
        jobs = yaml.safe_load((ROOT / '.github/workflows/desktop-native.yml').read_text())['jobs']

        def builds(job_id, command, only_saving):
            found = set()
            for step in jobs[job_id]['steps']:
                saving = "github.event_name == 'push'" in str(step.get('if', ''))
                for line in str(step.get('run', '')).splitlines():
                    if command in line and (saving or not only_saving):
                        words = line.split()
                        found.add(frozenset(
                            [word for word in words if word in ('--release', '--lib')]
                            + [f'{flag} {value}' for flag, value in zip(words, words[1:])
                               if flag in ('-p', '--manifest-path', '--features')]))
            return found

        tested = builds('app-tests-windows', 'cargo nextest run', only_saving=False)
        self.assertTrue(tested, 'app-tests-windows runs no tests')
        built = builds('core-windows', 'cargo test', only_saving=True)
        self.assertLessEqual(tested, built, 'core-windows saves the cache without the build app-tests-windows tests')
        # Clippy's checks of the dependencies are artifacts of their own (GEL-791).
        linted = builds('app-tests-windows', 'cargo clippy', only_saving=False)
        self.assertTrue(linted, 'app-tests-windows runs no Clippy')
        self.assertLessEqual(linted, builds('core-windows', 'cargo clippy', only_saving=True),
                             'core-windows saves the cache without what Clippy checks in app-tests-windows')


class ReleaseCaches(unittest.TestCase):
    """A release pull request (release/v* into main) reads the caches of
    main, not those of the development line, and GitHub drops a cache unused
    for 7 days. The push to main that merges it reuses the pull request's run
    (tested_tree.py), so desktop-caches.yml builds the desktop apps once more
    for main's caches; without it every release would build them from nothing
    (GEL-586). The release waits for CI on main (publish-images.yml), so that
    build is no part of CI."""

    def areas(self, **env):
        """The outputs of ci.yml's step Areas, run with `env`."""
        step = next(step for _, step in workflow_data.steps(workflow_data.load('ci.yml'))
                    if step.get('id') == 'areas')
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / 'output'
            environment = {**os.environ, 'EVENT': 'push', 'NEVER_MERGED': 'false', 'CANDIDATE': '',
                           'REUSED_RUN': '', 'BEFORE': '', 'GITHUB_REF': 'refs/heads/main',
                           'GITHUB_OUTPUT': str(output), 'GITHUB_STEP_SUMMARY': str(Path(tmp) / 'summary'), **env}
            subprocess.run(['bash', '-c', step['run']], cwd=ROOT, env=environment, check=True,
                           capture_output=True, stdin=subprocess.DEVNULL)
            return dict(line.split('=', 1) for line in output.read_text().splitlines())

    def test_the_merge_of_a_release_builds_the_desktop_apps_for_mains_caches(self):
        workflow = workflow_data.load('desktop-caches.yml')
        self.assertEqual(workflow['on'], {'push': {'branches': ['main']}})
        find = next(step for _, step in workflow_data.steps(workflow) if step.get('id') == 'find')
        self.assertIn('tested_tree.py find --candidate', find['run'])
        desktop = workflow['jobs']['desktop']
        self.assertEqual(workflow_data.local_call(desktop), 'desktop-native.yml')
        for run, builds in (('46000000000', True), ('', False)):
            with self.subTest(run=run):
                self.assertIs(condition(desktop['if'], {'needs.candidate.outputs.run': run}.__getitem__), builds)
        # A push writes the Rust caches, the release's pull request reads them.
        for job in ('core-linux', 'core-windows'):
            with self.subTest(job=job):
                cache = next(step for step in workflow_data.load('desktop-native.yml')['jobs'][job]['steps']
                             if step.get('uses', '').startswith('Swatinem/rust-cache@'))
                self.assertTrue(evaluate(cache['with']['save-if'], {'github.event_name': 'push'}.__getitem__))

    def test_the_release_waits_for_no_desktop_build(self):
        self.assertEqual(workflow_data.load('publish-images.yml')['on']['workflow_run']['workflows'], ['CI'])
        self.assertNotEqual(workflow_data.load('desktop-caches.yml')['name'], 'CI')
        # CI on the merge of a release checks nothing again, the desktop apps included.
        outputs = self.areas(REUSED_RUN='46000000000')
        values = {f'needs.changes.outputs.{name}': value for name, value in outputs.items()}
        desktop = workflow_data.load('ci.yml')['jobs']['desktop']
        self.assertFalse(condition(desktop['if'], lambda path: values.get(path, '')))


class NpmCache(unittest.TestCase):
    """One npm cache, which web-lint-build saves on pushes; every other job
    only restores it. setup-node's own cache saved a copy for every branch
    and pull request it ran for, which caches.py then had to find (GEL-578)."""

    def test_setup_node_saves_no_cache(self):
        found = [f'{name}: {job_id}: {step.get("name")}' for name in workflow_data.names()
                 for job_id, step in workflow_data.steps(workflow_data.load(name))
                 if step.get('uses', '').startswith('actions/setup-node@')
                 and {'cache', 'cache-dependency-path'} & set(step.get('with') or {})]
        self.assertEqual(found, [], 'Restore ~/.npm with actions/cache/restore and the key ci.yml\'s web-lint-build saves.')

    def test_only_pushes_save_it(self):
        saves = [(name, job_id, step) for name in workflow_data.names()
                 for job_id, step in workflow_data.steps(workflow_data.load(name))
                 if re.match(r'actions/cache(?:/save)?@', step.get('uses', ''))
                 and str((step.get('with') or {}).get('path', '')).strip() == '~/.npm']
        self.assertEqual([(name, job_id) for name, job_id, _ in saves], [('ci.yml', 'web-lint-build')])
        self.assertIn("github.event_name == 'push'", saves[0][2]['if'])

    def test_the_extended_e2e_jobs_restore_the_web_jobs_key(self):
        web = next(step for job_id, step in workflow_data.steps(workflow_data.load('ci.yml'))
                   if job_id == 'web-lint-build' and step.get('id') == 'npm-cache')
        for job in ('faults', 'desktop-live'):
            with self.subTest(job=job):
                steps = workflow_data.load('e2e-extended.yml')['jobs'][job]['steps']
                restore = [step for step in steps if step.get('uses', '').startswith('actions/cache/restore@')
                           and step['with']['path'] == '~/.npm']
                self.assertEqual([step['with'] for step in restore], [web['with']])
                self.assertEqual(restore[0]['uses'], web['uses'])


if __name__ == '__main__':
    unittest.main()
