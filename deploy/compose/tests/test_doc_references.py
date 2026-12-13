"""Pointers into the Markdown files lead somewhere (GEL-517).

Code, config and docs send readers to a Markdown file, often to a section of
it: `deploy/README.md ("Security")`, `(AGENTS.md, "Judgment")`,
`[guide](docs/x.md#setup)`. When a file or heading is renamed or deleted,
the pointer goes stale quietly; this test fails with the file that points.
"""
import functools
from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[3]

# A path to a Markdown file in this repository: under a top-level folder, or
# one of the root files.
PATH = re.compile(r'(?<![\w./@:-])((?:\.claude|\.github|\.impeccable|backend|deploy|desktop|docs|web)/[\w./-]*[\w-]\.md'
                  r'|(?:AGENTS|CLAUDE|CONTRIBUTING|PRODUCT|README|SECURITY)\.md)\b')
# A section cited after the path: `x.md ("A")`, `x.md, "A"`, `x.md "A"`.
SECTION = re.compile(r'(?<![\w./-])((?:[\w.-]+/)*[\w.-]+\.md)`?(?:,\s*|\s*\(\s*|\s+)"([^"]{2,80})"')
LINK = re.compile(r'\]\(([^)\s#]*[./][^)\s#]*)(?:#([^)\s]+))?\)')
COMMENT = re.compile(r'^\s*(?:#+|//[/!]?|\*|--)?\s?')

# Paths as test data, and paths of other projects.
NOT_POINTERS = {
    'deploy/compose/tests/test_affected_tests.py', 'deploy/compose/tests/test_changes.py',
    'deploy/compose/tests/test_e2e_jobs.py', 'deploy/compose/tests/test_edited_tests.py',
    'deploy/compose/tests/test_claude_stop_hook.py',
    'deploy/compose/tests/test_doc_references.py',
}
OTHER_PROJECTS = {('desktop/ui/src/platform/system_colors.rs', 'docs/theming.md')}  # Omarchy's
# Dated records and plans keep the sections they cited then.
RECORD = re.compile(r'docs/(?:v\d+\.\d+|review-)')


def tracked():
    out = subprocess.run(['git', 'ls-files'], cwd=ROOT, capture_output=True, text=True, check=True).stdout
    return [f for f in out.splitlines()
            if not f.startswith(('desktop/native/third_party/', '.github/release-notes/'))
            and not f.endswith(('package-lock.json', 'Cargo.lock'))]


def target(source, path):
    for base in (ROOT, (ROOT / source).parent):
        if (base / path).is_file():
            return base / path
    return None


@functools.cache
def headings(path):
    """Headings and bold lead-ins of a Markdown file, lower case, outside code blocks."""
    found, fence = [], False
    for line in path.read_text(errors='replace').splitlines():
        if line.lstrip().startswith('```'):
            fence = not fence
            continue
        if fence:
            continue
        if m := re.match(r'#{1,6}\s+(.*)', line):
            found.append(m.group(1).strip().strip('`').lower())
        found += [b.strip().rstrip(':.').lower() for b in re.findall(r'\*\*([^*]+)\*\*', line)]
    return tuple(found)


def anchor(heading):
    return re.sub(r'[^\w\- ]', '', heading).replace(' ', '-')


def problems(files, read):
    found = []
    for source in files:
        if source in NOT_POINTERS:
            continue
        try:
            text = read(source)
        except (UnicodeDecodeError, IsADirectoryError, FileNotFoundError):
            continue
        if source.endswith('.md'):
            for m in LINK.finditer(text):
                path, section = m.group(1), m.group(2)
                if re.match(r'\w+:', path):
                    continue
                hit = (ROOT / source).parent / path
                if not hit.exists():
                    found.append(f'{source}: link to {path}, which does not exist')
                elif section and hit.suffix == '.md' and section not in map(anchor, headings(hit)):
                    found.append(f'{source}: link to {path}#{section}, a heading it does not have')
        else:
            for m in PATH.finditer(text):
                if (source, m.group(1)) not in OTHER_PROJECTS and not target(source, m.group(1)):
                    found.append(f'{source}: names {m.group(1)}, which does not exist')
        if RECORD.match(source):
            continue
        # A citation may wrap across comment lines.
        flat = re.sub(r'\s+', ' ', ' '.join(COMMENT.sub('', line) for line in text.splitlines()))
        for m in SECTION.finditer(flat):
            path, section = m.group(1), m.group(2).strip()
            hit = target(source, path)
            if hit and not any(h.startswith(section.lower()) for h in headings(hit)):
                found.append(f'{source}: cites {path} "{section}", a section it does not have')
    return found


class DocReferencesTest(unittest.TestCase):
    def test_every_pointer_into_the_docs_resolves(self):
        found = problems(tracked(), lambda f: (ROOT / f).read_text())
        self.assertEqual(found, [], '\n' + '\n'.join(found) + '\nPoint at the file or heading that holds it now.')

    def test_finds_stale_paths_sections_and_links(self):
        files = {'a.rs': '// See AGENTS.md ("No such section") and docs/gone.md.\n'
                         '// deploy/README.md, "Security" is fine.',
                 'b.md': '[x](AGENTS.md#nope) [y](missing.md) [z](https://example.com/a.md) [i](16)\n'
                         'As AGENTS.md "Nowhere" says.'}
        found = problems(files, files.__getitem__)
        self.assertEqual(found, ['a.rs: names docs/gone.md, which does not exist',
                                 'a.rs: cites AGENTS.md "No such section", a section it does not have',
                                 'b.md: link to AGENTS.md#nope, a heading it does not have',
                                 'b.md: link to missing.md, which does not exist',
                                 'b.md: cites AGENTS.md "Nowhere", a section it does not have'])


if __name__ == '__main__':
    unittest.main()
