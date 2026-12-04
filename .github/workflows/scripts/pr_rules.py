"""Checks a pull request of this repository against the branch rules
(GEL-517): the branch name says the kind of work and its Linear issue, the
description links that issue, work goes to a version branch rather than
`main`, and nothing but the release goes into `main` while a release merged
there is not tagged yet.

Run by ci.yml's `pr-rules` job for pull requests from this repository (forks
keep their own branch names). The description is read from the API, not the
event, so a re-run after an edit sees the new text. Prints each problem as an
error annotation and exits 1 when there is one.
"""
import json
import os
import re
import subprocess
import sys
import urllib.request

WORK = re.compile(r'(?P<type>feature|fix|docs|ci|refactor|chore)/gel-(?P<issue>[0-9]+)-[a-z0-9]+(?:-[a-z0-9]+)*')
RELEASE = re.compile(r'release/v[0-9]+\.[0-9]+\.[0-9]+')
HOTFIX = re.compile(r'hotfix/v[0-9]+\.[0-9]+\.[0-9]+-[a-z0-9]+(?:-[a-z0-9]+)*')
SYNC = re.compile(r'sync/main-into-(?P<line>v[0-9]+\.[0-9]+)')
VERSION_BRANCH = re.compile(r'v[0-9]+\.[0-9]+')
# GitHub's subject for the merge of a release pull request into main.
RELEASE_MERGE = re.compile(r'Merge pull request #[0-9]+ from [^/\s]+/release/(?P<tag>v[0-9]+\.[0-9]+\.[0-9]+)')

NAMES = ('<type>/gel-<n>-<short-description> with type feature, fix, docs, ci, refactor or chore '
         '(e.g. fix/gel-21-edit-under-block), release/vX.Y.Z, hotfix/vX.Y.Z-<short-description> '
         'or sync/main-into-vX.Y')


def problems(head, base, body, pending_release=None):
    """What breaks the rules, as sentences; empty when nothing does.

    pending_release: the tag of a release merged into `main` that is not
    tagged yet, when `base` is main."""
    if head.startswith('dependabot/'):
        return []  # Dependabot's own names; its pull requests are never merged.
    found = []
    work = WORK.fullmatch(head)
    if not (work or RELEASE.fullmatch(head) or HOTFIX.fullmatch(head) or SYNC.fullmatch(head)):
        found.append(f"Branch '{head}' does not follow the naming rule: {NAMES}. Without a Linear "
                     'issue, open one first. A branch cannot be renamed in a pull request: push it '
                     'under the new name and open a new pull request.')
    if work:
        issue = f"GEL-{work['issue']}"
        if not re.search(rf'(?i)\b(fixes|part of)\s+{issue}\b', body or ''):
            found.append(f"The description links no issue: add 'Fixes {issue}' (or 'Part of {issue}' "
                         'when the pull request should not close it), then re-run this job.')
        if base == 'main':
            found.append('Work goes to the development line (the newest origin/v* branch), not main; '
                         'only release/ and hotfix/ branches target main. Change the base branch.')
    sync = SYNC.fullmatch(head)
    if sync and base != sync['line']:
        found.append(f"'{head}' brings main into {sync['line']}, but the pull request targets '{base}'.")
    if (RELEASE.fullmatch(head) or HOTFIX.fullmatch(head)) and base != 'main':
        found.append(f"A release or hotfix branch targets main, not '{base}'.")
    if base == 'main' and pending_release and head != f'release/{pending_release}':
        found.append(f'main holds release {pending_release}, which is not tagged yet: nothing else is '
                     'merged into main until it is out. Re-run this job after the release.')
    return found


def git(*args):
    return subprocess.run(['git', *args], capture_output=True, text=True, check=True).stdout.strip()


def pending_release(base_head_subject, tag_exists):
    """The tag of the release that main's head merged, while it does not exist."""
    merge = RELEASE_MERGE.match(base_head_subject or '')
    if merge and not tag_exists(merge['tag']):
        return merge['tag']
    return None


def tag_exists(tag):
    return bool(git('ls-remote', '--tags', 'origin', f'refs/tags/{tag}'))


def description(repository, number, token):
    request = urllib.request.Request(f'https://api.github.com/repos/{repository}/pulls/{number}',
                                     headers={'Authorization': f'Bearer {token}',
                                              'Accept': 'application/vnd.github+json'})
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response).get('body') or ''


def main():
    head, base = os.environ['HEAD_REF'], os.environ['BASE_REF']
    body = description(os.environ['GITHUB_REPOSITORY'], os.environ['PR_NUMBER'], os.environ['GH_TOKEN'])
    pending = None
    if base == 'main':
        # The checkout is the merge commit; its first parent is main's head.
        pending = pending_release(git('log', '-1', '--format=%s', 'HEAD^1'), tag_exists)
    found = problems(head, base, body, pending)
    for problem in found:
        print(f'::error::{problem}')
    if not found:
        print(f"'{head}' into '{base}': branch name, base and issue link follow the rules.")
    return 1 if found else 0


if __name__ == '__main__':
    sys.exit(main())
