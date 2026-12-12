"""The steps of e2e-extended.yml's browser jobs that decide a result, in
.github/workflows/scripts (GEL-471): the fault runs (e2e-faults.sh, in the
`faults` shards), the browser checks against a running app
(e2e-server-checks.sh, in the `server-checks` jobs) and the PWA smoke
(e2e-pwa-smoke.sh, in `pwa-smoke`).

Each real script runs from a copy of .github/workflows/scripts in a scratch
repository root, with stand-ins on PATH for the programs it starts; they
record their calls in CALLS. `sleep` is one of them, so a wait loop
retries at once, and READY_SECONDS=0 stands for a deadline that passed.
"""
from contextlib import closing
import os
from pathlib import Path
import re
import shutil
import select
import subprocess
import tempfile
import unittest

import workflow_data
from workflow_expressions import evaluate

ROOT = workflow_data.ROOT
SCRIPTS = ROOT / '.github/workflows/scripts'

# Records `<name> <args>` with the working directory relative to the root.
RECORD = r'''#!/usr/bin/env python3
import os, sys
name = os.path.basename(sys.argv[0])
where = os.path.relpath(os.getcwd(), os.environ['ROOT'])
with open(os.environ['CALLS'], 'a') as calls:
    calls.write(' '.join([name, *sys.argv[1:]]) + (f' (in {where})' if where != '.' else '') + '\n')
'''
# A server that runs until it is stopped: it records its start, pid and the
# environment it was given, logs a line and waits. With VITE_LAZY, Vite comes
# up only once curl asked for it: the checks then run before it unless the
# script waits for it.
SERVER = RECORD + r'''
import signal, time
if name == 'node' and os.environ.get('VITE_LAZY'):
    deadline = time.monotonic() + 30
    while ('curl -fsS http://127.0.0.1:5174/' not in open(os.environ['CALLS']).read()
           and time.monotonic() < deadline):
        time.sleep(0.01)
with open(os.environ['CALLS'], 'a') as calls:
    calls.write(f'started {name} pid={os.getpid()} ice={os.environ.get("MEDIA_ICE_BIND", "")} '
                f'advertised={os.environ.get("MEDIA_ADVERTISED_IP", "")}\n')
print(f'{name} log line', flush=True)
signal.pause()
'''
# Ready once the server behind the URL started. With CURL_NEVER the servers
# run but never answer: it fails once the script's servers have all started
# (SERVERS), so none is stopped before it could record itself.
CURL = RECORD + r'''
import time
servers = {'http://127.0.0.1:8080/ready': 'gelabber-api', 'http://127.0.0.1:8081/ready': 'gelabber-media',
           'http://127.0.0.1:5174/': 'node', 'http://127.0.0.1:4173/': 'docker'}
url = sys.argv[-1]
started = open(os.environ['CALLS']).read()
deadline = time.monotonic() + 30
while (os.environ.get('CURL_NEVER') and started.count('started ') < int(os.environ.get('SERVERS', '0'))
       and time.monotonic() < deadline):
    time.sleep(0.01)
    started = open(os.environ['CALLS']).read()
up = servers[url] == 'docker' and 'docker run' in started or f'started {servers[url]} ' in started
sys.exit(0 if up and not os.environ.get('CURL_NEVER') else 7)
'''
NPM = RECORD + r'''
sys.exit(int(os.environ.get('NPM_STATUS', '0')) if 'test:' in ' '.join(sys.argv) else 0)
'''
DOCKER = RECORD + r'''
if sys.argv[1:2] == ['logs']:
    print('nginx log line')
'''
# `ip -4 -o addr show scope global`, one line per address.
IP = r'''#!/bin/sh
echo '2: eth0    inet 10.1.2.3/24 brd 10.1.2.255 scope global dynamic eth0\       valid_lft 86000sec'
echo '3: docker0    inet 172.17.0.1/16 brd 172.17.255.255 scope global docker0\       valid_lft forever'
'''


