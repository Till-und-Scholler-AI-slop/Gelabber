"""No test or script empties Redis (GEL-517, formerly prose in the backend's
REALTIME_DELIVERY.md and VOICE_LEASES.md): test runs, the E2E scenarios and
a developer's stack share one Redis, so each removes only the keys it made."""
from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[3]
FLUSH = re.compile(r'(?i)["\'\[]\s*flush(?:all|db)\b|\.flush(?:all|db)\s*\(|redis-cli\b.*\bflush(?:all|db)\b')


def flushes(files, read):
    return [f'{name}:{number}' for name in files
            for number, line in enumerate(read(name).splitlines(), 1) if FLUSH.search(line)]


class SharedRedisTest(unittest.TestCase):
    def test_nothing_flushes_redis(self):
        out = subprocess.run(['git', 'ls-files', 'backend', 'web/scripts', 'web/src', 'desktop', 'deploy', '.github'],
                             cwd=ROOT, capture_output=True, text=True, check=True).stdout
        files = [f for f in out.splitlines() if f.endswith(('.rs', '.mjs', '.js', '.ts', '.py', '.sh', '.yml'))
                 and f != 'deploy/compose/tests/test_shared_redis.py' and not f.startswith('desktop/native/third_party/')]
        found = flushes(files, lambda f: (ROOT / f).read_text(errors='replace'))
        self.assertEqual(found, [], 'Delete only the keys the test made: ' + ', '.join(found))

    def test_finds_a_flush_in_each_language(self):
        files = {'a.rs': 'redis::cmd("FLUSHALL").query_async(&mut c)', 'b.mjs': 'await redis.flushdb();',
                 'c.sh': 'redis-cli -p 6379 FLUSHALL', 'd.mjs': '// No FLUSHALL/FLUSHDB/global keys.'}
        self.assertEqual(flushes(files, files.__getitem__), ['a.rs:1', 'b.mjs:1', 'c.sh:1'])


if __name__ == '__main__':
    unittest.main()
