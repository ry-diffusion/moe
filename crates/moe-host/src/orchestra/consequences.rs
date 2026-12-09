//! Consequences reports (ADR 0030, card #153). The pure parts (prompt, parser, badge, gate) are
//! in moe-core; here: the model call, the cache, the triggers and the gate in front of workers.
//!
//! The model call is a one-shot `claude -p --model haiku` child process on a background thread
//! (no session, no tools, no MCP): it needs no window, no transcript and cannot touch the UI
//! thread. A failed report leaves a gated card waiting for analysis.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use moe_core::consequences::{self as cq, Report};
use moe_db::Card;

use crate::store;
use super::{base_branch, git, list_adrs, short};
pub use crate::orchestra::state::{Consequences, DiffRevision};

pub const MODEL: &str = "haiku";
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// At most this many model calls at once; the rest wait for the next board change.
pub const MAX_INFLIGHT: usize = 2;
pub const DIFF_CHARS: usize = 30_000;

// ---- the setting -------------------------------------------------------------------------

/// The gate is on by default.
pub fn gate_enabled() -> bool {
    store::setting("consequences_gate").as_deref() != Some("0")
}

pub fn set_gate_enabled(on: bool) {
    tracing::info!(on, "consequences gate toggled");
    store::set_setting("consequences gate", "consequences_gate", if on { "1" } else { "0" });
}

// ---- cache -------------------------------------------------------------------------------

pub fn load(card: i64, kind: &str) -> Option<(String, Report)> {
    let (rev, json) = store::read("consequences", |db| db.consequences(card, kind)).flatten()?;
    Some((rev, serde_json::from_str(&json).ok()?))
}

/// The stored report revisions of a set of cards, read once per pass: `(card, kind) -> rev`.
/// Steps that only compare a revision (is there a report for this text?) use it instead of one
/// DB read per card; a decision that writes re-reads the DB (a stale entry only decides what to try).
#[derive(Default, Clone, Debug)]
pub struct Revs(HashMap<(i64, String), String>);

impl From<HashMap<(i64, String), String>> for Revs {
    fn from(m: HashMap<(i64, String), String>) -> Self {
        Self(m)
    }
}

impl Revs {
    pub fn get(&self, card: i64, kind: &str) -> Option<&str> {
        self.0.get(&(card, kind.to_owned())).map(String::as_str)
    }
}

/// The revisions of the cards the board change and the Autopilot tick look at (inbox and ready).
pub fn load_revs(db: &moe_db::Db, cards: &[Card]) -> moe_db::Result<Revs> {
    let ids: Vec<i64> = cards.iter().filter(|c| matches!(c.lane.as_str(), "inbox" | "ready")).map(|c| c.id).collect();
    Ok(Revs(db.consequence_revs(&ids)?))
}

/// Cache key, gate and ack of a spec report: the card's text only. Context (base, branches, ADRs)
/// feeds the prompt but not the key, or any unrelated commit would invalidate every report and ack.
pub fn spec_key(c: &Card) -> String {
    cq::spec_rev(&c.title, &c.spec)
}

pub fn ack_mark(c: &Card) -> String {
    format!("consequences acknowledged {}", spec_key(c))
}

/// Whether the user's go-ahead for this card's spec is already on its log.
pub fn ack_stored(c: &Card) -> bool {
    let mark = ack_mark(c);
    store::read("events", |db| db.events(c.id)).unwrap_or_default().iter().any(|e| e.kind == "decision" && e.text == mark)
}

/// Writes the go-ahead when the report gates the card and it is not there yet. The one writer: `spawn_worker`
/// with `acknowledged` and the `AcknowledgeConsequences` command both come here. True when it wrote.
pub fn record_ack(c: &Card, report: &Report, stored: bool) -> bool {
    if stored || !(report.irreversible || report.max_axis() >= cq::GATE_AT) {
        return false;
    }
    crate::store::log_card("ack", c.id, "decision", &ack_mark(c));
    true
}

