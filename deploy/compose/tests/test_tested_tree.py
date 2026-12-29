"""Which pull request run a push reuses (.github/workflows/scripts/tested_tree.py)."""
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import workflow_data
from workflow_expressions import condition

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.github/workflows/scripts/tested_tree.py'
REPO = 'Till-und-Scholler-AI-slop/Gelabber'
SHA = 'a' * 40
HEAD = 'b' * 40
TREE = 'c' * 40


def load():
    spec = importlib.util.spec_from_file_location('tested_tree', SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


tested_tree = load()


def pull(**changes):
    found = {'number': 740, 'merged_at': '2026-11-26T20:00:00Z', 'merge_commit_sha': SHA,
             'base': {'ref': 'main'}, 'head': {'sha': HEAD, 'repo': {'full_name': REPO}}}
    found.update(changes)
    return found


def run(number, started='2026-11-26T19:00:00Z', **changes):
    found = {'id': number, 'path': '.github/workflows/ci.yml', 'event': 'pull_request',
             'status': 'completed', 'conclusion': 'success', 'head_sha': HEAD,
             'run_started_at': started,
             'head_repository': {'full_name': REPO}, 'repository': {'full_name': REPO}}
    found.update(changes)
    return found


ALL = {'backend': 'true', 'web': 'true', 'desktop': 'true', 'desktop-core': 'true', 'deploy': 'true',
       'minio': 'true', 'minio-build': 'true', 'images': '[]'}


class RecordTest(unittest.TestCase):
    def test_records_the_areas_the_run_checked(self):
        record = tested_tree.record({**ALL, 'web': 'false'}, SHA, TREE)
        self.assertEqual(record['tree'], TREE)
        self.assertEqual(record['areas'], ['backend', 'deploy', 'desktop', 'desktop-core', 'minio'])


class MergedPullTest(unittest.TestCase):
    def test_the_merge_into_main_from_this_repository(self):
        self.assertEqual(tested_tree.merged_pull([pull()], SHA, REPO)['number'], 740)

    def test_nothing_else_counts(self):
        for other in (pull(merged_at=None), pull(merge_commit_sha='d' * 40),
                      pull(base={'ref': 'v0.14'}),
                      pull(head={'sha': HEAD, 'repo': {'full_name': 'someone/Gelabber'}}),
                      pull(head={'sha': HEAD, 'repo': None})):
            with self.subTest(other=other):
                self.assertIsNone(tested_tree.merged_pull([other], SHA, REPO))


class CandidateRunsTest(unittest.TestCase):
    def test_successful_ci_runs_of_the_last_head_newest_first(self):
        runs = [run(1, '2026-11-26T18:00:00Z'), run(2, '2026-11-26T19:00:00Z')]
        self.assertEqual([found['id'] for found in tested_tree.candidate_runs(runs, pull(), REPO)], [2, 1])

    def test_other_runs_do_not_count(self):
        for other in (run(1, conclusion='failure'), run(1, status='in_progress'),
                      run(1, event='push'), run(1, path='.github/workflows/e2e-extended.yml'),
                      run(1, head_sha='e' * 40), run(1, head_repository={'full_name': 'someone/Gelabber'})):
            with self.subTest(other=other):
                self.assertEqual(tested_tree.candidate_runs([other], pull(), REPO), [])


class StandsForTest(unittest.TestCase):
    def test_same_tree_with_every_area(self):
        self.assertTrue(tested_tree.stands_for(tested_tree.record(ALL, SHA, TREE), TREE))

    def test_a_record_of_an_older_run_still_stands(self):
        # Runs before GEL-474 also recorded the commit they were tested on; their records live 30 days.
        tested = {**tested_tree.record(ALL, SHA, TREE, candidate=True), 'base': 'd' * 40}
        self.assertTrue(tested_tree.stands_for(tested, TREE))
        self.assertTrue(tested_tree.stands_for(tested, TREE, candidate=True))

    def test_another_tree_or_fewer_areas_are_no_reuse(self):
        self.assertFalse(tested_tree.stands_for(tested_tree.record(ALL, SHA, TREE), 'f' * 40))
        self.assertFalse(tested_tree.stands_for(tested_tree.record({**ALL, 'desktop': 'false'}, SHA, TREE), TREE))
        self.assertFalse(tested_tree.stands_for({'tree': TREE, 'areas': list(tested_tree.AREAS)}, TREE))

    def test_a_run_of_some_crates_tests_is_no_reuse(self):
        self.assertFalse(tested_tree.stands_for(tested_tree.record(ALL, SHA, TREE, crates={'gelabber-api'}), TREE))
        old = {key: value for key, value in tested_tree.record(ALL, SHA, TREE).items() if key != 'crates'}
        self.assertTrue(tested_tree.stands_for(old, TREE))

    def test_a_run_that_skipped_the_core_tests_is_no_reuse(self):
        # A pull request that changed no input of the media core's tests skips them (GEL-559).
        tested = tested_tree.record({**ALL, 'desktop-core': 'false'}, SHA, TREE, candidate=True)
        self.assertFalse(tested_tree.stands_for(tested, TREE))
        self.assertFalse(tested_tree.stands_for(tested, TREE, candidate=True))


class CandidateTest(unittest.TestCase):
    """desktop-release.yml signs a release PR's packages only if it made them."""

    def test_a_candidate_run_stands_for_the_tag(self):
        tested = tested_tree.record(ALL, SHA, TREE, candidate=True)
        self.assertTrue(tested_tree.stands_for(tested, TREE, candidate=True))
        self.assertTrue(tested_tree.stands_for(tested, TREE))

    def test_a_run_without_packages_does_not(self):
        self.assertFalse(tested_tree.stands_for(tested_tree.record(ALL, SHA, TREE), TREE, candidate=True))
        self.assertFalse(tested_tree.stands_for(tested_tree.record(ALL, SHA, 'f' * 40, candidate=True),
                                                TREE, candidate=True))


class PassedTest(unittest.TestCase):
    """The areas a push to a version branch does not run again (GEL-771)."""

    KEYS = ('v0-rust-lint-Linux-x64-1', 'v0-rust-native-debian-1-Linux-x64-2', 'node-cache-Linux-x64-npm-3')
    API = {'gelabber-api'}

    def passed(self, paths=('backend/api/src/lib.rs', 'web/src/main.tsx'), keys=KEYS, crates=API, tree=TREE,
               base='v0.14', target='v0.14', areas=ALL):
        """`passed` for a push of TREE to v0.14, against a fake GitHub."""
        tested = tested_tree.record(areas, SHA, tree, crates=crates, target=target)

        def gh(*args):
            if args[:2] == ('run', 'download'):
                (Path(args[args.index('--dir') + 1]) / 'tested-tree.json').write_text(json.dumps(tested))
                return ''
            path = args[-1]
            if path.endswith('/pulls'):
                return json.dumps([pull(base={'ref': base})])
            if '/actions/caches?ref=refs/heads/v0.14&' in path:
                return json.dumps({'actions_caches': [{'key': key} for key in keys]})
            return json.dumps([{'workflow_runs': [run(1)]}])

        with mock.patch.object(tested_tree, 'gh', gh), mock.patch('sys.stderr', io.StringIO()):
            return tested_tree.passed(REPO, 'v0.14', SHA, TREE, list(paths))

    def test_what_the_pull_requests_run_passed_on_this_tree(self):
        self.assertEqual(self.passed(), {'backend', 'web', 'deploy'})
        self.assertEqual(self.passed(areas={**ALL, 'web': 'false'}), {'backend', 'deploy'})

    def test_another_tree_or_base_passed_nothing(self):
        self.assertEqual(self.passed(tree='f' * 40), set())
        self.assertEqual(self.passed(base='v0.13'), set())

    def test_a_push_that_changes_a_cache_key_runs_everything_and_saves_the_caches(self):
        self.assertEqual(self.passed(paths=['web/src/main.tsx', 'backend/Cargo.lock']), set())

    def test_an_area_whose_caches_the_branch_lost_runs_and_saves_them(self):
        for missing, left in ((0, {'web', 'deploy'}), (1, {'web', 'deploy'}), (2, {'backend', 'deploy'})):
            with self.subTest(missing=self.KEYS[missing]):
                keys = [key for key in self.KEYS if key != self.KEYS[missing]]
                self.assertEqual(self.passed(keys=keys), left)

    def test_the_backend_runs_when_the_push_needs_more_crates(self):
        # The push also holds a commit whose own push run was cancelled (GEL-363).
        shared = ['backend/shared/src/lib.rs']
        self.assertEqual(self.passed(paths=shared), {'web', 'deploy'})
        self.assertEqual(self.passed(paths=shared, crates=None), {'backend', 'web', 'deploy'})

    def test_a_retargeted_pull_request_did_not_test_this_branchs_upgrade(self):
        # Retargeting starts no new run; upgrade-from.sh reads the base branch.
        self.assertEqual(self.passed(target='feature/gel-1-x'), {'web', 'deploy'})

    def test_a_record_without_crates_does_not_stand_for_the_backend(self):
        tested = tested_tree.record(ALL, SHA, TREE, target='v0.14')
        old = {key: value for key, value in tested.items() if key != 'crates'}
        self.assertEqual(tested_tree.reusable(old, TREE, 'v0.14', self.API, self.KEYS), {'web', 'deploy'})


class RepeatedTest(unittest.TestCase):
    """An earlier green run of a pull request with the same merge (GEL-772)."""

    def repeated(self, tested, repo=REPO):
        def gh(*args):
            if args[:2] == ('run', 'download'):
                if tested is None:
                    raise subprocess.CalledProcessError(1, 'gh')
                (Path(args[args.index('--dir') + 1]) / 'tested-tree.json').write_text(json.dumps(tested))
                return ''
            self.assertIn('branch=fix%2Fgel-1-x&', args[-1])
            return json.dumps({'workflow_runs': [run(7, head_repository={'full_name': repo})]})

        with mock.patch.object(tested_tree, 'gh', gh), mock.patch('sys.stderr', io.StringIO()):
            return tested_tree.repeated(REPO, 'fix/gel-1-x', TREE, 'v0.14', HEAD)

    def test_the_same_tree_on_the_same_base(self):
        tested = tested_tree.record(ALL, SHA, TREE, target='v0.14', base=HEAD)
        self.assertEqual(self.repeated(tested), (7, tested))

    def test_anything_else_runs_again(self):
        same = {'areas': ALL, 'sha': SHA, 'tree': TREE, 'target': 'v0.14', 'base': HEAD}
        for name, tested, repo in (
                ('tree', tested_tree.record(**{**same, 'tree': 'f' * 40}), REPO),
                # The diff, and so the areas and crates, can differ.
                ('base', tested_tree.record(**{**same, 'base': 'f' * 40}), REPO),
                ('target', tested_tree.record(**{**same, 'target': 'v0.13'}), REPO),
                ('no base recorded', tested_tree.record(**{**same, 'base': None}), REPO),
                ('candidate', tested_tree.record(**same, candidate=True), REPO),
                ('fork', tested_tree.record(**same), 'someone/Gelabber'),
                ('no record', None, REPO)):
            with self.subTest(name):
                self.assertIsNone(self.repeated(tested, repo))


class CacheInputsTest(unittest.TestCase):
    """What the cache keys hash; rust_tests.py runs every backend test for it."""

    def test_cache_inputs(self):
        for path in ('backend/Cargo.lock', 'desktop/Cargo.toml', 'web/package-lock.json',
                     'rust-toolchain.toml', 'backend/media/Dockerfile', 'desktop/native/libwebrtc.env',
                     '.github/workflows/ci.yml'):
            with self.subTest(path=path):
                self.assertTrue(tested_tree.touches_cache_inputs(['web/src/main.tsx', path]))
        self.assertFalse(tested_tree.touches_cache_inputs(['web/src/main.tsx', 'backend/api/src/lib.rs', '']))


class LastGoodTest(unittest.TestCase):
    """A push's changes start at the last commit whose push run passed (GEL-363)."""

    def test_the_newest_passed_push_run_on_an_ancestor(self):
        runs = [run(1, '2026-11-26T18:00:00Z', event='push', head_sha='1' * 40),
                run(2, '2026-11-26T19:00:00Z', event='push', head_sha='2' * 40),
                run(3, '2026-11-26T20:00:00Z', event='push', head_sha='3' * 40, conclusion='cancelled'),
                run(4, '2026-11-26T21:00:00Z', event='push', head_sha='4' * 40)]
        ancestors = {'1' * 40, '2' * 40, '3' * 40}
        self.assertEqual(tested_tree.last_good(runs, REPO, SHA, ancestors.__contains__), '2' * 40)

    def test_the_pushed_commit_itself_and_other_events_do_not_count(self):
        runs = [run(1, event='push', head_sha=SHA), run(2, event='pull_request', head_sha='1' * 40)]
        self.assertIsNone(tested_tree.last_good(runs, REPO, SHA, lambda commit: True))


class WorkflowTest(unittest.TestCase):
    """ci.yml records the tree on pull requests and reuses it on pushes to main."""

    def setUp(self):
        self.steps = {step.get('name'): step
                      for step in workflow_data.load('ci.yml')['jobs']['changes']['steps']}

    def reuse(self, ref):
        """The tested_tree.py commands the reuse step runs for a push to `ref`."""
        step = self.steps['Run that passed this tree']
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / 'calls'
            python = Path(tmp) / 'python3'
            python.write_text('#!/bin/sh\necho "$*" >> "$CALLS"\n'
                              'case "$*" in *" since") echo since=abc ;; *) echo run= ;; esac\n')
            python.chmod(0o755)
            env = {**os.environ, **{key: 'x' for key in step.get('env', {})}, 'GITHUB_REF': ref,
                   'CALLS': str(log), 'GITHUB_OUTPUT': os.devnull,
                   'PATH': f'{tmp}{os.pathsep}{os.environ["PATH"]}'}
            subprocess.run(['bash', '-c', step['run']], env=env, check=True, capture_output=True)
            return [line.split('tested_tree.py ', 1)[1] for line in log.read_text().splitlines()]

    def test_reuse_only_on_pushes(self):
        step = self.steps['Run that passed this tree']
        self.assertTrue(workflow_data.skips(step, 'pull_request'))
        self.assertFalse(workflow_data.skips(step, 'push'))
        # main reuses the merged pull request's run; a version branch only finds where its changes start.
        self.assertEqual(self.reuse('refs/heads/main'), ['since', 'find'])
        self.assertEqual(self.reuse('refs/heads/v0.14'), ['since'])

    def test_a_pull_request_looks_for_an_earlier_run_unless_re_run(self):
        step = self.steps['Earlier run of this tree']
        context = {'github.event_name': 'pull_request', 'github.run_attempt': 1, 'github.repository': REPO,
                   'steps.candidate.outputs.candidate': 'false',
                   'github.event.pull_request.head.repo.full_name': REPO}
        for change, looks in (({}, True), ({'github.run_attempt': 2}, False),
                              ({'steps.candidate.outputs.candidate': 'true'}, False),
                              ({'github.event_name': 'push'}, False),
                              ({'github.event.pull_request.head.repo.full_name': 'someone/Gelabber'}, False)):
            with self.subTest(change):
                self.assertIs(condition(step['if'], {**context, **change}.__getitem__), looks)
        self.assertIn('steps.repeat.outputs.run', self.steps['Areas']['env']['REUSED_RUN'])
        # The copied record of the earlier run is uploaded, not a new one without areas.
        record = self.steps['Record the tested tree']['if']
        for found, records in (('7', False), ('', True)):
            self.assertIs(condition(record, {**context, 'steps.repeat.outputs.run': found}.__getitem__), records)

    def test_pull_requests_record_the_tree_find_reads(self):
        record, upload = self.steps['Record the tested tree'], self.steps['Upload the tested tree']
        for step in (record, upload):
            for event, skipped in (('pull_request', False), ('push', True)):
                with self.subTest(step=step['name'], event=event):
                    self.assertEqual(workflow_data.skips(step, event), skipped)
        self.assertIn('tested_tree.py record', record['run'])
        self.assertEqual(upload['with']['name'], tested_tree.ARTIFACT)
        self.assertEqual(upload['with']['path'], f'{tested_tree.ARTIFACT}.json')

if __name__ == '__main__':
    unittest.main()
