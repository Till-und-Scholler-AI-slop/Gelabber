"""What a pull request's CI run can write, and what its build code can read
(GEL-49).

A pull request runs code from outside: its own changes, crates, npm
packages, gclient hooks and Go modules. Its jobs therefore get read-only
tokens, writes (libwebrtc packages, images) run in jobs that pull requests
skip, and a checkout leaves no token in `.git/config` for that code to read.
GitHub caps a reusable workflow at its caller's permissions, so a workflow a
pull request calls asks for no write at all. Expressions in `run:` scripts
are pasted in before the shell parses them, so scripts read the github
context from the environment.

zizmor checks part of this too (template-injection, artipacked), but only
for contexts and steps it judges dangerous; these rules hold everywhere.
"""
import re
import unittest

from workflow_data import load, local_call, names, scripts, skips, steps, triggers, writes

CARGO = re.compile(r'\bcargo (?:build|test|clippy|run|check|nextest)\b')
# Each judged as itself: pull_request_target runs with the base branch's ref.
UNTRUSTED = ('pull_request', 'pull_request_target')


def untrusted_jobs(name, event):
    """The jobs of a workflow that a run for `event` can start, by job id."""
    return {job_id: job for job_id, job in load(name).get('jobs', {}).items() if not skips(job, event)}


def pull_request_workflows(event='pull_request'):
    """Workflows `event` starts, and those their jobs call, by file name."""
    todo = [name for name in names() if event in triggers(load(name))]
    seen = []
    while todo:
        name = todo.pop(0)
        if name not in seen:
            seen.append(name)
            todo += [call for job in untrusted_jobs(name, event).values() if (call := local_call(job))]
    return seen


class PullRequestTokens(unittest.TestCase):
    def test_the_walk_finds_ci_and_what_it_calls(self):
        self.assertEqual(set(pull_request_workflows()),
                         {'ci.yml', 'e2e-extended.yml', 'desktop-native.yml', 'desktop-arch-repo.yml',
                          'desktop-flatpak.yml',
                          'minio-images.yml', 'mutation-web.yml'})

    def test_untrusted_jobs_get_read_only_tokens(self):
        for event in UNTRUSTED:
            found = []
            for name in pull_request_workflows(event):
                if writes(load(name).get('permissions')):
                    found.append(f'{name}: top-level permissions')
                found += [f'{name}: job {job_id}' for job_id, job in untrusted_jobs(name, event).items()
                          if writes(job.get('permissions'))]
            with self.subTest(event=event):
                self.assertEqual(found, [], f'These run for {event} with a write token; grant '
                                 f'writes only to jobs whose `if:` skips {event}')

    def test_no_workflow_runs_for_a_merge_queue(self):
        # Write jobs skip only pull requests: a merge queue run would get a write token
        # on code that has not landed. The queue support was removed (GEL-362, GEL-474).
        found = [name for name in names() if 'merge_group' in triggers(load(name))]
        self.assertEqual(found, [], 'These run for merge_group, which no write job skips; there is no merge '
                         'queue (GEL-474): bring back its support in every write condition before '
                         'a ruleset adds one')

    def test_workflows_a_pull_request_calls_ask_for_no_write(self):
        # GitHub checks a call against the caller's grant before any `if:`.
        found = []
        for name in pull_request_workflows():
            for job_id, job in load(name)['jobs'].items():
                call = local_call(job)
                if call and job_id in untrusted_jobs(name, 'pull_request'):
                    called = load(call)
                    if writes(called.get('permissions')) or any(
                            writes(inner.get('permissions')) for inner in called['jobs'].values()):
                        found.append(f'{name}: job {job_id} calls {call}, which asks for a write')
        self.assertEqual(found, [])

    def test_checkouts_keep_no_credentials(self):
        found = [f'{name}: job {job_id}: {step.get("name", step["uses"])}'
                 for name in pull_request_workflows() for job_id, step in steps(load(name))
                 if step.get('uses', '').startswith('actions/checkout@')
                 and (step.get('with') or {}).get('persist-credentials') is not False]
        self.assertEqual(found, [], 'Check out with `persist-credentials: false`, so build code '
                         'cannot read the token from .git/config')