class Scratch:
    """A scratch root with the script, its stand-ins and their record."""

    def __init__(self, case, script, stand_ins):
        self.root = Path(case.enterContext(tempfile.TemporaryDirectory())).resolve()
        scripts = self.root / '.github/workflows/scripts'
        scripts.mkdir(parents=True)
        shutil.copy(SCRIPTS / script, scripts)
        self.script = scripts / script
        (self.root / 'web').mkdir()
        self.bin = self.root / 'bin'
        self.bin.mkdir()
        for name, text in {'sleep': RECORD, **stand_ins}.items():
            self.add(self.bin / name, text)
        self.calls = self.root / 'calls'
        self.calls.touch()
        self.tmp = self.root / 'tmp'
        self.tmp.mkdir()

    def add(self, path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        path.chmod(0o755)

    def run(self, *args, **env):
        env = dict(os.environ, PATH=f'{self.bin}:{os.environ["PATH"]}', ROOT=str(self.root),
                   CALLS=str(self.calls), TMPDIR=str(self.tmp), **env)
        # From elsewhere: the script finds the root itself.
        return subprocess.run(['bash', str(self.script), *args], cwd=self.tmp, env=env,
                              capture_output=True, text=True, timeout=120)

    def run_step(self, step, matrix, **env):
        """A workflow step's `run` from the root, with its `env` for this matrix leg."""
        env.update({name: str(evaluate(value, lambda path: matrix[path.removeprefix('matrix.')]))
                    for name, value in step.get('env', {}).items()})
        env = dict(os.environ, PATH=f'{self.bin}:{os.environ["PATH"]}', ROOT=str(self.root),
                   CALLS=str(self.calls), TMPDIR=str(self.tmp), **env)
        return subprocess.run(['bash', '-c', step['run']], cwd=self.root, env=env,
                              capture_output=True, text=True, timeout=120)

    def recorded(self, prefix=''):
        return [line for line in self.calls.read_text().splitlines()
                if line.startswith(prefix) and not line.startswith('sleep')]


class FaultRuns(unittest.TestCase):
    """e2e-faults.sh, with a stand-in node for web/scripts/e2e/fault-run.mjs."""

    NODE = RECORD + r'''
env = os.environ
with open(env['CALLS'], 'a') as calls:
    calls.write('|'.join([env['GELABBER_E2E_BROWSER'], env['GELABBER_E2E_PROFILE'],
                          env['GELABBER_E2E_MEDIA_FAULT_ENV'], env['GELABBER_E2E_MEDIA_MANIFEST'],
                          env['GELABBER_E2E_REPORT']]) + '\n')
failing = env.get('FAILING', '')
sys.exit(1 if f"{env['GELABBER_E2E_BROWSER']}/{env['GELABBER_E2E_PROFILE']}" in failing.split() else 0)
'''
    SFU = ['/tmp/private-media-control.env', '/tmp/media-control-manifest.json']

    def run_faults(self, *args, failing=''):
        scratch = Scratch(self, 'e2e-faults.sh', {'node': self.NODE})
        result = scratch.run(*args, GELABBER_E2E_MEDIA_FAULT_ENV=self.SFU[0],
                             GELABBER_E2E_MEDIA_MANIFEST=self.SFU[1], FAILING=failing)
        lines = scratch.calls.read_text().splitlines()
        return result, [line.split('|') for line in lines if '|' in line], \
            [line for line in lines if line.startswith('node ')]

    def test_every_profile_runs_after_a_failure_and_the_step_fails(self):
        result, runs, nodes = self.run_faults(failing='chromium/core-faults')
        # The script itself prints nothing; fault-run.mjs reports.
        self.assertEqual((result.returncode, result.stdout, result.stderr), (1, '', ''))
        # The faults in both browsers, the scenarios in Chromium; the core
        # profiles without the SFU's env and manifest.
        self.assertEqual([run[:4] for run in runs], [
            ['chromium', 'core-faults', '', ''],
            ['chromium', 'media-faults', *self.SFU],
            ['chromium', 'core', '', ''],
            ['chromium', 'media', *self.SFU],
            ['chromium', 'access', *self.SFU],
            ['firefox', 'core-faults', '', ''],
            ['firefox', 'media-faults', *self.SFU],
        ])
        self.assertEqual({run[4] for run in runs},
                         {f'/tmp/gelabber-e2e/{run[0]}-{run[1]}.json' for run in runs})
        self.assertEqual(set(nodes), {'node web/scripts/e2e/fault-run.mjs'})

    def test_a_failure_in_the_last_run_fails_the_step_too(self):
        result, runs, _ = self.run_faults(failing='firefox/media-faults')
        self.assertEqual(result.returncode, 1)
        self.assertEqual(len(runs), 7)

    def test_all_runs_green_pass(self):
        result, runs, _ = self.run_faults()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(runs), 7)

    def test_a_shard_runs_the_profiles_it_names_in_its_browser(self):
        result, runs, _ = self.run_faults('chromium', 'core', 'access', failing='chromium/core')
        self.assertEqual(result.returncode, 1)
        self.assertEqual([run[:4] for run in runs], [['chromium', 'core', '', ''],
                                                     ['chromium', 'access', *self.SFU]])
        result, runs, _ = self.run_faults('firefox')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([run[:2] for run in runs], [['firefox', 'core-faults'], ['firefox', 'media-faults']])

    def test_a_profile_the_browser_does_not_run_fails_before_any_run(self):
        for args, message in ((('firefox', 'media-faults', 'core'), 'firefox runs no profile core'),
                              (('webkit',), 'no browser webkit')):
            with self.subTest(args=args):
                result, runs, _ = self.run_faults(*args)
                self.assertEqual(result.returncode, 2)
                self.assertIn(message, result.stderr)
                self.assertEqual(runs, [])


