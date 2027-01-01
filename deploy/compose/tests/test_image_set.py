"""Mocked workflow/registry regressions; no GHCR publication or Docker runtime."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import yaml

from script_module import load_script
import workflow_data

ROOT = Path(__file__).resolve().parents[3]
m = load_script('image_set', ROOT / '.github/workflows/scripts/image_set.py')
SHA = 'a' * 40
DIGEST = 'sha256:' + 'b' * 64
OTHER = 'sha256:' + 'c' * 64
REPO = 'owner/gelabber'


def ci(**changes):
    record = dict(head_sha=SHA, head_branch='main', event='push', status='completed',
                  conclusion='success', path='.github/workflows/ci.yml',
                  repository={'full_name': REPO}, head_repository={'full_name': REPO})
    return {**record, **changes}


def aliased(calls):
    """The images a run's docker calls gave a `latest` tag."""
    return {call[-2].removesuffix(':latest') for call in calls
            if call[0] == 'docker' and call[-2].endswith(':latest')}


def every_image():
    """The images of the image set in the working directory."""
    manifest = json.loads(Path('image-set.json').read_text())
    return {item['image'] for item in (*manifest['images'].values(), manifest['minio'])}


class Gates(unittest.TestCase):
    def test_the_minio_pin_is_the_release_compose_starts(self):
        # Another tag here would only fail while a release waits for the image.
        compose = yaml.safe_load((ROOT / 'deploy/compose/compose.yaml').read_text())
        self.assertEqual(compose['services']['minio']['image'].removesuffix('}').rpartition(':')[2], m.MINIO_PIN)

    def test_ci_caddy_uses_compose_pin_and_checks_downloaded_version(self):
        compose = yaml.safe_load((ROOT / 'deploy/compose/compose.yaml').read_text())
        version = re.fullmatch(r'caddy:(.+)-alpine', compose['services']['proxy']['image']).group(1)
        step = next(step for step in workflow_data.load('ci.yml')['jobs']['deploy']['steps']
                    if 'CADDY_VERSION' in step.get('env', {}))
        install = step['run']
        self.assertEqual(str(step['env']['CADDY_VERSION']), version)
        # The download API can return a newer version despite its version query.
        # Use the exact upstream release asset and verify the installed binary.
        self.assertIn('/releases/download/v${CADDY_VERSION}/caddy_${CADDY_VERSION}_linux_amd64.tar.gz', install)
        self.assertNotIn('caddyserver.com/api/download', install)
        # The installed binary's own version is compared, on one line.
        self.assertRegex(install, r'\$\(caddy version[^\n]*= "v\$\{CADDY_VERSION\}"')

    def test_exact_success(self):
        m.check_ci(ci(), SHA, REPO)

    def test_failed_pending_foreign_or_wrong_sha_ci(self):
        for changes in ({'conclusion': 'failure'}, {'conclusion': 'cancelled'},
                        {'status': 'in_progress'}, {'head_sha': 'd' * 40},
                        {'event': 'pull_request'}, {'head_branch': 'feature'},
                        {'path': '.github/workflows/other.yml'},
                        {'head_repository': {'full_name': 'foreign/fork'}}):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                m.check_ci(ci(**changes), SHA, REPO)

    def test_unchanged_version_or_obsolete_main_not_promoted(self):
        self.assertFalse(m.promotion_allowed(SHA, SHA, 'd' * 40))
        self.assertFalse(m.promotion_allowed(SHA, 'd' * 40, None))
        self.assertTrue(m.promotion_allowed(SHA, SHA, SHA))
        self.assertTrue(m.promotion_allowed(SHA, SHA, None))

    def test_registry_errors_fail_closed(self):
        for message in ('unauthorized', 'timeout', 'repository not found'):
            with patch.object(m.subprocess, 'run', return_value=subprocess.CompletedProcess([], 1, '', message)):
                with self.assertRaises(RuntimeError):
                    m.registry_digest('image:version')
        with patch.object(m.subprocess, 'run', return_value=subprocess.CompletedProcess([], 1, '', 'manifest unknown')):
            self.assertIsNone(m.registry_digest('image:version'))
        with patch.object(m.subprocess, 'run', return_value=subprocess.CompletedProcess([], 1, '', 'ERROR: image:version: not found\n')):
            self.assertIsNone(m.registry_digest('image:version'))

    def test_different_release_digest_refused(self):
        for revision in ('d' * 40, ''):
            with patch.object(m, 'registry_digest', return_value=OTHER), \
                    patch.object(m, 'registry_revision', return_value=revision), self.assertRaises(ValueError):
                m.preflight({'api': {'image': 'image', 'digest': DIGEST, 'revision': SHA}}, 'v0.2.4')

    def test_only_version_releases_start_the_desktop_build(self):
        # Publishing the build-deps mirror release once ran the whole desktop build.
        jobs = workflow_data.load('desktop-release.yml')['jobs']
        for job in ('candidate', 'build'):
            with self.subTest(job=job):
                self.assertEqual(jobs[job]['if'], "github.event_name != 'release' || "
                                 "startsWith(github.event.release.tag_name, 'v')")

