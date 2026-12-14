//! ADR 0049 section 2: `moe-daemon` (the headless binary, ADR 0062) must never pull `gpui`, so a
//! headless daemon builds without the UI stack.

use std::process::Command;

#[test]
fn gpui_is_not_in_the_dependency_tree() {
    let tree_of = |offline: bool| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut cmd = Command::new(cargo);
        cmd.arg("tree");
        if offline {
            cmd.arg("--offline");
        }
        cmd.args(["-p", "moe-daemon", "--prefix", "none", "--edges", "normal,build,dev", "--target", "all"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("run cargo tree")
    };
    // `--target all` walks the crates of every platform, and a CI runner only has the host's in its registry
    // cache (card #646: macOS failed on "failed to download curve25519-dalek-derive" under `--offline`). Stay
    // offline when the cache is complete, and let cargo fetch the rest when it is not.
    let mut out = tree_of(true);
    if !out.status.success() {
        out = tree_of(false);
    }
    assert!(out.status.success(), "cargo tree failed: {}", String::from_utf8_lossy(&out.stderr));
    let tree = String::from_utf8_lossy(&out.stdout);
    let bad: Vec<&str> = tree.lines().filter(|l| l.starts_with("gpui") || l.starts_with("moe-ui ")).collect();
    assert!(bad.is_empty(), "moe-daemon must not depend on gpui or moe-ui: {bad:?}");
    assert!(tree.lines().any(|l| l.starts_with("moe-daemon ")), "unexpected cargo tree output: {tree}");
}
