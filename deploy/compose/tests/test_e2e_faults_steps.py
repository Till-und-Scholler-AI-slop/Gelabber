"""The steps of e2e-extended.yml's `faults` job that decide a result, in
.github/workflows/scripts (GEL-471): the fault runs (e2e-faults.sh), the
browser checks against a running app (e2e-server-checks.sh) and the PWA
smoke (e2e-pwa-smoke.sh).

Each real script runs from a copy of .github/workflows/scripts in a scratch
repository root, with stand-ins on PATH for the programs it starts; they
record their calls in CALLS. `sleep` is one of them, so a wait loop
retries at once, and READY_SECONDS=0 stands for a deadline that passed.
"""
from contextlib import closing
import os
from pathlib import Path
import shutil
import select
import subprocess
import tempfile
import unittest

import workflow_data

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

    def run(self, **env):
        env = dict(os.environ, PATH=f'{self.bin}:{os.environ["PATH"]}', ROOT=str(self.root),
                   CALLS=str(self.calls), TMPDIR=str(self.tmp), **env)
        # From elsewhere: the script finds the root itself.
        return subprocess.run(['bash', str(self.script)], cwd=self.tmp, env=env,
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

    def run_faults(self, failing=''):
        scratch = Scratch(self, 'e2e-faults.sh', {'node': self.NODE})
        result = scratch.run(GELABBER_E2E_MEDIA_FAULT_ENV=self.SFU[0],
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

    def test_the_job_runs_the_script(self):
        steps = workflow_data.load('e2e-extended.yml')['jobs']['faults']['steps']
        runs = [step.get('run', '') for step in steps]
        for script in ('e2e-faults.sh', 'e2e-server-checks.sh', 'e2e-pwa-smoke.sh'):
            with self.subTest(script=script):
                self.assertIn(f'.github/workflows/scripts/{script}', runs)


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
