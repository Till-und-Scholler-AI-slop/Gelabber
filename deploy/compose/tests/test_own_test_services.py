"""own-postgres.sh gives a test run its own servers (GEL-682)."""
import os
import pathlib
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.claude/skills/test-services/own-postgres.sh'

# Notes its calls and answers for the two servers; MinIO "runs" already.
DOCKER = '''#!/bin/sh
echo "$*" >> "$CALLS"
case "$1 $2" in
  "port gelabber-test-postgres-"*) echo 127.0.0.1:1111 ;;
  "port gelabber-test-redis-"*) echo 127.0.0.1:2222 ;;
esac
'''


class OwnTestServicesTest(unittest.TestCase):
    def run_script(self, *command):
        with tempfile.TemporaryDirectory() as directory:
            folder = pathlib.Path(directory)
            for name, text in {
                'docker': DOCKER,
                'curl': '#!/bin/sh\n',
                'flock': '#!/bin/sh\nshift 2\nexec "$@"\n',
            }.items():
                (folder / name).write_text(text)
                (folder / name).chmod(0o755)
            calls = folder / 'calls'
            result = subprocess.run(
                [SCRIPT, *command], capture_output=True, text=True, timeout=60,
                env={**os.environ, 'PATH': f'{folder}:{os.environ["PATH"]}', 'CALLS': str(calls)})
            return result, calls.read_text().splitlines()

    def test_a_run_gets_its_own_postgres_and_redis_of_the_deployments_images(self):
        compose = (ROOT / 'deploy/compose/compose.yaml').read_text()
        result, calls = self.run_script('sh', '-c', 'echo "$DATABASE_URL $REDIS_URL"')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.strip(),
            'postgres://gelabber:gelabber@127.0.0.1:1111/gelabber redis://127.0.0.1:2222')
        starts = [call for call in calls if call.startswith('run ')]
        self.assertEqual(len(starts), 2)
        for service in ('postgres', 'redis'):
            image = compose.split(f'image: {service}:')[1].split()[0]
            self.assertEqual(sum(f' {service}:{image} ' in call for call in starts), 1, starts)

    def test_both_servers_go_when_the_command_fails(self):
        result, calls = self.run_script('sh', '-c', 'exit 7')
        self.assertEqual(result.returncode, 7, result.stderr)
        self.assertRegex(calls[-1], r'^rm -f gelabber-test-postgres-\S+ gelabber-test-redis-\S+$')


if __name__ == '__main__':
    unittest.main()
