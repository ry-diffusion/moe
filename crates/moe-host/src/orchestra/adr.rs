use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::{AdrCommit, git};

// ---- ADRs (docs/adr, MADR): the project's decision log, in the repo ----------------

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(60).collect()
}

/// (number, title, status, file) of each ADR in `docs/adr`.
pub fn list_adrs(project: &Path) -> Vec<(u32, String, String, PathBuf)> {
    let dir = project.join("docs/adr");
    let mut out: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            let n: u32 = name.split('-').next()?.parse().ok()?;
            let text = std::fs::read_to_string(&path).ok()?;
            let title = text.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or(&name).to_string();
            let status = text.lines().find_map(|l| l.strip_prefix("Status:").or_else(|| l.strip_prefix("- Status:"))).unwrap_or("accepted").trim().to_string();
            Some((n, title, status, path))
        })
        .collect();
    out.sort_by_key(|a| a.0);
    out
}

/// The number inside an ADR file name (`0070-title.md` → 70).
fn adr_file_number(name: &str) -> Option<u32> {
    name.rsplit('/').next()?.split('-').next()?.parse().ok()
}

/// The highest ADR number anywhere it could already be taken (card #572): `docs/adr` on `base` (HEAD when there is
/// none), on every `moe/*` branch not merged into it yet (git, no checkout), and in the working folders of
/// `roots` (files written and not committed). Blocking (git): call it off the UI thread.
pub fn highest_adr_number(project: &Path, base: Option<&str>, roots: &[&Path]) -> u32 {
    let base = base.unwrap_or("HEAD");
    let mut refs = vec![base.to_string()];
    if let Ok(open) = git(project, &["branch", "--no-merged", base, "--list", "moe/*", "--format=%(refname:short)"]) {
        refs.extend(open.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string));
    }
    let mut top = 0;
    for r in &refs {
        // `--format=%(refname:short)` can print `heads/x` when a tag shares the name: the full ref is unambiguous.
        let spec = if r == base { r.clone() } else { format!("refs/heads/{r}") };
        if let Ok(files) = git(project, &["ls-tree", "--name-only", &spec, "docs/adr/"]) {
            top = top.max(files.lines().filter_map(adr_file_number).max().unwrap_or(0));
        }
    }
    for root in roots {
        top = top.max(list_adrs(root).last().map_or(0, |a| a.0));
    }
    top
}

/// Who asks for an ADR: a worker's lands in its own worktree (it travels with the card's branch); the
/// orchestrator's lands in the base checkout, committed by Moe.
#[derive(Debug, Clone)]
pub enum AdrCaller {
    Orchestrator,
    Worker { worktree: PathBuf },
}

/// An ADR on disk. `commit` is set only when Moe commits it itself (the orchestrator on the base checkout).
#[derive(Debug)]
pub struct AdrRecorded {
    pub file: PathBuf,
    pub number: u32,
    pub commit: Option<AdrCommit>,
}

/// Whether the checkout has uncommitted changes to tracked files. Blocking (git).
pub fn checkout_dirty(project: &Path) -> bool {
    git(project, &["status", "--porcelain", "--untracked-files=no"]).map_or(true, |o| !o.trim().is_empty())
}

/// The whole `adr` tool, off the UI thread: picks a number nobody holds (base, open card branches and the
/// reservations in the database), reserves it in one transaction, and writes the file where the caller belongs.
/// The orchestrator is refused (before a number is spent) when the checkout is off the base branch or dirty.
pub fn record_adr(project: &Path, base: Option<&str>, who: &AdrCaller, card: Option<i64>, a: &Value) -> Result<AdrRecorded, String> {
    let title = a["title"].as_str().filter(|t| !t.trim().is_empty()).ok_or("title is required")?.trim();
    a["decision"].as_str().ok_or("decision is required")?;
    let root = match who {
        AdrCaller::Orchestrator => {
            if !adr_on_base(project, base) {
                return Err("the checkout is not on the base branch, so Moe will not commit an ADR on it: switch it back, or ask a worker to write the ADR on its card".into());
            }
            if checkout_dirty(project) {
                return Err("the base checkout has uncommitted changes, so Moe will not commit an ADR on it: commit or stash them and call adr again".into());
            }
            project
        }
        AdrCaller::Worker { worktree } => worktree.as_path(),
    };
    let floor = highest_adr_number(project, base, &[project, root]);
    let key = super::project_key(project);
    let n = crate::store::with("adr reserve", |db| db.reserve_adr_number(&key, card, title, floor)).ok_or("could not reserve an ADR number: the database is unavailable")?;
    let (file, commit) = write_adr(root, n, card, a)?;
    Ok(AdrRecorded { file, number: n, commit: matches!(who, AdrCaller::Orchestrator).then_some(commit) })
}

