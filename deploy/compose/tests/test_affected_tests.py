"""Inside an area, CI tests what a change can affect, and everything when in
doubt (.github/workflows/scripts/rust_tests.py, GEL-393).

The crates and their dependencies come from the repository's own manifests,
so these tests follow the workspace when a crate gains a dependency.
"""
import importlib.util
import io
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from unittest import mock

import workflow_data

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.github/workflows/scripts/rust_tests.py'


def load():
    spec = importlib.util.spec_from_file_location('rust_tests', SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


rust_tests = load()
WORKSPACE = rust_tests.crates()


def selected(*paths, event='pull_request', base='v0.14', stdin=None):
    """The `$GITHUB_OUTPUT` lines ci.yml gets for these changed paths, which
    `git diff -z` ends with NUL each."""
    out = io.StringIO()
    text = stdin if stdin is not None else ''.join(f'{path}\0' for path in paths)
    with mock.patch.object(sys, 'stdin', io.StringIO(text)), \
            mock.patch.object(sys, 'stdout', out), mock.patch.object(sys, 'stderr', io.StringIO()):
        rust_tests.main(['--event', event, '--base', base])
    return dict(line.split('=', 1) for line in out.getvalue().splitlines())


def runs(*paths, event='pull_request', base='v0.14', stdin=None):
    """The crates whose tests run, or 'all'."""
    lines = selected(*paths, event=event, base=base, stdin=stdin)
    if lines['all'] == 'true':
        assert lines['filter'] == 'all()'
        return 'all'
    return set(re.findall(r'package\(([^)]+)\)', lines['filter']))


class Backend(unittest.TestCase):
    def test_the_workspace_is_read_from_its_manifests(self):
        self.assertEqual(set(WORKSPACE), {'gelabber-api', 'gelabber-media', 'gelabber-shared'})

    def test_a_change_in_shared_runs_api_and_media(self):
        self.assertEqual(runs('backend/shared/src/lib.rs'),
                         {'gelabber-shared', 'gelabber-api', 'gelabber-media'})

    def test_a_change_in_api_does_not_run_media(self):
        self.assertEqual(runs('backend/api/src/gateway/conn.rs', 'backend/api/tests/gateway.rs'),
                         {'gelabber-api'})
        self.assertEqual(runs('backend/media/src/lib.rs'), {'gelabber-media'})

    def test_other_areas_add_nothing(self):
        self.assertEqual(runs('backend/api/src/lib.rs', 'web/src/main.tsx', 'desktop/ui/src/app.rs', 'docs/ci.md'),
                         {'gelabber-api'})

    def test_whatever_every_crate_is_built_with_runs_all(self):
        # backend/media/Dockerfile's base stage is the image every backend test runs in.
        for path in ('backend/media/Dockerfile', 'backend/build/mediasoup-worker.sha256',
                     'backend/Cargo.lock', 'backend/Cargo.toml', 'backend/api/Cargo.toml', 'rust-toolchain.toml',
                     '.github/workflows/ci.yml', '.github/workflows/scripts/rust_tests.py',
                     'backend/.config/nextest.toml', 'backend/build/run-native-ci.sh', '.dockerignore'):
            with self.subTest(path=path):
                self.assertEqual(runs('backend/api/src/lib.rs', path), 'all')

    def test_a_pull_request_to_main_runs_all(self):
        # A push to main may reuse this run for the same tree (tested_tree.py).
        self.assertEqual(runs('backend/api/src/lib.rs', base='main'), 'all')

    def test_a_quoted_name_runs_all(self):
        self.assertEqual(runs('backend/api/src/lib.rs', '"backend/shared/src/a\\"b.rs"'), 'all')

    def test_odd_names_from_the_workflows_diff_reach_their_crate(self):
        """ci.yml's diff command on a scratch repository: a name git would
        quote still counts for its crate."""
        ci = (ROOT / '.github/workflows/ci.yml').read_text()
        command = re.search(r'^\s*(git .*diff .*HEAD\^1 HEAD)$', ci, re.M).group(1)
        env = {**os.environ, 'GIT_CONFIG_GLOBAL': os.devnull, 'GIT_CONFIG_NOSYSTEM': '1'}
        with tempfile.TemporaryDirectory() as tmp:
            def git(*args):
                subprocess.run(['git', '-c', 'user.name=t', '-c', 'user.email=t@t', *args],
                               cwd=tmp, env=env, check=True, capture_output=True)
            for folder in ('backend/api/src', 'backend/shared/src'):
                Path(tmp, folder).mkdir(parents=True)
            Path(tmp, 'backend/api/src/lib.rs').write_text('')
            git('init', '-q')
            git('add', '.')
            git('commit', '-q', '-m', 'base')
            Path(tmp, 'backend/api/src/lib.rs').write_text('// change\n')
            Path(tmp, 'backend/shared/src/say "hi"\\tab.rs').write_text('')
            git('add', '.')
            git('commit', '-q', '-m', 'change')
            diff = subprocess.run(command, shell=True, cwd=tmp, env=env, check=True,
                                  capture_output=True, text=True).stdout
        self.assertEqual(runs(stdin=diff), {'gelabber-shared', 'gelabber-api', 'gelabber-media'})

    def test_runs_all_when_in_doubt(self):
        self.assertEqual(runs(), 'all')
        self.assertEqual(runs('web/src/main.tsx'), 'all')
        for event in ('push', 'workflow_dispatch'):
            with self.subTest(event=event):
                self.assertEqual(runs('backend/api/src/lib.rs', event=event), 'all')

    def test_unreadable_manifests_run_all(self):
        with tempfile.TemporaryDirectory() as tmp:
            shutil.copytree(ROOT / 'backend', Path(tmp, 'backend'),
                            ignore=lambda folder, names: [name for name in names if name == 'target'])
            Path(tmp, 'backend/media/Cargo.toml').write_text('[package\n')
            with mock.patch.object(rust_tests, 'ROOT', Path(tmp)):
                self.assertEqual(runs('backend/api/src/lib.rs'), 'all')

    def test_a_new_dependent_crate_is_run_with_its_dependency(self):
        with tempfile.TemporaryDirectory() as tmp:
            shutil.copytree(ROOT / 'backend', Path(tmp, 'backend'),
                            ignore=lambda folder, names: [name for name in names if name == 'target'])
            manifest = Path(tmp, 'backend/Cargo.toml')
            manifest.write_text(manifest.read_text().replace('"shared"]', '"shared", "tools"]', 1))
            Path(tmp, 'backend/tools').mkdir()
            Path(tmp, 'backend/tools/Cargo.toml').write_text(
                '[package]\nname = "gelabber-tools"\n[dev-dependencies]\napi = { package = "gelabber-api", path = "../api" }\n')
            with mock.patch.object(rust_tests, 'ROOT', Path(tmp)):
                self.assertEqual(runs('backend/api/src/lib.rs'), {'gelabber-api', 'gelabber-tools'})


class Workflows(unittest.TestCase):
    def test_the_rust_jobs_run_what_the_selection_names(self):
        # rust-build selects, rust-test runs (GEL-585).
        jobs = workflow_data.load('ci.yml')['jobs']
        build, test = jobs['rust-build'], jobs['rust-test']
        self.assertEqual(build['steps'][0]['with']['fetch-depth'], 2)
        select = next(step for step in build['steps'] if step.get('id') == 'select')
        self.assertIn('rust_tests.py --event "$EVENT" --base "$BASE_REF"', select['run'])
        self.assertEqual(select['env']['BASE_REF'], '${{ github.base_ref }}')
        for name in ('all', 'filter', 'packages'):
            self.assertEqual(build['outputs'][name], f'${{{{ steps.select.outputs.{name} }}}}')
        run = next(step for step in test['steps'] if step['name'] == 'Test workspace')
        self.assertEqual(run['env']['SELECTED'], '${{ needs.rust-build.outputs.filter }}')
        self.assertIn('-E "($SELECTED) and not test(typing_broadcasts_fast_and_clears_on_stop)"', run['run'])
        typing = next(step for step in test['steps'] if step['name'] == 'Test typing latency in isolation')
        self.assertIn("needs.rust-build.outputs.all == 'true'", typing['if'])
        self.assertIn("contains(fromJSON(needs.rust-build.outputs.packages), 'gelabber-api')", typing['if'])
        self.assertIn('binary_id(gelabber-api::integration) and test(=gateway::typing_broadcasts_fast_and_clears_on_stop)',
                      typing['run'])

    def nextest_filters(self, core_tests):
        """desktop-native.yml's two Linux test steps, run with a fake cargo:
        {nextest profile: its -E filter}. core-linux and app-tests-linux
        share the tests between them (GEL-793)."""
        jobs = workflow_data.load('desktop-native.yml')['jobs']
        found = {}
        for job, name in (('core-linux', 'Loopback call against mediasoup 0.36'), ('app-tests-linux', 'Tests of the app')):
            step = next(step for step in jobs[job]['steps'] if step['name'] == name)
            if job == 'core-linux':
                self.assertEqual(step['env']['CORE_TESTS'], '${{ inputs.core_tests }}')
            found.update(self.filters_of(step, core_tests))
        return found

    def filters_of(self, step, core_tests):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / 'cargo.log'
            cargo = Path(tmp) / 'cargo'
            cargo.write_text('#!/bin/sh\nfor arg in "$@"; do printf "%s\\n" "$arg"; done >> "$CARGO_LOG"\n'
                             'echo --- >> "$CARGO_LOG"\n')
            cargo.chmod(0o755)
            env = {**os.environ, **step['env'], 'CORE_TESTS': 'true' if core_tests else 'false',
                   'CARGO_LOG': str(log), 'PATH': f'{tmp}{os.pathsep}{os.environ["PATH"]}'}
            subprocess.run(['bash', '-c', step['run']], env=env, check=True, capture_output=True)
            calls = [call.strip('\n').split('\n') for call in log.read_text().split('---\n') if call.strip()]
        return {call[call.index('--profile') + 1]: call[call.index('-E') + 1] for call in calls if 'nextest' in call}

    def test_desktop_media_tests_run_alone_and_the_others_side_by_side(self):
        profiles = tomllib.loads((ROOT / 'desktop/.config/nextest.toml').read_text())['profile']
        self.assertEqual(profiles['ci-media']['test-threads'], 1)
        self.assertNotIn('test-threads', profiles['ci'])
        media = 'package(gelabber-media-core) | (package(gelabber-call) & test(/^media::/))'
        self.assertEqual(self.nextest_filters(core_tests=True), {'ci-media': media, 'ci': f'not ({media})'})

    def test_without_the_core_tests_the_call_crates_engine_tests_still_run_alone(self):
        # GEL-559: the core's own tests are left out, and the call crate's
        # tests that start its engine still not run side by side (GEL-586).
        engine = 'package(gelabber-call) & test(/^media::/)'
        media = f'package(gelabber-media-core) | ({engine})'
        self.assertEqual(self.nextest_filters(core_tests=False), {'ci-media': engine, 'ci': f'not ({media})'})


if __name__ == '__main__':
    unittest.main()
