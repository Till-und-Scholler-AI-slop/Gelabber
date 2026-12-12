"""When the minio job builds MinIO and mc from source, and when it checks the
published pinned images instead (GEL-392). If the switch breaks, a pull
request that breaks a MinIO Dockerfile is checked against the old image."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[3]
WORKFLOWS = ROOT / '.github/workflows'
NOT_FOUND = "steps.published.outputs.found != 'true'"


def load(name):
    return yaml.safe_load((WORKFLOWS / name).read_text())


class MinioImages(unittest.TestCase):
    def setUp(self):
        self.images = load('minio-images.yml')
        self.build = self.images['jobs']['build']
        self.steps = {step['name']: step for step in self.build['steps']}
        self.check = {step['name']: step for step in self.images['jobs']['check']['steps']}

    def test_ci_passes_each_images_build_on(self):
        job = load('ci.yml')['jobs']['minio']
        self.assertEqual(job['uses'], './.github/workflows/minio-images.yml')
        self.assertEqual(job['with'], {'build_minio': "${{ needs.changes.outputs.minio-build == 'true' }}",
                                       'build_mc': "${{ needs.changes.outputs.mc-build == 'true' }}"})
        self.assertEqual(set(self.images[True]['workflow_call']['inputs']), {'build_minio', 'build_mc'})

    def test_each_image_builds_at_once_and_on_its_own_input(self):
        # GEL-587: one runner per image, and a change to one rebuilds only it.
        legs = {leg['name']: leg for leg in self.build['strategy']['matrix']['include']}
        self.assertEqual({name: leg['build'] for name, leg in legs.items()},
                         {'minio': '${{ inputs.build_minio }}', 'mc': '${{ inputs.build_mc }}'})
        self.assertNotIn('needs', self.build)
        self.assertEqual(self.images['jobs']['check']['needs'], 'build')

    def test_the_published_image_is_looked_up_only_when_no_build_is_asked(self):
        self.assertEqual(self.steps['Published image']['if'], '${{ !matrix.build }}')

    def test_everything_that_builds_runs_unless_the_image_is_published(self):
        for name in ('Sources', 'Set up Buildx', 'Build', 'Save the image', 'Upload the image'):
            with self.subTest(step=name):
                self.assertIn(NOT_FOUND, str(self.steps[name].get('if')))

    def test_the_checks_run_on_either_image(self):
        for name in ('Compose pin matches', 'Download the built images', 'Images', 'Verify minio --version',
                     'Verify mc --version', 'minio-init grants the bucket only'):
            with self.subTest(step=name):
                self.assertNotIn('if', self.check[name])

    def test_the_check_loads_what_was_built_and_pulls_the_rest(self):
        self.assertEqual(self.steps['Upload the image']['with']['name'], 'minio-image-${{ matrix.name }}')
        self.assertEqual(self.check['Download the built images']['with']['pattern'], 'minio-image-*')
        self.assertIn('"minio-image-${NAME}.tar"', self.steps['Save the image']['run'])
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / 'minio-image-minio.tar').write_text('image')
            code, outputs, calls = run_script(
                self.check['Images']['run'], tmp, {'docker': 'echo "$@" >> "$CALLS"\n'},
                {'GHCR_IMAGE': 'ghcr.io/o/r/minio', 'GHCR_MC_IMAGE': 'ghcr.io/o/r/mc', 'MINIO_RELEASE': 'R1',
                 'MC_RELEASE': 'R2', 'LOCAL_IMAGE': 'gelabber/minio', 'LOCAL_MC_IMAGE': 'gelabber/mc'})
        self.assertEqual((code, outputs), (0, 'minio=true\nmc=false\n'))
        self.assertEqual(calls, ['load -i minio-image-minio.tar', 'pull ghcr.io/o/r/mc:R2',
                                 'tag ghcr.io/o/r/mc:R2 gelabber/mc:R2',
                                 'image inspect gelabber/minio:R1 gelabber/mc:R2'])

    def test_a_failed_pull_fails_the_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            code, _, _ = run_script(self.check['Images']['run'], tmp, {'docker': 'exit 1\n'},
                                    {'GHCR_IMAGE': 'g/minio', 'GHCR_MC_IMAGE': 'g/mc', 'MINIO_RELEASE': 'R1',
                                     'MC_RELEASE': 'R2', 'LOCAL_IMAGE': 'l/minio', 'LOCAL_MC_IMAGE': 'l/mc'})
        self.assertNotEqual(code, 0)


class SourceLabel(unittest.TestCase):
    """Every build carries the tree its tag is compared with (GEL-402)."""

    def test_each_build_is_labelled_with_its_folders_tree(self):
        steps = {step['name']: step for step in load('minio-images.yml')['jobs']['build']['steps']}
        self.assertEqual(steps['Sources']['if'], NOT_FOUND)
        self.assertEqual(steps['Build']['with']['context'], 'deploy/compose/${{ matrix.name }}')
        self.assertEqual(steps['Build']['with']['labels'], 'org.gelabber.source-tree=${{ steps.trees.outputs.tree }}')
        self.assertIn('minio_source.py source "$NAME")', steps['Sources']['run'])


def run_script(script, cwd, fakes, env):
    """`script` under bash -e in `cwd`, as GitHub runs a step without a
    shell:, with each of `fakes` a command: (exit code, outputs, the calls
    the fakes logged to $CALLS)."""
    with tempfile.TemporaryDirectory() as tmp:
        for name, body in fakes.items():
            fake = Path(tmp) / name
            fake.write_text('#!/bin/sh\n' + body)
            fake.chmod(0o755)
        output, calls = Path(tmp) / 'output', Path(tmp) / 'calls'
        result = subprocess.run(['bash', '--noprofile', '--norc', '-e', '-c', script], capture_output=True, cwd=cwd,
                                env={**os.environ, **env, 'GITHUB_OUTPUT': str(output), 'CALLS': str(calls),
                                     'PATH': f'{tmp}{os.pathsep}{os.environ["PATH"]}'})
        return (result.returncode, output.read_text() if output.exists() else '',
                calls.read_text().splitlines() if calls.exists() else [])


def run_step(workflow, job, name, python, env=None):
    """A step's own run: text under bash -e, as GitHub runs it without a
    shell:, with `python` as the body of a fake python3: (exit code, outputs)."""
    script = next(step for step in load(workflow)['jobs'][job]['steps'] if step.get('name') == name)['run']
    with tempfile.TemporaryDirectory() as tmp:
        code, outputs, _ = run_script(script, tmp, {'python3': python}, env or {})
        return code, outputs


class StepsFail(unittest.TestCase):
    """A failing minio_source.py fails its step, not an empty output (review of #1116)."""

    def test_a_failing_plan_fails_the_plan_step(self):
        self.assertNotEqual(run_step('publish-minio.yml', 'plan', 'Plan', 'exit 3\n')[0], 0)
        self.assertEqual(run_step('publish-minio.yml', 'plan', 'Plan', 'echo minio=keep\necho build=false\n'),
                         (0, 'minio=keep\nbuild=false\n'))

    def test_failing_sources_fail_the_step_instead_of_an_empty_label(self):
        self.assertNotEqual(run_step('minio-images.yml', 'build', 'Sources', 'exit 3\n')[0], 0)
        self.assertEqual(run_step('minio-images.yml', 'build', 'Sources', 'echo "$3"\n', {'NAME': 'mc'}),
                         (0, 'tree=mc\n'))


if __name__ == '__main__':
    unittest.main()
