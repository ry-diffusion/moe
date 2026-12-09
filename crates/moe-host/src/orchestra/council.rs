//! FSD council (ADR 0029, card #152): with FSD on for a project, open questions go to three
//! members of mixed agents/models instead of waiting for the user. The pure parts (guardrails,
//! prompts, tally, budget) are in moe-core; here: the model calls, the budget, the triggers
//! and what a decision does. Any failure leaves the question with the user, as before.
//!
//! Sources: a worker's or Moe's question that sent a card to `needs_you`, the consequences gate,
//! and a worker's tool-permission prompt. A council never answers an `AskUserQuestion` form.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use moe_core::council::{self as cn, Answer, Engine, Framing, Member, Opt, Question};
use moe_db::Card;

use crate::store;
use super::{autopilot_enabled, project_key, short};

/// Event timestamp (ms) of a reply sent from a task.
pub fn ts() -> u64 {
    u64::try_from(moe_db::now()).unwrap_or(0) * 1000
}

pub const PERMISSION_QUESTION: &str = "The worker asks to run the tool ";
pub const TIMEOUT: Duration = Duration::from_secs(150);
/// One council: a framing call and two rounds of three members.
pub const CALLS: i64 = 7;
/// What one call is assumed to cost when budgeting, before the real size is known.
pub const CALL_ESTIMATE: i64 = 3_000;
/// A card that already had this many live council decisions waits for the user.
pub const MAX_PER_CARD: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// A free-text question for the card's worker.
    Escalation,
    /// The consequences gate: start the card anyway?
    Gate,
    /// A worker's tool-permission prompt.
    Permission { sid: u64, idx: usize },
}

/// Council decisions of a card that the user has not overturned.
pub fn live_count(decisions: &[moe_db::CouncilDecision], card: i64) -> usize {
    decisions.iter().filter(|d| d.card_id == card && !d.overturned).count()
}

// ---- settings ----------------------------------------------------------------------------

/// FSD is off by default and needs Autopilot.
pub fn fsd_enabled(project: &Path, has_orchestrator: bool) -> bool {
    store::setting(&format!("fsd:{}", project_key(project))).as_deref() == Some("1") && autopilot_enabled(project, has_orchestrator)
}

pub fn set_fsd(project: &Path, on: bool) {
    tracing::info!(project = %project.display(), on, "fsd toggled");
    store::set_setting("fsd", &format!("fsd:{}", project_key(project)), if on { "1" } else { "0" });
}


pub fn budget(project: &Path) -> i64 {
    store::setting(&format!("fsd_budget:{}", project_key(project))).and_then(|v| v.parse().ok()).unwrap_or(cn::DEFAULT_BUDGET)
}

pub fn spent_key(project: &Path) -> String {
    format!("fsd_spent:{}:{}", project_key(project), moe_db::now() / 86_400)
}

pub fn spent_today(project: &Path) -> i64 {
    store::setting(&spent_key(project)).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn add_spent(project: &Path, tokens: i64) {
    // One SQL UPDATE: councils finishing in parallel must not overwrite each other's total.
    store::add_to_setting("fsd spent", &spent_key(project), tokens);
}

// ---- the model calls ---------------------------------------------------------------------

/// Unique per call: concurrent councils (and members of one) must never read or delete each other's answer.
pub fn output_path(role: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!("moe-council-{}-{}-{}.txt", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed), role))
}

/// Whether one more council fits today's budget, counting the ones still running (their spend is written only when they finish).
pub fn council_fits(spent: i64, inflight: usize, budget: i64) -> bool {
    let one = CALLS * CALL_ESTIMATE;
    cn::within_budget(spent + inflight as i64 * one, budget, one)
}

