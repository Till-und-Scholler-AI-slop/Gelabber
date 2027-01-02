"""The Git hooks in .githooks: pre-push runs the checks .agents/toolkit.json
lists for each package the pushed commits change."""
from importlib.machinery import SourceFileLoader
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
HOOK = ROOT / '.githooks/pre-push'
ZERO = '0' * 40


def load():
    loader = SourceFileLoader('pre_push', str(HOOK))
    spec = importlib.util.spec_from_loader('pre_push', loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


hook = load()


def git(repo, *args):
    return subprocess.run(['git', '-C', str(repo), '-c', 'user.name=t', '-c', 'user.email=t@t', *args],
                          check=True, capture_output=True, text=True).stdout.strip()


def commit(repo, *files):
    for name in files:
        path = repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(path.read_text() + 'x' if path.exists() else 'x')
    git(repo, 'add', '-A')
    git(repo, 'commit', '-q', '-m', 'c')
    return git(repo, 'rev-parse', 'HEAD')


CONFIG = {'packages': {
    'web': {'path': 'web', 'commands': {'build': 'b', 'lint': 'l', 'test': 't', 'testFast': 'f'}},
    'backend': {'path': 'backend/', 'commands': {'lint': 'bl', 'test': 'bt'}, 'ciOnly': ['test']},
    'desktop': {'path': 'desktop', 'commands': {'lint': 'dl'}, 'skip': 'needs libwebrtc'},
}}


class Steps(unittest.TestCase):
    def test_a_changed_package_runs_its_checks_lint_first(self):
        found, skipped = hook.steps(CONFIG, {'web/src/a.ts'})
        self.assertEqual(found, [('web', 'lint', 'l'), ('web', 'test', 't'), ('web', 'build', 'b')])
        self.assertEqual(skipped, [])

    def test_an_untouched_package_runs_nothing(self):
        self.assertEqual(hook.steps(CONFIG, {'docs/a.txt', 'webpack.txt'}), ([], []))

    def test_ci_only_checks_stay_in_ci(self):
        self.assertEqual(hook.steps(CONFIG, {'backend/api/x.rs'})[0], [('backend', 'lint', 'bl')])

    def test_a_skipped_package_says_why(self):
        self.assertEqual(hook.steps(CONFIG, {'desktop/ui/x.rs'}), ([], ['desktop (needs libwebrtc)']))


class Config(unittest.TestCase):
    def test_the_local_file_overrides_single_commands(self):
        with tempfile.TemporaryDirectory() as tmp:
            agents = Path(tmp) / '.agents'
            agents.mkdir()
            (agents / 'toolkit.json').write_text(json.dumps(CONFIG))
            (agents / 'toolkit.local.json').write_text(json.dumps(
                {'packages': {'web': {'commands': {'lint': 'local lint'}}}}))
            web = hook.config(Path(tmp))['packages']['web']['commands']
        self.assertEqual(web, {'build': 'b', 'lint': 'local lint', 'test': 't', 'testFast': 'f'})

    def test_the_repository_config_names_existing_packages_and_known_checks(self):
        config = json.loads((ROOT / '.agents/toolkit.json').read_text())
        for name, package in config['packages'].items():
            self.assertTrue((ROOT / package['path']).is_dir(), name)
            self.assertLessEqual(set(package['commands']), set(hook.STEPS) | {'testFast'}, name)


    def test_a_push_leaves_the_repositorys_test_suites_and_builds_to_ci(self):
        config = json.loads((ROOT / '.agents/toolkit.json').read_text())
        paths = {f"{package['path']}/x" for package in config['packages'].values()}
        found = {(name, step) for name, step, _ in hook.steps(config, paths)[0]}
        self.assertEqual(found, {('backend', 'lint'), ('web', 'lint'), ('web', 'typecheck'), ('desktop', 'lint')})


class Pushed(unittest.TestCase):
    def test_deletions_and_tags_have_nothing_to_check(self):
        lines = [f'refs/heads/a {"1" * 40} refs/heads/a {ZERO}',
                 f'(delete) {ZERO} refs/heads/b {"2" * 40}',
                 f'refs/tags/v1 {"3" * 40} refs/tags/v1 {ZERO}']
        self.assertEqual(hook.pushed(lines), [('1' * 40, ZERO)])


class Changed(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self.tmp.name)
        git(self.repo, 'init', '-q', '-b', 'v1')
        self.base = commit(self.repo, 'web/a.ts')
        git(self.repo, 'update-ref', 'refs/remotes/origin/v1', self.base)

    def tearDown(self):
        self.tmp.cleanup()

    def test_a_new_branch_is_checked_against_the_base(self):
        git(self.repo, 'checkout', '-q', '-b', 'feature')
        commit(self.repo, 'backend/x.rs')
        head = commit(self.repo, 'web/a.ts')
        self.assertEqual(hook.changed(self.repo, 'origin/v1', [(head, ZERO)]), {'backend/x.rs', 'web/a.ts'})

    def test_a_branch_pushed_before_is_checked_for_its_new_commits(self):
        git(self.repo, 'checkout', '-q', '-b', 'feature')
        earlier = commit(self.repo, 'backend/x.rs')
        head = commit(self.repo, 'web/a.ts')
        self.assertEqual(hook.changed(self.repo, 'origin/v1', [(head, earlier)]), {'web/a.ts'})

    def test_a_non_ascii_path_still_selects_its_package(self):
        head = commit(self.repo, 'web/Grüße aus Köln.ts')
        paths = hook.changed(self.repo, 'origin/v1', [(head, ZERO)])
        self.assertEqual(paths, {'web/Grüße aus Köln.ts'})
        self.assertIn('web', {name for name, _, _ in hook.steps(CONFIG, paths)[0]})

    def test_a_rewritten_branch_is_checked_against_the_base(self):
        git(self.repo, 'checkout', '-q', '-b', 'feature')
        gone = commit(self.repo, 'desktop/y.rs')
        git(self.repo, 'reset', '-q', '--hard', self.base)
        head = commit(self.repo, 'web/a.ts')
        self.assertEqual(hook.changed(self.repo, 'origin/v1', [(head, gone)]), {'web/a.ts'})


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self.tmp.name)
        git(self.repo, 'init', '-q', '-b', 'main')
        self.head = commit(self.repo, 'README')
        self.remote('main')
        git(self.repo, 'symbolic-ref', 'refs/remotes/origin/HEAD', 'refs/remotes/origin/main')

    def tearDown(self):
        self.tmp.cleanup()

    def remote(self, branch):
        git(self.repo, 'update-ref', f'refs/remotes/origin/{branch}', self.head)

    def test_a_new_branch_is_compared_with_the_newest_version_branch(self):
        for branch in ('v0.9', 'v0.10', 'vendor'):
            self.remote(branch)
        self.assertEqual(hook.base_ref(self.repo), 'origin/v0.10')

    def test_without_a_version_branch_the_default_branch_is_the_base(self):
        self.assertEqual(hook.base_ref(self.repo), 'origin/main')


