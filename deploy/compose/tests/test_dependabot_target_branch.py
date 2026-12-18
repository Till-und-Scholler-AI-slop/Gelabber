"""Dependabot reads .github/dependabot.yml on main only, and its version
updates go to target-branch (GEL-644). Once a release puts the file on main,
the development line is the one cut from main after that release: vX.(Y+1)
for server version X.Y.Z. The release that bumps the version moves
target-branch with it (.claude/skills/release/SKILL.md, step Version)."""
import json
from pathlib import Path
import re
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[3]


def next_line():
    version = json.loads((ROOT / 'web/package.json').read_text())['version']
    major, minor = re.match(r'(\d+)\.(\d+)\.', version).groups()
    return f'v{major}.{int(minor) + 1}'


class DependabotTargetBranch(unittest.TestCase):
    def test_every_update_targets_the_line_after_the_server_version(self):
        config = yaml.safe_load((ROOT / '.github/dependabot.yml').read_text())
        expected = next_line()
        for update in config['updates']:
            with self.subTest(update['package-ecosystem']):
                self.assertEqual(update.get('target-branch'), expected,
                                 f'set target-branch: {expected} in .github/dependabot.yml, the line '
                                 'cut from main after the release of the version in web/package.json')


if __name__ == '__main__':
    unittest.main()
