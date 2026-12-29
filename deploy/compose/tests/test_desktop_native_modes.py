"""Which jobs and steps of desktop-native.yml run in each of its modes.

The callers (the `desktop` jobs of ci.yml and desktop-caches.yml,
desktop-release.yml's `build` job) set
its inputs from the event; desktop-native.yml's `if:` conditions read them.
This evaluates both from the parsed workflows for a run where every step
that runs succeeds, and holds the result as a table, so an edit to either
side cannot change what a mode packages, signs or checks without changing
the table here too.
"""
import re
import tomllib
import unittest

from workflow_data import ROOT, load, names
from workflow_expressions import condition, evaluate

WORKFLOW = 'desktop-native.yml'

# mode: (calling workflow, its job, the event's context, outputs of the caller's other jobs)
PULL_REQUEST = {'github.event_name': 'pull_request', 'github.ref': 'refs/pull/1/merge'}
DISPATCH_TAG = {'github.event_name': 'workflow_dispatch', 'github.ref': 'refs/tags/v0.14.1',
                'github.event.release.tag_name': '', 'inputs.release_tag': 'v0.14.1'}
MODES = {
    'pull request': ('ci.yml', 'desktop', PULL_REQUEST,
                     {'needs.changes.outputs.candidate': 'false', 'needs.changes.outputs.desktop-core': 'true'}),
    # A pull request that changes nothing the media core's tests read (GEL-559).
    'app pull request': ('ci.yml', 'desktop', PULL_REQUEST,
                         {'needs.changes.outputs.candidate': 'false',
                          'needs.changes.outputs.desktop-core': 'false'}),
    'release candidate': ('ci.yml', 'desktop', PULL_REQUEST,
                          {'needs.changes.outputs.candidate': 'true', 'needs.changes.outputs.desktop-core': 'true'}),
    # A push whose diff leaves the core's tests out still runs them.
    'push to v*': ('ci.yml', 'desktop', {'github.event_name': 'push', 'github.ref': 'refs/heads/v0.14'},
                   {'needs.changes.outputs.candidate': '', 'needs.changes.outputs.desktop-core': 'false'}),
    'push to main': ('ci.yml', 'desktop', {'github.event_name': 'push', 'github.ref': 'refs/heads/main'},
                     {'needs.changes.outputs.candidate': '', 'needs.changes.outputs.desktop-core': 'true'}),
    # The merge of a release pull request whose run main reuses: the
    # candidate's build again, for main's caches (GEL-586).
    'release merged to main': ('desktop-caches.yml', 'desktop',
                               {'github.event_name': 'push', 'github.ref': 'refs/heads/main'}, {}),
    'manual run': ('ci.yml', 'desktop', {'github.event_name': 'workflow_dispatch',
                                        'github.ref': 'refs/heads/ci/gel-395-x'},
                   {'needs.changes.outputs.candidate': '', 'needs.changes.outputs.desktop-core': 'true'}),
    # release.yml dispatches desktop-release.yml on the tag.
    'release build': ('desktop-release.yml', 'build', DISPATCH_TAG, {'needs.candidate.outputs.run': ''}),
    'release from prebuilt': ('desktop-release.yml', 'build', DISPATCH_TAG,
                              {'needs.candidate.outputs.run': '46000000000'}),
}
ALL = frozenset(MODES)
# The runs that check: every one but a release's.
CI = frozenset(mode for mode, (caller, *_) in MODES.items() if caller != 'desktop-release.yml')
# Packaged as the release ships them, unsigned: never the release itself.
CANDIDATES = {'release candidate', 'release merged to main'}
BUILT = ALL - {'release from prebuilt'}
PACKAGED = ALL - {'pull request', 'app pull request'}
# With the media core's own tests.
CORE_TESTS = ALL - {'app pull request'}
# Signed with the run's own Authenticode certificate, so never what a release ships.
TEST_SIGNED = {'push to v*', 'push to main', 'manual run'}

