//! Fast lane (card #839, ADR 0119): a small, low-risk diff skips the clean-context reviewer, and its integrate gate runs the card plan
//! (only what the diff can break, ADR 0105) instead of the whole suite. Off unless the project's `.moe/worktree.toml` says `fast_lane = true`.

use std::path::Path;

/// At most this many changed lines (added + deleted)...
pub const MAX_LINES: u64 = 80;
/// ...in at most this many files.
pub const MAX_FILES: usize = 5;

/// The environment variable that tells `scripts/gate-card.sh` which base to diff against at integrate: the merge's first parent.
pub const BASE_ENV: (&str, &str) = ("MOE_GATE_BASE", "HEAD^1");

/// Whether the project turned the fast lane on (read from the base checkout, so a worker cannot turn it on in its branch).
pub fn enabled(root: &Path) -> bool {
    super::worktree::worktree_scripts(root).and_then(|s| s.fast_lane) == Some(true)
}

/// A path whose change always takes the normal lane: it changes what is built or how (manifests, lockfiles, build scripts, interfaces,
/// migrations, CI, Moe's own config and scripts) or records a decision (an ADR).
fn risky(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let dirs = [".github/", ".moe/", ".config/", "scripts/", "migrations/", "docs/adr/"];
    let names = ["Cargo.toml", "Cargo.lock", "build.rs", "package.json", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "bun.lockb", "mix.exs", "mix.lock", "go.mod", "go.sum", "rust-toolchain.toml", "rust-toolchain"];
    dirs.iter().any(|d| path.starts_with(d) || path.contains(&format!("/{d}"))) || names.contains(&name) || name.ends_with(".wit") || name.ends_with(".proto")
}

/// The verdict on a `git diff --numstat` output: `Ok(summary)` for the fast lane, `Err(why not)` otherwise.
pub fn verdict(numstat: &str) -> Result<String, String> {
    let (mut lines, mut files) = (0u64, 0usize);
    for row in numstat.lines().filter(|l| !l.trim().is_empty()) {
        let mut cols = row.splitn(3, '\t');
        let (Some(add), Some(del), Some(path)) = (cols.next(), cols.next(), cols.next()) else { return Err(format!("unreadable diff line: {row}")) };
        // A rename reads `old => new` (or `dir/{old => new}`): judge both sides.
        if path.split(" => ").any(|p| risky(p.trim_matches(|c| c == '{' || c == '}'))) {
            return Err(format!("{path} takes the normal lane"));
        }
        let (Ok(a), Ok(d)) = (add.parse::<u64>(), del.parse::<u64>()) else { return Err(format!("{path} is binary")) };
        lines += a + d;
        files += 1;
    }
    if files == 0 {
        return Err("empty diff".into());
    }
    if files > MAX_FILES || lines > MAX_LINES {
        return Err(format!("{lines} lines in {files} files (fast lane: up to {MAX_LINES} in {MAX_FILES})"));
    }
    let plural = |n: u64, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    Ok(format!("{} em {}", plural(lines, "linha"), plural(files as u64, "arquivo")))
}

/// The verdict on `rev` against `base` (three dots: what `rev` adds since they split), read with git in `dir`. Runs git: off the actor
/// when it can, it is one quick `git diff --numstat`.
pub fn check(dir: &Path, base: &str, rev: &str) -> Result<String, String> {
    let range = format!("{base}...{rev}");
    verdict(&super::worktree::git(dir, &["diff", "--numstat", "--no-color", &range])?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_code_diff_takes_the_fast_lane() {
        assert_eq!(verdict("3\t1\tcrates/a/src/lib.rs\n10\t0\tcrates/a/src/view.rs\n").unwrap(), "14 linhas em 2 arquivos");
        assert_eq!(verdict("1\t1\tREADME.md\n").unwrap(), "2 linhas em 1 arquivo");
    }

    #[test]
    fn size_binaries_and_risky_paths_take_the_normal_lane() {
        assert!(verdict("81\t0\tsrc/a.rs\n").is_err(), "over the line limit");
        assert!(verdict(&"1\t0\tsrc/x.rs\n".repeat(MAX_FILES + 1)).is_err(), "over the file limit");
        assert!(verdict("-\t-\tassets/icon.png\n").unwrap_err().contains("binary"));
        assert!(verdict("").is_err(), "an empty diff is not small, it is suspicious");
        for p in ["Cargo.toml", "crates/a/Cargo.toml", "Cargo.lock", "crates/a/build.rs", "wit/plugin.wit", "proto/x.proto", ".moe/worktree.toml", ".config/nextest.toml", "scripts/gate-card.sh", "crates/db/migrations/0001.sql", "docs/adr/0119-x.md", ".github/workflows/ci.yml", "web/package.json"] {
            assert!(verdict(&format!("1\t0\t{p}\n")).is_err(), "{p} must take the normal lane");
        }
        assert!(verdict("1\t0\tsrc/{a.rs => Cargo.toml}\n").is_err(), "a rename into a manifest");
        assert!(verdict("1\t0\tsrc/old.rs => .moe/new.toml\n").is_err(), "a move into .moe/");
    }

    #[test]
    fn check_reads_what_the_branch_adds_since_the_split() {
        let d = moe_tmp::TempPath::new("moe-fast-lane", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let g = |args: &[&str]| super::super::worktree::git(&d, &[&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"], args].concat()).unwrap();
        g(&["init", "-q", "-b", "main"]);
        std::fs::write(d.join("a.rs"), "a\n").unwrap();
        g(&["add", "."]);
        g(&["commit", "-qm", "a"]);
        g(&["checkout", "-qb", "feat"]);
        std::fs::write(d.join("a.rs"), "a\nb\n").unwrap();
        g(&["commit", "-qam", "b"]);
        // The base moves on with a big change of its own: it is not the card's diff.
        g(&["checkout", "-q", "main"]);
        std::fs::write(d.join("big.rs"), "x\n".repeat(500)).unwrap();
        g(&["add", "."]);
        g(&["commit", "-qm", "big"]);
        assert_eq!(check(&d, "main", "feat").unwrap(), "1 linha em 1 arquivo");
        assert!(check(&d, "feat", "main").is_err(), "the other way round the diff is big");
    }
}
