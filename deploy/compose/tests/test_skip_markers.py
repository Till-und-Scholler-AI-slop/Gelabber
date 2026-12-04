"""Every skipped or ignored test says what ends the skip (GEL-517, formerly
prose in AGENTS.md "Tests"): the issue that ends it (`GEL-<n>`), the
workflow that runs it (`<name>.yml`), or the platform it is skipped on.

A skip because a tool or service is missing goes through the helper of its
language instead (`gelabber_testing::missing`, `prerequisites.py`,
`web/scripts/prerequisite.mjs`), which fails when `CI` is set. The reason may
stand on the marker's line or in a comment on the two lines above it.
"""
from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[3]

REASON = re.compile(r'GEL-[0-9]+|[\w-]+\.ya?ml\b|win32|darwin|Windows|macOS|Linux|linux')
MARKERS = {
    '.rs': re.compile(r'#\[ignore\b'),
    '.py': re.compile(r'@unittest\.skip|unittest\.skip(?:If|Unless)\(|\.skipTest\(|pytest\.mark\.skip'),
    '.js': re.compile(r'\b(?:it|test|describe|suite)\.(?:skip|todo|skipIf|runIf|fixme)\b|\{\s*skip\s*:|\bt\.skip\('),
}
for ending in ('.ts', '.tsx', '.mjs', '.cjs', '.jsx'):
    MARKERS[ending] = MARKERS['.js']

# Files that hold these markers as data: the detectors and their tests.
DATA = {
    '.github/workflows/scripts/edited_tests.py',
    'deploy/compose/tests/test_edited_tests.py',
    'deploy/compose/tests/prerequisites.py',
    'deploy/compose/tests/test_skip_markers.py',
}


def unexplained(path, text):
    """`path:line: text` for each skip marker without a reason nearby."""
    marker = MARKERS[Path(path).suffix]
    lines = text.splitlines()
    found = []
    for number, line in enumerate(lines, 1):
        if marker.search(line) and not REASON.search('\n'.join(lines[max(0, number - 3):number])):
            found.append(f'{path}:{number}: {line.strip()}')
    return found


def tracked():
    out = subprocess.run(['git', 'ls-files', '-z'], cwd=ROOT, capture_output=True, text=True, check=True).stdout
    return [path for path in out.split('\0')
            if Path(path).suffix in MARKERS and path not in DATA and '/node_modules/' not in path]


class SkipMarkersTest(unittest.TestCase):
    def test_every_skip_names_what_ends_it(self):
        found = []
        for path in tracked():
            file = ROOT / path
            if file.is_file():
                found += unexplained(path, file.read_text(errors='replace'))
        self.assertEqual(found, [], 'Name the issue that ends the skip (GEL-<n>), the workflow that runs '
                                    'the test (<name>.yml) or the platform; or skip through the '
                                    "language's prerequisite helper.")

    def test_detects_a_bare_skip(self):
        self.assertEqual(len(unexplained('a.rs', '#[test]\n#[ignore]\nfn slow() {}')), 1)
        self.assertEqual(unexplained('a.rs', '#[ignore = "runs in e2e-extended.yml (GEL-376)"]'), [])
        self.assertEqual(len(unexplained('a.test.ts', 'it.skip("flaky", () => {})')), 1)
        self.assertEqual(unexplained('a.test.ts', '// GEL-12: flaky on CI\nit.skip("x", () => {})'), [])
        self.assertEqual(unexplained('a.test.mjs', 'describe.skipIf(process.platform === "win32")'), [])
        self.assertEqual(len(unexplained('t.py', '    @unittest.skip("later")\n')), 1)


if __name__ == '__main__':
    unittest.main()
