#!/usr/bin/env python3
"""Tests of scripts/test-cache.py (card #838). Run: python3 -I scripts/test-cache_test.py"""
import importlib.util
import os
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("test_cache", os.path.join(HERE, "test-cache.py"))
tc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tc)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


def key_for(crate, binary_bytes=b"ELF1", shared="s", profile="full", toolchain="rustc 1.9"):
    return tc.make_key(tc.hashlib.sha256(binary_bytes).hexdigest(), tc.hash_tree(crate), shared, profile, "p", toolchain, "c::t")


JUNIT_OK = '<testsuites><testsuite name="a" tests="2" failures="0" errors="0"><testcase name="x"/><testcase name="y"/></testsuite></testsuites>'
JUNIT_FLAKY = '<testsuites><testsuite name="a" tests="1" failures="0" errors="0"><testcase name="x"><flakyFailure message="m"/></testcase></testsuite></testsuites>'
JUNIT_FAIL = '<testsuites><testsuite name="a" tests="1" failures="1" errors="0"><testcase name="x"><failure/></testcase></testsuite></testsuites>'


class Keys(unittest.TestCase):
    def test_an_identical_binary_and_crate_have_the_same_key_and_a_changed_fixture_has_another(self):
        with tempfile.TemporaryDirectory() as d:
            write(f"{d}/c/tests/golden.txt", "one")
            write(f"{d}/c/src/lib.rs", "fn a() {}")
            first = key_for(f"{d}/c")
            self.assertEqual(first, key_for(f"{d}/c"))
            write(f"{d}/c/tests/golden.txt", "two")
            self.assertNotEqual(first, key_for(f"{d}/c"))

    def test_the_binary_the_profile_and_the_toolchain_are_in_the_key(self):
        with tempfile.TemporaryDirectory() as d:
            write(f"{d}/c/a.txt", "x")
            base = key_for(f"{d}/c")
            self.assertNotEqual(base, key_for(f"{d}/c", binary_bytes=b"ELF2"))
            self.assertNotEqual(base, key_for(f"{d}/c", profile="card"))
            self.assertNotEqual(base, key_for(f"{d}/c", toolchain="rustc 2.0"))
            self.assertNotEqual(base, key_for(f"{d}/c", shared="other"))


class Verdicts(unittest.TestCase):
    def test_a_clean_suite_may_be_cached(self):
        self.assertEqual(tc.junit_verdicts(JUNIT_OK), {"a": True})

    def test_a_flaky_pass_never_enters_the_cache(self):
        self.assertEqual(tc.junit_verdicts(JUNIT_FLAKY), {"a": False})

    def test_a_failure_never_enters_the_cache(self):
        self.assertEqual(tc.junit_verdicts(JUNIT_FAIL), {"a": False})


class CacheStore(unittest.TestCase):
    def test_a_recorded_key_is_a_hit_and_an_unknown_one_is_not(self):
        with tempfile.TemporaryDirectory() as d:
            c = tc.Cache(f"{d}/cache")
            self.assertFalse(c.has("k"))
            c.put("k", {"binary_id": "a"})
            self.assertTrue(c.has("k"))

    def test_rotation_drops_old_entries_and_keeps_the_newest_up_to_the_cap(self):
        with tempfile.TemporaryDirectory() as d:
            c = tc.Cache(d)
            now = time.time()
            for i in range(5):
                c.put(f"k{i}", {})
                os.utime(f"{d}/k{i}.json", (now - i * 10, now - i * 10))
            os.utime(f"{d}/k4.json", (now - 40 * 86400,) * 2)
            self.assertEqual(c.rotate(max_entries=3, max_age_days=30, now=now), 2)
            self.assertEqual(sorted(os.listdir(d)), ["k0.json", "k1.json", "k2.json"])


class Safety(unittest.TestCase):
    def test_the_run_alone_filter_is_read_from_the_real_nextest_config(self):
        with open(os.path.join(HERE, "../.config/nextest.toml")) as f:
            flt = tc.run_alone_filter(f.read())
        self.assertIn("binary(quit_506)", flt)
        self.assertIn("test(perf_772::)", flt)

    def test_no_run_alone_group_means_no_filter(self):
        self.assertIsNone(tc.run_alone_filter("[profile.default]\nretries = 1\n"))

    def test_a_binary_reading_another_crate_or_target_is_never_skipped(self):
        self.assertIsNotNone(tc.reads_outside(None))
        self.assertIsNotNone(tc.reads_outside('Path::new(env!("CARGO_MANIFEST_DIR")).join("../moe-core/src/x")'))
        self.assertIsNotNone(tc.reads_outside('Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")'))
        self.assertIsNotNone(tc.reads_outside('Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/moe")'))
        self.assertIsNotNone(tc.reads_outside('Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2)'))

    def test_a_read_into_a_shared_data_dir_or_inside_the_crate_is_covered_by_the_key(self):
        self.assertIsNone(tc.reads_outside('Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")'))
        self.assertIsNone(tc.reads_outside('concat!(env!("CARGO_MANIFEST_DIR"), "/../../wit/x.wit")'))
        self.assertIsNone(tc.reads_outside('Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")'))


class Filters(unittest.TestCase):
    def test_skip_filter_keeps_the_original_and_leaves_out_the_skipped_binaries(self):
        self.assertEqual(tc.skip_filter("not package(moe-daemon)", {"b", "a::t"}), "(not package(moe-daemon)) & not (binary_id(=a::t) | binary_id(=b))")
        self.assertEqual(tc.skip_filter("", {"a"}), "not (binary_id(=a))")
        self.assertEqual(tc.skip_filter("x", set()), "x")

    def test_unknown_nextest_arguments_turn_the_cache_off(self):
        self.assertIsNone(tc.list_args(["--workspace", "--fail-fast"]))
        self.assertEqual(tc.list_args(["--workspace", "--profile", "full", "-E", "x", "--no-tests=pass"]), ["--workspace", "--profile", "full"])


if __name__ == "__main__":
    unittest.main()