def profile_cases():
    """web/scripts/e2e/profiles.mjs: each profile's cases."""
    text = (ROOT / 'web/scripts/e2e/profiles.mjs').read_text()
    found = re.findall(r'^  "?([\w-]+)"?: \{\n(?:    .*\n)*?    cases: \[([^\]]*)\]', text, re.M)
    return {profile: re.findall(r'"([^"]+)"', cases) for profile, cases in found}


def server_checks():
    """The checks web/scripts/e2e/server-checks.mjs lists, in its order."""
    text = (ROOT / 'web/scripts/e2e/server-checks.mjs').read_text()
    listing = re.search(r'^const scripts = \[\n(.*?)^\];', text, re.M | re.S)[1]
    return re.findall(r'^  \[?\n?\s*"([\w/.-]+\.mjs)",', listing, re.M)


class Shards(unittest.TestCase):
    """The `faults` and `server-checks` jobs together run every fault case
    and every check exactly once, each job with only its browsers (GEL-584)."""

    def setUp(self):
        self.jobs = workflow_data.load('e2e-extended.yml')['jobs']

    def legs(self, job):
        matrix = self.jobs[job]['strategy']['matrix']
        self.assertEqual(set(matrix), {'include'}, 'every leg is listed in full')
        self.assertFalse(self.jobs[job]['strategy']['fail-fast'])
        return matrix['include']

    def step(self, job, script):
        return next(step for step in self.jobs[job]['steps'] if script in step.get('run', ''))

    def fault_runs(self, step=None, matrix=None):
        scratch = Scratch(self, 'e2e-faults.sh', {'node': FaultRuns.NODE})
        sfu = dict(GELABBER_E2E_MEDIA_FAULT_ENV=FaultRuns.SFU[0], GELABBER_E2E_MEDIA_MANIFEST=FaultRuns.SFU[1])
        result = scratch.run(**sfu) if step is None else scratch.run_step(step, matrix, **sfu)
        self.assertEqual(result.returncode, 0, result.stderr)
        return [tuple(line.split('|')[:2]) for line in scratch.calls.read_text().splitlines() if '|' in line]

    def test_the_fault_shards_run_every_case_once(self):
        cases = profile_cases()
        everything = self.fault_runs()
        # e2e-faults.sh knows every profile of profiles.mjs.
        self.assertEqual({profile for _, profile in everything}, set(cases))
        step = self.step('faults', 'e2e-faults.sh')
        sharded = [run for leg in self.legs('faults') for run in self.fault_runs(step, leg)]
        self.assertEqual(sorted(sharded), sorted(everything))
        self.assertEqual(sorted((engine, case) for engine, profile in sharded for case in cases[profile]),
                         sorted((engine, case) for engine, profile in everything for case in cases[profile]))

    def test_each_fault_shard_installs_only_its_browser(self):
        install = self.step('faults', 'playwright-browsers.sh')
        self.assertIn('playwright-browsers.sh "$BROWSER"', install['run'])
        self.assertEqual(install['env']['BROWSER'], '${{ matrix.browser }}')
        step = self.step('faults', 'e2e-faults.sh')
        for leg in self.legs('faults'):
            with self.subTest(leg=leg):
                self.assertEqual({engine for engine, _ in self.fault_runs(step, leg)}, {leg['browser']})

    def test_the_server_check_jobs_run_every_check_once(self):
        checks = server_checks()
        self.assertEqual(len(checks), 7, checks)
        step = self.step('server-checks', 'e2e-server-checks.sh')
        self.assertEqual(step['run'], '.github/workflows/scripts/e2e-server-checks.sh $CHECKS')
        named = [check for leg in self.legs('server-checks')
                 for check in evaluate(step['env']['CHECKS'], lambda path: leg[path.removeprefix('matrix.')]).split()]
        self.assertEqual(sorted(named), sorted(checks))
        install = self.step('server-checks', 'playwright-browsers.sh')
        self.assertIn('playwright-browsers.sh $BROWSERS', install['run'])
        self.assertEqual(install['env']['BROWSERS'], '${{ matrix.browsers }}')

    def test_the_pwa_smoke_needs_no_server(self):
        job = self.jobs['pwa-smoke']
        self.assertEqual(job['needs'], 'plan')
        self.assertNotIn('services', job)
        self.assertEqual(self.step('pwa-smoke', 'e2e-pwa-smoke.sh')['run'],
                         '.github/workflows/scripts/e2e-pwa-smoke.sh')
        self.assertIn('playwright-browsers.sh chromium\n', self.step('pwa-smoke', 'playwright-browsers.sh')['run'])

    def test_each_job_uploads_under_its_own_name(self):
        for job in ('faults', 'server-checks'):
            with self.subTest(job=job):
                uploads = [step['with']['name'] for step in self.jobs[job]['steps']
                           if step.get('uses', '').startswith('actions/upload-artifact@')]
                self.assertEqual(len(uploads), 1)
                self.assertIn('${{ strategy.job-index }}', uploads[0])