class PushPaths(unittest.TestCase):
    """Pushes and releases still write, from jobs that build nothing."""

    def test_libwebrtc_packages_are_uploaded_by_a_job_that_builds_nothing(self):
        for name in names():
            for job_id, _, script in scripts(load(name)):
                if 'gh release upload' in script and 'libwebrtc-packages' in script:
                    with self.subTest(name=name, job=job_id):
                        self.assertEqual(name, 'libwebrtc-store.yml')
        store = load('libwebrtc-store.yml')['jobs']
        self.assertEqual(set(store), {'linux', 'windows'})
        for job_id, job in store.items():
            with self.subTest(job=job_id):
                self.assertEqual(writes(job.get('permissions')), {'contents'})
                self.assertFalse([script for _, _, script in scripts({'jobs': {job_id: job}})
                                  if 'build-libwebrtc' in script])
        for name in ('ci.yml', 'desktop-release.yml'):
            with self.subTest(name=name):
                caller = load(name)['jobs']['libwebrtc-store']
                self.assertEqual(local_call(caller), 'libwebrtc-store.yml')
                self.assertEqual(writes(caller.get('permissions')), {'contents'})

    def test_minio_images_are_pushed_from_main_by_a_job_that_builds_nothing(self):
        workflow = load('publish-minio.yml')
        self.assertEqual(workflow['on']['push']['branches'], ['main'])
        images, publish = workflow['jobs']['images'], workflow['jobs']['publish']
        self.assertEqual(local_call(images), 'minio-images.yml')
        self.assertFalse(writes(images.get('permissions')))
        self.assertEqual(writes(publish.get('permissions')), {'packages'})
        self.assertTrue(skips(publish, 'pull_request'))
        self.assertNotIn('uses', publish)
        self.assertFalse([step for step in publish['steps']
                          if step.get('uses', '').startswith('docker/build-push-action@')])
        pushes = [script for _, _, script in scripts({'jobs': {'publish': publish}})
                  if 'minio_source.py publish' in script]
        self.assertTrue(pushes)


class PushWiring(unittest.TestCase):
    """The writes above get what they write: a broken link here fails nothing
    visibly, the package or image is simply never stored."""

    def test_each_line_writes_its_own_image_cache_and_every_build_reads_both(self):
        # GEL-587: main's release writes buildcache, pushes to the development
        # line buildcache-dev; pull requests read both and write none.
        def cache(job):
            build = next(step['with'] for step in job['steps']
                         if step.get('uses', '').startswith('docker/build-push-action@'))
            image = build['cache-from'].split('ref=', 1)[1].split(':buildcache', 1)[0]
            reads = [line.strip() for line in build['cache-from'].splitlines() if line.strip()]
            return image, reads, build.get('cache-to')

        ci, publish = load('ci.yml')['jobs'], load('publish-images.yml')['jobs']['publish']
        for job, tag in ((ci['images'], None), (ci['image-cache'], 'buildcache-dev'), (publish, 'buildcache')):
            image, reads, written = cache(job)
            with self.subTest(job=job['name'] if 'name' in job else 'publish'):
                self.assertEqual(reads, [f'type=registry,ref={image}:buildcache-dev',
                                         f'type=registry,ref={image}:buildcache'])
                self.assertEqual(written, tag and f'type=registry,ref={image}:{tag},mode=max')
                self.assertEqual(writes(job.get('permissions')), set() if tag is None else {'packages'})
        writer = ci['image-cache']
        self.assertTrue(skips(writer, 'pull_request'))
        self.assertIn("github.ref != 'refs/heads/main'", writer['if'])
        self.assertEqual(writer['strategy']['matrix'], ci['images']['strategy']['matrix'])
        self.assertIn('image-cache', ci['ci-ok']['needs'])

    def test_a_missing_libwebrtc_package_reaches_the_store(self):
        native = load('desktop-native.yml')
        for system in ('linux', 'windows'):
            with self.subTest(system=system):
                store = native['jobs'][f'libwebrtc-{system}']['outputs']['store']
                self.assertEqual(store, "${{ steps.asset.outputs.missing == 'true' && steps.key.outputs.key || '' }}")
                self.assertEqual(native['on']['workflow_call']['outputs'][f'libwebrtc-{system}-store']['value'],
                                 f'${{{{ jobs.libwebrtc-{system}.outputs.store }}}}')
                job = load('libwebrtc-store.yml')['jobs'][system]
                self.assertEqual(job['if'], f"inputs.{system}-key != ''")
                self.assertIn(f'${{{{ inputs.{system}-key }}}}',
                              [step.get('env', {}).get('KEY') for step in job['steps']])
        for name in ('ci.yml', 'desktop-release.yml'):
            caller = load(name)['jobs']['libwebrtc-store']
            self.assertEqual(local_call(load(name)['jobs'][caller['needs']]), 'desktop-native.yml')
            for system in ('linux', 'windows'):
                with self.subTest(name=name, system=system):
                    self.assertEqual(caller['with'][f'{system}-key'],
                                     f"${{{{ needs.{caller['needs']}.outputs.libwebrtc-{system}-store }}}}")

    def test_both_minio_images_reach_the_registry(self):
        workflow = load('publish-minio.yml')
        images, publish = workflow['jobs']['images'], workflow['jobs']['publish']
        # GEL-587: each image builds when the plan does not keep it.
        self.assertEqual(images['with'], {'build_minio': "${{ needs.plan.outputs.minio != 'keep' }}",
                                          'build_mc': "${{ needs.plan.outputs.mc != 'keep' }}"})
        for name in ('minio', 'mc'):
            with self.subTest(built=name):
                self.assertIn(f"needs.images.outputs.{name}-built == 'true'", publish['if'])
        uploaded = [step['with']['name'] for _, step in steps(load('minio-images.yml'))
                    if step.get('uses', '').startswith('actions/upload-artifact@')]
        downloaded = [step['with']['pattern'] for step in publish['steps']
                      if step.get('uses', '').startswith('actions/download-artifact@')]
        self.assertEqual(uploaded, ['minio-image-${{ matrix.name }}'])
        self.assertEqual(downloaded, ['minio-image-*'])
        self.assertEqual({leg['name'] for leg in load('minio-images.yml')['jobs']['build']['strategy']['matrix']['include']},
                         {'minio', 'mc'})
        # test_minio_source.py runs plan and publish; here, the plan reaches the push.
        plan = workflow['jobs']['plan']
        self.assertIn('minio_source.py plan', next(step['run'] for step in plan['steps'] if step.get('id') == 'plan'))
        pushed = ' '.join(script for _, _, script in scripts({'jobs': {'publish': publish}}))
        self.assertIn('minio_source.py publish "$MINIO_ACTION" "$MC_ACTION"', pushed)
        for name in ('minio', 'mc'):
            with self.subTest(output=name):
                self.assertEqual(plan['outputs'][name], f'${{{{ steps.plan.outputs.{name} }}}}')
        for name, env in (('minio', 'MINIO_ACTION'), ('mc', 'MC_ACTION')):
            with self.subTest(env=env):
                self.assertEqual(publish['env'][env], f'${{{{ needs.plan.outputs.{name} }}}}')