/// `AcknowledgeConsequences`: the user says go ahead without spawning anything; a later `spawn_worker` finds the mark.
pub fn acknowledge_consequences(c: &Card) -> Result<String, String> {
    let Some(report) = spec_report(c) else {
        return Err(format!("card #{} has no consequences report yet; Moe is computing it. Try again then.", c.id));
    };
    let wrote = record_ack(c, &report, ack_stored(c));
    Ok(if wrote { format!("consequences acknowledged on card #{}", c.id) } else { format!("card #{} needs no acknowledgement (none pending)", c.id) })
}

pub fn spec_report(c: &Card) -> Option<Report> {
    load(c.id, "spec").filter(|(rev, _)| *rev == spec_key(c)).map(|(_, r)| r)
}

/// Work never waits forever on a report: with the gate off, no claude CLI, or a failed analysis it proceeds.
pub fn proceeds_unreported(gate_on: bool, cli: bool, failed: bool) -> bool {
    !gate_on || !cli || failed
}

pub trait ConsequencesExt {
    fn unavailable(&self, id: i64, rev: &str) -> bool;
    fn pending(&self, c: &Card, revs: &Revs) -> bool;
}

impl ConsequencesExt for Consequences {
    fn unavailable(&self, id: i64, rev: &str) -> bool {
        proceeds_unreported(gate_enabled(), moe_acp::which("claude").is_some(), self.failed.contains(&(id, rev.to_owned())))
    }

    /// A gated spawn waits only while a report can still arrive.
    fn pending(&self, c: &Card, revs: &Revs) -> bool {
        revs.get(c.id, "spec") != Some(spec_key(c).as_str()) && !self.unavailable(c.id, &spec_key(c))
    }
}

/// Mitigations of the spec report the card started under; the reviewer's checklist (empty without a report).
pub fn spec_mitigations(c: &Card) -> Vec<String> {
    spec_report(c).map_or_default(|r| r.mitigations)
}

pub fn diff_report(c: &Card) -> Option<Report> {
    load(c.id, "diff").map(|(_, r)| r)
}

/// What the board and the orchestrator see: the pre-integrate report once the card has a branch
/// to look at, else the one for the current spec.
pub fn shown_report(c: &Card) -> Option<(&'static str, Report)> {
    if matches!(c.lane.as_str(), "validating" | "ready" | "done")
        && let Some(r) = diff_report(c)
    {
        return Some(("diff", r));
    }
    spec_report(c).map(|r| ("spec", r))
}

pub fn report_json(c: &Card) -> Option<serde_json::Value> {
    let (stage, r) = shown_report(c)?;
    Some(serde_json::json!({"stage": stage, "badge": r.badge().code(), "max_axis": r.max_axis(), "irreversible": r.irreversible,
        "friction": cq::AXES.iter().zip(&r.axes).map(|(n, a)| (n.to_string(), serde_json::json!({"score": a.score, "reason": a.reason}))).collect::<serde_json::Map<_, _>>(),
        "affected": r.affected.iter().map(|a| serde_json::json!({"who": a.who, "how": a.how})).collect::<Vec<_>>(), "mitigations": r.mitigations}))
}

// ---- the model call ----------------------------------------------------------------------

pub fn run_model(prompt: &str) -> Result<String, String> {
    run_claude(MODEL, prompt, TIMEOUT)
}

/// A one-shot, tool-less `claude -p` call (also the FSD council's members, #152).
pub fn run_claude(model: &str, prompt: &str, timeout: Duration) -> Result<String, String> {
    let bin = moe_acp::which("claude").ok_or("the claude CLI was not found")?;
    let mut command = Command::new(bin);
    command
        .args(["-p", "--model", model, "--effort", "low", "--output-format", "text", "--no-session-persistence", "--tools", "", "--strict-mcp-config", "--disable-slash-commands"])
        .current_dir(std::env::temp_dir());
    let (status, stdout, stderr) = crate::platform::run_in_process_group_with_input(command, "claude", timeout, Some(prompt.to_owned()))?;
    if status.success() {
        Ok(stdout)
    } else {
        Err(super::council::failure_reason(&status.to_string(), &stdout, &stderr))
    }
}

