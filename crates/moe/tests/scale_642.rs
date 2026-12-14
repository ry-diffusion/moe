//! Card #642: no `z(<number>)` outside the scale in the UI files. Space, radius, row height and text come from
//! `moe_ui::scale` (`z(SP_2)`, `z(RAD_MD)`, `z(ROW_LIST)`, `z(TXT_BASE)`); a bare number is a decision nobody wrote down.
//!
//! What is allowed, and why (the exceptions are explicit):
//! - a name (`z(SP_2)`, `z(FACE)`, `z(-SP_2)`) or an expression with no number in it (`z(w)`, `z(COLUMN) + gutter`);
//! - a literal of 2 or less: a hairline, a dot, a ring or an optical nudge, none of them a space;
//! - a literal of 40 or more: the size of a pane, a popover, a picture or a "round all the way" radius (999), none of them a space.
//!
//! [`EXPRESSIONS`] lists the few files whose lengths are computed from data with a number in the formula, each with its reason.
//! [`LEGACY`] is the migration: the files not moved to the scale yet. It only shrinks, and the test also fails when a file in it is
//! already clean, so the list cannot rot.

use std::path::{Path, PathBuf};

/// Files whose lengths are computed from data; a number in the formula is part of the geometry, not a space.
const EXPRESSIONS: &[(&str, &str)] = &[];

/// Files not on the scale yet (card #642, expand → migrate → contract). Empty when the card is done.
const LEGACY: &[&str] = &[
    "app/projects.rs",
    "autopilot_dialog.rs",
    "board_view.rs",
    "design_ref.rs",
    "panels/blast.rs",
    "panels/browser.rs",
    "panels/changes.rs",
    "panels/design.rs",
    "panels/layout.rs",
    "panels/plugin.rs",
    "panels/side.rs",
    "panels/taskmgr.rs",
    "panels/tasks.rs",
    "panels/terminal.rs",
    "toast.rs",
    "view/artifacts.rs",
    "view/ask.rs",
    "view/bands.rs",
    "view/chat.rs",
    "view/chrome.rs",
    "view/composer.rs",
    "view/create.rs",
    "view/file_chip.rs",
    "view/group_chat.rs",
    "view/inspector.rs",
    "view/iobox.rs",
    "view/items.rs",
    "view/mod.rs",
    "view/popovers.rs",
    "view/progress_chip.rs",
    "view/sidebar.rs",
    "view/sidebar_footer.rs",
    "view/sidebar_tabs.rs",
    "view/sidebar_top.rs",
    "view/tools.rs",
];

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("src is readable").flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The arguments of every `z(...)` call in `src` (balanced), with the 1-based line.
fn calls(src: &str) -> Vec<(usize, String)> {
    let b = src.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i + 2 <= b.len() {
        let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        if b[i] == b'z' && b.get(i + 1) == Some(&b'(') && (i == 0 || !(ident(b[i - 1]) || b[i - 1] == b'.')) {
            let (mut depth, mut j) = (1, i + 2);
            while j < b.len() && depth > 0 {
                match b[j] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            let line = src[..i].bytes().filter(|c| *c == b'\n').count() + 1;
            out.push((line, src[i + 2..j - 1].trim().to_string()));
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// Numeric literals in `expr` (not the digits inside a name like `SP_2`).
fn numbers(expr: &str) -> Vec<f32> {
    let b = expr.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
        } else if c.is_ascii_digit() {
            let s = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            let t = expr[s..i].trim_end_matches('.');
            out.push(t.parse().unwrap_or(f32::NAN));
        } else {
            i += 1;
        }
    }
    out
}

fn allowed(expr: &str) -> bool {
    let n = numbers(expr);
    if n.is_empty() {
        return true;
    }
    let literal = expr.trim_start_matches('-').chars().all(|c| c.is_ascii_digit() || c == '.');
    literal && n.len() == 1 && (n[0] <= 2. || n[0] >= 40.)
}

fn violations(path: &Path) -> Vec<(usize, String)> {
    let src = std::fs::read_to_string(path).expect("file is readable");
    calls(&src).into_iter().filter(|(_, e)| !allowed(e)).collect()
}

#[test]
fn the_ui_uses_the_scale_and_no_loose_numbers() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = vec![];
    files(&src, &mut all);
    all.sort();
    let mut bad = vec![];
    for p in &all {
        let rel = p.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        let v = violations(p);
        let listed = LEGACY.contains(&rel.as_str()) || EXPRESSIONS.iter().any(|(f, _)| *f == rel);
        match (v.is_empty(), listed) {
            (false, false) => bad.extend(v.iter().map(|(l, e)| format!("{rel}:{l}: z({e})"))),
            (true, true) => bad.push(format!("{rel}: already on the scale, take it off the exception lists")),
            _ => {}
        }
    }
    assert!(bad.is_empty(), "z(number) outside the scale (use moe_ui::scale):\n{}", bad.join("\n"));
}

#[test]
fn the_checker_knows_names_hairlines_and_sizes_from_loose_numbers() {
    for ok in ["SP_2", "-SP_2", "FACE", "w", "COLUMN", "1.", "0.5", "2.", "-2.", "420.", "999.", "40."] {
        assert!(allowed(ok), "{ok}");
    }
    for bad in ["8.", "6.", "13.5", "-6.", "6. + 20. * depth as f32", "x.max(4.)", "3.", "39."] {
        assert!(!allowed(bad), "{bad}");
    }
    assert_eq!(calls("a.gap(z(SP_2)).w(z(w * 2.)) zz(3.)").iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["SP_2", "w * 2."]);
}
