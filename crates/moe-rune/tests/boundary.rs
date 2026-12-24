//! ADR 0135: the interface talks to the Host only through `moe-proto`, never touches the disk or a process, never blocks, and Rune stays on one
//! commit.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const REV: &str = "7d60e8884d949d1505c244747f0b298602a3991d";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The names in the `[dependencies]` tables of a manifest (target ones too; not dev or build dependencies).
fn dependencies(manifest: &str) -> BTreeSet<String> {
    let mut inside = false;
    let mut found = BTreeSet::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.ends_with("dependencies]")
                && !line.contains("dev-")
                && !line.contains("build-");
            if let Some(name) = line.strip_prefix("[dependencies.") {
                found.insert(name.trim_end_matches(']').to_string());
            }
        } else if inside
            && !line.starts_with('#')
            && let Some(name) = line.split(['.', '=', ' ']).next().filter(|n| !n.is_empty())
        {
            found.insert(name.to_string());
        }
    }
    found
}

#[test]
fn neither_the_host_nor_the_database_is_reached_even_through_another_crate() {
    let (mut seen, mut next) = (BTreeSet::new(), vec!["moe-rune".to_string()]);
    while let Some(name) = next.pop() {
        if seen.insert(name.clone()) {
            next.extend(
                dependencies(&read(root().join("crates").join(&name).join("Cargo.toml")))
                    .into_iter()
                    .filter(|d| d.starts_with("moe-")),
            );
        }
    }
    assert!(
        seen.contains("moe-proto"),
        "the walk found nothing: {seen:?}"
    );
    for banned in ["moe-host", "moe-db"] {
        assert!(
            !seen.contains(banned),
            "moe-rune reaches {banned}: {seen:?}"
        );
    }
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_disk_no_process_no_blocking_call() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(files.len() > 5, "{files:?}");
    for file in files {
        let code: String = read(&file)
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .flat_map(|l| l.chars().filter(|c| !c.is_whitespace()))
            .collect();
        // `use std::{` could bring `fs` in under a name this scan does not see, so it is refused whole.
        for banned in [
            "std::fs",
            "std::process",
            "std::net",
            "std::{",
            "usestd;",
            "usestdas",
            "block_on",
            "moe_host",
            "moe_db",
            "thread::sleep",
            ".recv()",
        ] {
            assert!(!code.contains(banned), "{} uses {banned}", file.display());
        }
    }
}

#[test]
fn rune_is_pinned_to_one_commit() {
    let manifest = read(root().join("Cargo.toml"));
    let pins: Vec<_> = manifest
        .lines()
        .filter(|l| l.contains("anomalyco/rune"))
        .collect();
    assert!(
        !pins.is_empty() && pins.iter().all(|l| l.contains(REV)),
        "{pins:?}"
    );
    let lock = read(root().join("Cargo.lock"));
    let locked: BTreeSet<_> = lock
        .lines()
        .filter(|l| l.contains("anomalyco/rune"))
        .collect();
    assert_eq!(locked.len(), 1, "{locked:?}");
}