# The table: job -> modes it runs in.
JOBS = {
    'libwebrtc-linux': BUILT,
    'libwebrtc-windows': BUILT,
    'core-linux': BUILT,
    # The app's own tests beside the core's (GEL-793), as on Windows.
    'app-tests-linux': CI,
    'notices': BUILT,
    'core-windows': BUILT,
    # A release build runs no tests of the app; CI ran them on the same tree.
    'app-tests-windows': CI,
    'prebuilt': {'release from prebuilt'},
    # The pacman repository (desktop-arch-repo.yml): not for a candidate, which
    # desktop-release.yml repeats, nor for a release, whose own job builds it
    # beside the uploads of the apps (GEL-582).
    'arch-repo': PACKAGED - CANDIDATES - {'release build', 'release from prebuilt'},
    # The Flatpak (desktop-flatpak.yml) where the pacman repository is built.
    'flatpak': PACKAGED - CANDIDATES - {'release build', 'release from prebuilt'},
}
# (job, step) -> modes it runs in, for every step that does not run in all
# of its job's modes.
STEPS = {
    # The libwebrtc-packages release is written after pushes and releases only.
    ('libwebrtc-linux', 'Is the package stored?'): BUILT & PACKAGED - CANDIDATES,
    ('libwebrtc-windows', 'Is the package stored?'): BUILT & PACKAGED - CANDIDATES,
    # A release build runs one loopback call; CI ran the rest on the same tree.
    **{('core-linux', step): CI for step in (
        'Format', 'Clippy', 'Install cargo-nextest', 'Loopback call against mediasoup 0.36',
        'Flaky tests', 'Upload the test report')},
    # An app pull request skips the core's own tests (GEL-559).
    **{('core-linux', step): CI & CORE_TESTS for step in (
        'Loopback call with the GStreamer H264 encoder',
        'Loopback call with the GStreamer H264 decoder', 'Loopback call with GStreamer AV1 codecs',
        'Loopback call with failing GStreamer AV1 codecs', 'Screen capture through the ScreenCast portal',
        'Voice through PulseAudio devices')},
    ('core-linux', 'Voice test backtrace'): set(),
    # The core from the cache of earlier checks, as on Windows (GEL-586).
    **{('core-linux', step): CI - CANDIDATES for step in ('Native core cache key', 'Restore the native core')},
    **{('app-tests-linux', step): CI - CANDIDATES for step in ('Native core cache key', 'Restore the native core')},
    ('core-linux', 'Save the native core'): {'push to v*', 'push to main'},
    ('core-linux', 'Loopback call of the release build'): {'release build'},
    ('core-linux', 'Package the native app'): PACKAGED - {'release from prebuilt'},
    ('core-linux', 'Upload the native app'): PACKAGED - {'release from prebuilt'},
    # The Windows core from the cache of earlier checks (GEL-560): a release
    # and its candidate build it, and pull requests only read the cache.
    **{('core-windows', step): CI - CANDIDATES for step in (
        'Native core cache key', 'Restore the native core')},
    ('core-windows', 'Save the native core'): {'push to v*', 'push to main'},
    **{('core-windows', step): PACKAGED - {'release from prebuilt'} for step in (
        'Stage the native installer', 'Native installer', 'Checksum of the setup')},
    **{('core-windows', step): TEST_SIGNED for step in (
        'Authenticode test certificate', 'Sign the app and the uninstaller', 'Sign the setup')},
    # A candidate's installer is signed once its tag exists (prebuilt).
    ('core-windows', 'Sign the native update'): PACKAGED - CANDIDATES - {'release from prebuilt'},
    ('core-windows', 'Native update signature'): PACKAGED - CANDIDATES - {'release from prebuilt'},
    # Its key goes into the installer's app only.
    ('core-windows', 'Updater key'): PACKAGED - {'release from prebuilt'},
    ('core-windows', 'Install, update and remove like a user'): PACKAGED - {'release from prebuilt'},
    ('core-windows', 'Upload the native app'): PACKAGED - {'release from prebuilt'},
    ('core-windows', 'Loopback call with libwebrtc logs'): set(),
    # Without the core's tests no worker is built, so a failing run keeps no
    # cache either; pull requests write none anyway.
    **{('core-windows', step): BUILT & CORE_TESTS for step in (
        'Tests of the core with their mediasoup worker (build)', 'Rust cache also from a run that fails from here on',
        'Address for the loopback call', 'Loopback call against mediasoup 0.36')},
    # Only the runs that save the Rust cache app-tests-windows reads.
    **{('core-windows', step): {'push to v*', 'push to main', 'release merged to main'} for step in (
        'Platform tests of the app (build, for the cache)', 'Clippy (for the cache)')},
}


