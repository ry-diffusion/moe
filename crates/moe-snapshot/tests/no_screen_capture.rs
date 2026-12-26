//! Card #816: pictures of the UI come from Moe's own renderer, never from the system. This scans the sources (every crate, the scripts,
//! the bundle script and the manifests) for the ways a program asks macOS or gpui for screen pixels, and fails on any of them.

use std::path::{Path, PathBuf};

/// The system's screen and window capture: the `screencapture` tool, Core Graphics' images of windows and displays, `ScreenCaptureKit`
/// and gpui's own `screen-capture` feature (which pulls `ScreenCaptureKit` in). `CGWindowListCopyWindowInfo`, which only says who has a
/// window and gives no pixel, is how a test sees that the browser engine opened none.
const FORBIDDEN: [&str; 7] = ["screencapture", "CGWindowListCreateImage", "CGDisplayCreateImage", "ScreenCaptureKit", "SCScreenshotManager", "screen-capture", "screen_capture"];

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if p.is_dir() {
            if !matches!(name, "target" | "node_modules" | ".git") && !name.starts_with("gate-") {
                walk(&p, out);
            }
        } else if matches!(p.extension().and_then(|x| x.to_str()), Some("rs" | "sh" | "toml" | "ts" | "js" | "swift" | "m" | "py")) {
            out.push(p);
        }
    }
}

#[test]
fn no_code_captures_the_screen() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let me = Path::new(file!()).file_name().unwrap().to_owned();
    let mut files = vec![root.join("bundle.sh"), root.join("Cargo.toml")];
    for d in ["crates", "scripts", "plugins"] {
        walk(&root.join(d), &mut files);
    }
    assert!(files.len() > 100, "the scan found too few files: {}", files.len());
    let mut hits = vec![];
    for f in &files {
        if f.file_name() == Some(me.as_os_str()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(f) else { continue };
        for (n, line) in text.lines().enumerate() {
            for bad in FORBIDDEN {
                if line.contains(bad) {
                    hits.push(format!("{}:{}: {bad}", f.display(), n + 1));
                }
            }
        }
    }
    assert!(hits.is_empty(), "screen capture is forbidden (card #816); draw with moe_ui::snapshot or the snapshot_ui tool instead:\n{}", hits.join("\n"));
}