class Run(unittest.TestCase):
    """The hook as git runs it, in a repository with a package."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self.tmp.name)
        git(self.repo, 'init', '-q', '-b', 'v1')
        (self.repo / '.agents').mkdir()
        (self.repo / '.agents/toolkit.json').write_text(json.dumps({
            'packages': {'web': {'path': 'web', 'commands': {
                'lint': 'test -f web/ok', 'test': 'echo tested; echo "pre-push: left out the slow ones"'}}}}))
        self.base = commit(self.repo, 'README')
        git(self.repo, 'update-ref', 'refs/remotes/origin/v1', self.base)
        git(self.repo, 'checkout', '-q', '-b', 'feature')

    def tearDown(self):
        self.tmp.cleanup()

    def push(self, local):
        env = {**os.environ, 'XDG_CACHE_HOME': self.tmp.name + '/cache'}
        return subprocess.run([sys.executable, str(HOOK), 'origin', 'url'], cwd=self.repo, env=env, text=True,
                              timeout=15, input=f'refs/heads/feature {local} refs/heads/feature {ZERO}\n', capture_output=True)

    def test_a_failing_check_stops_the_push_and_its_package(self):
        result = self.push(commit(self.repo, 'web/a.ts'))
        self.assertEqual(result.returncode, 1)
        self.assertIn('web lint: FAILED', result.stderr)
        self.assertNotIn('web test', result.stderr)

    def test_packages_overlap_and_report_both_failures(self):
        path = self.repo / '.agents/toolkit.json'
        config = json.loads(path.read_text())
        config['packages']['web']['commands']['lint'] = 'echo ready > pipe; exit 4'
        config['packages']['desktop'] = {'path': 'desktop', 'commands': {
            'lint': 'read line < pipe; echo "$line from web"; exit 5'}}
        path.write_text(json.dumps(config))
        head = commit(self.repo, 'web/main.ts', 'desktop/main.rs')
        os.mkfifo(self.repo / 'pipe')
        result = self.push(head)
        self.assertEqual(result.returncode, 1)
        self.assertIn('web lint: FAILED (exit 4)', result.stderr)
        self.assertIn('desktop lint: FAILED (exit 5)', result.stderr)
        self.assertIn('ready from web', result.stderr)
        self.assertNotIn('web test', result.stderr)

    def test_setup_matches_deployed_postgres_and_waits_for_all_installers(self):
        cloud = (ROOT / '.claude/cloud-setup.sh').read_text()
        compose = (ROOT / 'deploy/compose/compose.yaml').read_text()
        major = compose.split('image: postgres:')[1].split('.')[0]
        self.assertIn(f'pg_ctlcluster {major} main start', cloud)
        self.assertIn('for pid in "$node_pid" "$rust_pid" "$postgres_pid"', cloud)
        self.assertIn('wait "$pid" || status=$?', cloud)

    def test_passing_checks_let_the_push_through(self):
        result = self.push(commit(self.repo, 'web/ok'))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('web test: ok', result.stderr)

    def test_a_check_says_what_it_left_out_and_nothing_else(self):
        result = self.push(commit(self.repo, 'web/ok'))
        self.assertIn('\npre-push: left out the slow ones\n', result.stderr)
        self.assertNotIn('tested', result.stderr)

    def test_uncommitted_changes_stop_the_push_before_any_check(self):
        head = commit(self.repo, 'web/ok')
        (self.repo / 'web/ok').write_text('edited')
        result = self.push(head)
        self.assertEqual(result.returncode, 1)
        self.assertIn('does not hold the pushed commit', result.stderr)
        self.assertNotIn('web lint', result.stderr)


if __name__ == '__main__':
    unittest.main()