/// The numbers reserved for a project, as `(number, card, title)`: what the tool reports back to the user.
pub fn reserved_adr_numbers(project: &Path) -> Vec<(u32, Option<i64>, String)> {
    let key = super::project_key(project);
    crate::store::with("adr reservations", |db| db.adr_reservations(&key)).unwrap_or_default()
}

/// Frees a reserved number (the explicit release for a card that was dropped).
pub fn release_adr_number(project: &Path, number: u32) -> bool {
    let key = super::project_key(project);
    crate::store::with("adr release", |db| db.release_adr_number(&key, number)).unwrap_or(false)
}

/// Writes ADR `n` under `root` (MADR layout); a superseded one is marked, never rewritten.
/// Returns its path and what `commit_adr` needs; writing files only, so it is quick.
pub fn write_adr(root: &Path, n: u32, card: Option<i64>, a: &Value) -> Result<(PathBuf, AdrCommit), String> {
    let title = a["title"].as_str().filter(|t| !t.trim().is_empty()).ok_or("title is required")?.trim();
    let decision = a["decision"].as_str().ok_or("decision is required")?;
    let existing = list_adrs(root);
    let dir = root.join("docs/adr");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{n:04}-{}.md", slug(title)));
    let opt = |k: &str| a[k].as_str().filter(|s| !s.trim().is_empty());
    let mut md = format!("# {title}\n\nStatus: {}\nDate: {}\n", opt("status").unwrap_or("accepted"), today());
    if let Some(s) = a["supersedes"].as_u64() {
        md.push_str(&format!("Supersedes: ADR {s:04}\n"));
    }
    if let Some(c) = card {
        md.push_str(&format!("Card: {c_code}\n", c_code = crate::store::code_of(c)));
    }
    md.push_str(&format!("\n## Context\n\n{}\n\n## Decision\n\n{decision}\n", opt("context").unwrap_or("(not given)")));
    if let Some(o) = opt("options") {
        md.push_str(&format!("\n## Options considered\n\n{o}\n"));
    }
    md.push_str(&format!("\n## Consequences\n\n{}\n", opt("consequences").unwrap_or("(not given)")));
    std::fs::write(&file, md).map_err(|e| e.to_string())?;
    let mut touched = vec![file.clone()];
    if let Some(s) = a["supersedes"].as_u64()
        && let Some((_, _, _, old)) = existing.iter().find(|e| u64::from(e.0) == s)
        && let Ok(text) = std::fs::read_to_string(old)
    {
        let name = file.file_name().map_or_default(|f| f.to_string_lossy().into_owned());
        let marked = text.lines().map(|l| if l.starts_with("Status:") { format!("Status: superseded by [ADR {n:04}]({name})") } else { l.to_string() }).collect::<Vec<_>>().join("\n") + "\n";
        let _ = std::fs::write(old, marked);
        touched.push(old.clone());
    }
    tracing::info!(root = %root.display(), n, file = %file.display(), "ADR written");
    Ok((file, AdrCommit { touched, msg: format!("docs(adr): {n:04} {title}") }))
}


/// Whether the checkout is on `base` (no base set: yes), the only place an ADR is committed. An integrate that holds the checkout counts as
/// on it: the commit waits for its end ([`adr_decision`]). Runs git:
/// call it off the main thread, with `base` read beforehand.
pub fn adr_on_base(project: &Path, base: Option<&str>) -> bool {
    base.is_none_or(|b| super::hold::checked_out(project).is_some_and(|cur| cur == b))
}

/// What to do with an ADR commit request: wait while an integrate holds the checkout.
#[derive(Debug, PartialEq)]
pub enum AdrDecision {
    Defer,
    CommitNow,
}

pub fn adr_decision(integrating: Option<i64>) -> AdrDecision {
    if integrating.is_some() { AdrDecision::Defer } else { AdrDecision::CommitNow }
}

