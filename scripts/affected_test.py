#!/usr/bin/env python3
"""Tests of scripts/affected.py (card #736). Run: python3 -I scripts/affected_test.py"""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import affected  # noqa: E402

ROOT = "/ws"


def pkg(name, deps=()):
    return {
        "id": f"{name} 0.1.0 (path+file://{ROOT}/crates/{name})",
        "name": name,
        "manifest_path": f"{ROOT}/crates/{name}/Cargo.toml",
        "dependencies": [{"name": d} for d in deps] + [{"name": "serde"}],
    }


# core <- proto <- rune <- rune-web ; core <- db <- host <- daemon ; host -> proto ; app -> rune, host
META = {
    "workspace_root": ROOT,
    "workspace_members": [pkg(n)["id"] for n in ("moe-core", "moe-proto", "moe-rune", "moe-rune-web", "moe-db", "moe-host", "moe-daemon", "moe-rune-app", "moe-i18n")],
    "packages": [
        pkg("moe-core"),
        pkg("moe-i18n"),
        pkg("moe-proto", ["moe-core"]),
        pkg("moe-rune", ["moe-proto", "moe-core", "moe-i18n"]),
        pkg("moe-rune-web", ["moe-rune", "moe-proto", "moe-core", "moe-i18n"]),
        pkg("moe-db", ["moe-core"]),
        pkg("moe-host", ["moe-db", "moe-proto", "moe-core"]),
        pkg("moe-daemon", ["moe-host"]),
        pkg("moe-rune-app", ["moe-rune", "moe-host"]),
        {"id": "serde 1.0.0 (registry+x)", "name": "serde", "manifest_path": "/reg/serde/Cargo.toml", "dependencies": []},
    ],
}


class Plan(unittest.TestCase):
    def test_a_crate_file_maps_to_the_crate_and_its_reverse_deps(self):
        d = affected.plan(["crates/moe-proto/src/lib.rs"], META)
        self.assertEqual(d["mode"], "subset")
        self.assertEqual(d["touched"], ["moe-proto"])
        self.assertEqual(d["affected"], ["moe-daemon", "moe-host", "moe-proto", "moe-rune", "moe-rune-app", "moe-rune-web"])

    def test_a_leaf_crate_affects_only_itself(self):
        d = affected.plan(["crates/moe-rune-web/src/main.rs"], META)
        self.assertEqual((d["touched"], d["affected"]), (["moe-rune-web"], ["moe-rune-web"]))

    def test_the_deepest_crate_wins_and_a_prefix_is_not_a_match(self):
        crates = {"a": "crates/moe", "b": "crates/moe-rune"}
        self.assertEqual(affected.crate_of("crates/moe-rune/src/x.rs", crates), "b")
        self.assertEqual(affected.crate_of("crates/moe/src/x.rs", crates), "a")
        self.assertIsNone(affected.crate_of("crates/moe-runex/src/x.rs", crates))

    def test_core_reaches_almost_everything(self):
        d = affected.plan(["crates/moe-core/src/lib.rs"], META)
        self.assertEqual(len(d["affected"]), 8)

    def test_files_outside_a_crate_run_everything(self):
        for f in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".moe/worktree.toml", "scripts/gate-card.sh", "scripts/test-cache.py", ".config/nextest.toml", "wit/moe-plugin.wit", "assets/x.png"]:
            self.assertEqual(affected.plan([f], META)["mode"], "full", f)

    def test_what_only_tests_read_touches_the_crate_that_reads_it(self):
        for f in [".moe/tasks.toml", "bundle.sh", "scripts/release.sh", ".github/workflows/ci.yml"]:
            self.assertEqual(affected.plan([f], META).get("touched"), ["moe-host"], f)
        self.assertEqual(affected.plan([".moe/tasks.toml", "crates/moe-db/src/a.rs"], META)["touched"], ["moe-db", "moe-host"])

    def test_one_outside_file_beats_crate_files(self):
        self.assertEqual(affected.plan(["crates/moe-rune/src/a.rs", "Cargo.lock"], META)["mode"], "full")

    def test_an_empty_diff_runs_everything(self):
        self.assertEqual(affected.plan([], META)["mode"], "full")

    def test_docs_only_runs_nothing(self):
        self.assertEqual(affected.plan(["docs/testing.md", "docs/adr/0104-x.md", "README.md"], META)["mode"], "none")

    def test_design_files_only_run_nothing(self):
        self.assertEqual(affected.plan(["design/moe.figcraft"], META)["mode"], "none")

    def test_design_beside_a_crate_tests_only_that_crate(self):
        self.assertEqual(affected.plan(["design/moe.figcraft", "crates/moe-db/src/lib.rs"], META)["touched"], ["moe-db"])

    def test_docs_beside_a_crate_still_test_the_crate(self):
        self.assertEqual(affected.plan(["docs/a.md", "crates/moe-db/src/lib.rs"], META)["touched"], ["moe-db"])

    def test_wasm_and_linux_follow_the_touched_crates_trees(self):
        ui = affected.plan(["crates/moe-rune/src/a.rs"], META)
        self.assertEqual((ui["wasm"], ui["linux"]), (1, 0))
        db = affected.plan(["crates/moe-db/src/a.rs"], META)
        self.assertEqual((db["wasm"], db["linux"]), (0, 1))
        app = affected.plan(["crates/moe-rune-app/src/a.rs"], META)
        self.assertEqual((app["wasm"], app["linux"]), (0, 0))
        core = affected.plan(["crates/moe-core/src/a.rs"], META)
        self.assertEqual((core["wasm"], core["linux"]), (1, 1))

    def test_empty_metadata_is_uncertain(self):
        with self.assertRaises(affected.Uncertain):
            affected.plan(["crates/x/a.rs"], {"workspace_root": ROOT, "workspace_members": [], "packages": []})


