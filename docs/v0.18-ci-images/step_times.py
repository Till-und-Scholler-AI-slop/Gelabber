"""Prints the duration of every step of a GitHub Actions run's jobs (GEL-589).

Usage: step_times.py RUN_ID [JOB_NAME_PART...]

Needs gh, signed in. Only jobs whose name contains one of the parts, if given.
"""
from datetime import datetime
import json
import subprocess
import sys

REPO = 'Till-und-Scholler-AI-slop/Gelabber'


def seconds(start, end):
    parse = lambda s: datetime.fromisoformat(s.replace('Z', '+00:00'))
    return (parse(end) - parse(start)).total_seconds()


def main(run, parts):
    lines = subprocess.check_output(
        ['gh', 'api', '--paginate', f'repos/{REPO}/actions/runs/{run}/jobs?per_page=100',
         '--jq', '.jobs[] | @json'], text=True).splitlines()
    for job in map(json.loads, lines):
        if parts and not any(p in job['name'] for p in parts):
            continue
        if not (job.get('started_at') and job.get('completed_at')):
            print(f"== {job['name']} [{job['status']}]")
            continue
        total = seconds(job['started_at'], job['completed_at'])
        print(f"== {job['name']} [{job['conclusion']}] total {total:.0f}s")
        for step in job['steps']:
            if step.get('started_at') and step.get('completed_at'):
                took = seconds(step['started_at'], step['completed_at'])
                print(f"   {took:6.0f}s  {step['name']} [{step['conclusion']}]")


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2:])
