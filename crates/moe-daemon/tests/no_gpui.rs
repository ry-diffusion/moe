//! ADR 0049 section 2: `moe-daemon` (the headless binary, ADR 0062) must never pull `gpui`, so a
//! headless daemon builds without the UI stack.

use std::process::Command;

#[test]
fn gpui_is_not_in_the_dependency_tree() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["tree", "--offline", "-p", "moe-daemon", "--prefix", "none", "--edges", "normal,build,dev", "--target", "all"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo tree");
    assert!(out.status.success(), "cargo tree failed: {}", String::from_utf8_lossy(&out.stderr));
    let tree = String::from_utf8_lossy(&out.stdout);
    let bad: Vec<&str> = tree.lines().filter(|l| l.starts_with("gpui") || l.starts_with("moe-ui ")).collect();
    assert!(bad.is_empty(), "moe-daemon must not depend on gpui or moe-ui: {bad:?}");
    assert!(tree.lines().any(|l| l.starts_with("moe-daemon ")), "unexpected cargo tree output: {tree}");
}
