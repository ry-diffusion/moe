//! The first error lines of a task's log (card #824): what the model gets in the "failed" message and in `.summary.txt`, so it does
//! not have to open the whole log. Compiler errors with their location, failed tests by name, panics, npm/tsc/eslint errors.

/// At most this many lines go in a summary.
pub const MAX_LINES: usize = 20;
/// And at most this many characters per line.
const MAX_LINE: usize = 300;

/// The error lines of `log` (ANSI already stripped), in order, at most [`MAX_LINES`]. A failed run with none of them gets its last
/// lines instead, so the model still sees why.
pub fn errors(log: &str, failed: bool) -> Vec<String> {
    let lines: Vec<&str> = log.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() && out.len() < MAX_LINES {
        let l = lines[i];
        let t = l.trim_start();
        if is_error(t) {
            push(&mut out, l.trim_end());
            // rustc's ` --> src/x.rs:3:5` right after the message.
            if let Some(next) = lines.get(i + 1).filter(|n| n.trim_start().starts_with("--> ")) {
                push(&mut out, next.trim_end());
                i += 1;
            }
        }
        i += 1;
    }
    if out.is_empty() && failed {
        let tail: Vec<&str> = lines.iter().rev().filter(|l| !l.trim().is_empty()).take(10).copied().collect();
        out = tail.into_iter().rev().map(|l| cut(l.trim_end())).collect();
    }
    out
}

/// The log's own last word on how it went, for a run's card (card #856): nextest's `3 passed, 1 skipped`, or cargo test's results
/// added up over its binaries. None for a log with neither (a build, a lint).
pub fn result_line(log: &str) -> Option<String> {
    // nextest: `     Summary [  61.1s] 4 tests run: 3 passed, 1 failed, 1 skipped`; the last one counts (a retry prints another).
    let nextest = log.lines().rev().find_map(|l| l.trim_start().strip_prefix("Summary [").and_then(|r| r.split_once(" run: ")).map(|(_, r)| cut(r.trim())));
    if nextest.is_some() {
        return nextest;
    }
    // cargo test: one `test result: ok. 12 passed; 0 failed; 1 ignored; …` per binary.
    let (mut passed, mut failed, mut ignored, mut seen) = (0u64, 0u64, 0u64, false);
    for l in log.lines().filter_map(|l| l.trim_start().strip_prefix("test result: ")) {
        for part in l.split([';', '.']) {
            let mut w = part.split_whitespace();
            let (Some(n), Some(what)) = (w.next().and_then(|n| n.parse::<u64>().ok()), w.next()) else { continue };
            match what {
                "passed" => passed += n,
                "failed" => failed += n,
                "ignored" => ignored += n,
                _ => continue,
            }
            seen = true;
        }
    }
    seen.then(|| {
        let mut s = format!("{passed} passed");
        if failed > 0 {
            s.push_str(&format!(", {failed} failed"));
        }
        if ignored > 0 {
            s.push_str(&format!(", {ignored} ignored"));
        }
        s
    })
}

fn push(out: &mut Vec<String>, l: &str) {
    let l = cut(l);
    if !out.contains(&l) {
        out.push(l);
    }
}

fn cut(l: &str) -> String {
    if l.chars().count() <= MAX_LINE { l.to_string() } else { format!("{}…", l.chars().take(MAX_LINE).collect::<String>()) }
}

fn is_error(t: &str) -> bool {
    // `--message-format short` puts the location first: `src/a.rs:3:5: error[E0308]: …` (card #857).
    (t.starts_with("error[") || t.starts_with("error:") || t.contains(": error[") || t.contains(": error:"))
        && !t.starts_with("error: could not compile")
        && !t.starts_with("error: aborting due to")
        || t.starts_with("test ") && t.ends_with(" FAILED")
        || (t.starts_with("FAIL [") || t.starts_with("FAIL  [") || t.starts_with("SIGSEGV [") || t.starts_with("TIMEOUT ["))
        || t.contains("panicked at")
        || t.starts_with("npm ERR!")
        || t.starts_with("npm error")
        || t.starts_with("ERR_PNPM")
        || t.contains(": error TS")
        || t.starts_with("error TS")
        || t.starts_with("✖ ")
        || t.starts_with("Error: ")
        || t.starts_with("FAILED ")
}
