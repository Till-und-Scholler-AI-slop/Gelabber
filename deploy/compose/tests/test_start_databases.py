"""start-databases.sh gives Extended E2E its Postgres and Redis, also while a
registry refuses the runner (GEL-752)."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import workflow_data
import yaml

SCRIPT = workflow_data.WORKFLOWS / 'scripts/start-databases.sh'

# Notes its calls; the registries REFUSED names (`hub` for an image name
# without one) give no image, and only an image pulled or tagged runs.
DOCKER = r'''#!/usr/bin/env python3
import os, sys
args = sys.argv[1:]
with open(os.environ['CALLS'], 'a') as calls:
    calls.write(' '.join(args) + '\n')
images = os.environ['CALLS'] + '.images'
def add(image):
    with open(images, 'a') as known:
        known.write(image + '\n')
if args[0] == 'pull':
    registry = args[-1].split('/')[0] if '/' in args[-1] else 'hub'
    if registry in os.environ['REFUSED'].split():
        sys.exit('Error response from daemon: error from registry: Data limit exceeded')
    add(args[-1])
elif args[0] == 'tag':
    add(args[2])
elif args[0] == 'run':
    if not set(open(images).read().split()) & set(args):
        sys.exit(f'no such image: {args}')
'''


def run_with_docker(refused, command, **env):
    """The command's result and its `docker run`s, while the registries
    `refused` names give no image."""
    with tempfile.TemporaryDirectory() as directory:
        folder = Path(directory)
        for name, text in {'docker': DOCKER, 'sleep': '#!/bin/sh\n'}.items():
            (folder / name).write_text(text)
            (folder / name).chmod(0o755)
        calls = folder / 'calls'
        result = subprocess.run(
            command, capture_output=True, text=True, timeout=60,
            env={**os.environ, 'PATH': f'{folder}:{os.environ["PATH"]}', 'CALLS': str(calls),
                 'REFUSED': refused, **env})
        return result, [call for call in calls.read_text().splitlines() if call.startswith('run ')]


class StartDatabasesTest(unittest.TestCase):
    def start(self, refused):
        return run_with_docker(refused, [SCRIPT])

    def test_one_refusing_registry_stops_neither_server(self):
        services = yaml.safe_load((workflow_data.ROOT / 'deploy/compose/compose.yaml').read_text())['services']
        for refused in ('', 'public.ecr.aws', 'hub'):
            with self.subTest(refused=refused):
                result, starts = self.start(refused)
                self.assertEqual(result.returncode, 0, result.stderr)
                postgres, redis = starts
                self.assertIn(f' {services["postgres"]["image"]} ', postgres)
                self.assertIn(' -p 127.0.0.1:5432:5432 ', postgres)
                self.assertTrue(redis.endswith(f' {services["redis"]["image"]}'), redis)
                self.assertIn(' -p 127.0.0.1:6379:6379 ', redis)

    def test_postgres_runs_in_memory_without_fsync(self):
        postgres = self.start('')[1][0]
        self.assertIn(' --tmpfs /var/lib/postgresql ', postgres)
        self.assertTrue(postgres.endswith(' -c fsync=off -c synchronous_commit=off -c full_page_writes=off'), postgres)

    def test_no_registry_left_fails_the_step(self):
        result, starts = self.start('hub public.ecr.aws')
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(starts, [])


if __name__ == '__main__':
    unittest.main()
