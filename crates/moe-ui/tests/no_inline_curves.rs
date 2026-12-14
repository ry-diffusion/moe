//! Card #620: no spring, duration or easing outside `src/motion.rs` (the grep lives in `scripts/check-motion.sh`).

#[cfg(unix)]
#[test]
fn no_inline_animation_curves_outside_the_motion_module() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/check-motion.sh");
    let out = std::process::Command::new("sh").arg(&script).output().expect("sh runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