// ---- computing ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct ReportContext {
    pub base: Option<String>,
    pub adrs: Vec<String>,
    pub work: Vec<OtherWork>,
}

#[derive(Clone)]
pub struct OtherWork {
    pub id: i64,
    pub description: String,
    pub head: Option<String>,
}

impl ReportContext {
    pub fn capture(project: &Path, cards: &[Card]) -> Self {
        let refs = git(project, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads"]).unwrap_or_default();
        let refs: HashMap<_, _> = refs.lines().filter_map(|line| line.strip_prefix("refs/heads/")?.split_once(' ')).collect();
        let base = base_branch(project).and_then(|branch| refs.get(branch.as_str()).map(ToString::to_string));
        let adrs: Vec<_> = list_adrs(project).into_iter().filter_map(|(n, title, status, path)| {
            let text = std::fs::read_to_string(path).ok()?;
            let decision = text.split_once("\n## Decision").map_or("", |(_, rest)| rest.split("\n## ").next().unwrap_or_default().trim());
            Some(format!("ADR {n:04} {title} ({status})\n{}", short(decision, 700)))
        }).collect();
        let mut work: Vec<_> = cards.iter()
            .filter(|c| matches!(c.lane.as_str(), "building" | "validating" | "needs_you" | "ready"))
            .map(|c| {
                let branch = c.branch.as_deref().unwrap_or("no branch");
                let head = refs.get(branch).map(ToString::to_string);
                OtherWork { id: c.id, description: format!("#{} {} ({}, {branch})", c.id, c.title, c.lane), head }
            })
            .collect();
        work.sort_unstable_by_key(|c| c.id);
        Self { base, adrs, work }
    }
}

/// The revision to integrate: one with its report, or (gate off, no claude CLI, failed analysis) the bare head.
/// Reads the revision the background check resolved: no git on the calling (main) thread. A missing
/// entry means "not ready yet".
pub fn ready_diff_revision(card: &Card, state: &Consequences) -> Option<DiffRevision> {
    let rev = state.resolved.get(&card.id)?;
    let reported = load(card.id, "diff").is_some_and(|(key, _)| key == rev.key());
    diff_revision_if(card, state, rev, reported)
}

/// `ready_diff_revision` over preloaded revisions: only for deciding what to try; integrate re-checks.
pub fn ready_diff_revision_in(card: &Card, state: &Consequences, revs: &Revs) -> Option<DiffRevision> {
    let rev = state.resolved.get(&card.id)?;
    let reported = revs.get(card.id, "diff") == Some(rev.key().as_str());
    diff_revision_if(card, state, rev, reported)
}

pub fn diff_revision_if(card: &Card, state: &Consequences, rev: &DiffRevision, reported: bool) -> Option<DiffRevision> {
    (reported || state.unavailable(card.id, &rev.key())).then(|| rev.clone())
}

pub struct Job {
    pub kind: &'static str,
    pub project: PathBuf,
    pub card: Card,
    pub context: ReportContext,
    pub diff: Option<DiffRevision>,
    pub rev: String,
}

/// Files a card branch touches against the base (few, for the overlap check).
pub fn touched(project: &Path, base: Option<&str>, branch: &str) -> Vec<String> {
    let Some(base) = base else { return vec![] };
    let Some(files) = git(project, &["diff", "--name-only", &format!("{base}...{branch}")]).ok() else { return vec![] };
    let all: Vec<String> = files.lines().map(String::from).collect();
    let mut shown: Vec<String> = all.iter().take(40).cloned().collect();
    if all.len() > shown.len() {
        shown.push(format!("… {} more", all.len() - shown.len()));
    }
    shown
}

/// What an empty or non-empty `base...head` means for the pre-integrate report.
#[derive(Debug, PartialEq, Eq)]
pub enum DiffOutcome {
    Report,
    /// The branch is already in the base (integrated meanwhile): nothing to assess, and not a failure.
    AlreadyMerged,
    Empty,
}

pub fn diff_outcome(diff_empty: bool, head_in_base: bool) -> DiffOutcome {
    match (diff_empty, head_in_base) {
        (false, _) => DiffOutcome::Report,
        (true, true) => DiffOutcome::AlreadyMerged,
        (true, false) => DiffOutcome::Empty,
    }
}

/// A card being integrated right now is assessed already: its base moves with the merge, so a new
/// diff report would see an empty diff (#237).
pub fn skip_diff_report(card: i64, integrating: Option<i64>) -> bool {
    integrating == Some(card)
}

/// Check out no files while analyzing: the diff and overlap inputs use captured commit IDs.
pub fn compute(j: &Job) -> Result<Computed, String> {
    let mut input = cq::Input { title: j.card.title.clone(), spec: short(&j.card.spec, 4000), ..Default::default() };
    input.adrs.clone_from(&j.context.adrs);
    input.board = j.context.work.iter().filter(|c| c.id != j.card.id).map(|c| {
        let files = c.head.as_deref().map_or_default(|head| touched(&j.project, j.context.base.as_deref(), head));
        if files.is_empty() { c.description.clone() } else { format!("{} touches {}", c.description, files.join(", ")) }
    }).collect();
    if let Some(rev) = &j.diff {
        let dir = j.card.worktree.as_deref().map_or_else(|| j.project.clone(), PathBuf::from);
        let range = format!("{}...{}", rev.base, rev.head);
        let diff = git(&dir, &["diff", &range])?;
        let contained = git(&j.project, &["merge-base", "--is-ancestor", &rev.head, &rev.base]).is_ok();
        match diff_outcome(diff.is_empty(), contained) {
            DiffOutcome::Report => {}
            DiffOutcome::AlreadyMerged => {
                tracing::info!(card = j.card.id, "consequences: branch already contained in the base; no diff report needed");
                return Ok(Computed::AlreadyMerged);
            }
            DiffOutcome::Empty => return Err("empty diff".into()),
        }
        let files: Vec<(String, u64, u64)> = git(&dir, &["diff", "--numstat", &range])
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut p = l.splitn(3, '\t');
                let (add, del, path) = (p.next()?, p.next()?, p.next()?);
                Some((path.to_string(), add.parse().unwrap_or(0), del.parse().unwrap_or(0)))
            })
            .collect();
        input.blast = Some(moe_core::blast_radius::analyze_blast_radius(&dir, &files, &diff).audit_prompt());
        input.diff = Some(short(&diff, DIFF_CHARS));
    }
    let prompt = cq::build_prompt(&input);
    let r = run_model(&prompt).and_then(|t| {
        if let Some(rep) = cq::parse(&t) {
            Ok(rep)
        } else {
            tracing::warn!(card = j.card.id, missing = ?cq::missing_key_in(&t), "consequences: reply rejected, retrying once");
            tracing::debug!(card = j.card.id, reply = %t, "consequences: rejected reply");
            // Exactly one extra call: same prompt (same schema) plus a note about the rejection.
            let retry = format!("{prompt}\n\nYour previous reply was rejected. Answer with ONE JSON object containing all keys: affected, friction (breaking, ux, coordination, review, rollback, each with score and reason), mitigations, irreversible.");
            run_model(&retry).and_then(|t2| {
                cq::parse(&t2).ok_or_else(|| {
                    tracing::warn!(card = j.card.id, missing = ?cq::missing_key_in(&t2), "consequences: retry rejected too");
                    tracing::debug!(card = j.card.id, reply = %t2, "consequences: rejected retry reply");
                    format!("not a consequences report: {}", short(&t2, 200))
                })
            })
        }
    });
    r.and_then(|rep| {
        let json = serde_json::to_string(&rep).map_err(|e| e.to_string())?;
        store::with("consequences", |db| db.set_consequences(j.card.id, j.kind, &j.rev, &json)).ok_or("could not store the report")?;
        if j.kind == "diff" && rep.badge() == cq::Badge::High {
            crate::store::log_card("consequences note", j.card.id, "note", &format!("Consequences before integrate: {}", rep.summary()));
        }
        Ok(Computed::Stored)
    })
}

