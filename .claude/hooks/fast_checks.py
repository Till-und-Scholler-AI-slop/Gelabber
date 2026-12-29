#!/usr/bin/env python3
"""Stop hook: runs the fast checks of the areas with uncommitted or unpushed
changes before Claude ends its turn. Exit code 2 sends Claude back to fix
what failed (stderr shows why), once: when Claude stops again right after
(`stop_hook_active`), it may stop, and the person sees what still fails.
Checks whose tools are missing are skipped, and the slow ones (clippy, test
suites) stay with CI and AGENTS.md.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

TAIL = 60  # lines of output per failed check


def run(args, cwd, timeout=300):
    try:
        result = subprocess.run(args, cwd=cwd, capture_output=True, text=True, timeout=timeout)
    except (OSError, subprocess.SubprocessError) as error:
        return None, str(error)
    return result.returncode, (result.stdout + result.stderr).strip()


def changed_files(root):
    """Paths changed in the working tree, staged, untracked or in commits no remote has."""
    paths = set()
    # -z: without it git quotes a path with an umlaut, and no such file exists.
    for args in (['git', 'diff', '-z', '--name-only', 'HEAD'],
                 ['git', 'ls-files', '-z', '--others', '--exclude-standard'],
                 ['git', 'log', '-z', '--name-only', '--format=', 'HEAD', '--not', '--remotes']):
        code, out = run(args, root, timeout=30)
        if code == 0:
            paths.update(path for path in out.split('\0') if path)
    return sorted(paths)


def checks(root, paths):
    """(name, command, working directory) of each check the changed paths need."""
    found = []
    has_rustfmt = (any(p.endswith('.rs') for p in paths) and shutil.which('cargo')
                   and run(['cargo', 'fmt', '--version'], root, 30)[0] == 0)
    for workspace in ('backend', 'desktop'):
        if has_rustfmt and any(p.startswith(workspace + '/') and p.endswith('.rs') for p in paths):
            found.append((f'{workspace}: cargo fmt',
                          ['cargo', 'fmt', '--manifest-path', f'{workspace}/Cargo.toml', '--all', '--', '--check', '--color', 'never'],
                          root))
    web = root / 'web'
    scripts = [p[len('web/'):] for p in paths
               if p.startswith('web/') and p.endswith(('.ts', '.tsx', '.js', '.mjs', '.cjs', '.jsx'))]
    if scripts and (web / 'node_modules').is_dir() and shutil.which('node'):
        found.append(('web: eslint',
                      ['node', '--require', './eslint-ts6-register.cjs', './node_modules/eslint/bin/eslint.js',
                       '--cache', '--cache-strategy', 'content', '--cache-location', 'node_modules/.cache/.eslintcache',
                       '--no-warn-ignored', *scripts], web))
        if any(p.endswith(('.ts', '.tsx')) for p in scripts):
            found.append(('web: tsc', ['node', './node_modules/typescript/bin/tsc', '--noEmit'], web))
    if any(p.startswith('.github/workflows/') for p in paths):
        found.append(('workflows: action pins',
                      [sys.executable, '-m', 'unittest', '-q', 'test_workflow_pins'],
                      root / 'deploy/compose/tests'))
    return found


def fingerprint(root, paths):
    # HEAD covers clean dependencies. Hash dirty files too, including config
    # and untracked inputs. Never share successful runs across worktrees.
    code, info = run(['git', 'rev-parse', '--absolute-git-dir', 'HEAD'], root)
    if code or not paths:
        return None, None
    directory, head = info.splitlines()
    digest = hashlib.sha256(head.encode())
    digest.update(Path(__file__).read_bytes())
    for name in paths:
        path = root / name
        if not path.is_file():
            return None, None
        digest.update(os.fsencode(name) + b'\0')
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    for tool in ('node', 'cargo', 'rustfmt'):
        binary = shutil.which(tool)
        digest.update(str((binary, Path(binary).stat().st_mtime_ns if binary else None)).encode())
    modules = root / 'web/node_modules'
    digest.update(str(modules.stat().st_mtime_ns if modules.is_dir() else None).encode())
    return Path(directory) / 'gelabber-fast-checks', digest.hexdigest()


def main():
    try:
        data = json.load(sys.stdin)
    except ValueError:
        data = {}
    retried = isinstance(data, dict) and bool(data.get('stop_hook_active'))
    root = Path(os.environ.get('CLAUDE_PROJECT_DIR') or '.').resolve()
    failures = []
    paths = changed_files(root)
    try:
        cache, key = fingerprint(root, paths)
        if cache and cache.exists() and cache.read_text() == key:
            return 0
    except OSError:
        cache = None
    selected = checks(root, [p for p in paths if (root / p).exists()])
    if any(p.endswith('.rs') for p in paths) and not any('cargo fmt' in name for name, _, _ in selected):
        cache = None
    for name, args, cwd in selected:
        code, out = run(args, cwd)
        if code is None:
            cache = None
            continue  # the tool could not start: not this change's fault
        if code != 0:
            failures.append(f'## {name} failed: {" ".join(args)} (in {cwd.relative_to(root) or "."})\n'
                            + '\n'.join(out.splitlines()[-TAIL:]))
    if not failures:
        if cache:
            try:
                cache.write_text(key)
            except OSError:
                pass  # The cache is optional.
        return 0
    if retried:
        # Claude was sent back once; a failure it could not fix must not loop.
        # systemMessage shows the person what still fails (stderr on exit 0
        # reaches neither them nor Claude).
        print(json.dumps({'systemMessage': 'Fast checks still fail after one retry '
                          '(.claude/hooks/fast_checks.py):\n\n' + '\n\n'.join(failures)}))
        return 0
    print('Fast checks failed on your changes; fix them before you finish '
          '(.claude/hooks/fast_checks.py):\n\n' + '\n\n'.join(failures), file=sys.stderr)
    return 2


if __name__ == '__main__':
    sys.exit(main())