class Cli(unittest.TestCase):
    """The command line, in a throwaway git repo: errors must end in `mode=full`."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = self.tmp.name
        self.git("init", "-q", "-b", "develop")
        self.git("config", "user.email", "t@example.com")
        self.git("config", "user.name", "t")
        os.makedirs(os.path.join(self.dir, "crates/moe-rune"))
        self.write("crates/moe-rune/a.rs", "1")
        self.git("add", ".")
        self.git("commit", "-q", "-m", "base")
        self.git("checkout", "-q", "-b", "card")
        self.meta_tmp = tempfile.TemporaryDirectory()  # outside the repo: an untracked file in it would count as a change
        self.meta = os.path.join(self.meta_tmp.name, "meta.json")

    def tearDown(self):
        self.tmp.cleanup()
        self.meta_tmp.cleanup()

    def git(self, *a):
        subprocess.run(["git", *a], cwd=self.dir, check=True, stdout=subprocess.DEVNULL)

    def write(self, rel, text):
        with open(os.path.join(self.dir, rel), "w") as f:
            f.write(text)

    def cli(self, *extra):
        r = subprocess.run([sys.executable, "-I", os.path.join(os.path.dirname(os.path.abspath(__file__)), "affected.py"), "--cwd", self.dir, *extra], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return dict(line.split("=", 1) for line in r.stdout.splitlines())

    def meta_file(self, text):
        with open(self.meta, "w") as f:
            f.write(text)

    def test_a_crate_edit_gives_a_subset(self):
        import json

        m = {"workspace_root": self.dir, "workspace_members": ["u"], "packages": [{"id": "u", "name": "moe-rune", "manifest_path": os.path.join(self.dir, "crates/moe-rune/Cargo.toml"), "dependencies": []}]}
        self.meta_file(json.dumps(m))
        self.write("crates/moe-rune/a.rs", "2")
        out = self.cli("--metadata", self.meta)
        self.assertEqual((out["mode"], out["touched"], out["affected"]), ("subset", "moe-rune", "moe-rune"))

    def test_a_file_moved_or_deleted_out_of_a_crate_counts_for_the_crate(self):
        import json

        m = {"workspace_root": self.dir, "workspace_members": ["u"], "packages": [{"id": "u", "name": "moe-rune", "manifest_path": os.path.join(self.dir, "crates/moe-rune/Cargo.toml"), "dependencies": []}]}
        self.meta_file(json.dumps(m))
        os.makedirs(os.path.join(self.dir, "docs"))
        self.git("mv", "crates/moe-rune/a.rs", "docs/a.md")
        self.assertEqual(self.cli("--metadata", self.meta)["touched"], "moe-rune")
        self.git("rm", "-q", "-f", "docs/a.md")
        self.assertEqual(self.cli("--metadata", self.meta)["touched"], "moe-rune")

    def test_broken_metadata_runs_everything(self):
        self.meta_file("not json")
        self.write("crates/moe-rune/a.rs", "2")
        self.assertEqual(self.cli("--metadata", self.meta)["mode"], "full")

    def test_a_missing_metadata_file_runs_everything(self):
        self.write("crates/moe-rune/a.rs", "2")
        self.assertEqual(self.cli("--metadata", os.path.join(self.dir, "nope.json"))["mode"], "full")

    def test_no_base_ref_runs_everything(self):
        self.git("branch", "-q", "-m", "develop", "other")
        self.git("branch", "-q", "-m", "other", "elsewhere")
        self.meta_file("{}")
        out = self.cli("--metadata", self.meta, "--base", "nope")
        self.assertEqual(out["mode"], "full")

    def test_not_a_git_repo_runs_everything(self):
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run([sys.executable, "-I", os.path.join(os.path.dirname(os.path.abspath(__file__)), "affected.py"), "--cwd", d], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0)
            self.assertIn("mode=full", r.stdout)


if __name__ == "__main__":
    unittest.main()
