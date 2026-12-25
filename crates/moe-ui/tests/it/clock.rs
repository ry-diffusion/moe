//! moe-ui must run on wasm32, where `std::time::Instant::now` and `SystemTime::now` panic (card #685).
//! Every file takes its clock from `moe_ui::time` (web-time); this fails on a new std import.
//! (Only `Instant` and the `SystemTime::now` call are banned: a plain `SystemTime` value, like the
//! one `Shell::ago` takes, never reads the clock.)

use std::{fs, path::Path};

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_std_clock_in_moe_ui() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    let mut bad = Vec::new();
    for f in files.iter().filter(|f| !f.ends_with("time.rs")) {
        let text = fs::read_to_string(f).unwrap();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let std_use = code.contains("std::time::Instant")
                || code.contains("std::time::SystemTime::now")
                || (code.contains("std::time::{") && code.contains("Instant"))
                || (code.contains("std::{") && code.contains("time::Instant"));
            if std_use {
                bad.push(format!("{}:{}: {}", f.display(), n + 1, line.trim()));
            }
        }
    }
    assert!(bad.is_empty(), "use crate::time::{{Instant, SystemTime}}, not std's:\n{}", bad.join("\n"));
}