def inputs_from(mode):
    """desktop-native.yml's inputs as the mode's caller sets them."""
    caller, job_id, event, outputs = MODES[mode]
    job = load(caller)['jobs'][job_id]
    declared = load(WORKFLOW)['on']['workflow_call']['inputs']
    context = {**event, **outputs}

    def lookup(path):
        if path not in context:
            raise ValueError(f'{caller} {job_id}: no value for {path} in mode {mode!r}')
        return context[path]

    unknown = set(job.get('with', {})) - set(declared)
    if unknown:
        raise AssertionError(f'{caller} {job_id} passes inputs {WORKFLOW} does not have: {unknown}')
    values = {name: spec.get('default', False if spec.get('type') == 'boolean' else '')
              for name, spec in declared.items()}
    for name, value in job.get('with', {}).items():
        if isinstance(value, str) and '${{' in value:
            value = evaluate(value, lookup)
        if declared[name].get('type') == 'boolean' and not isinstance(value, bool):
            raise AssertionError(f'{caller} {job_id}: {name} is {value!r}, not a boolean')
        values[name] = value
    return values, event


def needs_of(job):
    needs = job.get('needs', [])
    return [needs] if isinstance(needs, str) else needs


def runs(mode, failing=None):
    """{job id: [names of the steps that run]} for the jobs that run in `mode`,
    where the step `failing` fails and all others succeed."""
    workflow = load(WORKFLOW)
    inputs, event = inputs_from(mode)
    results = {}
    jobs = dict(workflow['jobs'])
    ran = {}
    while jobs:
        ready = [job_id for job_id, job in jobs.items() if all(need in results for need in needs_of(job))]
        if not ready:
            raise AssertionError(f'circular needs among {sorted(jobs)}')
        for job_id in ready:
            job = jobs.pop(job_id)
            needs = needs_of(job)

            def job_lookup(path, needs=needs):
                if path.startswith('inputs.'):
                    return inputs[path.removeprefix('inputs.')]
                if path in ('github.event_name', 'github.ref'):
                    return event[path]
                parts = path.split('.')
                if parts[0] == 'needs' and parts[1] in needs and parts[2] == 'result':
                    return results[parts[1]]
                raise ValueError(f'{job_id}: cannot tell {path}')

            status_ok = all(results[need] == 'success' for need in needs)
            if not condition(job.get('if'), job_lookup, status_ok):
                results[job_id] = 'skipped'
                continue
            results[job_id] = 'success'
            outcomes, steps, steps_ok = {}, [], True
            for step in job.get('steps', []):
                def step_lookup(path):
                    parts = path.split('.')
                    if parts[0] == 'steps':
                        if parts[2] in ('outcome', 'conclusion'):
                            return outcomes.get(parts[1], 'skipped')
                        if parts[2] == 'outputs':
                            return ''
                    return job_lookup(path)

                if condition(step.get('if'), step_lookup, steps_ok):
                    steps.append(step['name'])
                    failed = step['name'] == failing
                    steps_ok = steps_ok and not failed
                    if 'id' in step:
                        outcomes[step['id']] = 'failure' if failed else 'success'
                elif 'id' in step:
                    outcomes[step['id']] = 'skipped'
            ran[job_id] = steps
            if not steps_ok:
                results[job_id] = 'failure'
    return ran