pub fn run_member(m: &Member, prompt: &str) -> Result<String, String> {
    match m.engine {
        Engine::Claude => super::consequences::run_claude(&m.model, prompt, TIMEOUT),
        Engine::Codex => {
            let bin = moe_acp::which("codex").ok_or("the codex CLI was not found")?;
            let out = output_path(m.role);
            let mut command = Command::new(bin);
            // The user's config may say xhigh (minutes per answer) and a notify hook that opens other apps.
            command.args(["exec", "--skip-git-repo-check", "--ephemeral", "-s", "read-only", "-c", "model_reasoning_effort=\"low\"", "-c", "notify=[]", "-C"]).arg(std::env::temp_dir()).arg("-o").arg(&out).arg("-").current_dir(std::env::temp_dir());
            // The user's MCP servers and hooks start before codex answers; spawned by Moe, some never come up (150 s timeouts).
            match CODEX_HOME.get_or_init(council_codex_home) {
                Ok(home) => {
                    command.env("CODEX_HOME", home);
                }
                Err(e) => tracing::warn!(error = %e, "council: no isolated codex home; using the user's"),
            }
            if !m.model.is_empty() {
                command.args(["-m", &m.model]);
            }
            let (status, stdout, stderr) = crate::platform::run_in_process_group_with_input(command, "codex", TIMEOUT, Some(prompt.to_owned()))?;
            let text = std::fs::read_to_string(&out);
            let _ = std::fs::remove_file(&out);
            if status.success() { text.map_err(|e| e.to_string()) } else { Err(failure_reason(&status.to_string(), &stdout, &stderr)) }
        }
    }
}

/// Why a CLI member failed, in one line: the exit status and the last meaningful lines of its output.
/// The head of codex's output is its banner and the echoed prompt, which say nothing about the cause.
pub fn failure_reason(status: &str, stdout: &str, stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().chain(stdout.lines()).map(str::trim).filter(|l| !l.is_empty()).collect();
    let is_error = |l: &&str| {
        let l = l.to_ascii_lowercase();
        l.starts_with("error") || l.starts_with("fatal") || l.starts_with("warning: ") || l.contains("rate limit") || l.contains("unauthorized") || l.contains("timed out")
    };
    let mut picked: Vec<&str> = lines.iter().rev().copied().filter(is_error).take(2).collect();
    picked.reverse();
    if picked.is_empty() {
        // No error line: the tail, unless it is still the echoed prompt (a "user" marker with nothing after it) or banner.
        let after_prompt = lines.iter().rposition(|l| *l == "user").map_or(&lines[..], |_| &lines[..0]);
        let banner = |l: &&str| l.starts_with("OpenAI Codex") || l.starts_with("-----") || l.split_once(": ").is_some_and(|(k, _)| matches!(k, "workdir" | "model" | "provider" | "approval" | "sandbox" | "reasoning effort" | "reasoning summaries" | "session id"));
        picked = after_prompt.iter().rev().copied().filter(|l| !banner(l)).take(3).collect();
        picked.reverse();
    }
    let detail = short(&picked.join(" | "), 300);
    if detail.is_empty() { status.to_owned() } else { format!("{status}: {detail}") }
}

/// Built once per launch: parallel members would otherwise rewrite the same config.toml at once.
pub static CODEX_HOME: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();

/// A `CODEX_HOME` for council members: the user's login and model choice, none of their MCP servers, hooks or notify.
pub fn council_codex_home() -> Result<PathBuf, String> {
    let user = std::env::var_os("CODEX_HOME").map_or_else(|| moe_acp::home_dir().join(".codex"), PathBuf::from);
    let home = crate::settings::data_dir().join("codex-council");
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let auth = home.join("auth.json");
    if std::fs::symlink_metadata(&auth).is_err() {
        link(&user.join("auth.json"), &auth)?;
    }
    let config = std::fs::read_to_string(user.join("config.toml")).unwrap_or_default();
    std::fs::write(home.join("config.toml"), model_config(&config)).map_err(|e| e.to_string())?;
    Ok(home)
}

#[cfg(unix)]
pub fn link(from: &Path, to: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(from, to).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
pub fn link(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to).map(drop).map_err(|e| e.to_string())
}

/// Only the keys that pick the model and how to reach it, from the user's codex config.
pub fn model_config(user: &str) -> String {
    let Ok(toml::Value::Table(t)) = user.parse::<toml::Value>() else { return String::new() };
    let kept: toml::map::Map<String, toml::Value> = t.into_iter().filter(|(k, _)| matches!(k.as_str(), "model" | "model_provider" | "model_providers" | "service_tier")).collect();
    toml::to_string(&kept).unwrap_or_default()
}

/// The result of a council: what was asked, who voted, what won.
pub struct Outcome {
    pub framing: Framing,
    pub votes: Vec<(String, Answer)>,
    pub verdict: cn::Verdict,
    pub tokens: i64,
}

