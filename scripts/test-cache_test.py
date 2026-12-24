#!/usr/bin/env python3
"""Tests of scripts/test-cache.py (cards #838, MOE-1186). Run: python3 -I scripts/test-cache_test.py"""
import importlib.util
import json
import os
import subprocess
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


def package(root, name, deps=(), tests=()):
    return {
        "name": name,
        "id": f"id-{name}",
        "manifest_path": f"{root}/crates/{name}/Cargo.toml",
        "dependencies": [{"name": d.lstrip("~"), "kind": "dev" if d[0] == "~" else None, "path": "x"} for d in deps],
        "targets": [{"name": t, "kind": ["test"]} for t in tests],
    }


class Workspace(unittest.TestCase):
    """app -> ui -> core, app also has `helper` only for its tests; ui has the integration tests `a`, `b` (which names `common`) and `far`."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = os.path.realpath(self.tmp.name)
        for path, text in {
            "VERSION": "1",
            ".gitignore": "target/\n",
            "Cargo.lock": "lock",
            ".config/nextest.toml": "x",
            "docs/a.md": "doc",
            "crates/core/src/lib.rs": 'include_str!("../../../VERSION");\n#[cfg(test)]\nmod tests {\n    env!("CARGO_MANIFEST_DIR").ancestors();\n}\n',
            "crates/ui/src/lib.rs": 'concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/x.svg"); let temp = d.join("target/debug");',
            "crates/ui/tests/a.rs": "fn a() {}",
            "crates/ui/tests/b.rs": "mod common;",
            "crates/ui/tests/common.rs": "fn c() {}",
            "crates/ui/tests/far.rs": 'env!("CARGO_MANIFEST_DIR").join("../..")',
            "crates/ui/tests/golden.txt": "gold",
            "crates/app/src/main.rs": "fn main() {}",
            "crates/helper/src/lib.rs": "",
            "crates/other/src/lib.rs": "",
            "crates/built/src/lib.rs": 'env!("CARGO_MANIFEST_DIR").join("../../target/debug/app")',
        }.items():
            write(f"{self.root}/{path}", text)
        subprocess.run(["git", "init", "-q", self.root], check=True)
        self.meta = {"packages": [package(self.root, "core"), package(self.root, "ui", ["core"], ["a", "b", "common", "far"]), package(self.root, "app", ["ui", "~helper"]), package(self.root, "helper"), package(self.root, "other"), package(self.root, "built")]}
        self.bins = {n: {"package-id": f"id-{n}", "kind": "lib", "binary-name": n} for n in ("core", "ui", "app", "helper", "other", "built")}
        self.bins |= {f"ui::{t}": {"package-id": "id-ui", "kind": "test", "binary-name": t} for t in ("a", "b", "far")}

    def keys(self, root=None, common="c"):
        root = root or self.root
        return tc.binary_keys(root, tc.read_tree(root), json.loads(json.dumps(self.meta).replace(self.root, root)), self.bins, common)[0]

    def changed_by(self, path, text="changed"):
        before = self.keys()
        write(f"{self.root}/{path}", text)
        after = self.keys()
        return {b for b in before if before[b] != after.get(b)}

    def test_two_checkouts_of_the_same_files_have_the_same_keys(self):
        with tempfile.TemporaryDirectory() as d:
            other = os.path.realpath(d) + "/slot-2"
            subprocess.run(["cp", "-R", self.root, other], check=True)
            self.assertEqual(self.keys(), self.keys(other))

    def test_a_source_changes_its_crate_and_the_ones_built_from_it(self):
        self.assertEqual(self.changed_by("crates/ui/src/lib.rs"), {"ui", "app", "ui::a", "ui::b", "ui::far", "core"})
        self.assertEqual(self.changed_by("crates/helper/src/lib.rs"), {"helper", "app", "ui::far", "core"}, "a dev dependency counts for the crate's own tests")
        self.assertEqual(self.changed_by("crates/other/src/new.rs"), {"other", "ui::far", "core"}, "a new file counts")

    def test_a_test_file_changes_only_the_tests_that_name_it_and_a_fixture_all_of_the_crate(self):
        # core and ui::far read files up from their crate: any change is theirs.
        self.assertEqual(self.changed_by("crates/ui/tests/a.rs"), {"ui::a", "ui::far", "core"})
        self.assertEqual(self.changed_by("crates/ui/tests/common.rs"), {"ui::b", "ui::far", "core"})
        self.assertEqual(self.changed_by("crates/ui/tests/golden.txt"), {"ui", "ui::a", "ui::b", "ui::far", "core"})

    def test_a_version_bump_or_a_document_changes_only_what_reads_the_whole_tree(self):
        self.assertEqual(self.changed_by("VERSION", "2"), {"ui::far", "core"})
        self.assertEqual(self.changed_by("docs/a.md"), {"ui::far", "core"})
        self.assertEqual(self.changed_by("target/debug/x"), set(), "ignored files do not count")

    def test_the_lock_the_nextest_file_a_shared_asset_and_the_build_change_everything(self):
        for path in ("Cargo.lock", ".config/nextest.toml", "assets/x.svg"):
            self.assertEqual(self.changed_by(path), set(self.keys()), path)
        a, b = self.keys(), self.keys(common="another toolchain")
        self.assertFalse(set(a.values()) & set(b.values()))

    def test_only_a_binary_that_reads_the_workspaces_target_has_no_key(self):
        self.assertEqual(set(self.bins) - set(self.keys()), {"built"}, "ui only writes one in a temporary folder")


class Verdicts(unittest.TestCase):
    def test_only_a_pass_at_the_first_try_counts(self):
        case = '<testcase name="{}" time="{}">{}</testcase>'
        cases = case.format("ok", 1.5, "") + case.format("flaky", 1, "<flakyFailure/>") + case.format("bad", 1, "<failure/>") + case.format("off", 0, "<skipped/>")
        self.assertEqual(tc.junit_passes(f'<testsuites><testsuite name="a">{cases}</testsuite></testsuites>'), {"a": {"ok": 1.5}})


class CacheStore(unittest.TestCase):
    def test_the_tests_that_passed_add_up_under_a_key(self):
        with tempfile.TemporaryDirectory() as d:
            c = tc.Cache(f"{d}/cache")
            self.assertEqual(c.passed("k"), set())
            c.add("k", "a", ["x"])
            c.add("k", "a", ["y"])
            self.assertEqual((c.passed("k"), c.passed("other")), ({"x", "y"}, set()))
            write(c.path("k"), "{ broken")
            self.assertEqual(c.passed("k"), set())

    def test_rotation_drops_old_entries_and_keeps_the_newest_up_to_the_cap(self):
        with tempfile.TemporaryDirectory() as d:
            c = tc.Cache(d)
            now = time.time()
            for i in range(5):
                c.add(f"k{i}", "a", [])
                os.utime(f"{d}/k{i}.json", (now - i * 10, now - i * 10))
            os.utime(f"{d}/k4.json", (now - 40 * 86400,) * 2)
            self.assertEqual(c.rotate(max_entries=3, max_age_days=30, now=now), 2)
            self.assertEqual(sorted(os.listdir(d)), ["k0.json", "k1.json", "k2.json"])


class Filters(unittest.TestCase):
    def test_the_filter_keeps_the_original_and_runs_only_what_is_left(self):
        self.assertEqual(tc.run_filter("not package(d)", {"b", "a::t"}, {}), "(not package(d)) & (not (binary_id(=a::t) | binary_id(=b)))")
        self.assertEqual(tc.run_filter("", {"a"}, {"b": {"m::y", "x"}}), "not (binary_id(=a) | binary_id(=b)) | (binary_id(=b) & (test(=m::y) | test(=x)))")
        self.assertEqual(tc.run_filter("x", set(), {}), "x")

    def test_unknown_nextest_arguments_turn_the_cache_off(self):
        self.assertIsNone(tc.list_args(["--workspace", "--fail-fast"]))
        self.assertEqual(tc.list_args(["--workspace", "--profile", "full", "-E", "x", "--no-tests=pass"]), ["--workspace", "--profile", "full"])


if __name__ == "__main__":
    unittest.main()