class ServerChecks(unittest.TestCase):
    """e2e-server-checks.sh with stand-in servers, Vite (node), curl and npm."""

    def scratch(self):
        scratch = Scratch(self, 'e2e-server-checks.sh', {
            'pulseaudio': RECORD, 'pactl': RECORD, 'ip': IP, 'curl': CURL, 'npm': NPM,
            'node': SERVER})
        for name in ('gelabber-api', 'gelabber-media'):
            scratch.add(scratch.root / 'backend/target/debug' / name, SERVER)
        return scratch

    def run_checks(self, scratch, **env):
        result = scratch.run(GELABBER_SMOKE_URL='http://127.0.0.1:5174', **env)
        self.addCleanup(self.stop, scratch)
        return result

    def pids(self, scratch):
        return [int(line.split('pid=')[1].split()[0]) for line in scratch.recorded('started ')]

    def stop(self, scratch):
        for pid in self.pids(scratch):
            try:
                os.kill(pid, 9)
            except ProcessLookupError:
                pass

    def assert_stopped(self, scratch):
        pids = self.pids(scratch)
        self.assertEqual(len(pids), 3)
        # The trap's SIGTERM reaches them as the script exits: wait for each exit.
        alive = [pid for pid in pids if not exits(pid, within=10)]
        self.assertEqual(alive, [], 'the script left its servers running')

    def test_the_checks_run_once_all_three_answer(self):
        scratch = self.scratch()
        result = self.run_checks(scratch, VITE_LAZY='1')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = scratch.recorded()
        checks = calls.index('npm run --prefix web test:e2e-server')
        self.assertEqual(len([c for c in calls[:checks] if c.startswith('started ')]), 3)
        self.assertEqual(calls[:2], ['pulseaudio --start --exit-idle-time=-1',
                                     'pactl load-module module-null-sink sink_name=gelabber-speakers'])
        # Vite from web/, the SFU on the first address that is not loopback.
        self.assertIn('node node_modules/vite/bin/vite.js --host 127.0.0.1 --port 5174 --strictPort (in web)',
                      calls)
        media = next(c for c in calls if c.startswith('started gelabber-media '))
        self.assertTrue(media.endswith('ice=10.1.2.3:0 advertised=10.1.2.3'), media)
        self.assert_stopped(scratch)

    def test_the_checks_named_reach_server_checks_mjs(self):
        scratch = self.scratch()
        result = scratch.run('e2e/chat-workflows.mjs', 'smoke-reactions.mjs',
                             GELABBER_SMOKE_URL='http://127.0.0.1:5174')
        self.addCleanup(self.stop, scratch)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('npm run --prefix web test:e2e-server -- e2e/chat-workflows.mjs smoke-reactions.mjs',
                      scratch.recorded())

    def test_the_checks_result_is_the_steps(self):
        scratch = self.scratch()
        result = self.run_checks(scratch, NPM_STATUS='3', VITE_LAZY='1')
        self.assertEqual(result.returncode, 3)
        self.assert_stopped(scratch)

    def test_servers_that_do_not_answer_in_time_fail_with_their_logs(self):
        scratch = self.scratch()
        result = self.run_checks(scratch, CURL_NEVER='1', SERVERS='3', READY_SECONDS='0')
        self.assertEqual(result.returncode, 1)
        self.assertIn('API, SFU or Vite did not come up within 0s', result.stdout)
        for log in ('api', 'media', 'vite'):
            self.assertIn(f'==> {scratch.tmp}/gelabber-checks-{log}.log <==', result.stdout)
        self.assertNotIn('npm run --prefix web test:e2e-server', scratch.recorded())
        self.assert_stopped(scratch)


