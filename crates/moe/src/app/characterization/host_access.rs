//! Guard for card #503 (ADR 0061 step 3): the shell stops reaching into `Moe::host`. Counts `.host.` in the shell's own
//! code (everything before a file's `#[cfg(test)]`; `characterization/`, the test-only `host_sessions.rs` and the door `host_door.rs` are skipped)
//! and only lets the number go down. It reaches 0 by #464, and #502 (the swap of the Host's owner) waits for that.
//! The session areas (connect, migrate, retry, load, read, write, send, queue, sleep, sessions, and the views that read sessions) must be at 0.

use std::path::{Path, PathBuf};

/// Occurrences in the shell's non-test code, as of the last commit. Lower it when a slice removes accesses.
const BASELINE: usize = 0;

/// The session areas of the shell (card #503), as slices land: no `.host.` may come back in these, whatever the baseline
/// says. Each slice adds its file; the card is done when all of connect, migrate, retry, load, read, write, send and queue are here.
const SESSION_AREAS: [&str; 14] = ["app/retry.rs", "app/load.rs", "app/queue.rs", "app/read.rs", "app/write.rs", "app/migrate.rs", "app/send.rs", "app/connect.rs", "app/sessions.rs", "app/sleep.rs", "view/chat.rs", "view/markdown.rs", "view/popovers.rs", "view/tools.rs"];

/// The orchestration files of the shell (card #463), as slices land: no `.host.` may come back in these (use the door).
const ORCHESTRA_AREAS: [&str; 9] = ["orchestra/cards.rs", "orchestra/autopilot.rs", "orchestra/coordinator.rs", "orchestra/integrate.rs", "orchestra/mod.rs", "orchestra/consequences.rs", "orchestra/council.rs", "orchestra/leases.rs", "app/board_write.rs"];

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read src dir").flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "characterization") {
                continue;
            }
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") && p.file_name().is_none_or(|n| n != "host_sessions.rs" && n != "host_door.rs") {
            out.push(p);
        }
    }
}

fn count_in(text: &str) -> usize {
    // Only an inline test MODULE (`mod t {`) ends the production code: a `#[cfg(test)]` on a single item, a `use` or a
    // `mod x;` declaration (app/mod.rs) leaves the rest counted.
    let end = text
        .match_indices("#[cfg(test)]")
        .find(|(i, m)| {
            let rest = text[i + m.len()..].trim_start();
            rest.starts_with("mod ") && rest.find(['{', ';']).is_some_and(|k| rest.as_bytes()[k] == b'{')
        })
        .map_or(text.len(), |(i, _)| i);
    let prod = &text[..end];
    // `.host.` also written as `\n    .host.` after a line break (rustfmt chains): count the token, not the spelling.
    prod.matches(".host.").count()
}

fn per_file() -> Vec<(PathBuf, usize)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    files.sort();
    files.into_iter().map(|f| (f.clone(), count_in(&std::fs::read_to_string(&f).unwrap_or_default()))).filter(|(_, n)| *n > 0).collect()
}

#[test]
fn host_accesses_in_the_shell_only_go_down() {
    let files = per_file();
    let count: usize = files.iter().map(|(_, n)| n).sum();
    let list: Vec<String> = files.iter().map(|(f, n)| format!("{n:>4} {}", f.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap_or(f).display())).collect();
    assert_eq!(count, BASELINE, "{count} `.host.` accesses in the shell, the baseline is {BASELINE} (lower BASELINE when you remove some). Files that still have them:\n{}", list.join("\n"));
}

#[test]
fn the_session_areas_do_not_touch_the_host() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let bad: Vec<_> = per_file().into_iter().filter(|(f, _)| f.strip_prefix(&src).is_ok_and(|r| SESSION_AREAS.iter().any(|a| r == Path::new(a)))).collect();
    assert!(bad.is_empty(), "session areas must use read-models, SessionEdit or typed Commands, not `.host.`: {bad:?}");
}

#[test]
fn the_orchestration_areas_do_not_touch_the_host() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let bad: Vec<_> = per_file().into_iter().filter(|(f, _)| f.strip_prefix(&src).is_ok_and(|r| ORCHESTRA_AREAS.iter().any(|a| r == Path::new(a)))).collect();
    assert!(bad.is_empty(), "orchestration areas must go through the door (`door_*`), not `.host.`: {bad:?}");
}

/// `host_sessions.rs` is a test-only module, so the ratchet skips it; it still must not reach into the Host.
#[test]
fn the_test_only_session_module_does_not_touch_the_host() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/host_sessions.rs")).expect("host_sessions.rs");
    assert_eq!(text.matches(".host.").count(), 0, "host_sessions.rs must use read-models and Moe::edit");
}

/// ADR 0061 / #464: `Moe::host` is visible to `app/` only (a compile-time wall for views, panels and `main.rs`), and the
/// shell names the `Host` type nowhere but the field and its constructor in `app/mod.rs`. #502 deletes the field; this
/// is as close to "crates/moe cannot name Host" as the entity allows until then.
#[test]
fn the_shell_names_the_host_type_only_in_the_entity() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    let mut bad = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap_or(&f).to_path_buf();
        if rel == Path::new("app/mod.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        let end = text.find("#[cfg(test)]\nmod ").unwrap_or(text.len());
        let prod = &text[..end];
        if prod.contains("host::Host") || prod.contains("&Host") || prod.contains(": Host") || prod.contains("<Host>") {
            bad.push(rel);
        }
    }
    assert!(bad.is_empty(), "only app/mod.rs may name moe_host::host::Host: {bad:?}");
    let modrs = std::fs::read_to_string(src.join("app/mod.rs")).unwrap();
    assert!(modrs.contains("pub(in crate::app) host:"), "Moe::host must stay visible to app/ only");
}

#[test]
fn the_ratchet_sees_what_it_should() {
    assert_eq!(count_in("self.host.sessions\n    .host.current"), 2);
    assert_eq!(count_in("fn a() {}\n#[cfg(test)]\nmod t { m.host.x }"), 0, "test code is not counted");
    assert_eq!(count_in("#[cfg(test)]\nmod h;\nfn f() { self.host.x }"), 1, "a `mod x;` declaration does not end the code");
    assert_eq!(count_in("#[cfg(test)]\nuse a::B;\nfn f() { self.host.x }\n#[cfg(test)]\nmod t { m.host.y }"), 1, "a cfg(test) item before the code does not hide it");
}

/// Informative only: how many methods the door (`app/host_door.rs`) has. It grows while the areas are cleaned, and each is
/// one Command for the mailbox in #502. The goal of #464 is 0 `.host.` outside the door.
#[test]
fn the_door_size_is_reported() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/host_door.rs")).expect("host_door.rs");
    let n = text.matches("fn door_").count();
    println!("host_door.rs: {n} methods");
    assert!(n > 0);
}