class Promotion(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.old = os.getcwd()
        os.chdir(self.tmp.name)
        Path('backend').mkdir()
        Path('backend/Cargo.toml').write_text('[workspace.package]\nversion="0.2.4"\n')
        Path('digests').mkdir()
        self.images = {}
        for name in m.SERVICES:
            item = dict(image=f'ghcr.io/{REPO}/{name}', digest=DIGEST, revision=SHA, tag='sha-build')
            self.images[name] = item
            Path(f'digests/{name}.json').write_text(json.dumps(item))
        self.env = patch.dict(os.environ, GITHUB_REPOSITORY=REPO, SOURCE_SHA=SHA,
                              CI_RUN_ID='1', GITHUB_RUN_ID='2')
        self.env.start()
        self.api = patch.object(m, 'api', side_effect=lambda path: ci() if path.startswith('actions/') else {'object': {'sha': SHA}})
        self.api.start()
        # The MinIO tag's build: test_minio_source.py tests the waiting itself.
        self.waited = []
        self.minio = [patch.object(m.minio_source, 'source', side_effect=lambda name, rev='HEAD': f'{name}-sources'),
                      patch.object(m.minio_source, 'main_head', return_value='main-head'),
                      patch.object(m.minio_source, 'wait_for',
                                   side_effect=lambda ref, tree: self.waited.append((ref, tree)) or DIGEST)]
        for patcher in self.minio:
            patcher.start()

    def tearDown(self):
        for patcher in self.minio:
            patcher.stop()
        self.api.stop()
        self.env.stop()
        os.chdir(self.old)
        self.tmp.cleanup()

    def test_shipped_version_only_records_candidate(self):
        with patch.object(m, 'tag_sha', return_value='d' * 40), patch.object(m, 'registry_digest', return_value=DIGEST), patch.object(m, 'run') as writes:
            m.promote()
            writes.assert_not_called()
        manifest = json.loads(Path('image-set.json').read_text())
        self.assertFalse(manifest['promoted'])
        self.assertEqual(manifest['revision'], SHA)
        env = Path('image-set.env').read_text()
        self.assertEqual(env.count('@sha256:'), 4)

    def test_failure_does_not_write_any_release_tags(self):
        with patch.object(m, 'api', return_value=ci(conclusion='failure')), patch.object(m, 'run') as writes:
            with self.assertRaises(ValueError):
                m.promote()
            writes.assert_not_called()
        self.assertFalse(Path('image-set.json').exists())

    def test_preflight_whole_set_before_any_write(self):
        def digest(ref):
            return OTHER if ref.endswith('/media:v0.2.4') else DIGEST
        with patch.object(m, 'tag_sha', return_value=None), patch.object(m, 'registry_digest', side_effect=digest), \
                patch.object(m, 'registry_revision', return_value='d' * 40), patch.object(m, 'run') as writes:
            with self.assertRaises(ValueError):
                m.promote()
            writes.assert_not_called()

    def test_a_rerun_keeps_what_an_earlier_attempt_published_from_this_commit(self):
        """GEL-1101: the web image built again differs when the last releases'
        files could not be fetched this time."""
        registry = {f'ghcr.io/{REPO}/{name}:sha-build': DIGEST for name in m.SERVICES}
        registry[f'ghcr.io/{REPO}/web:v0.2.4'] = OTHER

        def docker(*args):
            if args[3] == 'inspect':
                self.assertEqual(args[4], f'ghcr.io/{REPO}/web@{OTHER}')
                return SHA
            registry[args[-2]] = args[-1].rpartition('@')[2]
        with patch.object(m, 'tag_sha', return_value=SHA), patch.object(m, 'registry_digest', side_effect=registry.get), \
                patch.object(m, 'run', side_effect=docker):
            m.promote()
        published = {name: registry[f'ghcr.io/{REPO}/{name}:v0.2.4'] for name in m.SERVICES}
        self.assertEqual(published, {'api': DIGEST, 'web': OTHER, 'media': DIGEST})
        # What is released is what the set records.
        images = json.loads(Path('image-set.json').read_text())['images']
        self.assertEqual({name: item['digest'] for name, item in images.items()}, published)

    def test_successful_set_preserves_exact_digest(self):
        with patch.object(m, 'tag_sha', return_value=None), patch.object(m, 'registry_digest', return_value=DIGEST), patch.object(m, 'run') as writes:
            m.promote()
            self.assertEqual(writes.call_count, 3)
            for call in writes.call_args_list:
                self.assertIn('--prefer-index=false', call.args)
                self.assertTrue(call.args[-1].endswith('@' + DIGEST))
        self.assertTrue(json.loads(Path('image-set.json').read_text())['promoted'])

    def test_release_refuses_candidate_before_external_write(self):
        Path('image-set.json').write_text(json.dumps(dict(promoted=False, revision=SHA, version='v0.2.4')))
        with patch.dict(os.environ, RELEASE_TAG='v0.2.4'), patch.object(m, 'run') as writes:
            with self.assertRaises(ValueError):
                m.release()
            writes.assert_not_called()

    def prepare_release(self):
        Path('image-set.json').write_text(json.dumps(dict(
            promoted=True, revision=SHA, version='v0.2.4', publish_run_id=2,
            ci_run_id=1, images=self.images,
            minio=dict(image=f'ghcr.io/{REPO}/minio', digest=DIGEST, source_pin=m.MINIO_PIN))))
        self.publish = dict(conclusion='success', status='completed', event='workflow_run',
                            head_branch='main', head_sha=SHA, repository={'full_name': REPO},
                            path='.github/workflows/publish-images.yml')

    def release_api(self, path):
        if path == 'actions/runs/2':
            return self.publish
        if path == 'actions/runs/1':
            return ci()
        if path == 'releases/latest':
            return dict(tag_name='v0.2.3', draft=False, prerelease=False, published_at='2026-09-20T00:00:00Z')
        if path == 'releases/tags/v0.2.4':
            return dict(tag_name='v0.2.4', draft=False, prerelease=False, published_at='2026-09-29T00:00:00Z')
        if path.startswith('releases'):
            return []
        return {'object': {'sha': SHA}}

    def test_release_requires_successful_publisher(self):
        self.prepare_release()
        self.publish['conclusion'] = 'failure'
        with patch.dict(os.environ, RELEASE_TAG='v0.2.4'), patch.object(m, 'api', side_effect=self.release_api), patch.object(m, 'run') as writes:
            with self.assertRaises(ValueError):
                m.release()
            writes.assert_not_called()

    def test_release_rejects_foreign_tag_or_digest(self):
        self.prepare_release()
        for tag, digest in [('d' * 40, DIGEST), (SHA, OTHER)]:
            with patch.dict(os.environ, RELEASE_TAG='v0.2.4'), patch.object(m, 'api', side_effect=self.release_api), patch.object(m, 'tag_sha', return_value=tag), patch.object(m, 'registry_digest', return_value=digest), patch.object(m, 'run', return_value=SHA) as writes:
                with self.assertRaises(ValueError):
                    m.release()
                self.assertFalse([call for call in writes.call_args_list if call.args[0] in ('gh', 'docker')])

    def test_verified_release_attaches_exact_manifest(self):
        self.prepare_release()
        with patch.dict(os.environ, RELEASE_TAG='v0.2.4'), patch.object(m, 'api', side_effect=self.release_api), patch.object(m, 'tag_sha', side_effect=[None, SHA]), patch.object(m, 'registry_digest', return_value=DIGEST), patch.object(m, 'run', return_value=SHA) as writes:
            m.release()
            args = next(call.args for call in writes.call_args_list if call.args[:3] == ('gh', 'release', 'create'))
            self.assertEqual(args[:4], ('gh', 'release', 'create', 'v0.2.4'))
            self.assertIn('image-set.json', args)
            self.assertIn('image-set.env', args)
            self.assertIn(SHA, args)
            calls = [call.args for call in writes.call_args_list]
            self.assertEqual(aliased(calls), every_image())
            for call in (c for c in calls if c[0] == 'docker'):
                self.assertTrue(call[-2].endswith(':latest'), call)
                self.assertTrue(call[-1].endswith('@' + DIGEST))

    def test_pre_release_is_flagged_and_never_latest(self):
        """deploy/README.md: pre-releases are started by hand with tag and image_run_id."""
        self.prepare_release()
        Path('backend/Cargo.toml').write_text('[workspace.package]\nversion="0.2.5-rc.1"\n')
        manifest = json.loads(Path('image-set.json').read_text())
        Path('image-set.json').write_text(json.dumps({**manifest, 'version': 'v0.2.5-rc.1'}))
        for existing in ([], [{'tag_name': 'v0.2.5-rc.1'}]):
            def api(path):
                return existing if path == 'releases?per_page=100' else self.release_api(path)
            with self.subTest(existing=existing), patch.dict(os.environ, RELEASE_TAG='v0.2.5-rc.1'), patch.object(m, 'api', side_effect=api), patch.object(m, 'tag_sha', return_value=None), patch.object(m, 'registry_digest', return_value=DIGEST), patch.object(m, 'run', return_value=SHA) as writes:
                m.release()
                calls = [c.args for c in writes.call_args_list]
                self.assertFalse(any(c[0] == 'docker' for c in calls))
                created = [c for c in calls if c[:3] == ('gh', 'release', 'create')]
                if existing:
                    self.assertEqual(created, [])
                else:
                    self.assertEqual(created[0][3], 'v0.2.5-rc.1')
                    self.assertIn('--prerelease', created[0])
                    self.assertIn('--latest=false', created[0])

    def test_stable_release_is_not_a_pre_release(self):
        self.prepare_release()
        with patch.dict(os.environ, RELEASE_TAG='v0.2.4'), patch.object(m, 'api', side_effect=self.release_api), patch.object(m, 'tag_sha', side_effect=[None, SHA]), patch.object(m, 'registry_digest', return_value=DIGEST), patch.object(m, 'run', return_value=SHA) as writes:
            m.release()
            args = next(call.args for call in writes.call_args_list if call.args[:3] == ('gh', 'release', 'create'))
            self.assertNotIn('--prerelease', args)
            # Latest only once the desktop apps are attached (desktop-release.yml).
            self.assertIn('--latest=false', args)

    def latest_run(self, api=None, digest=None, run=None, tag=SHA):
        with patch.dict(os.environ, RELEASE_TAG='v0.2.4'), patch.object(m, 'api', side_effect=api or self.release_api), patch.object(m, 'tag_sha', return_value=tag), patch.object(m, 'registry_digest', side_effect=digest or (lambda ref: DIGEST)), patch.object(m, 'run', side_effect=run or (lambda *args: SHA)) as calls:
            m.latest()
            return [c.args for c in calls.call_args_list]

    def test_latest_repairs_published_release_after_main_advanced_without_new_release(self):
        self.prepare_release()
        manifest = json.loads(Path('image-set.json').read_text())
        expected = {}
        for index, (name, item) in enumerate({**manifest['images'], 'minio': manifest['minio']}.items(), 1):
            item['digest'] = 'sha256:' + str(index) * 64
            expected[item['image']] = item['digest']
        Path('image-set.json').write_text(json.dumps(manifest))
        calls = self.latest_run(digest=lambda ref: expected[ref.split('@')[0].rsplit(':', 1)[0]])
        self.assertIn(('git', 'merge-base', '--is-ancestor', SHA, 'HEAD'), calls)
        self.assertIn(('git', 'fetch', '--no-tags', 'origin', 'refs/tags/v0.2.4:refs/tags/v0.2.4'), calls)
        self.assertEqual(aliased(calls), every_image())
        self.assertFalse(any(c[0] == 'gh' for c in calls))
        for call in (c for c in calls if c[0] == 'docker'):
            image = call[-2].removesuffix(':latest')
            self.assertEqual(call[-1], image + '@' + expected[image])

    def test_existing_release_is_preserved_while_aliases_are_repaired(self):
        self.prepare_release()
        def api(path):
            return [{'tag_name': 'v0.2.4'}] if path == 'releases?per_page=100' else self.release_api(path)
        with patch.dict(os.environ, RELEASE_TAG='v0.2.4'), patch.object(m, 'api', side_effect=api), patch.object(m, 'tag_sha', return_value=SHA), patch.object(m, 'registry_digest', return_value=DIGEST), patch.object(m, 'run', return_value=SHA) as calls:
            m.release()
            self.assertFalse(any(c.args[0] == 'gh' for c in calls.call_args_list))
            self.assertEqual(aliased([c.args for c in calls.call_args_list]), every_image())

    def test_latest_refuses_old_draft_and_prerelease_before_alias_writes(self):
        self.prepare_release()
        cases = [('releases/latest', {'tag_name': 'v0.2.5'}), ('releases/latest', {'tag_name': 'v0.10.0'}),
                 ('releases/tags/v0.2.4', {'draft': True}), ('releases/tags/v0.2.4', {'prerelease': True}),
                 ('releases/tags/v0.2.4', {'published_at': None})]
        for where, changes in cases:
            calls = []
            def api(path):
                value = self.release_api(path)
                return {**value, **changes} if path == where else value
            with self.subTest(where=where, changes=changes), self.assertRaises(ValueError):
                self.latest_run(api=api, run=lambda *args: calls.append(args))
            self.assertEqual(calls, [])

    def test_latest_moves_while_the_release_waits_for_its_desktop_apps(self):
        # The new release is not GitHub's Latest yet, or it already is (a repair).
        self.prepare_release()
        for shown in ('v0.2.3', 'v0.2.4'):
            def api(path):
                value = self.release_api(path)
                return {**value, 'tag_name': shown} if path == 'releases/latest' else value
            with self.subTest(shown=shown):
                calls = self.latest_run(api=api)
                self.assertEqual(aliased(calls), every_image())

    def test_promote_records_the_minio_build_of_the_release_commit(self):
        # GEL-402: the tag may still be rebuilt from this commit's sources.
        with patch.object(m, 'tag_sha', return_value=None), patch.object(m, 'registry_digest', return_value=DIGEST), \
                patch.object(m, 'run'), patch.object(m.minio_source, 'wait_for', return_value=OTHER) as wait:
            m.promote()
        wait.assert_called_once_with(f'ghcr.io/{REPO}/minio:{m.MINIO_PIN}', 'minio-sources')
        self.assertEqual(json.loads(Path('image-set.json').read_text())['minio']['digest'], OTHER)

    def test_promote_fails_at_once_when_main_has_other_minio_sources(self):
        # publish-minio.yml builds only main's sources: waiting for these could not end.
        sources = {SHA: 'old', 'main-head': 'new'}
        with patch.object(m, 'tag_sha', return_value=None), patch.object(m, 'registry_digest', return_value=DIGEST), \
                patch.object(m, 'run'), patch.object(m.minio_source, 'source', side_effect=lambda name, rev: sources[rev]), \
                patch.object(m.minio_source, 'wait_for') as wait, self.assertRaisesRegex(ValueError, 'main has moved on'):
            m.promote()
        wait.assert_not_called()

    def test_latest_keeps_the_released_minio_build_after_its_tag_was_rebuilt(self):
        # publish-minio.yml replaces the pinned tag when its build image changes (GEL-402).
        self.prepare_release()
        calls = self.latest_run(digest=lambda ref: OTHER if ref.endswith(':' + m.MINIO_PIN) else DIGEST)
        minio = [c for c in calls if c[0] == 'docker' and '/minio:latest' in c[-2]]
        self.assertEqual(len(minio), 1)
        self.assertTrue(minio[0][-1].endswith('/minio@' + DIGEST))

    def test_latest_preflights_minio_and_all_app_digests_before_any_alias_write(self):
        self.prepare_release()
        # MinIO's recorded build is checked by its digest (GEL-402); a build
        # the registry no longer has ("manifest unknown", None) fails too.
        for bad, answer in (('media:v0.2.4', OTHER), ('minio@' + DIGEST, OTHER), ('minio@' + DIGEST, None)):
            calls = []
            with self.subTest(bad=bad, answer=answer), self.assertRaises(ValueError):
                self.latest_run(digest=lambda ref: answer if ref.endswith(bad) else DIGEST,
                                run=lambda *args: calls.append(args))
            self.assertFalse(any(c[0] == 'docker' for c in calls))

    def test_latest_refuses_wrong_publish_source_or_tag(self):
        self.prepare_release()
        self.publish['head_sha'] = 'd' * 40
        calls = []
        with self.assertRaises(ValueError):
            self.latest_run(run=lambda *args: calls.append(args))
        self.assertFalse(any(c[0] == 'docker' for c in calls))
        self.publish['head_sha'] = SHA
        with self.assertRaises(ValueError):
            self.latest_run(tag='d' * 40)

    def test_latest_partial_write_failure_remains_red_and_is_retryable(self):
        self.prepare_release()
        calls = []
        def fail(*args):
            calls.append(args)
            if args[0] == 'docker' and args[-2].endswith('/web:latest'):
                raise subprocess.CalledProcessError(1, args)
            return SHA
        with self.assertRaises(subprocess.CalledProcessError):
            self.latest_run(run=fail)
        self.assertLess(aliased(calls), every_image())
        self.assertEqual(aliased(self.latest_run()), every_image())

    def test_latest_verifies_written_alias_digest(self):
        self.prepare_release()
        with self.assertRaises(ValueError):
            self.latest_run(digest=lambda ref: OTHER if ref.endswith(':latest') else DIGEST)

    def test_failed_release_creation_never_updates_latest(self):
        self.prepare_release()
        def run(*args):
            if args[0] == 'gh':
                raise subprocess.CalledProcessError(1, args)
            return SHA
        with patch.dict(os.environ, RELEASE_TAG='v0.2.4'), patch.object(m, 'api', side_effect=self.release_api), patch.object(m, 'tag_sha', return_value=None), patch.object(m, 'registry_digest', return_value=DIGEST), patch.object(m, 'run', side_effect=run) as calls:
            with self.assertRaises(subprocess.CalledProcessError):
                m.release()
            self.assertFalse(any(c.args[0] == 'docker' for c in calls.call_args_list))



class Decide(unittest.TestCase):
    """What release.yml releases on its own after a publish run."""

    setUp = Promotion.setUp
    tearDown = Promotion.tearDown

    def decide(self, run_id='2'):
        import contextlib
        import io
        out = io.StringIO()
        with patch.dict(os.environ, IMAGE_RUN_ID=run_id), contextlib.redirect_stdout(out):
            m.decide()
        return out.getvalue()

    def promote(self, tag=None):
        with patch.object(m, 'tag_sha', return_value=tag), patch.object(m, 'registry_digest', return_value=DIGEST), patch.object(m, 'run'):
            m.promote()

    def test_a_new_version_is_released(self):
        self.promote()
        self.assertEqual(self.decide(), 'tag=v0.2.4\nimage_run_id=2\n')

    def test_a_shipped_version_is_not_released_again(self):
        self.promote(tag='d' * 40)
        self.assertEqual(self.decide(), '')

    def test_a_pre_release_is_left_to_a_maintainer(self):
        Path('backend/Cargo.toml').write_text('[workspace.package]\nversion="0.3.0-rc.1"\n')
        self.promote()
        self.assertEqual(self.decide(), '')

    def test_the_set_of_another_run_is_refused(self):
        self.promote()
        with self.assertRaises(ValueError):
            self.decide(run_id='3')


if __name__ == '__main__':
    unittest.main()
