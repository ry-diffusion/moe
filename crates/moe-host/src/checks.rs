//! GitHub reads for the watchers (cards #100, #571, ADR 0022 and 0070): one `gh pr view` per poll, parsed into a typed [`Snapshot`].
//! The decision of what a snapshot means lives in `watchers.rs`; nothing here writes to GitHub.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::watchers::{Checks, PrState, Snapshot, Target};

/// The wait between two polls of a healthy watcher.
pub const INTERVAL: Duration = Duration::from_secs(30);

/// Polls `target` with the `gh` found on PATH.
pub fn probe(target: &Target) -> Result<Snapshot, String> {
    let gh = moe_acp::which("gh").ok_or("gh is not installed; install and authenticate GitHub CLI")?;
    probe_with(&gh, target)
}

/// Polls `target` with an explicit `gh` program (tests pass a fake script).
pub fn probe_with(gh: &Path, target: &Target) -> Result<Snapshot, String> {
    let Target::GithubPr { repo, number } = target;
    let mut command = Command::new(gh);
    command
        .args(["pr", "view", &number.to_string(), "--repo", repo, "--json", "headRefOid,state,url,statusCheckRollup,reviews,comments"])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_PAGER", "cat");
    let (status, stdout, stderr) = crate::platform::run_in_process_group(command, "GitHub watcher", Duration::from_secs(20))?;
    if !status.success() {
        return Err(short(&stderr, 500));
    }
    let value = serde_json::from_str(&stdout).map_err(|e| format!("GitHub returned invalid JSON: {e}"))?;
    snapshot(&value)
}

pub fn short(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Parses `gh pr view --json ...` into a [`Snapshot`].
pub fn snapshot(pr: &Value) -> Result<Snapshot, String> {
    let head = pr["headRefOid"].as_str().filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("GitHub returned no valid head SHA")?;
    let state = match pr["state"].as_str().ok_or("GitHub returned no PR state")? {
        "OPEN" => PrState::Open,
        "CLOSED" => PrState::Closed,
        "MERGED" => PrState::Merged,
        other => return Err(format!("Unknown PR state: {other}")),
    };
    let url = pr["url"].as_str().unwrap_or_default().to_string();
    let reviews = format!("{}/{}", pr["reviews"].as_array().map_or(0, Vec::len), pr["comments"].as_array().map_or(0, Vec::len));
    let checks = if state == PrState::Open { checks_of(pr["statusCheckRollup"].as_array().ok_or("GitHub returned no check list")?)? } else { Checks::Pending };
    Ok(Snapshot { state, head: head.into(), url, checks, reviews })
}

fn checks_of(list: &[Value]) -> Result<Checks, String> {
    if list.is_empty() {
        return Ok(Checks::Pending);
    }
    let mut pending = false;
    let mut failed = vec![];
    for check in list {
        let conclusion = if check["status"].as_str() == Some("COMPLETED") {
            check["conclusion"].as_str().unwrap_or_default()
        } else if let Some(state) = check["state"].as_str() {
            state
        } else {
            pending = true;
            continue;
        };
        match conclusion {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => {}
            "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" | "STALE" => {
                let name = check["name"].as_str().or(check["context"].as_str()).unwrap_or("check");
                failed.push(format!("{:?}: {conclusion}", short(name, 160)));
            }
            "PENDING" | "EXPECTED" | "" => pending = true,
            other => return Err(format!("Unknown check conclusion: {other}")),
        }
    }
    if !failed.is_empty() {
        failed.truncate(16);
        return Ok(Checks::Failed(failed));
    }
    Ok(if pending { Checks::Pending } else { Checks::Passed(list.len()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pr(checks: Value) -> Value {
        json!({"state":"OPEN", "headRefOid":"1234567890123456789012345678901234567890", "url":"https://github.com/o/r/pull/1", "statusCheckRollup":checks, "reviews":[], "comments":[]})
    }

    #[test]
    fn waits_for_every_check_and_never_calls_an_empty_list_successful() {
        assert_eq!(snapshot(&pr(json!([]))).unwrap().checks, Checks::Pending);
        assert_eq!(snapshot(&pr(json!([{"status":"COMPLETED","conclusion":"SUCCESS"},{"status":"IN_PROGRESS"}]))).unwrap().checks, Checks::Pending);
        assert_eq!(snapshot(&pr(json!([{"status":"COMPLETED","conclusion":"SUCCESS"},{"state":"SUCCESS"}]))).unwrap().checks, Checks::Passed(2));
    }

    #[test]
    fn failures_count_even_while_other_checks_are_pending() {
        for conclusion in ["FAILURE", "CANCELLED", "ACTION_REQUIRED", "TIMED_OUT"] {
            let s = snapshot(&pr(json!([{"name":"Windows","status":"COMPLETED","conclusion":conclusion},{"status":"QUEUED"}]))).unwrap();
            let Checks::Failed(list) = s.checks else { panic!("failed expected") };
            assert!(list[0].contains(conclusion));
        }
        let mut closed = pr(json!([]));
        closed["state"] = json!("CLOSED");
        assert_eq!(snapshot(&closed).unwrap().state, PrState::Closed);
        assert!(snapshot(&json!({})).is_err());
    }

    #[test]
    fn reviews_and_comments_make_the_review_cursor() {
        let mut p = pr(json!([]));
        p["reviews"] = json!([{"id":"a"}]);
        p["comments"] = json!([{"id":"b"}, {"id":"c"}]);
        assert_eq!(snapshot(&p).unwrap().reviews, "1/2");
    }
}
