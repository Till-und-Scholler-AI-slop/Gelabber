"""Each migration has a version number of its own.

sqlx takes a migration's version from the number its file name starts with.
Two pull requests that each add the next free number pass CI alone; merged
one after the other, both files land on the development line, every
`#[sqlx::test]` fails with `Key (version)=(72) already exists` and the API
does not start (GEL-616, GEL-622). This test names the clash.
"""
from collections import defaultdict
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[3]
MIGRATIONS = ROOT / 'backend/api/migrations'
NAME = re.compile(r'(\d+)_[\w-]+\.sql')


def clashes(names):
    """Version → file names, for every version more than one file has."""
    by_version = defaultdict(list)
    for name in names:
        match = NAME.fullmatch(name)
        if match:
            by_version[int(match.group(1))].append(name)
    return {version: sorted(files) for version, files in by_version.items() if len(files) > 1}


class MigrationNumbers(unittest.TestCase):
    def test_no_two_migrations_share_a_version(self):
        names = [path.name for path in MIGRATIONS.glob('*.sql')]
        self.assertGreater(len(names), 70)
        found = clashes(names)
        self.assertEqual(found, {}, 'migrations share a version; give the one merged later the '
                         f'next free number and check that nothing names the old one: {found}')

    def test_a_clash_is_found_whatever_the_padding(self):
        self.assertEqual(clashes(['0072_ban_reason.sql', '72_message_flags.sql', '0073_x.sql']),
                         {72: ['0072_ban_reason.sql', '72_message_flags.sql']})
        self.assertEqual(clashes(['0071_a.sql', '0072_b.sql', 'README.md']), {})


if __name__ == '__main__':
    unittest.main()