/// Commits, retrying once after a short wait when git reports a lock. Blocking.
pub fn commit_adr_retrying(project: &Path, c: &AdrCommit) -> Result<(), String> {
    match commit_adr(project, c) {
        Err(e) if super::worktree::should_retry(&e, 1, 2) => {
            tracing::warn!(error = %e, "ADR commit hit a lock; retrying once");
            std::thread::sleep(Duration::from_secs(2));
            commit_adr(project, c)
        }
        r => r,
    }
}


/// Commits just the ADR files: never someone else's work. Blocking (git may wait on gpg's
/// pinentry): call off the UI thread.
pub fn commit_adr(project: &Path, c: &AdrCommit) -> Result<(), String> {
    if super::hold::attached(project).is_none() {
        return Err("the checkout is on no branch (detached HEAD), so the commit would be in none".into());
    }
    let paths: Vec<String> = c.touched.iter().map(|p| p.display().to_string()).collect();
    let mut args = vec!["add", "--"];
    args.extend(paths.iter().map(String::as_str));
    git(project, &args)?;
    let mut a = vec!["commit", "-m", c.msg.as_str(), "--"];
    a.extend(paths.iter().map(String::as_str));
    git(project, &a).map(|_| ())
}

/// Today's UTC date as `YYYY-MM-DD`.
fn today() -> String {
    format_utc_date(jiff::Timestamp::now())
}