def exits(pid, within):
    """Whether the process has ended or ends within `within` seconds."""
    if hasattr(select, 'kqueue'):
        # macOS has no pidfd. Registering after the process exited gives ESRCH.
        with closing(select.kqueue()) as queue:
            event = select.kevent(pid, filter=select.KQ_FILTER_PROC, flags=select.KQ_EV_ADD,
                                  fflags=select.KQ_NOTE_EXIT)
            try:
                events = queue.control([event], 1, within)
            except ProcessLookupError:
                return True
            return any(e.fflags & select.KQ_NOTE_EXIT for e in events)
    try:
        fd = os.pidfd_open(pid)
    except ProcessLookupError:
        return True
    with os.fdopen(fd) as handle:
        # A pidfd turns readable when its process ends.
        return bool(select.select([handle], [], [], within)[0])


class PwaSmoke(unittest.TestCase):
    """e2e-pwa-smoke.sh with a stand-in docker, curl and npm."""

    def run_smoke(self, dockerfile=None, **env):
        scratch = Scratch(self, 'e2e-pwa-smoke.sh', {'curl': CURL, 'npm': NPM, 'docker': DOCKER})
        text = dockerfile if dockerfile is not None else (ROOT / 'web/Dockerfile').read_text()
        (scratch.root / 'web/Dockerfile').write_text(text)
        return scratch, scratch.run(**env)

    def test_the_smoke_runs_against_the_nginx_the_dockerfile_names(self):
        scratch, result = self.run_smoke()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = scratch.recorded()
        self.assertEqual(calls[0], 'npm run --prefix web build')
        self.assertEqual(calls[-1], 'npm run --prefix web test:pwa-smoke')
        run = next(call for call in calls if call.startswith('docker run '))
        image = run.split()[-1]
        self.assertTrue(image.startswith('nginx:'), run)
        self.assertIn(f'FROM {image}', (ROOT / 'web/Dockerfile').read_text())
        root = scratch.root
        for mount in (f'{root}/web/dist:/usr/share/nginx/html:ro',
                      f'{root}/web/nginx.conf:/etc/nginx/conf.d/default.conf:ro'):
            self.assertIn(f'-v {mount}', run)
        self.assertIn('--name gelabber-pwa-test -p 127.0.0.1:4173:80', run)

    def test_the_smokes_result_is_the_steps(self):
        _, result = self.run_smoke(NPM_STATUS='4')
        self.assertEqual(result.returncode, 4)

    def test_an_nginx_that_does_not_answer_in_time_fails_with_its_log(self):
        scratch, result = self.run_smoke(CURL_NEVER='1', READY_SECONDS='0')
        self.assertEqual(result.returncode, 1)
        self.assertIn('nginx log line', result.stdout)
        self.assertIn('docker logs gelabber-pwa-test', scratch.recorded())
        self.assertNotIn('npm run --prefix web test:pwa-smoke', scratch.recorded())

    def test_a_dockerfile_without_nginx_fails_before_docker(self):
        scratch, result = self.run_smoke(dockerfile='FROM node:26 AS build\n')
        self.assertEqual(result.returncode, 1)
        self.assertIn('names no nginx image', result.stderr)
        self.assertEqual(scratch.recorded('docker'), [])


if __name__ == '__main__':
    unittest.main()
