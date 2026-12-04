"""The branch rules ci.yml's `pr-rules` job checks on pull requests
(.github/workflows/scripts/pr_rules.py, GEL-517)."""
import importlib.util
from pathlib import Path
import unittest

import workflow_data

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.github/workflows/scripts/pr_rules.py'


def load():
    spec = importlib.util.spec_from_file_location('pr_rules', SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


pr_rules = load()


class PrRulesTest(unittest.TestCase):
    def test_work_branch_with_its_issue_passes(self):
        for body in ('Fixes GEL-21', 'Some text.\n\nfixes GEL-21\n', 'Part of GEL-21'):
            with self.subTest(body=body):
                self.assertEqual(pr_rules.problems('fix/gel-21-edit-under-block', 'v0.16', body), [])

    def test_branch_names_outside_the_rule_fail(self):
        for head in ('t3/remove-merge-queue', 'claude/project-thread-x', 'fix/21-edit',
                     'Fix/gel-21-edit', 'feature/gel-30', 'fix/gel-21-Edit_under', 'v0.16-work'):
            with self.subTest(head=head):
                found = pr_rules.problems(head, 'v0.16', 'Fixes GEL-21')
                self.assertEqual(len(found), 1)
                self.assertIn('naming rule', found[0])

    def test_release_hotfix_sync_and_dependabot_names_pass(self):
        self.assertEqual(pr_rules.problems('release/v0.16.0', 'main', ''), [])
        self.assertEqual(pr_rules.problems('hotfix/v0.15.1-login-loop', 'main', ''), [])
        self.assertEqual(pr_rules.problems('sync/main-into-v0.16', 'v0.16', ''), [])
        self.assertEqual(pr_rules.problems('dependabot/npm_and_yarn/web/npm-b43c', 'main', ''), [])

    def test_description_must_link_the_branchs_issue(self):
        self.assertEqual(len(pr_rules.problems('feature/gel-30-search', 'v0.16', '')), 1)
        self.assertEqual(len(pr_rules.problems('feature/gel-30-search', 'v0.16', 'Fixes GEL-301')), 1)
        self.assertEqual(len(pr_rules.problems('feature/gel-30-search', 'v0.16', 'Fixes GEL-3')), 1)
        self.assertEqual(len(pr_rules.problems('feature/gel-30-search', 'v0.16', 'Mentions GEL-30')), 1)

    def test_work_does_not_target_main(self):
        found = pr_rules.problems('feature/gel-30-search', 'main', 'Fixes GEL-30')
        self.assertEqual(len(found), 1)
        self.assertIn('development line', found[0])
        # Older lines and stacked pull requests stay allowed.
        self.assertEqual(pr_rules.problems('fix/gel-30-search', 'v0.14', 'Fixes GEL-30'), [])
        self.assertEqual(pr_rules.problems('fix/gel-31-more', 'feature/gel-30-search', 'Fixes GEL-31'), [])

    def test_release_and_sync_targets(self):
        self.assertEqual(len(pr_rules.problems('release/v0.16.0', 'v0.16', '')), 1)
        self.assertEqual(len(pr_rules.problems('sync/main-into-v0.16', 'v0.15', '')), 1)

    def test_main_waits_for_a_merged_release_to_be_tagged(self):
        subject = 'Merge pull request #1357 from Till-und-Scholler-AI-slop/release/v0.15.0'
        self.assertEqual(pr_rules.pending_release(subject, lambda tag: False), 'v0.15.0')
        self.assertIsNone(pr_rules.pending_release(subject, lambda tag: True))
        self.assertIsNone(pr_rules.pending_release('Merge pull request #1 from o/hotfix/v0.15.1-x',
                                                   lambda tag: False))
        found = pr_rules.problems('hotfix/v0.15.1-login-loop', 'main', '', pending_release='v0.15.0')
        self.assertEqual(len(found), 1)
        self.assertIn('not tagged yet', found[0])
        self.assertEqual(pr_rules.problems('release/v0.15.0', 'main', '', pending_release='v0.15.0'), [])

    def test_ci_runs_it_for_own_pull_requests_and_gates_on_it(self):
        ci = workflow_data.load('ci.yml')
        job = ci['jobs']['pr-rules']
        self.assertIn("github.event_name == 'pull_request'", job['if'])
        self.assertIn('head.repo.full_name == github.repository', job['if'])
        self.assertIn('pr-rules', ci['jobs']['ci-ok']['needs'])
        self.assertTrue(any('pr_rules.py' in (step.get('run') or '') for step in job['steps']))


if __name__ == '__main__':
    unittest.main()
