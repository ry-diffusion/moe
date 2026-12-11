//! Guard for ADR 0055 stage 1 (card #461): the views stop reading `Host` and read mirrors instead.
//! This counts the `.host.` reads left in the shell outside `app/` (the glue that still owns `Host`)
//! and only lets the number go down. When a commit removes reads, lower `BASELINE` to the new count;
//! the test fails on a higher count (a view reads `Host` again) and on a lower one (the ratchet is stale).

use std::path::{Path, PathBuf};

/// `.host.` occurrences in `crates/moe/src` outside `app/`, including comments, as of the last commit.
const BASELINE: usize = 163;

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read src dir").flatten() {
        let p = e.path();
        if p.is_dir() {
            // `app/` is glue: it owns Host until the actor move (stages a to c).
            if p.file_name().is_some_and(|n| n == "app") {
                continue;
            }
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn host_reads_outside_app_only_go_down() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    let count: usize = files.iter().map(|f| std::fs::read_to_string(f).unwrap_or_default().matches(".host.").count()).sum();
    assert!(count <= BASELINE, "{count} `.host.` reads outside app/, the baseline is {BASELINE}: a view reads Host again; read the mirror instead (ADR 0055)");
    assert_eq!(count, BASELINE, "{count} `.host.` reads outside app/: lower BASELINE in {} to {count}", file!());
}
