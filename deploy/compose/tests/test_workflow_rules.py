"""Rules every workflow follows (GEL-517, formerly prose in
.claude/rules/ci-workflows.md): top-level `permissions`, a `timeout-minutes`
on every job that runs steps, and runners named by version, never `-latest`,
so that an image change is a reviewed change."""
import re
import unittest

import workflow_data


def jobs():
    """(workflow, job id, job) for every job that runs steps itself."""
    return [(name, job_id, job) for name in workflow_data.names()
            for job_id, job in workflow_data.load(name).get('jobs', {}).items()
            if 'uses' not in job]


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


if __name__ == '__main__':
    unittest.main()
