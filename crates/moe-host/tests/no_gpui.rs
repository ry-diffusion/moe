//! ADR 0049 section 2: `moe-host` is the daemon-only core and must never pull `gpui`, so a
//! headless daemon builds without the UI stack.

use std::process::Command;

#[test]
fn gpui_is_not_in_the_dependency_tree() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args([
            "tree",
            "--offline",
            "-p",
            "moe-host",
            "--prefix",
            "none",
            "--edges",
            "normal,build,dev",
            "--target",
            "all",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo tree");
    assert!(
        out.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let tree = String::from_utf8_lossy(&out.stdout);
    let bad: Vec<&str> = tree
        .lines()
        .filter(|l| l.starts_with("gpui") || l.starts_with("moe-ui "))
        .collect();
    assert!(
        bad.is_empty(),
        "moe-host must not depend on gpui or moe-ui: {bad:?}"
    );
    assert!(
        tree.lines().any(|l| l.starts_with("moe-host ")),
        "unexpected cargo tree output: {tree}"
    );
}
