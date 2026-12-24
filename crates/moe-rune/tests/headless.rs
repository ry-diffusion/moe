//! The real program without a window: every state is drawn, and the numbers of `docs/research/rune-stage-0.md`.

use std::path::Path;
use std::process::Command;

const PROGRAM: &str = env!("CARGO_BIN_EXE_moe-rune-fixture");

fn out(name: &str) -> String {
    Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(name)
        .display()
        .to_string()
}

/// Runs the program with Rune's headless flags and returns what it said.
fn run(args: &[&str]) -> String {
    said(Command::new(PROGRAM).args(args))
}

fn said(program: &mut Command) -> String {
    let done = program.output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(done.status.success(), "{program:?}: {said}");
    said
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn every_state_is_drawn() {
    for (scene, at, expected) in [
        ("ready", "3", "session-s0"),
        ("conversation", "3", "item-4999"),
        ("no-answer", "1", "sessions-skeleton"),
        ("no-answer", "11", "sessions-waiting"),
        ("failed", "3", "sessions-failed"),
        ("conversation-no-answer", "1", "conversation-skeleton"),
        ("conversation-no-answer", "11", "conversation-waiting"),
        ("conversation-failed", "3", "conversation-failed"),
        ("reduced", "3", "item-4999"),
    ] {
        let (png, tree) = (
            out(&format!("{scene}-{at}.png")),
            out(&format!("{scene}-{at}.json")),
        );
        run(&[
            "--scene", scene, "--at", at, "--snap", &png, "--tree", &tree,
        ]);
        let tree = std::fs::read_to_string(&tree).unwrap();
        assert!(
            tree.contains(expected),
            "{scene} at {at}s has no {expected}"
        );
        // An image of one flat colour packs into a few KB.
        let bytes = std::fs::metadata(&png).unwrap().len();
        assert!(
            bytes > 10_000,
            "{scene} at {at}s drew almost nothing: {bytes} bytes"
        );
    }
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn glass_is_drawn_when_asked_for() {
    let png = out("glass.png");
    said(Command::new(PROGRAM).env("MOE_RUNE_LENS", "1").args([
        "--scene",
        "conversation",
        "--at",
        "3",
        "--snap",
        &png,
    ]));
    assert!(std::fs::metadata(&png).unwrap().len() > 10_000);
}

/// `cargo nextest run --release -p moe-rune --features rune/tooling --run-ignored only -E 'test(measure)' --no-capture`
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_scroll_of_5000_items() {
    let script = out("scroll.json");
    let steps = r#"[{"t":0.5,"type":"scroll","x":740,"y":400,"dy":60000,"dur":3.0},{"t":4.0,"type":"scroll","x":740,"y":400,"dy":-30000,"dur":3.0}]"#;
    std::fs::write(&script, steps).unwrap();
    for _ in 0..3 {
        let tree = out("scrolled.json");
        println!(
            "{}",
            run(&[
                "--scene",
                "conversation",
                "--script",
                &script,
                "--fps",
                "120",
                "--frames",
                "900",
                "--out",
                &out("frames"),
                "--every",
                "900",
                "--tree",
                &tree
            ])
        );
        assert!(
            !std::fs::read_to_string(&tree)
                .unwrap()
                .contains("item-4999"),
            "it never scrolled"
        );
    }
}

/// Linux only: the most memory the program held while it drew that conversation once.
#[test]
#[cfg(target_os = "linux")]
#[ignore = "a measurement, not a check"]
fn measure_the_memory() {
    let mut child = Command::new(PROGRAM)
        .args([
            "--scene",
            "conversation",
            "--at",
            "3",
            "--snap",
            &out("memory.png"),
        ])
        .spawn()
        .unwrap();
    let mut peak = String::new();
    while child.try_wait().unwrap().is_none() {
        let status =
            std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap_or_default();
        peak = status
            .lines()
            .find(|l| l.starts_with("VmHWM"))
            .map_or(peak, Into::into);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    println!("{peak}");
}

/// Run without `--features rune/tooling` for the size of what would ship.
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_size_of_the_program() {
    println!(
        "{PROGRAM}: {} bytes",
        std::fs::metadata(PROGRAM).unwrap().len()
    );
}
