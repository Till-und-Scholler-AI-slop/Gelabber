"""Prints the receive-loss case's ramp-up of Extended E2E runs as TSV (GEL-652).

Usage: ramp_up.py RUN_ID...

Needs gh, signed in, and unexpired `app-acceptance-chromium-*` artifacts. Each
attempt of a run has a report of its own. Times are in milliseconds; an empty
field was not reached or not recorded.
"""
import io
import json
import re
import subprocess
import sys
import zipfile

REPO = 'repos/Till-und-Scholler-AI-slop/Gelabber'
CASE = 'receive-loss-one-viewer-steps-down'
TOP = [2, 2]
COLUMNS = ('finished', 'run', 'commit', 'mediasoup', 'chromium', 'result', 'joined_first', 'publisher_at_join',
           'first_ramp_up', 'second_ramp_up', 'lossy_layer_at_loss', 'other_layer_at_loss', 'lossy_on_top_before_loss',
           'other_left_top_after', 'other_stayed_on_top', 'step_down', 'recovery')


def api(path, *args):
    return subprocess.check_output(['gh', 'api', *args, f'{REPO}/{path}'])


def mediasoup(commit):
    lock = api(f'contents/backend/Cargo.lock?ref={commit}', '-H', 'Accept: application/vnd.github.raw').decode()
    return re.search(r'name = "mediasoup"\nversion = "([^"]+)', lock)[1]


def reached_top(history):
    return next((at for *layer, at in history if layer == TOP), None)


def ramp_up(history):
    at = reached_top(history)
    return None if at is None else at - history[0][2]


def line(run, report):
    case = next(r for r in report['results'] if r['id'] == CASE)
    metrics = case['metrics']
    lossy, other = metrics['before']['lossy'], metrics['before']['other']
    # The other viewer's last sample: its history goes on past the start of the loss.
    watched = metrics.get('other', {})
    end = metrics.get('sample') or watched.get('recovery', watched)['last']
    top_at = reached_top(end['layerHistory'])
    left_at = top_at and next((at for spatial, _, at in end['layerHistory'] if at > top_at and spatial < TOP[0]), None)
    first, second = sorted((lossy['layerHistory'], end['layerHistory']), key=lambda history: history[0][2])
    *lossy_layer, lossy_since = lossy['layerHistory'][-1]
    return (report['at'], run, report['source'][:9], mediasoup(report['source']), report['browser']['version'],
            case.get('reason') or case['status'], 'lossy' if first is lossy['layerHistory'] else 'other',
            # The layer of the first report shows what the publisher sent by then.
            'upper layers on' if first[0][0] == TOP[0] else 'upper layers off',
            ramp_up(first), ramp_up(second),
            ','.join(map(str, lossy_layer)), ','.join(map(str, other['layerHistory'][-1][:2])),
            lossy['at'] - lossy_since if lossy_layer == TOP else None,
            left_at and left_at - top_at, top_at and not left_at and end['at'] - top_at,
            metrics.get('steppedMs'), metrics.get('recoveredMs'))


def main(runs):
    print(*COLUMNS, sep='\t')
    for run in runs:
        artifacts = json.loads(api(f'actions/runs/{run}/artifacts?per_page=100'))['artifacts']
        lines = []
        for artifact in artifacts:
            if not artifact['name'].startswith('app-acceptance-chromium-'):
                continue
            with zipfile.ZipFile(io.BytesIO(api(f"actions/artifacts/{artifact['id']}/zip"))) as reports:
                if 'chromium-media.json' in reports.namelist():
                    lines.append(line(run, json.loads(reports.read('chromium-media.json'))))
        for fields in sorted(lines, key=lambda fields: fields[0]):
            print(*('' if f is None or f is False else f for f in fields), sep='\t')


if __name__ == '__main__':
    main(sys.argv[1:])