class RunScripts(unittest.TestCase):
    def test_scripts_read_the_github_context_from_the_environment(self):
        found = [f'{name}: job {job_id}: {step}' for name in names()
                 for job_id, step, script in scripts(load(name)) if '${{ github.' in script]
        self.assertEqual(found, [], 'Use $GITHUB_REF, $GITHUB_REPOSITORY, … or an `env:` entry')

    def test_desktop_cargo_builds_keep_the_lock_file(self):
        found = [f'job {job_id}: {line.strip()}'
                 for job_id, _, script in scripts(load('desktop-native.yml'))
                 for line in script.splitlines() if CARGO.search(line) and '--locked' not in line]
        self.assertEqual(found, [])


class Conditions(unittest.TestCase):
    """`skips` reads a job's `if:` the way GitHub evaluates it for an event."""

    def test_an_equally_safe_condition_counts(self):
        for condition in ("github.event_name != 'pull_request'", "github.event_name == 'push'",
                          "${{ github.ref == 'refs/heads/main' && always() }}",
                          "(github.event_name == 'push' || github.event_name == 'release') && x",
                          # The flaky-tests job (GEL-389): pushes only, whatever else it needs.
                          "!cancelled() && github.event_name == 'push' && (a || b)"):
            with self.subTest(condition=condition):
                self.assertTrue(skips({'if': condition}, 'pull_request'))

    def test_a_condition_a_pull_request_can_meet_does_not(self):
        for condition in ('always()', "github.event_name == 'push' || github.event_name == 'pull_request'",
                          "github.event_name != 'release'", "github.ref != 'refs/heads/main'",
                          "github.event_name == 'push' || always()", None):
            with self.subTest(condition=condition):
                self.assertFalse(skips({'if': condition} if condition else {}, 'pull_request'))


if __name__ == '__main__':
    unittest.main()
