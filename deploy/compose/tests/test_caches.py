"""The Actions caches cache-cleanup.yml deletes (.github/workflows/scripts/caches.py)."""
from datetime import datetime
import importlib.util
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / '.github/workflows/scripts/caches.py'


def load():
    spec = importlib.util.spec_from_file_location('caches', SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


caches = load()
DEBIAN = 'v0-rust-native-debian-af417170b5b2208ed4e554cb708ffb466c341721e756cf990843b331916bc5d2-Linux-x64'
LINUX = 'v0-rust-core-linux-Linux-x64-2d3e5bdd-947bdb6b'
WINDOWS = 'v0-rust-1-core-windows-Windows_NT-x64-744a7afe-578b7d58'
NOW = datetime.fromisoformat('2026-11-29T12:00:00Z')


def cache(number, key, ref='refs/heads/main', created='2026-11-24T00:00:00Z', used=None, size=10**9):
    return {'id': number, 'key': key, 'ref': ref, 'created_at': created,
            'last_accessed_at': used or created, 'size_in_bytes': size}


def deleted(entries, development='v0.14'):
    return sorted(cache_id for cache_id, *_ in caches.superseded(entries, development, NOW))


class KindTest(unittest.TestCase):
    def test_generations_of_one_cache_share_a_kind(self):
        self.assertEqual(caches.kind('v0-rust-1-core-windows-Windows_NT-x64-744a7afe-578b7d58'),
                         caches.kind('v0-rust-1-core-windows-Windows_NT-x64-744a7afe-8bbe2e12'))
        self.assertEqual(caches.kind(DEBIAN), 'v0-rust-native-debian-Linux-x64')
        # The key once the environment and Cargo.lock hashes are in it (GEL-355).
        self.assertEqual(caches.kind(DEBIAN + '-0123abcd-89abcdef'), caches.kind(DEBIAN))

    def test_different_caches_have_different_kinds(self):
        self.assertNotEqual(caches.kind('v0-rust-core-linux-Linux-x64-2d3e5bdd-947bdb6b'),
                            caches.kind('v0-rust-1-core-windows-Windows_NT-x64-744a7afe-578b7d58'))

    def test_generations_of_the_windows_core_share_a_kind(self):
        # The core desktop-native.yml keeps for checks (GEL-560); its generations differ in the hash.
        prefix = re.search(r'"key=([\w-]+-)\$\(', (ROOT / '.github/workflows/desktop-native.yml').read_text())[1]
        self.assertIsNotNone(caches.kind(prefix + 'a' * 64))
        self.assertEqual(caches.kind(prefix + 'a' * 64), caches.kind(prefix + '0123abcd' * 8))

    def test_buildkit_layers_are_left_alone(self):
        self.assertIsNone(caches.kind('index-media-1-f921bd05#28'))
        self.assertIsNone(caches.kind('buildkit-blob-1-sha256:0123456789abcdef'))


class SupersededTest(unittest.TestCase):
    def test_only_the_newest_generation_stays(self):
        entries = [cache(1, 'v0-rust-core-linux-Linux-x64-2d3e5bdd-12f24d94', created='2026-11-23T14:54:37Z'),
                   cache(2, LINUX, created='2026-11-24T12:51:08Z')]
        self.assertEqual(deleted(entries), [1])

    def test_main_and_the_development_line_keep_their_own(self):
        self.assertEqual(deleted([cache(1, LINUX), cache(2, LINUX, ref='refs/heads/v0.14')]), [])

    def test_idle_older_version_branches_and_pull_requests_go(self):
        entries = [cache(1, WINDOWS, ref='refs/heads/v0.13'),
                   cache(2, 'node-cache-Linux-x64-npm-5f98175b', ref='refs/pull/748/merge',
                         created='2026-11-29T11:00:00Z'),
                   cache(3, WINDOWS, ref='refs/heads/v0.14')]
        self.assertEqual(deleted(entries), [1, 2])

    def test_the_line_before_keeps_its_newest_while_it_gets_pushes(self):
        # v0.15 was cut on 27 Nov; v0.14.1 was still built on v0.14 (GEL-478).
        entries = [cache(1, LINUX, ref='refs/heads/v0.14', created='2026-11-20T00:00:00Z'),
                   cache(2, 'v0-rust-core-linux-Linux-x64-2d3e5bdd-12f24d94', ref='refs/heads/v0.14',
                         created='2026-11-28T17:00:00Z'),
                   cache(3, WINDOWS, ref='refs/heads/v0.14', created='2026-11-22T00:00:00Z',
                         used='2026-11-28T17:05:00Z'),
                   cache(4, LINUX, ref='refs/heads/v0.15', created='2026-11-27T19:00:00Z')]
        self.assertEqual(deleted(entries, development='v0.15'), [1])

    def test_a_branch_is_in_use_while_any_of_its_caches_is(self):
        # Only the web job ran lately; the branch's Rust caches stay with it.
        entries = [cache(1, LINUX, ref='refs/heads/v0.14', created='2026-11-20T00:00:00Z'),
                   cache(2, 'node-cache-Linux-x64-npm-5f98175b', ref='refs/heads/v0.14',
                         created='2026-11-27T00:00:00Z')]
        self.assertEqual(deleted(entries, development='v0.15'), [])

    def test_an_older_branch_without_pushes_loses_all_its_caches(self):
        entries = [cache(1, LINUX, ref='refs/heads/v0.14', created='2026-11-20T00:00:00Z',
                         used='2026-11-25T11:00:00Z'),
                   cache(2, WINDOWS, ref='refs/heads/v0.14', created='2026-11-20T00:00:00Z'),
                   cache(3, LINUX, ref='refs/heads/v0.15', created='2026-11-10T00:00:00Z')]
        # The development line keeps its caches however long it idles.
        self.assertEqual(deleted(entries, development='v0.15'), [1, 2])

    def test_over_budget_the_older_line_gives_way_least_recently_used_first(self):
        gb = 10**9
        entries = [cache(1, LINUX, ref='refs/heads/v0.15', size=3 * gb),
                   cache(2, WINDOWS, ref='refs/heads/v0.15', size=2 * gb),
                   cache(3, LINUX, ref='refs/heads/v0.14', used='2026-11-29T08:00:00Z', size=2 * gb),
                   cache(4, WINDOWS, ref='refs/heads/v0.14', used='2026-11-28T08:00:00Z', size=2 * gb),
                   cache(5, DEBIAN, ref='refs/heads/v0.14', used='2026-11-29T09:00:00Z', size=gb // 2),
                   cache(6, 'index-media-1-f921bd05#28', size=gb)]
        # 10.5 GB with the layers this script leaves alone; dropping cache 4 leaves 8.5,
        # cache 3 then 6.5 GB.
        self.assertEqual(deleted(entries, development='v0.15'), [3, 4])

    def test_over_budget_main_and_the_development_line_keep_their_newest(self):
        # Used least recently, yet they stay: only an older line gives way. A third of
        # the eval runs on GEL-478 evicted main's or the development line's caches (GEL-517).
        gb = 10**9
        entries = [cache(1, 'libwebrtc-linux-x64-' + 'a' * 64, used='2026-11-20T00:00:00Z', size=gb // 4),
                   cache(2, LINUX, ref='refs/heads/v0.15', used='2026-11-21T00:00:00Z', size=3 * gb),
                   cache(3, WINDOWS, ref='refs/heads/v0.15', used='2026-11-21T00:00:00Z', size=2 * gb),
                   cache(4, LINUX, ref='refs/heads/v0.14', used='2026-11-29T08:00:00Z', size=3 * gb),
                   cache(5, WINDOWS, ref='refs/heads/v0.14', used='2026-11-29T09:00:00Z', size=2 * gb)]
        self.assertEqual(deleted(entries, development='v0.15'), [4])

    def test_other_families_stay(self):
        entries = [cache(1, 'index-media-1-f921bd05#28'), cache(2, 'index-media-1-f921bd05#29'),
                   cache(3, 'index-media-1-f921bd05#30', ref='refs/heads/ci/gel-552-diagnose',
                         created='2026-11-01T00:00:00Z')]
        self.assertEqual(deleted(entries), [])

    def test_other_branches_keep_a_cache_only_while_it_is_used(self):
        # GEL-578: runs by hand on a branch (setup-node in e2e-extended.yml)
        # left 55 MB npm caches that nothing deleted.
        entries = [cache(1, 'node-cache-Linux-x64-npm-c4ec4d69', ref='refs/heads/ci/gel-552-diagnose',
                         created='2026-11-20T00:00:00Z', used='2026-11-24T00:00:00Z'),
                   cache(2, 'node-cache-Linux-x64-npm-e729d524', ref='refs/heads/ci/gel-576-short-push-e2e',
                         created='2026-11-28T00:00:00Z'),
                   cache(3, LINUX, ref='refs/heads/release/v0.14.0', created='2026-11-20T00:00:00Z'),
                   cache(4, WINDOWS, ref='refs/heads/release/v0.14.0', created='2026-11-27T00:00:00Z')]
        self.assertEqual(deleted(entries), [1, 3])

    def test_over_budget_other_branches_give_way_with_the_older_lines(self):
        gb = 10**9
        entries = [cache(1, LINUX, ref='refs/heads/v0.15', size=4 * gb),
                   cache(2, WINDOWS, ref='refs/heads/v0.15', size=3 * gb),
                   cache(3, LINUX, ref='refs/heads/fix/gel-1-a', used='2026-11-28T08:00:00Z', size=2 * gb),
                   cache(4, LINUX, ref='refs/heads/v0.14', used='2026-11-29T08:00:00Z', size=gb)]
        # 10 GB; dropping the least recently used, the branch's cache, leaves 8.
        self.assertEqual(deleted(entries, development='v0.15'), [3])

    def test_without_a_version_branch_main_still_keeps_its_newest(self):
        entries = [cache(1, 'libwebrtc-linux-x64-dfaec169', created='2026-11-12T00:00:00Z'),
                   cache(2, 'libwebrtc-linux-x64-0badc0de', created='2026-11-20T00:00:00Z')]
        self.assertEqual(deleted(entries, development=None), [1])


class DevelopmentLineTest(unittest.TestCase):
    def test_the_newest_version_branch_by_number(self):
        self.assertEqual(caches.development_line(['main', 'v0.9', 'v0.14', 'v0.13', 'release/v0.15.0']), 'v0.14')
        self.assertIsNone(caches.development_line(['main', 'release/v0.15.0']))


if __name__ == '__main__':
    unittest.main()
