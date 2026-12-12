#!/usr/bin/env python3
"""Runs the tests that `python3 -m unittest discover -s DIR` finds on several
processes, one test class per task (GEL-581).

    python3 deploy/compose/tests/run_parallel.py [-s DIR] [-j JOBS] [-v]

DIR defaults to this file's folder. A class runs whole in one process, with
its setUpClass and its module's setUpModule, as discover runs it. The run
fails when a test fails, or when the classes it loads hold another number of
tests than discover found. Standard library only."""
import argparse
from concurrent.futures import ProcessPoolExecutor, as_completed
import io
import os
from pathlib import Path
import sys
import time
import unittest


class Stream(io.StringIO):
    """The stream TextTestResult writes to."""

    def writeln(self, line=''):
        self.write(line + '\n')


def tests(suite):
    for test in suite:
        if isinstance(test, unittest.TestSuite):
            yield from tests(test)
        else:
            yield test


def classes(start):
    """The test classes in `start` by dotted name, each with its number of
    tests. A module that does not import counts as one class of its name, as
    discover reports it as one failed test."""
    counts = {}
    for test in tests(unittest.defaultTestLoader.discover(start)):
        if isinstance(test, unittest.loader._FailedTest):
            name = test._testMethodName
        else:
            name = f'{type(test).__module__}.{type(test).__qualname__}'
        counts[name] = counts.get(name, 0) + 1
    return counts


def start_worker(start):
    # discover puts the start folder first on sys.path; the tests import their helpers from it.
    sys.path.insert(0, start)


def run_class(name, verbosity):
    started = time.monotonic()
    stream, errors = Stream(), Stream()
    result = unittest.TextTestResult(stream, True, verbosity)
    suite = unittest.defaultTestLoader.loadTestsFromName(name)
    result.startTestRun()
    suite.run(result)
    result.stopTestRun()
    result.stream = errors
    result.printErrors()
    return {'name': name, 'output': stream.getvalue(), 'errors': errors.getvalue(),
            'loaded': suite.countTestCases(), 'run': result.testsRun, 'failures': len(result.failures), 'errors_count': len(result.errors),
            'skipped': len(result.skipped), 'expected_failures': len(result.expectedFailures),
            'unexpected_successes': len(result.unexpectedSuccesses),
            'seconds': time.monotonic() - started}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('-s', '--start-directory', default=str(Path(__file__).resolve().parent))
    parser.add_argument('-j', '--jobs', type=int, default=(getattr(os, 'process_cpu_count', None) or os.cpu_count)())
    parser.add_argument('-v', '--verbose', action='store_const', const=2, default=1, dest='verbosity')
    args = parser.parse_args()
    start = str(Path(args.start_directory).resolve())

    began = time.monotonic()
    counts = classes(start)
    # The classes with most tests first, so that a long one does not start last.
    names = sorted(counts, key=lambda name: (-counts[name], name))
    results = []
    with ProcessPoolExecutor(max_workers=args.jobs, initializer=start_worker, initargs=(start,)) as pool:
        futures = [pool.submit(run_class, name, args.verbosity) for name in names]
        for future in as_completed(futures):
            result = future.result()
            results.append(result)
            sys.stderr.write(result['output'])
            sys.stderr.flush()
    took = time.monotonic() - began

    for result in sorted(results, key=lambda r: r['name']):
        sys.stderr.write(result['errors'])
    run = sum(r['run'] for r in results)
    totals = {key: sum(r[field] for r in results) for key, field in (
        ('failures', 'failures'), ('errors', 'errors_count'), ('skipped', 'skipped'),
        ('expected failures', 'expected_failures'), ('unexpected successes', 'unexpected_successes'))}
    expected, loaded = sum(counts.values()), sum(r['loaded'] for r in results)
    print('-' * 70, file=sys.stderr)
    print(f'Ran {run} tests in {took:.3f}s on {args.jobs} processes', file=sys.stderr)
    if args.verbosity > 1:
        slowest = sorted(results, key=lambda r: -r['seconds'])[:5]
        print('Slowest classes: ' + ', '.join(f"{r['name']} {r['seconds']:.2f}s" for r in slowest), file=sys.stderr)
    print(file=sys.stderr)
    if loaded != expected:
        print(f'unittest discover finds {expected} tests, but the classes held {loaded}', file=sys.stderr)
    ok = loaded == expected and run > 0 and not (totals['failures'] or totals['errors'] or totals['unexpected successes'])
    details = ', '.join(f'{key}={value}' for key, value in totals.items() if value)
    print(('OK' if ok else 'FAILED') + (f' ({details})' if details else ''), file=sys.stderr)
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
