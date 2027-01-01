"""own-postgres.sh gives a test run its own servers (GEL-682)."""
import hashlib
import os
import pathlib
import re
import subprocess
import tempfile
import unittest

import workflow_data

ROOT = pathlib.Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.claude/skills/test-services/own-postgres.sh'

# Notes its calls and answers for the two servers; MinIO "runs" already.
DOCKER = '''#!/bin/sh
echo "$*" >> "$CALLS"
case "$*" in
  *"-d migrated") cat > "$CALLS.sql"; exit "${MIGRATING:-0}" ;;
esac
case "$1 $2" in
  "port gelabber-test-postgres-"*) echo 127.0.0.1:1111 ;;
  "port gelabber-test-redis-"*) echo 127.0.0.1:2222 ;;
esac
'''


class OwnTestServicesTest(unittest.TestCase):
    def run_script(self, *command, **env):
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
                env={**os.environ, 'PATH': f'{folder}:{os.environ["PATH"]}', 'CALLS': str(calls), **env})
            self.sql = (folder / 'calls.sql').read_text()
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

    def test_the_databases_of_the_tests_start_with_every_migration_as_sqlx_records_it(self):
        result, calls = self.run_script('true')
        self.assertEqual(result.returncode, 0, result.stderr)
        files = sorted((ROOT / 'backend/api/migrations').glob('*.sql'))
        recorded = re.findall(
            r"^;INSERT INTO _sqlx_migrations VALUES \((\d+), '(.*)', now\(\), true, '\\x(\w+)', 0\);$", self.sql, re.M)
        self.assertEqual(recorded, [
            (str(int(file.stem.split('_')[0])), file.stem.split('_', 1)[1].replace('_', ' '),
             hashlib.sha384(file.read_bytes()).hexdigest()) for file in files])
        for file in files:
            self.assertIn(file.read_text().rstrip('\n'), self.sql)
        self.assertTrue(any('RENAME TO template1' in call for call in calls))

    def test_a_failing_migration_leaves_the_template_alone_and_runs_the_command(self):
        result, calls = self.run_script('sh', '-c', 'echo ran', MIGRATING='3')
        self.assertEqual((result.returncode, result.stdout), (0, 'ran\n'), result.stderr)
        self.assertIn('the migrations failed', result.stderr)
        self.assertFalse(any('RENAME' in call for call in calls))

    def test_ci_copies_the_same_schema(self):
        # The template goes into the Postgres the tests use, before they run (GEL-789).
        steps = workflow_data.load('ci.yml')['jobs']['rust-test']['steps']
        runs = [str(step.get('run', '')) for step in steps]
        template = next(index for index, run in enumerate(runs) if 'backend/build/migrated-template.sh' in run)
        container = re.search(r'migrated-template\.sh (\S+)', runs[template]).group(1)
        script = '.github/workflows/scripts/start-databases.sh'
        self.assertIn(script, '\n'.join(runs[:template]))
        self.assertIn(f'docker run -d --name {container} -p 127.0.0.1:5432:5432',
                      (workflow_data.ROOT / script).read_text())
        self.assertLess(template, next(index for index, run in enumerate(runs) if 'nextest run' in run))

    def test_both_servers_go_when_the_command_fails(self):
        result, calls = self.run_script('sh', '-c', 'exit 7')
        self.assertEqual(result.returncode, 7, result.stderr)
        self.assertRegex(calls[-1], r'^rm -f gelabber-test-postgres-\S+ gelabber-test-redis-\S+$')


if __name__ == '__main__':
    unittest.main()
