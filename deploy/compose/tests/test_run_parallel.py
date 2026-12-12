"""run_parallel.py runs the tests that unittest discover finds, several test
classes at once, and reports them as discover does (GEL-581)."""
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest

import workflow_data

RUNNER = Path(__file__).resolve().parent / 'run_parallel.py'

SUITE = {
    'test_pass.py': '''
        import unittest

        class Passing(unittest.TestCase):
            def test_one(self):
                pass

            def test_two(self):
                pass

        class WithoutItsTool(unittest.TestCase):
            @classmethod
            def setUpClass(cls):
                raise unittest.SkipTest('no tool')

            def test_needs_the_tool(self):
                pass
        ''',
    'test_fail.py': '''
        import unittest

        class Failing(unittest.TestCase):
            def test_fails(self):
                self.assertEqual(1, 2)
        ''',
    'test_broken.py': 'import no_such_module\n',
}

# Each class waits until the other one started: it passes only when they run at the same time.
MEET = '''
    from pathlib import Path
    import time
    import unittest

    HERE = Path(__file__).parent

    def meet(me, other):
        (HERE / me).touch()
        deadline = time.monotonic() + 60
        while not (HERE / other).exists():
            assert time.monotonic() < deadline, f'{other} did not run alongside {me}'
            time.sleep(0.01)

    class A(unittest.TestCase):
        def test_a(self):
            meet('a', 'b')

    class B(unittest.TestCase):
        def test_b(self):
            meet('b', 'a')
    '''


def run(files, *command):
    """Exit code, the number of tests and the last line that `command` prints
    for a folder of `files`, and all it printed."""
    with tempfile.TemporaryDirectory() as tmp:
        for name, text in files.items():
            (Path(tmp) / name).write_text(textwrap.dedent(text))
        result = subprocess.run([sys.executable, *command, '-s', tmp], cwd=tmp, capture_output=True, text=True)
    ran = re.search(r'^Ran (\d+) tests? in', result.stderr, re.M)
    return (result.returncode, ran and int(ran.group(1)), result.stderr.strip().splitlines()[-1]), result.stderr


class RunParallel(unittest.TestCase):
    def test_it_reports_what_unittest_discover_reports(self):
        serial, _ = run(SUITE, '-m', 'unittest', 'discover')
        parallel, printed = run(SUITE, str(RUNNER))
        self.assertEqual(parallel, serial)
        self.assertEqual(parallel, (1, 4, 'FAILED (failures=1, errors=1, skipped=1)'))
        self.assertIn('AssertionError: 1 != 2', printed)
        self.assertIn("No module named 'no_such_module'", printed)

    def test_a_passing_suite_passes(self):
        files = {'test_pass.py': SUITE['test_pass.py']}
        self.assertEqual(run(files, str(RUNNER))[0], (0, 2, 'OK (skipped=1)'))

    def test_classes_run_at_the_same_time(self):
        self.assertEqual(run({'test_meet.py': MEET}, str(RUNNER), '-j', '2')[0], (0, 2, 'OK'))

    def test_a_class_that_discover_finds_twice_fails_the_run(self):
        # discover runs a class imported into a second module twice; this runner would run it once.
        files = {'test_pass.py': SUITE['test_pass.py'], 'test_again.py': 'from test_pass import Passing\n'}
        result, printed = run(files, str(RUNNER))
        self.assertEqual(result[0], 1)
        self.assertIn('unittest discover finds 5 tests, but the classes held 3', printed)


class InCi(unittest.TestCase):
    def test_the_toolchain_is_installed_before_the_tests_run(self):
        # The stop hook's cargo fmt and the recipe's cargo metadata each made
        # rustup install the toolchain; at the same time, they failed (GEL-581).
        steps = workflow_data.load('ci.yml')['jobs']['deploy']['steps']
        runs = [str(step.get('run', '')) for step in steps]
        tests = next(i for i, run in enumerate(runs) if 'run_parallel.py' in run)
        toolchain = next(i for i, run in enumerate(runs) if 'scripts/rust-toolchain.sh' in run)
        self.assertLess(toolchain, tests)
        self.assertIn('rustfmt', runs[toolchain].split())


if __name__ == '__main__':
    unittest.main()
