//! Exposes the git commit as `MOE_GIT` ("unknown" outside a checkout), for --version and Settings.
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    // The builder may name the commit: a cross build's copy of the tree has no history (run_task's remote builds, ADR 0150).
    println!("cargo:rerun-if-env-changed=MOE_GIT");
    let given = std::env::var("MOE_GIT").ok();
    // HEAD is a symbolic ref and does not change on commit; logs/HEAD is appended by every commit, checkout and reset.
    // Not watched when the commit is given: there every build is a checkout, and would rebuild the crate for nothing.
    if given.is_none() {
        for path in ["HEAD", "logs/HEAD"] {
            if let Some(p) = git(&["rev-parse", "--git-path", path]) {
                println!("cargo:rerun-if-changed={p}");
            }
        }
    }
    let commit = given.or_else(|| git(&["rev-parse", "--short=9", "HEAD"])).unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=MOE_GIT={commit}");
    println!("cargo:rerun-if-changed=build.rs");
}