/// One round: every member answers in parallel; a member that fails or answers badly is out.
pub fn round(roster: &[Member], q: &Question, f: &Framing, previous: &[(String, Answer)], tokens: &mut i64) -> Vec<(String, Answer)> {
    let results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = roster
            .iter()
            .map(|m| {
                let others: Vec<_> = previous.iter().filter(|(r, _)| r != m.role).cloned().collect();
                let prompt = cn::member_prompt(m.role, q, f, &others);
                s.spawn(move || {
                    let r = run_member(m, &prompt);
                    (m.role, cn::tokens(&prompt, r.as_deref().unwrap_or_default()), r.and_then(|t| cn::parse_answer(&t, f).ok_or_else(|| format!("not an answer: {}", short(&t, 160)))))
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut votes = vec![];
    for (role, used, r) in results {
        *tokens += used;
        match r {
            Ok(a) => votes.push((role.to_owned(), a)),
            Err(e) => tracing::warn!(role, error = %e, "council: member out"),
        }
    }
    votes
}

/// Who sits on this project's council: the default roster with the picks from the board (`council_<role>_agent` / `_model`).
pub fn council_roster(project: &Path) -> Vec<Member> {
    cn::roster_with(moe_acp::which("claude").is_some(), moe_acp::which("codex").is_some(), |role| {
        let engine = match super::project_pick(project, &format!("council_{role}_agent"))?.as_str() {
            "claude" => Engine::Claude,
            "codex" => Engine::Codex,
            _ => return None,
        };
        Some((engine, super::project_pick(project, &format!("council_{role}_model")).unwrap_or_default()))
    })
}

pub fn deliberate(roster: &[Member], q: &Question, preset: Option<Framing>) -> Result<Outcome, String> {
    let Some(first) = roster.first() else { return Err("no agent CLI (claude or codex) was found".into()) };
    let mut tokens = 0;
    let framing = if let Some(f) = preset {
        f
    } else {
        let prompt = cn::framing_prompt(q);
        let text = run_member(first, &prompt)?;
        tokens += cn::tokens(&prompt, &text);
        cn::parse_framing(&text).ok_or_else(|| format!("could not frame the question: {}", short(&text, 160)))?
    };
    if framing.guarded {
        return Err("an option is irreversible or outward-facing: the user decides".into());
    }
    let first_round = round(roster, q, &framing, &[], &mut tokens);
    // Only members that answered get a rebuttal round: one that timed out would just time out again.
    let answered: Vec<Member> = roster.iter().filter(|m| first_round.iter().any(|(r, _)| r == m.role)).cloned().collect();
    let votes = if first_round.len() < 2 { first_round } else { round(&answered, q, &framing, &first_round, &mut tokens) };
    // A member that fell out in the rebuttal round keeps its first answer.
    let votes: Vec<_> = roster.iter().filter_map(|m| votes.iter().find(|(r, _)| r == m.role).cloned()).collect();
    let verdict = cn::tally(&votes, &framing).ok_or("fewer than two members answered")?;
    Ok(Outcome { framing, votes, verdict, tokens })
}

pub fn preset(subject: &Subject) -> Option<Framing> {
    let opts = |no: &str, yes: &str| Framing { options: vec![Opt { letter: 'A', text: no.into(), conservative: true }, Opt { letter: 'B', text: yes.into(), conservative: false }], guarded: false };
    match subject {
        Subject::Escalation => None,
        Subject::Gate => Some(opts("Do not start the card; keep it waiting for the user", "Start the card, applying the listed mitigations")),
        Subject::Permission { .. } => Some(opts("Reject this tool call", "Allow this tool call once")),
    }
}

// ---- triggers and effects ----------------------------------------------------------------

pub struct Job {
    pub subject: Subject,
    pub project: PathBuf,
    pub card: Option<Card>,
    pub question: String,
    pub adrs: Vec<String>,
}

/// Who moved the card on: the latest move or lease event in its log (text only, newest last).
pub fn moved_by<'a>(events: impl DoubleEndedIterator<Item = (&'a str, &'a str)>) -> String {
    events.rev().find(|(k, _)| matches!(*k, "move" | "lease")).map_or_else(|| "unknown".into(), |(_, t)| short(t, 160))
}

/// A council outcome is valid only for the state it saw (#277's idea): it may act on a card only
/// while the card is still where the council started (waiting for the user) and nobody took the
/// lease since (a new lease bumps the epoch). `None` for the lane means the card is gone.
pub fn outcome_applies(lane_start: &str, lane_now: Option<&str>, epoch_start: i64, epoch_now: i64) -> bool {
    lane_now == Some("needs_you") && lane_now == Some(lane_start) && epoch_start == epoch_now
}


