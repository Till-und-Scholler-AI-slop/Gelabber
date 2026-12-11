"""Rules every workflow follows (GEL-517, formerly prose in the CI rules
file): top-level `permissions`, a `timeout-minutes`
on every job that runs steps, and runners named by version, never `-latest`,
so that an image change is a reviewed change. Rust comes from
rust-toolchain.toml through the runner's rustup (GEL-545)."""
import re
import unittest

import workflow_data

# An action that installs Rust: dtolnay/rust-toolchain, actions-rs/toolchain,
# actions-rust-lang/setup-rust-toolchain and the like.
RUST_ACTION = re.compile(r'rust-toolchain|setup-rust|actions-rs/')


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


if __name__ == '__main__':
    unittest.main()
