"""Compatibility code that is due goes before its release.

AGENTS.md ("Judgment"): code kept for an older version names the
minor version that removes it, as `remove in vX.Y`. Once the workspace
version in backend/Cargo.toml reaches that minor version, the code is due,
and this test fails with its file and line. A release pull request bumps
that version and runs every CI area, so it stays red until the due code and
its tests are gone.
"""
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[3]
MARKER = re.compile(r'remove in v(\d+)\.(\d+)', re.IGNORECASE)
# The rule's own wording, the history of past releases and this test's
# examples are not markers.
NOT_MARKERS = (':(exclude)AGENTS.md', ':(exclude).claude/', ':(exclude).github/release-notes/',
               ':(exclude)deploy/compose/tests/test_compat_markers.py')


def workspace_minor(root):
    version = tomllib.loads((root / 'backend/Cargo.toml').read_text())['workspace']['package']['version']
    major, minor = version.split('.')[:2]
    return int(major), int(minor)


# A marker a comment wraps after `remove` or `remove in`: the rest opens the
# next line, after the comment's own leader (`//`, `///`, `*`, `#`).
WRAPPED = re.compile(r'\bremove(?: in)?\s*$', re.IGNORECASE)
LEADER = re.compile(r'^\s*(?:/{2,3}!?|\*|#|--)?\s*')


def due_markers(root, current):
    """`path:line: text` of every marker whose version is `current` or older,
    in tracked files and new files git does not ignore. A marker that wraps
    counts on its first line, with the next one joined."""
    found = subprocess.run(
        ['git', 'grep', '--untracked', '-I', '-n', '-i', '-E', r'remove in v[0-9]+\.[0-9]+|remove( in)?\s*$',
         '--', '.', *NOT_MARKERS],
        cwd=root, capture_output=True, text=True, check=False,
    )
    if found.returncode not in (0, 1):
        raise RuntimeError(found.stderr)
    due = []
    for line in found.stdout.splitlines():
        path, number, text = line.split(':', 2)
        if WRAPPED.search(text):
            lines = (root / path).read_text().splitlines()
            following = lines[int(number)] if int(number) < len(lines) else ''
            text = f'{text.rstrip()} {LEADER.sub("", following, count=1)}'
        for match in MARKER.finditer(text):
            if (int(match.group(1)), int(match.group(2))) <= current:
                due.append(f'{path}:{number}: {text.strip()}')
                break
    return due


# A server version gate is compatibility code by definition, so each call
# names the version that removes it (GEL-571). The definitions and the
# gates' own tests (desktop/client/src/version.rs, web test files) are exempt.
GATE_CALLS = r'serverAtLeast\(|(^|[^A-Za-z0-9_])at_least\('
GATE_HOMES = (':(exclude)desktop/client/src/version.rs',
              ':(exclude)web/src/*.test.ts', ':(exclude)web/src/*.test.tsx')
GATE_WINDOW = 6


def unmarked_gates(root):
    """`path:line: text` of every version gate call without `remove in vX.Y`
    on its line or in the GATE_WINDOW lines before it."""
    found = subprocess.run(
        ['git', 'grep', '--untracked', '-I', '-n', '-E', GATE_CALLS,
         '--', 'web/src', 'desktop', *GATE_HOMES],
        cwd=root, capture_output=True, text=True, check=False,
    )
    if found.returncode not in (0, 1):
        raise RuntimeError(found.stderr)
    unmarked = []
    for line in found.stdout.splitlines():
        path, number, text = line.split(':', 2)
        if 'function serverAtLeast(' in text:
            continue
        lines = (root / path).read_text().splitlines()
        end = int(number)
        if not any(MARKER.search(l) for l in lines[max(0, end - 1 - GATE_WINDOW):end]):
            unmarked.append(f'{path}:{number}: {text.strip()}')
    return unmarked


class CompatMarkers(unittest.TestCase):
    def test_every_version_gate_names_its_removal(self):
        unmarked = unmarked_gates(ROOT)
        self.assertEqual(
            unmarked, [],
            'a server version gate is compatibility code: say which servers it '
            f'serves and `remove in vX.Y` on its line or in the {GATE_WINDOW} '
            'lines before it (AGENTS.md, "Judgment"):\n' + '\n'.join(unmarked))

    def test_a_gate_without_a_marker_is_named(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(['git', 'init', '-q'], cwd=root, check=True)
            (root / 'web/src').mkdir(parents=True)
            (root / 'desktop/client/src').mkdir(parents=True)
            (root / 'web/src/serverVersion.ts').write_text('export function serverAtLeast(a, b) {}\n')
            (root / 'web/src/gate.test.ts').write_text('serverAtLeast(0, 1);\n')
            (root / 'web/src/send.ts').write_text(
                '// Servers before v0.18 do not (remove in v0.19).\n'
                'export const dedupes = () => serverAtLeast(0, 18);\n'
                + '\n' * GATE_WINDOW
                + 'export const later = () => serverAtLeast(0, 19);\n')
            (root / 'desktop/client/src/version.rs').write_text('pub fn at_least() {}\nat_least("0.1", 0, 1);\n')
            (root / 'desktop/client/src/outbox.rs').write_text(
                'let a = crate::version::at_least(&v, 0, 18);\n'
                'let b = not_at_least(&v);\n')
            self.assertEqual(unmarked_gates(root), [
                'desktop/client/src/outbox.rs:1: let a = crate::version::at_least(&v, 0, 18);',
                f'web/src/send.ts:{3 + GATE_WINDOW}: export const later = () => serverAtLeast(0, 19);',
            ])

    def test_no_compatibility_code_is_due(self):
        current = workspace_minor(ROOT)
        due = due_markers(ROOT, current)
        self.assertEqual(
            due, [],
            f'due in v{current[0]}.{current[1]}: remove this code and its tests '
            'in a pull request of its own:\n' + '\n'.join(due))

    def test_a_marker_is_due_from_its_minor_version_on(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(['git', 'init', '-q'], cwd=root, check=True)
            (root / 'AGENTS.md').write_text('remove in v0.1\n')
            (root / 'a.rs').write_text('// Remove in V0.14: old clients.\n// remove in v0.15\n')
            (root / 'b.ts').write_text('x();\n// for v0.12 servers, remove in v0.13.\n')
            (root / 'c.py').write_text('# remove in v1.0\n')
            (root / 'd.rs').write_text('/// along, so it refuses. Remove in\n/// v0.14.\nfn f() {}\n')
            (root / 'f.rs').write_text('/// Old servers send none (remove\n/// in v0.14).\n// what they remove\n// in v0 terms\n')
            (root / 'e.ts').write_text('/** Absent before v0.13 (remove in\n *  v0.15). */\n')
            self.assertEqual(due_markers(root, (0, 14)), [
                'a.rs:1: // Remove in V0.14: old clients.',
                'b.ts:2: // for v0.12 servers, remove in v0.13.',
                'd.rs:1: /// along, so it refuses. Remove in v0.14.',
                'f.rs:1: /// Old servers send none (remove in v0.14).',
            ])
            self.assertEqual(due_markers(root, (0, 13)), ['b.ts:2: // for v0.12 servers, remove in v0.13.'])


if __name__ == '__main__':
    unittest.main()