class Modes(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.runs = {mode: runs(mode) for mode in MODES}

    def test_each_mode_runs_its_jobs(self):
        found = {job_id: {mode for mode in MODES if job_id in self.runs[mode]}
                 for job_id in load(WORKFLOW)['jobs']}
        self.assertEqual(found, {job: set(modes) for job, modes in JOBS.items()})

    def test_each_mode_runs_its_steps(self):
        found = {}
        for job_id, job in load(WORKFLOW)['jobs'].items():
            for step in job.get('steps', []):
                modes = {mode for mode in MODES if step['name'] in self.runs[mode].get(job_id, [])}
                if modes != set(JOBS[job_id]):
                    found[(job_id, step['name'])] = modes
        self.assertEqual(found, {key: set(modes) for key, modes in STEPS.items()})

    def test_a_release_merged_to_main_builds_as_its_candidate_did(self):
        merged, _ = inputs_from('release merged to main')
        candidate, _ = inputs_from('release candidate')
        self.assertEqual(merged, candidate)
        # Except for what only a run that saves the Rust cache builds.
        merged_runs = {job: [step for step in steps if not step.endswith('for the cache)')]
                       for job, steps in self.runs['release merged to main'].items()}
        self.assertEqual(merged_runs, self.runs['release candidate'])

    def test_only_a_pull_request_that_changes_none_of_their_inputs_skips_the_core_tests(self):
        for mode in MODES:
            with self.subTest(mode=mode):
                self.assertIs(inputs_from(mode)[0]['core_tests'], mode in CORE_TESTS)

    def test_step_names_are_unique_in_a_job(self):
        for job_id, job in load(WORKFLOW)['jobs'].items():
            names = [step.get('name') for step in job.get('steps', [])]
            with self.subTest(job=job_id):
                self.assertNotIn(None, names)
                self.assertEqual(len(names), len(set(names)))


class WindowsSigning(unittest.TestCase):
    """The order of the Windows installer's steps, each on what the one before
    it made: a setup whose signing failed is neither tested nor uploaded."""
    CHAIN = ['Stage the native installer', 'Authenticode test certificate', 'Sign the app and the uninstaller',
             'Native installer', 'Sign the setup', 'Checksum of the setup', 'Sign the native update',
             'Upload the native app']
    # They use the finished setup, and nothing uses them.
    CHECKS = ['Native update signature', 'Install, update and remove like a user']

    def test_the_steps_run_in_this_order(self):
        ran = runs('push to v*')['core-windows']
        self.assertEqual([step for step in ran if step in self.CHAIN], self.CHAIN)

    def test_after_a_failure_nothing_is_made_of_the_setup(self):
        for index, failing in enumerate(self.CHAIN[:-1]):
            with self.subTest(failing=failing):
                ran = runs('push to v*', failing)['core-windows']
                self.assertIn(failing, ran)
                later = self.CHAIN[index + 1:] + (self.CHECKS if failing != 'Sign the native update' else self.CHECKS[:1])
                self.assertEqual([step for step in ran if step in later], [])

    def test_an_unsigned_build_stops_at_a_failure_too(self):
        # A candidate and a release build skip the three Authenticode steps.
        chain = [step for step in self.CHAIN if step not in (
            'Authenticode test certificate', 'Sign the app and the uninstaller', 'Sign the setup')]
        for mode in ('release candidate', 'release build'):
            # A candidate's setup gets its updater signature after the tag (prebuilt).
            steps = [step for step in chain if mode != 'release candidate' or step != 'Sign the native update']
            self.assertEqual([step for step in runs(mode)['core-windows'] if step in self.CHAIN], steps)
            for index, failing in enumerate(steps[:-1]):
                with self.subTest(mode=mode, failing=failing):
                    ran = runs(mode, failing)['core-windows']
                    self.assertIn(failing, ran)
                    self.assertEqual([step for step in ran if step in steps[index + 1:]], [])

    def test_the_scripts_sign_where_the_steps_do(self):
        value = load(WORKFLOW)['jobs']['core-windows']['env']['GELABBER_AUTHENTICODE']
        for mode in JOBS['core-windows']:
            inputs, _ = inputs_from(mode)
            with self.subTest(mode=mode):
                self.assertEqual(evaluate(value, lambda path: inputs[path.removeprefix('inputs.')]),
                                 'test' if mode in TEST_SIGNED else '')


class WindowsCoreCache(unittest.TestCase):
    """The Windows core that check runs keep in an Actions cache (GEL-560).
    Every cache step of core-windows counts, except the libwebrtc package
    that the job is handed over, so a new one cannot slip past."""

    @classmethod
    def setUpClass(cls):
        steps = load(WORKFLOW)['jobs']['core-windows']['steps']
        cls.caches = {step['name']: step['uses'] for step in steps
                      if step.get('uses', '').startswith('actions/cache')
                      and not str(step['with']['key']).startswith('${{ needs.')}

    def test_there_is_one_to_restore_and_one_to_save(self):
        self.assertEqual(sorted(uses.split('@')[0] for uses in self.caches.values()),
                         ['actions/cache/restore', 'actions/cache/save'])

    def test_a_release_and_its_candidate_never_read_or_write_it(self):
        for mode in (*CANDIDATES, 'release build'):
            with self.subTest(mode=mode):
                self.assertEqual([step for step in runs(mode)['core-windows'] if step in self.caches], [])

    def test_only_pushes_save_it(self):
        saves = {name for name, uses in self.caches.items() if uses.startswith('actions/cache/save@')}
        for mode in JOBS['core-windows']:
            with self.subTest(mode=mode):
                ran = saves & set(runs(mode)['core-windows'])
                self.assertEqual(bool(ran), MODES[mode][2]['github.event_name'] == 'push' and mode not in CANDIDATES)


class WindowsUnoptimisedApp(unittest.TestCase):
    """Without packages, core-windows leaves the app's own crates unoptimised (GEL-774)."""

    def setUp(self):
        self.step = next(step for step in load(WORKFLOW)['jobs']['core-windows']['steps']
                         if step.get('id') == 'native')

    def test_whatever_ships_is_optimised(self):
        for mode in BUILT:
            with self.subTest(mode=mode):
                inputs, _ = inputs_from(mode)
                packaged = evaluate(self.step['env']['PACKAGED'], lambda path: inputs[path.removeprefix('inputs.')])
                self.assertIs(packaged, mode in PACKAGED)
        self.assertIn("if ($env:PACKAGED -ne 'true')", self.step['run'])
        self.assertIn('cargo build --release @unoptimised ', self.step['run'])

    def test_the_crates_exist(self):
        # Cargo only warns about a --config profile for a package it does not know.
        named = set(re.findall(r"'(gelabber[a-z-]*)'", self.step['run']))
        members = {tomllib.loads(path.read_text())['package']['name'] for path in (ROOT / 'desktop').glob('*/Cargo.toml')}
        self.assertTrue(named)
        self.assertLessEqual(named, members)


class WindowsPackage(unittest.TestCase):
    """What part 1 of the app's THIRD-PARTY-NOTICES.txt says about the job
    that builds the Windows package (desktop/packaging/third-party-notices.py
    reads the build settings and the check script; this holds the wiring)."""
    INSTALLER = 'gelabber-native-windows-x64-setup.exe'
    ARTIFACT = 'gelabber-native-windows-x64'
    CHECK = './desktop/packaging/native/windows/check-binaries.ps1'
    SETTINGS = 'desktop/native/windows-build.env'

    @classmethod
    def setUpClass(cls):
        cls.workflow = load(WORKFLOW)
        cls.windows = cls.workflow['jobs']['core-windows']

    def test_the_job_builds_with_the_build_settings(self):
        steps = self.windows['steps']
        loads = [index for index, step in enumerate(steps)
                 if self.SETTINGS in str(step.get('run', '')) and 'GITHUB_ENV' in str(step.get('run', ''))]
        self.assertEqual(len(loads), 1)
        self.assertNotIn('if', steps[loads[0]])
        builds = [index for index, step in enumerate(steps)
                  if 'cargo ' in str(step.get('run', '')) or 'rust-cache' in step.get('uses', '')]
        self.assertTrue(builds)
        self.assertLess(loads[0], min(builds))
        # Nothing sets the variables again.
        for scope, env in [('workflow', self.workflow.get('env', {})), ('job', self.windows.get('env', {})),
                           *[(step['name'], step.get('env', {})) for step in steps]]:
            with self.subTest(scope=scope):
                self.assertFalse({'RUSTFLAGS', 'MESON_ARGS', 'CARGO_ENCODED_RUSTFLAGS'} & set(env))
        for step in steps[loads[0] + 1:]:
            with self.subTest(step=step['name']):
                self.assertNotRegex(str(step.get('run', '')), r'RUSTFLAGS|MESON_ARGS')
        # Nor do the scripts the job runs (outside comments).
        called = {ROOT / script for step in steps
                  for script in re.findall(r'\./(desktop/\S+\.ps1)\b', str(step.get('run', '')))}
        self.assertIn('authenticode.ps1', {script.name for script in called})
        for script in called:
            code = '\n'.join(line for line in script.read_text().splitlines() if not line.lstrip().startswith('#'))
            with self.subTest(script=script.name):
                self.assertNotRegex(code, r'RUSTFLAGS|MESON_ARGS')

    def test_every_build_runs_the_check_of_the_binaries(self):
        checks = [step for step in self.windows['steps'] if step.get('run') == self.CHECK]
        self.assertEqual(len(checks), 1)
        named = [checks[0]['name']]
        # A failed check fails the job.
        self.assertFalse(checks[0].get('continue-on-error', False))
        self.assertFalse(self.windows.get('continue-on-error', False))
        for mode in JOBS['core-windows']:
            with self.subTest(mode=mode):
                self.assertIn(named[0], runs(mode)['core-windows'])

    def test_a_release_takes_the_windows_installer_from_that_job_only(self):
        release = load('desktop-release.yml')['jobs']
        upload = release['release-asset-windows']
        self.assertEqual(needs_of(upload), ['build'])
        self.assertEqual(release['build']['uses'], f'./.github/workflows/{WORKFLOW}')
        # The jobs of the build that upload the installer: core-windows, and
        # prebuilt, which signs core-windows' installer of the candidate run and builds nothing.
        uploaders = {job_id for job_id, job in self.workflow['jobs'].items() for step in job.get('steps', [])
                     if step.get('uses', '').startswith('actions/upload-artifact@')
                     and step['with']['name'] == self.ARTIFACT}
        self.assertEqual(uploaders, {'core-windows', 'prebuilt'})
        prebuilt = ' '.join(str(step.get('run', '')) for step in self.workflow['jobs']['prebuilt']['steps'])
        for mark in ('cargo ', 'makensis', 'build-installer'):
            self.assertNotIn(mark, prebuilt)
        downloads = [step['with'] for step in self.workflow['jobs']['prebuilt']['steps']
                     if step.get('uses', '').startswith('actions/download-artifact@')
                     and step['with']['name'] == self.ARTIFACT]
        self.assertEqual([d['run-id'] for d in downloads], ['${{ inputs.prebuilt_run }}'])
        # No other job of any workflow makes or handles the installer.
        allowed = {(WORKFLOW, 'core-windows'), (WORKFLOW, 'prebuilt'), ('desktop-release.yml', 'release-asset-windows')}
        found = [(name, job_id) for name in names() for job_id, job in load(name).get('jobs', {}).items()
                 if (name, job_id) not in allowed
                 and any(self.INSTALLER in str(step.get('run', '')) + str(step.get('with', ''))
                         or 'build-installer.ps1' in str(step.get('run', '')) for step in job.get('steps', []))]
        self.assertEqual(found, [])


class Expressions(unittest.TestCase):
    """The evaluator against the rules of GitHub's expression docs."""

    def value(self, text, **context):
        return evaluate(text, lambda path: context[path.replace('.', '_').replace('-', '_')])

    def test_operators_return_an_operand(self):
        self.assertEqual(self.value("inputs.tag || 'none'", inputs_tag=''), 'none')
        self.assertEqual(self.value("inputs.tag && 'set'", inputs_tag='v1'), 'set')
        self.assertEqual(self.value("inputs.tag && 'set'", inputs_tag=''), '')

    def test_loose_equality(self):
        self.assertIs(self.value("'Push' == 'push'"), True)
        self.assertIs(self.value("inputs.flag == 'true'", inputs_flag=True), False)
        self.assertIs(self.value('inputs.flag == 1', inputs_flag=True), True)
        self.assertIs(self.value("'' == 0"), True)
        self.assertIs(self.value("needs.x-y.outputs.n != ''", needs_x_y_outputs_n='1'), True)

    def test_precedence_and_negation(self):
        text = "(github.event_name != 'pull_request' && github.event_name != 'release') || inputs.c"
        for event, flag, expected in (('pull_request', False, False), ('pull_request', True, True),
                                      ('release', False, False), ('push', False, True)):
            with self.subTest(event=event, flag=flag):
                self.assertEqual(bool(self.value(text, github_event_name=event, inputs_c=flag)), expected)
        self.assertIs(self.value('!inputs.c && true', inputs_c=False), True)

    def test_status_functions(self):
        lookup = {'steps.a.outcome': 'success'}.__getitem__
        self.assertTrue(condition("steps.a.outcome == 'success'", lookup))
        self.assertFalse(condition("steps.a.outcome == 'success'", lookup, status_ok=False))
        self.assertTrue(condition("${{ !cancelled() && steps.a.outcome == 'success' }}", lookup, status_ok=False))
        self.assertFalse(condition('failure()', lookup))

    def test_what_it_cannot_read_raises(self):
        for text in ("inputs.a ~ 'b'", "fromJSON('[1]')[0]", "'open", 'a == ', 'x ${{ y }}'):
            with self.subTest(text=text):
                with self.assertRaises((ValueError, KeyError)):
                    self.value(text, inputs_a='', a='', y='')


if __name__ == '__main__':
    unittest.main()
