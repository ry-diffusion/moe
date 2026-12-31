//! What more than one test of this crate needs.

const CHILD: &str = "MOE_TEST_RUNE_LOCAL_CHILD";

/// Runs the test `name` (with its module, as nextest lists it) in a process and a HOME of its own.
pub fn alone(name: &str, scenario: fn()) {
    if std::env::var_os(CHILD).is_some() {
        return scenario();
    }
    // One letter: on macOS the path of the socket in it is one byte under the most a socket takes.
    let home = moe_tmp::TempPath::dir("r");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, "1")
        .env("HOME", &*home)
        // Its terminals run nobody's own shell.
        .env("SHELL", "/bin/sh");
    for var in [
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
    ] {
        child.env_remove(var);
    }
    assert!(child.status().unwrap().success());
}
