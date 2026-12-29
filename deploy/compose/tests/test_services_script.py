"""services.sh says when a service it started never gets ready (GEL-884)."""
import os
import pathlib
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.claude/skills/test-services/services.sh'


class ServicesScriptTest(unittest.TestCase):
    def test_a_minio_that_never_gets_healthy_is_named(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = pathlib.Path(directory)
            for name, code in {'docker': 0, 'curl': 7, 'sleep': 0}.items():
                (folder / name).write_text(f'#!/bin/sh\nexit {code}\n')
                (folder / name).chmod(0o755)
            result = subprocess.run(
                [SCRIPT], capture_output=True, text=True, timeout=60,
                env={**os.environ, 'PATH': f'{folder}:{os.environ["PATH"]}', 'SERVICES_MINIO_ONLY': '1'})
        self.assertIn('MinIO did not become healthy', result.stderr)
        # The environment still comes: most tests do without MinIO.
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('export DATABASE_URL=', result.stdout)


if __name__ == '__main__':
    unittest.main()