fn format_utc_date(at: jiff::Timestamp) -> String {
    at.strftime("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn adr_commit_defers_only_while_integrating() {
        assert_eq!(adr_decision(Some(3)), AdrDecision::Defer);
        assert_eq!(adr_decision(None), AdrDecision::CommitNow);
    }

    #[test]
    fn adrs_number_up_and_supersede_without_rewriting() {
        let d = moe_tmp::TempPath::new("moe-adr", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (a1, _) = write_adr(&d, 1, None, &json!({"title": "Store links in D1, not KV!", "decision": "Use D1."})).unwrap();
        assert!(a1.ends_with("docs/adr/0001-store-links-in-d1-not-kv.md"));
        let (a2, _) = write_adr(&d, 2, None, &json!({"title": "Move links to Postgres", "decision": "Use Postgres.", "supersedes": 1})).unwrap();
        assert!(a2.file_name().unwrap().to_string_lossy().starts_with("0002-"));
        let old = std::fs::read_to_string(&a1).unwrap();
        assert!(old.contains("Status: superseded by [ADR 0002]"), "{old}");
        assert!(old.contains("Use D1."), "the old decision stays as written");
        let list = list_adrs(&d);
        assert_eq!(list.iter().map(|a| a.0).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(list[1].2, "accepted");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn sh(dir: &Path, args: &[&str]) -> String {
        git(dir, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
    }

    /// A repository on `develop` with ADRs 0001..=0003 committed, and an identity for its commits.
    fn repo(tag: &str) -> moe_tmp::TempPath {
        let d = moe_tmp::TempPath::new(tag, "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("docs/adr")).unwrap();
        sh(&d, &["init", "-q", "-b", "develop"]);
        for (k, v) in [("user.name", "t"), ("user.email", "t@t"), ("commit.gpgsign", "false")] {
            sh(&d, &["config", k, v]);
        }
        for n in 1..=3 {
            std::fs::write(d.join(format!("docs/adr/{n:04}-old-{n}.md")), format!("# Old {n}\n\nStatus: accepted\n")).unwrap();
        }
        std::fs::write(d.join("a.txt"), "a").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "base"]);
        d
    }

    /// A branch off develop that adds ADR `n` and is left unmerged, as an open card's would be.
    fn open_card_with_adr(d: &Path, card: i64, n: u32) {
        let b = format!("moe/card-{card}");
        sh(d, &["checkout", "-q", "-b", &b]);
        std::fs::write(d.join(format!("docs/adr/{n:04}-proposed.md")), "# Proposed\n").unwrap();
        sh(d, &["add", "."]);
        sh(d, &["commit", "-qm", "proposed"]);
        sh(d, &["checkout", "-q", "develop"]);
    }

    #[test]
    fn the_next_number_skips_adrs_proposed_on_open_card_branches() {
        let d = repo("moe-adr-branches");
        open_card_with_adr(&d, 1, 4);
        open_card_with_adr(&d, 2, 5);
        assert_eq!(highest_adr_number(&d, Some("develop"), &[&d]), 5);
        let r = record_adr(&d, Some("develop"), &AdrCaller::Orchestrator, None, &json!({"title": "Next", "decision": "d"})).unwrap();
        assert_eq!(r.number, 6, "it jumps over 0004 and 0005");
        assert!(r.file.ends_with("docs/adr/0006-next.md"));
        let again = record_adr(&d, Some("develop"), &AdrCaller::Orchestrator, None, &json!({"title": "Other", "decision": "d"})).unwrap();
        assert_eq!(again.number, 7, "the number is reserved at once, before anything is committed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_merged_branch_and_the_reservations_count_too() {
        let d = repo("moe-adr-reserved");
        let key = super::super::project_key(&d);
        crate::store::with("t", |db| db.reserve_adr_number(&key, Some(9), "held", 3)).unwrap();
        let r = record_adr(&d, Some("develop"), &AdrCaller::Orchestrator, None, &json!({"title": "X", "decision": "d"})).unwrap();
        assert_eq!(r.number, 5, "0004 is reserved by another card");
        assert_eq!(reserved_adr_numbers(&d).iter().map(|r| r.0).collect::<Vec<_>>(), [4, 5]);
        assert!(release_adr_number(&d, 5));
        assert_eq!(reserved_adr_numbers(&d).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_worker_writes_in_its_worktree_not_in_the_base_checkout() {
        let d = repo("moe-adr-worker");
        let wt = moe_tmp::TempPath::new("moe-adr-worker-wt", "");
        let _ = std::fs::remove_dir_all(&wt);
        sh(&d, &["worktree", "add", "-q", "-b", "moe/card-7", &wt.display().to_string()]);
        let r = record_adr(&d, Some("develop"), &AdrCaller::Worker { worktree: wt.to_path_buf() }, Some(7), &json!({"title": "From worker", "decision": "d"})).unwrap();
        assert!(r.file.starts_with(&wt) && r.file.is_file(), "{:?}", r.file);
        assert!(r.commit.is_none(), "it goes with the card's branch, Moe does not commit it");
        assert!(std::fs::read_to_string(&r.file).unwrap().contains("Card: #7"));
        assert!(!d.join("docs/adr").join(r.file.file_name().unwrap()).exists(), "nothing loose in the base checkout");
        assert_eq!(sh(&d, &["status", "--porcelain"]), "");
        // the worker's own uncommitted ADR counts for its next one
        let next = record_adr(&d, Some("develop"), &AdrCaller::Worker { worktree: wt.to_path_buf() }, Some(7), &json!({"title": "Second", "decision": "d"})).unwrap();
        assert_eq!(next.number, r.number + 1);
        sh(&d, &["worktree", "remove", "--force", &wt.display().to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_orchestrator_gets_one_commit_on_base_and_a_dirty_checkout_is_refused() {
        let d = repo("moe-adr-orch");
        let before = sh(&d, &["rev-list", "--count", "HEAD"]);
        std::fs::write(d.join("a.txt"), "changed").unwrap();
        let spent = reserved_adr_numbers(&d).len();
        let e = record_adr(&d, Some("develop"), &AdrCaller::Orchestrator, None, &json!({"title": "Dirty", "decision": "d"})).unwrap_err();
        assert!(e.contains("uncommitted"), "{e}");
        assert_eq!(reserved_adr_numbers(&d).len(), spent, "a refusal spends no number");
        assert!(!d.join("docs/adr/0004-dirty.md").exists());
        sh(&d, &["checkout", "-q", "--", "a.txt"]);

        let r = record_adr(&d, Some("develop"), &AdrCaller::Orchestrator, Some(12), &json!({"title": "Clean call", "decision": "d"})).unwrap();
        commit_adr(&d, r.commit.as_ref().unwrap()).unwrap();
        assert_eq!(sh(&d, &["log", "-1", "--format=%s"]), "docs(adr): 0004 Clean call");
        assert_eq!(sh(&d, &["rev-list", "--count", "HEAD"]).parse::<u32>().unwrap(), before.parse::<u32>().unwrap() + 1);
        assert_eq!(sh(&d, &["status", "--porcelain"]), "");

        sh(&d, &["checkout", "-q", "-b", "elsewhere"]);
        let e = record_adr(&d, Some("develop"), &AdrCaller::Orchestrator, None, &json!({"title": "Off base", "decision": "d"})).unwrap_err();
        assert!(e.contains("not on the base branch"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn today_formats_iso_date() {
        assert_eq!(format_utc_date(jiff::Timestamp::UNIX_EPOCH), "1970-01-01");
        assert_eq!(format_utc_date(jiff::Timestamp::from_second(1_796_044_800).unwrap()), "2026-11-30");
    }
}
