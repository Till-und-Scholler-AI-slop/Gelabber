---
name: release
description: Prepare and ship a Gelabber release vX.Y.Z from the development line to main, then complete the Linear milestone and open the next line.
disable-model-invocation: true
---

# Release vX.Y.Z

`pr-rules` (`.github/workflows/scripts/pr_rules.py`) checks the branch
names, their bases and that nothing else goes into `main` until the release
is tagged. This is the order of the work; check each step's result before
the next one. A hotfix of the shipped line is a pull request from
`hotfix/vX.Y.Z-<what>` to `main`; then `main` goes into the development
line by a pull request that keeps the hotfix commits.

1. **Scope.** The Linear milestone vX.Y.Z has no open issue that should
   ship; move the rest to the next milestone. CI on the development line's head is
   green. Verify a green full Extended E2E run for that exact head. Dispatch
   it on vX.Y with quick disabled if the nightly run tested an older commit.
   The short push checks cover only Chromium core and the native client. Compatibility code due in vX.Y fails
   `deploy/compose/tests/test_compat_markers.py` once the version is
   bumped; remove it with its tests in a pull request of its own to the
   development line first.
2. **Branch.** `release/vX.Y.Z` from the development line, then
   `git merge origin/main`, so hotfixes on `main` stay in.
3. **Version.** `.claude/skills/release/bump_version.py X.Y.Z --dry-run`
   shows the diff, then `.claude/skills/release/bump_version.py X.Y.Z` sets
   it in every file that carries it (workspace manifests and lock files,
   `web/src/version.ts`, the image tags in `deploy/compose/compose.yaml`,
   `deploy/README.md`). It writes nothing if a file is not where it
   expects; fix that file or the script's `SITES`, not the files by hand.
   Set every `target-branch` in `.github/dependabot.yml` to `vX.(Y+1)`, the
   line cut from `main` after this release: Dependabot reads the file on
   `main` only. Then
   `PYTHONPATH=~/.cache/gelabber-pyyaml python3 -m unittest discover -s deploy/compose/tests`
   with the PyYAML that `deploy/compose/tests/requirements.txt` pins (it
   checks that the versions agree).
4. **Notes.** `.github/release-notes/vX.Y.Z.md`, short, in the shape of
   `v0.12.0.md` (notes before it are longer and follow an older shape):
   - `# Gelabber vX.Y.Z`, then two or three sentences on what the release
     is about, with the upgrade risk in bold (migrations, backup).
   - `## Changes`: one line per change, grouped under a few bold topics,
     saying what changed for people using it and ending with its PRs and
     Linear IDs, e.g. `#651 (GEL-27)`. A change without a PR names its
     commit. The detail stays in the PR.
   - `## Upgrade notes`: the versions it upgrades from in one step (the
     previous minor version, see `deploy/README.md` "Supported upgrades"),
     backup, migrations by number, new or changed `.env` variables, image
     pins, rollback, order (server, then clients) and what breaks older
     clients.
   - A last line linking the compare view `vPREV...vX.Y.Z`.

   Then the members' notes: a first entry `{"version": "X.Y.Z", "de": …,
   "en": …}` in `web/src/whatsNew/notes.json`, two to five sentences per
   language on what changed for members, with "du" in German, and nothing
   about operators, CI or the repository. Both clients show it after the
   update, and the desktop update banner shows it before the restart. A
   release that changes nothing members notice gets no entry and no notice.

   The notes describe what ships. Pending tests and follow-ups go into
   Linear issues; the notes have no "Open" section. Source:
   `git log --first-parent --format='%h %s' <last tag>..HEAD`. Check the
   upgrade traps that came up before: image pins that must move together,
   new required `.env` variables, and migrations that cannot be undone.
5. **Pull request** `release: vX.Y.Z` to `main`. A maintainer merges it once
   `ci-ok` is green; no second approval is needed. Extended E2E runs on it by
   itself; a red run there is understood before the merge. **Merging it deploys
   production:** `release.yml` moves `latest` and the server's Watchtower
   pulls it. So the merge needs an explicit go from a maintainer, never only
   an agent's decision, and before it the operator takes a backup
   (`deploy/backup.sh`, see `deploy/README.md` "Backup") or pauses
   Watchtower. With a migration in the notes, rollback is only through that
   backup. Until the release is out, nothing else is merged into `main`.
6. **After the merge** the chain runs by itself: CI (push) on `main`, then
   "Publish app images", then `release.yml`, which tags, publishes and starts
   `desktop-release.yml` for the tag. That run signs and attaches the apps
   the release PR's CI packaged (its job "Packages of the release's pull
   request" names the run); if `main` moved or the packages expired after 14
   days, it builds them again, which takes about 16 minutes more. The release becomes "Latest" only
   when that run's `mark-latest` job has attached the apps: until then the
   installed apps and the web's download links keep the previous one. If the
   desktop run fails, fix it and run it again for the tag. Watch it with
   `gh run list --branch main --limit 5`. If CI on the release commit was
   cancelled, re-run it on `main`'s head. `release.yml` by hand
   (`-f tag=vX.Y.Z -f image_run_id=<publish run>`) only repairs a release.
   Never `gh release create`.
7. **Desktop packages.** The pacman repository job publishes to GitHub
   Pages without an approval. The `libwebrtc-packages` and `build-deps` releases stay
   pre-releases: as "Latest", the apps' updater and the web client's
   download links would point at them.
8. **Planning.** In Linear, complete the milestone, move its open issues to
   the next one, and write the next milestone's goal if it has none.
9. **Sync**, only after a hotfix or patch release: `main` into the development
   line, by a pull request from `sync/main-into-<that line>` that is merged
   with a merge commit, to keep the release commits. A line cut from `main`
   after the release (step 10) has them already.
10. **Next line.** Once `vX.(Y+1)` is cut from `main`, the upgrade test
    (`backend/api/tests/upgrade.rs`) starts from vX.Y.Z's schema there. If
    the release shipped a migration that changes a table or column its
    `ROWS` write, the test fails on the new line and no pull request to it
    gets a green `ci-ok` (GEL-504). See it on `main` before the cut:
    `UPGRADE_FROM=vX.Y.Z UPGRADE_FROM_MIGRATION=<its highest migration> sh backend/build/run-native-ci.sh nextest run --locked -p gelabber-api --test integration -E 'test(/^upgrade::/)'`.
    Then the new line's first pull request brings `ROWS` and the
    expectations to vX.Y.Z's schema and removes tests of the step before it.

Tell the person what operators have to do from the notes' upgrade section.
