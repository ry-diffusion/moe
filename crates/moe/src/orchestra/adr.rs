use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::git;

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

/// Writes the next ADR (MADR layout); a superseded one is marked, never rewritten.
/// Returns its path and what `commit_adr` needs; writing files only, so it is quick.
pub(super) fn write_adr(project: &Path, a: &Value) -> Result<(PathBuf, AdrCommit), String> {
    let title = a["title"].as_str().filter(|t| !t.trim().is_empty()).ok_or("title is required")?.trim();
    let decision = a["decision"].as_str().ok_or("decision is required")?;
    let existing = list_adrs(project);
    let n = existing.last().map_or(1, |l| l.0 + 1);
    let dir = project.join("docs/adr");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{n:04}-{}.md", slug(title)));
    let opt = |k: &str| a[k].as_str().filter(|s| !s.trim().is_empty());
    let mut md = format!("# {title}\n\nStatus: {}\nDate: {}\n", opt("status").unwrap_or("accepted"), today());
    if let Some(s) = a["supersedes"].as_u64() {
        md.push_str(&format!("Supersedes: ADR {s:04}\n"));
    }
    if let Some(c) = a["card"].as_i64() {
        md.push_str(&format!("Card: #{c}\n"));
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
        let name = file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let marked = text.lines().map(|l| if l.starts_with("Status:") { format!("Status: superseded by [ADR {n:04}]({name})") } else { l.to_string() }).collect::<Vec<_>>().join("\n") + "\n";
        let _ = std::fs::write(old, marked);
        touched.push(old.clone());
    }
    tracing::info!(project = %project.display(), n, file = %file.display(), "ADR written");
    Ok((file, AdrCommit { touched, msg: format!("docs(adr): {n:04} {title}") }))
}

/// The files of a written ADR and the message of the commit that records them.
pub(crate) struct AdrCommit {
    touched: Vec<PathBuf>,
    msg: String,
}

/// Whether the checkout is on `base` (no base set: yes), the only place an ADR is committed. Runs git:
/// call it off the main thread, with `base` read beforehand.
pub(super) fn adr_on_base(project: &Path, base: Option<&str>) -> bool {
    base.is_none_or(|b| git(project, &["symbolic-ref", "--short", "HEAD"]).is_ok_and(|cur| cur == b))
}

/// What to do with an ADR commit request: wait while an integrate holds the checkout.
#[derive(Debug, PartialEq)]
pub(super) enum AdrDecision {
    Defer,
    CommitNow,
}

pub(super) fn adr_decision(integrating: Option<i64>) -> AdrDecision {
    if integrating.is_some() { AdrDecision::Defer } else { AdrDecision::CommitNow }
}

/// Commits, retrying once after a short wait when git reports a lock. Blocking.
pub(super) fn commit_adr_retrying(project: &Path, c: &AdrCommit) -> Result<(), String> {
    match commit_adr(project, c) {
        Err(e) if super::worktree::should_retry(&e, 1, 2) => {
            tracing::warn!(error = %e, "ADR commit hit a lock; retrying once");
            std::thread::sleep(Duration::from_secs(2));
            commit_adr(project, c)
        }
        r => r,
    }
}

/// Commits in the background (retrying once on a lock); a failure is a note on the card.
pub(crate) fn spawn_adr_commit(project: PathBuf, card: Option<i64>, commit: AdrCommit, cx: &mut gpui::Context<crate::app::Moe>) {
    cx.background_executor()
        .spawn(async move {
            if let Err(e) = commit_adr_retrying(&project, &commit) {
                tracing::warn!(error = %e, "ADR commit failed");
                if let Some(c) = card {
                    crate::store::with("adr note", |db| db.log(c, "note", &format!("ADR commit failed, commit it by hand: {e}")));
                }
            }
        })
        .detach();
}

/// Commits just the ADR files: never someone else's work. Blocking (git may wait on gpg's
/// pinentry): call off the UI thread.
pub(super) fn commit_adr(project: &Path, c: &AdrCommit) -> Result<(), String> {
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
        let (a1, _) = write_adr(&d, &json!({"title": "Store links in D1, not KV!", "decision": "Use D1."})).unwrap();
        assert!(a1.ends_with("docs/adr/0001-store-links-in-d1-not-kv.md"));
        let (a2, _) = write_adr(&d, &json!({"title": "Move links to Postgres", "decision": "Use Postgres.", "supersedes": 1})).unwrap();
        assert!(a2.file_name().unwrap().to_string_lossy().starts_with("0002-"));
        let old = std::fs::read_to_string(&a1).unwrap();
        assert!(old.contains("Status: superseded by [ADR 0002]"), "{old}");
        assert!(old.contains("Use D1."), "the old decision stays as written");
        let list = list_adrs(&d);
        assert_eq!(list.iter().map(|a| a.0).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(list[1].2, "accepted");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn today_formats_iso_date() {
        assert_eq!(format_utc_date(jiff::Timestamp::UNIX_EPOCH), "1970-01-01");
        assert_eq!(format_utc_date(jiff::Timestamp::from_second(1_796_044_800).unwrap()), "2026-11-30");
    }
}
