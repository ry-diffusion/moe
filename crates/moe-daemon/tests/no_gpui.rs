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

/// Card #488 (ADR 0063): until authentication lands (card #489) the daemon that ships has no network server at all. The WebSocket stack is an
/// optional dependency behind `test-listener`, which only this crate's own tests turn on (a dev-dependency on itself), so it is not in the tree
/// of a normal or build edge, and with the feature it is.
#[test]
fn the_shipped_daemon_has_no_websocket_stack_and_the_test_feature_brings_it() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let tree = |extra: &[&str]| {
        let out = Command::new(&cargo)
            .args(["tree", "--offline", "-p", "moe-daemon", "--prefix", "none", "--edges", "normal,build", "--target", "all"])
            .args(extra)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("run cargo tree");
        assert!(out.status.success(), "cargo tree failed: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert!(!tree(&[]).lines().any(|l| l.starts_with("tungstenite ")), "a shipped moe-daemon must not contain a WebSocket server");
    assert!(tree(&["--features", "test-listener"]).lines().any(|l| l.starts_with("tungstenite ")), "the test-listener feature brings the WebSocket stack");
}
