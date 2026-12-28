"""start-build-container.sh gives the package jobs the container their steps
run in, also while a registry refuses the runner (GEL-757). That the steps do
run in it, with what they read, is test_release_wiring.py's
(desktop/packaging/tests)."""
import unittest

from test_start_databases import run_with_docker
import workflow_data

SCRIPT = workflow_data.WORKFLOWS / 'scripts/start-build-container.sh'
WORKSPACE, TEMP = '/home/runner/work/Gelabber/Gelabber', '/home/runner/work/_temp'


class StartBuildContainerTest(unittest.TestCase):
    def start(self, refused, *options):
        return run_with_docker(refused, [SCRIPT, 'ubuntu:26.04', *options],
                               GITHUB_WORKSPACE=WORKSPACE, RUNNER_TEMP=TEMP)

    def test_one_refusing_registry_does_not_stop_the_job(self):
        for refused in ('', 'public.ecr.aws', 'hub'):
            with self.subTest(refused=refused):
                result, starts = self.start(refused)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(len(starts), 1)
                self.assertIn(' ubuntu:26.04 ', starts[0])

    def test_no_registry_left_fails_the_step(self):
        result, starts = self.start('hub public.ecr.aws')
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(starts, [])

    def test_the_container_holds_the_job_and_nothing_else(self):
        # The whole call, as anything more would be there unasked: a
        # privilege, a folder of the runner, or a variable such as the
        # signing key, which `docker inspect` would show. The steps find the
        # checkout and the scripts the runner writes for them at the paths
        # they have outside; `sleep` keeps the container for all of them.
        given = f'-v {WORKSPACE}:{WORKSPACE} -v {TEMP}:{TEMP} -w {WORKSPACE}'
        self.assertEqual(self.start('')[1], [
            f'run -d --init --name gelabber-build {given} ubuntu:26.04 sleep infinity'])
        # The job's own options go to docker, not to the image's command.
        self.assertEqual(self.start('', '--privileged', '--shm-size', '1g')[1], [
            f'run -d --init --name gelabber-build {given} --privileged --shm-size 1g ubuntu:26.04 sleep infinity'])


if __name__ == '__main__':
    unittest.main()
