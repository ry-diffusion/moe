//! Guard for card #462 (ADR 0055 stage (a), step 2): the shell stops reaching into sessions and names each change with
//! `Moe::edit` (`moe_host::edit::SessionEdit`), which the host applies. This counts the ways left to get a `&mut Session`
//! in the shell's own code (everything before a file's `#[cfg(test)]`) and only lets the number go down. It is zero today:
//! the contract step (`host_sessions.rs` is skipped: a test-only module). A higher count means a screen or a handler writes a session again; add a `SessionEdit` instead.

use std::path::{Path, PathBuf};

/// Occurrences in the shell's non-test code, as of the last commit.
const BASELINE: usize = 0;

/// What hands out a `&mut Session` (or `&mut` of the list) from the shell.
const DOORS: [&str; 5] = ["session_mut(", "sessions.iter_mut()", "host.sessions.get_mut(", "host.sessions.last_mut()", "host.sessions.first_mut()"];

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read src dir").flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "characterization") {
                continue;
            }
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") && !p.file_name().is_some_and(|n| n == "host_sessions.rs") {
            // host_sessions.rs is a test-only module (declared under cfg(test)): its setup edits sessions on purpose.
            out.push(p);
        }
    }
}

fn count_in(text: &str) -> usize {
    let prod = text.split("#[cfg(test)]").next().unwrap_or_default();
    DOORS.iter().map(|d| prod.matches(d).count()).sum()
}

#[test]
fn session_writes_outside_the_host_only_go_down() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    let count: usize = files.iter().map(|f| count_in(&std::fs::read_to_string(f).unwrap_or_default())).sum();
    assert!(count <= BASELINE, "{count} ways to get a `&mut Session` in the shell, the baseline is {BASELINE}: add a `SessionEdit` in moe-host/src/edit.rs and call `Moe::edit` (ADR 0055)");
    assert_eq!(count, BASELINE, "{count} ways to get a `&mut Session`: lower BASELINE in {} to {count}", file!());
}

#[test]
fn the_ratchet_sees_what_it_should() {
    assert_eq!(count_in("self.session_mut(id)\nself.host.sessions.iter_mut()"), 2);
    assert_eq!(count_in("fn a() {}\n#[cfg(test)]\nmod t { m.session_mut(1) }"), 0, "test code is not counted");
}