/// The pure "needs work?" decision: a report is computed only when none is cached for this
/// revision, none failed for it and none is running. Nothing here touches git or fs.
pub fn needs_work(cached_rev: Option<&str>, rev: &str, failed: bool, running: bool) -> bool {
    cached_rev != Some(rev) && !failed && !running
}

/// A model call takes a slot only once it is known to be needed, so cards whose report is cached
/// never starve the ones that need one.
pub fn slot_free(computing: usize) -> bool {
    computing < MAX_INFLIGHT
}

/// Ready cards are rechecked against git at most this often on board changes (their head can move
/// without a card change); moving to ready and a user retry always check.
pub const RECHECK: Duration = Duration::from_secs(60);

/// Whether a card's check should start now: not already checking or computing, and for diff checks
/// not checked too recently (unless forced).
pub fn should_check(busy: bool, since_last_check: Option<Duration>, force: bool) -> bool {
    !busy && (force || since_last_check.is_none_or(|d| d >= RECHECK))
}

/// What the cheap background check found.
pub enum Check {
    /// Nothing to do (no branch, cached, failed before): no board change follows.
    Skip,
    /// Gate off or no claude CLI: the card proceeds unreported.
    Unavailable { kind: &'static str },
    /// A report is needed; it still has to get a slot.
    Compute { kind: &'static str, diff: Option<DiffRevision>, rev: String },
}

/// What the model call produced; applied on the main thread with `this.update`.
pub struct Outcome {
    pub kind: &'static str,
    pub rev: String,
    pub result: Result<Computed, String>,
}

/// Off the main thread: resolve the diff revision and re-check the cache. No slot is held.
pub fn check_request(card: &Card, want_diff: bool, failed: &HashSet<String>, retry: bool) -> (Check, Option<DiffRevision>) {
    let project = PathBuf::from(&card.project);
    let (kind, diff) = if want_diff {
        let Some(diff) = card.branch.as_deref().and_then(|branch| DiffRevision::resolve(&project, branch)) else { return (Check::Skip, None) };
        ("diff", Some(diff))
    } else {
        ("spec", None)
    };
    let rev = diff.as_ref().map_or_else(|| spec_key(card), DiffRevision::key);
    let cached = load(card.id, kind).map(|(r, _)| r);
    if !needs_work(cached.as_deref(), &rev, !retry && failed.contains(&rev), false) {
        return (Check::Skip, diff);
    }
    if !gate_enabled() || moe_acp::which("claude").is_none() {
        return (Check::Unavailable { kind }, diff);
    }
    (Check::Compute { kind, diff: diff.clone(), rev }, diff)
}

/// Off the main thread, holding a slot: capture the context and call the model.
pub fn run_compute(card: Card, kind: &'static str, diff: Option<DiffRevision>, rev: String) -> Outcome {
    let project = PathBuf::from(&card.project);
    let context = ReportContext::capture(&project, &super::board_cards(&project));
    tracing::info!(card = card.id, kind, "consequences: computing");
    let job = Job { kind, project, card, context, diff, rev: rev.clone() };
    Outcome { kind, rev, result: compute(&job) }
}

/// How a finished job ended: a report was cached, or the branch was already in the base (nothing cached).
#[derive(Debug, PartialEq, Eq)]
pub enum Computed {
    Stored,
    AlreadyMerged,
}

/// Whether the revision is marked settled so board changes stop respawning its job. Only the
/// already-merged case does so silently (no notice); a failure is marked too, with its notice.
pub fn settles_revision(r: &Result<Computed, String>) -> bool {
    matches!(r, Ok(Computed::AlreadyMerged) | Err(_))
}


