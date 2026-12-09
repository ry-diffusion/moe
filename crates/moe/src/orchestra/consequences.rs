//! Consequences reports (ADR 0030, card #153). The pure parts (prompt, parser, badge, gate) are
//! in moe-core; here: the model call, the cache, the triggers and the gate in front of workers.
//!
//! The model call is a one-shot `claude -p --model haiku` child process on a background thread
//! (no session, no tools, no MCP): it needs no window, no transcript and cannot touch the UI
//! thread. A failed report leaves a gated card waiting for analysis.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use gpui::Context;
use moe_core::consequences::{self as cq, Gate, Report};
use moe_db::Card;

use crate::app::Moe;
use crate::store;
use super::{base_branch, git, list_adrs, short};

const MODEL: &str = "haiku";
const TIMEOUT: Duration = Duration::from_secs(120);
/// At most this many model calls at once; the rest wait for the next board change.
const MAX_INFLIGHT: usize = 2;
const DIFF_CHARS: usize = 30_000;

#[derive(Default)]
pub struct Consequences {
    /// Model calls running (they hold a slot).
    inflight: HashSet<(i64, &'static str)>,
    /// The diff revision each ready card's last background check resolved (none until a check ran).
    /// Integrate re-verifies base and head, so an older entry is safe: it is rejected as stale.
    resolved: HashMap<i64, DiffRevision>,
    /// Cheap background checks running (no slot).
    checking: HashSet<(i64, &'static str)>,
    /// When each card's check last ran, to throttle git rechecks of ready cards.
    checked: HashMap<(i64, &'static str), Instant>,
    /// Revisions whose model call failed: held until a user retry or app restart.
    failed: HashSet<(i64, String)>,
    /// Cards already announced to the orchestrator as proceeding without a report.
    told: HashSet<(i64, &'static str)>,
    /// Cards whose report is expanded on the board.
    pub open: HashSet<i64>,
}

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

fn load(card: i64, kind: &str) -> Option<(String, Report)> {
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
fn spec_key(c: &Card) -> String {
    cq::spec_rev(&c.title, &c.spec)
}

pub(super) fn ack_mark(c: &Card) -> String {
    format!("consequences acknowledged {}", spec_key(c))
}

/// Whether the user's go-ahead for this card's spec is already on its log.
fn ack_stored(c: &Card) -> bool {
    let mark = ack_mark(c);
    store::read("events", |db| db.events(c.id)).unwrap_or_default().iter().any(|e| e.kind == "decision" && e.text == mark)
}

/// Writes the go-ahead when the report gates the card and it is not there yet. The one writer: `spawn_worker`
/// with `acknowledged` and the `AcknowledgeConsequences` command both come here. True when it wrote.
fn record_ack(c: &Card, report: &Report, stored: bool) -> bool {
    if stored || !(report.irreversible || report.max_axis() >= cq::GATE_AT) {
        return false;
    }
    crate::store::log_card("ack", c.id, "decision", &ack_mark(c));
    true
}

/// `AcknowledgeConsequences`: the user says go ahead without spawning anything; a later `spawn_worker` finds the mark.
pub(crate) fn acknowledge_consequences(c: &Card) -> Result<String, String> {
    let Some(report) = spec_report(c) else {
        return Err(format!("card #{} has no consequences report yet; Moe is computing it. Try again then.", c.id));
    };
    let wrote = record_ack(c, &report, ack_stored(c));
    Ok(if wrote { format!("consequences acknowledged on card #{}", c.id) } else { format!("card #{} needs no acknowledgement (none pending)", c.id) })
}

fn spec_report(c: &Card) -> Option<Report> {
    load(c.id, "spec").filter(|(rev, _)| *rev == spec_key(c)).map(|(_, r)| r)
}

/// Work never waits forever on a report: with the gate off, no claude CLI, or a failed analysis it proceeds.
fn proceeds_unreported(gate_on: bool, cli: bool, failed: bool) -> bool {
    !gate_on || !cli || failed
}

impl Consequences {
    fn unavailable(&self, id: i64, rev: &str) -> bool {
        proceeds_unreported(gate_enabled(), moe_acp::which("claude").is_some(), self.failed.contains(&(id, rev.to_owned())))
    }

    /// A gated spawn waits only while a report can still arrive.
    pub(super) fn pending(&self, c: &Card, revs: &Revs) -> bool {
        revs.get(c.id, "spec") != Some(spec_key(c).as_str()) && !self.unavailable(c.id, &spec_key(c))
    }
}

/// Mitigations of the spec report the card started under; the reviewer's checklist (empty without a report).
pub fn spec_mitigations(c: &Card) -> Vec<String> {
    spec_report(c).map_or_default(|r| r.mitigations)
}

fn diff_report(c: &Card) -> Option<Report> {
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

fn run_model(prompt: &str) -> Result<String, String> {
    run_claude(MODEL, prompt, TIMEOUT)
}

/// A one-shot, tool-less `claude -p` call (also the FSD council's members, #152).
pub(super) fn run_claude(model: &str, prompt: &str, timeout: Duration) -> Result<String, String> {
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
pub(super) struct ReportContext {
    base: Option<String>,
    adrs: Vec<String>,
    work: Vec<OtherWork>,
}

#[derive(Clone)]
struct OtherWork {
    id: i64,
    description: String,
    head: Option<String>,
}

impl ReportContext {
    pub(super) fn capture(project: &Path, cards: &[Card]) -> Self {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DiffRevision {
    pub base: String,
    pub head: String,
}

impl DiffRevision {
    pub(super) fn resolve(project: &Path, branch: &str) -> Option<Self> {
        Self::for_branches(project, &base_branch(project)?, branch)
    }

    pub(super) fn for_branches(project: &Path, base: &str, branch: &str) -> Option<Self> {
        let resolve = |name: &str| git(project, &["rev-parse", "--verify", &format!("refs/heads/{name}^{{commit}}")]).ok();
        Some(Self { base: resolve(base)?, head: resolve(branch)? })
    }

    fn key(&self) -> String {
        cq::diff_rev(&format!("{}:{}", self.base, self.head))
    }
}

/// The revision to integrate: one with its report, or (gate off, no claude CLI, failed analysis) the bare head.
/// Reads the revision the background check resolved: no git on the calling (main) thread. A missing
/// entry means "not ready yet".
pub(super) fn ready_diff_revision(card: &Card, state: &Consequences) -> Option<DiffRevision> {
    let rev = state.resolved.get(&card.id)?;
    let reported = load(card.id, "diff").is_some_and(|(key, _)| key == rev.key());
    diff_revision_if(card, state, rev, reported)
}

/// `ready_diff_revision` over preloaded revisions: only for deciding what to try; integrate re-checks.
pub(super) fn ready_diff_revision_in(card: &Card, state: &Consequences, revs: &Revs) -> Option<DiffRevision> {
    let rev = state.resolved.get(&card.id)?;
    let reported = revs.get(card.id, "diff") == Some(rev.key().as_str());
    diff_revision_if(card, state, rev, reported)
}

fn diff_revision_if(card: &Card, state: &Consequences, rev: &DiffRevision, reported: bool) -> Option<DiffRevision> {
    (reported || state.unavailable(card.id, &rev.key())).then(|| rev.clone())
}

struct Job {
    kind: &'static str,
    project: PathBuf,
    card: Card,
    context: ReportContext,
    diff: Option<DiffRevision>,
    rev: String,
}

/// Files a card branch touches against the base (few, for the overlap check).
fn touched(project: &Path, base: Option<&str>, branch: &str) -> Vec<String> {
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
enum DiffOutcome {
    Report,
    /// The branch is already in the base (integrated meanwhile): nothing to assess, and not a failure.
    AlreadyMerged,
    Empty,
}

fn diff_outcome(diff_empty: bool, head_in_base: bool) -> DiffOutcome {
    match (diff_empty, head_in_base) {
        (false, _) => DiffOutcome::Report,
        (true, true) => DiffOutcome::AlreadyMerged,
        (true, false) => DiffOutcome::Empty,
    }
}

/// A card being integrated right now is assessed already: its base moves with the merge, so a new
/// diff report would see an empty diff (#237).
fn skip_diff_report(card: i64, integrating: Option<i64>) -> bool {
    integrating == Some(card)
}

/// Check out no files while analyzing: the diff and overlap inputs use captured commit IDs.
fn compute(j: &Job) -> Result<Computed, String> {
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
fn needs_work(cached_rev: Option<&str>, rev: &str, failed: bool, running: bool) -> bool {
    cached_rev != Some(rev) && !failed && !running
}

/// A model call takes a slot only once it is known to be needed, so cards whose report is cached
/// never starve the ones that need one.
fn slot_free(computing: usize) -> bool {
    computing < MAX_INFLIGHT
}

/// Ready cards are rechecked against git at most this often on board changes (their head can move
/// without a card change); moving to ready and a user retry always check.
const RECHECK: Duration = Duration::from_secs(60);

/// Whether a card's check should start now: not already checking or computing, and for diff checks
/// not checked too recently (unless forced).
fn should_check(busy: bool, since_last_check: Option<Duration>, force: bool) -> bool {
    !busy && (force || since_last_check.is_none_or(|d| d >= RECHECK))
}

/// What the cheap background check found.
enum Check {
    /// Nothing to do (no branch, cached, failed before): no board change follows.
    Skip,
    /// Gate off or no claude CLI: the card proceeds unreported.
    Unavailable { kind: &'static str },
    /// A report is needed; it still has to get a slot.
    Compute { kind: &'static str, diff: Option<DiffRevision>, rev: String },
}

/// What the model call produced; applied on the main thread with `this.update`.
struct Outcome {
    kind: &'static str,
    rev: String,
    result: Result<Computed, String>,
}

/// Off the main thread: resolve the diff revision and re-check the cache. No slot is held.
fn check_request(card: &Card, want_diff: bool, failed: &HashSet<String>, retry: bool) -> (Check, Option<DiffRevision>) {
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
fn run_compute(card: Card, kind: &'static str, diff: Option<DiffRevision>, rev: String) -> Outcome {
    let project = PathBuf::from(&card.project);
    let context = ReportContext::capture(&project, &Moe::board_cards(&project));
    tracing::info!(card = card.id, kind, "consequences: computing");
    let job = Job { kind, project, card, context, diff, rev: rev.clone() };
    Outcome { kind, rev, result: compute(&job) }
}

/// How a finished job ended: a report was cached, or the branch was already in the base (nothing cached).
#[derive(Debug, PartialEq, Eq)]
enum Computed {
    Stored,
    AlreadyMerged,
}

/// Whether the revision is marked settled so board changes stop respawning its job. Only the
/// already-merged case does so silently (no notice); a failure is marked too, with its notice.
fn settles_revision(r: &Result<Computed, String>) -> bool {
    matches!(r, Ok(Computed::AlreadyMerged) | Err(_))
}

impl Moe {
    /// Starts the report for a card unless it is cached, running or failed. The main thread does only
    /// the spec cache check (one DB read); git, fs and context capture run in background tasks, and a
    /// card takes a model slot only after the check decided it needs a report.
    fn request_consequences(&mut self, card: &Card, want_diff: bool, retry: bool, force: bool, revs: Option<&Revs>, cx: &mut Context<Self>) {
        let kind = if want_diff { "diff" } else { "spec" };
        let id = card.id;
        if want_diff && skip_diff_report(id, self.host.integrating) {
            return;
        }
        let key = (id, kind);
        let busy = self.consequences.checking.contains(&key) || self.consequences.inflight.contains(&key);
        let since = self.consequences.checked.get(&key).map(Instant::elapsed);
        if !should_check(busy, if want_diff { since } else { None }, force || retry) {
            return;
        }
        if !want_diff {
            let rev = spec_key(card);
            // With the preloaded revisions no DB read happens here; the background check re-reads the cache anyway.
            let cached = match revs {
                Some(r) => r.get(id, kind).map(str::to_owned),
                None => load(id, kind).map(|(r, _)| r),
            };
            if !needs_work(cached.as_deref(), &rev, self.consequences.failed.contains(&(id, rev.clone())), false) {
                return;
            }
        }
        self.consequences.checking.insert(key);
        self.consequences.checked.insert(key, Instant::now());
        let failed: HashSet<String> = self.consequences.failed.iter().filter(|(c, _)| *c == id).map(|(_, r)| r.clone()).collect();
        let card = card.clone();
        let spec_at_start = spec_key(&card);
        cx.spawn(async move |this, cx| {
            let task_card = card.clone();
            let (check, resolved) = cx.background_executor().spawn(async move { check_request(&task_card, want_diff, &failed, retry) }).await;
            let _ = this.update(cx, |this, cx| {
                this.consequences.checking.remove(&key);
                if want_diff {
                    match resolved {
                        Some(diff) => this.consequences.resolved.insert(id, diff),
                        None => this.consequences.resolved.remove(&id),
                    };
                }
                let current = store::read("card", |db| db.card(id));
                let stale = current.as_ref().is_none_or(|c| spec_key(c) != spec_at_start);
                match check {
                    Check::Skip => {}
                    Check::Unavailable { kind } => {
                        if !stale && let Some(card) = &current {
                            this.proceed_unreported(card, kind, "the claude CLI was not found", cx);
                        }
                    }
                    Check::Compute { kind, diff, rev } => {
                        if stale || !slot_free(this.consequences.inflight.len()) {
                            // No slot (or the spec moved): forget the check so the next board change retries.
                            this.consequences.checked.remove(&(id, kind));
                            return;
                        }
                        this.consequences.inflight.insert((id, kind));
                        this.spawn_compute(card, kind, diff, rev, spec_at_start, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn spawn_compute(&mut self, card: Card, kind: &'static str, diff: Option<DiffRevision>, rev: String, spec_at_start: String, cx: &mut Context<Self>) {
        let id = card.id;
        cx.spawn(async move |this, cx| {
            let outcome = cx.background_executor().spawn(async move { run_compute(card, kind, diff, rev) }).await;
            let _ = this.update(cx, |this, cx| {
                this.consequences.inflight.remove(&(id, kind));
                // Stale: the spec changed while the report was computed; the next board change recomputes.
                let current = store::read("card", |db| db.card(id));
                let stale = current.as_ref().is_none_or(|c| spec_key(c) != spec_at_start);
                let Outcome { kind, rev, result } = outcome;
                if settles_revision(&result) && !(stale && result.is_err()) {
                    this.consequences.failed.insert((id, rev.clone()));
                }
                match result {
                    Ok(Computed::Stored) => {
                        this.consequences.failed.remove(&(id, rev));
                        tracing::info!(card = id, kind, "consequences: report stored");
                    }
                    Ok(Computed::AlreadyMerged) => {
                        tracing::info!(card = id, kind, "consequences: already merged; settled without a report");
                    }
                    Err(error) => {
                        tracing::warn!(card = id, kind, error = %error, "consequences: report unavailable; work proceeds without it");
                        if !stale && let Some(card) = &current {
                            this.proceed_unreported(card, kind, &error, cx);
                        }
                    }
                }
                this.board_changed(cx);
            });
        })
        .detach();
    }

    /// Tell the orchestrator once that a card goes on without its report (never a permanent hold).
    pub(super) fn proceed_unreported(&mut self, card: &Card, kind: &'static str, why: &str, cx: &mut Context<Self>) {
        if !gate_enabled() || !self.consequences.told.insert((card.id, kind)) {
            return;
        }
        tracing::warn!(card = card.id, kind, why, "consequences: no report; work proceeds without it");
        self.notify_coordinator(Path::new(&card.project), format!("Consequences report unavailable for card #{} ({kind}: {}); it proceeds without one.", card.id, short(why, 160)), false, cx);
    }

    /// Runs on every board change: no git, fs or report-context work here, only the cached spec check.
    /// `all` is the board the caller just read: one read per board change.
    pub(crate) fn ensure_consequences(&mut self, all: &[Card], revs: &Revs, cx: &mut Context<Self>) {
        for card in all.iter().filter(|c| matches!(c.lane.as_str(), "inbox" | "ready")) {
            if super::is_worker_worktree(Path::new(&card.project)) {
                continue;
            }
            self.request_consequences(card, card.lane == "ready", false, false, Some(revs), cx);
        }
    }

    /// Pre-integrate pass, when a card reaches ready or a report needs recomputing.
    pub(super) fn consequences_before_integrate(&mut self, card: &Card, retry: bool, cx: &mut Context<Self>) {
        if card.branch.is_some() {
            // Reaching ready always checks git: the head just moved.
            self.request_consequences(card, true, retry, true, None, cx);
        }
    }

    /// The gate in front of a worker (`spawn_worker`, and so Autopilot). `Ok(None)`: start. `Ok(Some(msg))`:
    /// the card was sent to `needs_you`. `Err`: the report is not ready, retry.
    pub(crate) fn consequences_gate(&mut self, card: &Card, acknowledged: bool, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        if !gate_enabled() {
            return Ok(None);
        }
        let stored_ack = ack_stored(card);
        let Some(report) = spec_report(card) else {
            if self.consequences.unavailable(card.id, &spec_key(card)) {
                self.proceed_unreported(card, "spec", "analysis unavailable", cx);
                return Ok(None);
            }
            self.request_consequences(card, false, false, false, None, cx);
            return Err(format!("card #{} has no consequences report yet; Moe is computing it (a cheap model, about a minute). Try again then.", card.id));
        };
        if acknowledged {
            record_ack(card, &report, stored_ack);
        }
        let acked = acknowledged || stored_ack;
        let Gate::Ask(question) = cq::gate(&report, true, acked) else { return Ok(None) };
        // With FSD on, the council answers it unless the impact is irreversible (ADR 0029).
        tracing::info!(card = card.id, max = report.max_axis(), irreversible = report.irreversible, "consequences gate: card goes to needs_you");
        // The council sees the card as it is after this move (lane needs_you, current lease epoch).
        let held = self.move_card(card.id, "needs_you", Some(&question), cx)?;
        if !report.irreversible {
            self.council_consider(&held, super::council::Subject::Gate, question, cx);
        }
        Ok(Some(format!("card #{} was not started: its consequences are high (max friction {}/5{}), so it waits in needs_you for the user. If the user says to go ahead, call spawn_worker again with acknowledged=true.", card.id, report.max_axis(), if report.irreversible { ", irreversible" } else { "" })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, spec: &str) -> Card {
        Card { title: title.into(), spec: spec.into(), ..Default::default() }
    }

    #[test]
    fn key_and_ack_follow_the_spec_only() {
        let c = card("t", "spec");
        let mut moved = c.clone();
        moved.branch = Some("moe/card-1".into());
        moved.lane = "ready".into();
        assert_eq!(spec_key(&c), spec_key(&moved));
        assert_eq!(ack_mark(&c), ack_mark(&moved));
        assert_ne!(ack_mark(&c), ack_mark(&card("t", "other spec")));
        assert_eq!(spec_key(&c), cq::spec_rev("t", "spec"));
    }

    #[test]
    fn needs_work_only_without_a_cached_current_report() {
        assert!(needs_work(None, "r1", false, false), "no report yet");
        assert!(needs_work(Some("r0"), "r1", false, false), "spec changed");
        assert!(!needs_work(Some("r1"), "r1", false, false), "no change: no work, no git");
        assert!(!needs_work(None, "r1", true, false), "failed before");
        assert!(!needs_work(None, "r1", false, true), "already running");
    }

    #[test]
    fn cached_cards_never_starve_the_ones_that_need_a_report() {
        // Three ready cards, the first two cached: checks hold no slot, so the third still gets one.
        let computing = 0;
        let needs: Vec<bool> = [Some("r"), Some("r"), None].iter().map(|c| needs_work(*c, "r", false, false)).collect();
        assert_eq!(needs, [false, false, true]);
        assert!(slot_free(computing), "cached cards took no slot");
        assert!(!slot_free(MAX_INFLIGHT), "but a full house still waits");
    }

    #[test]
    fn ready_cards_are_not_rechecked_against_git_on_every_board_change() {
        assert!(should_check(false, None, false), "never checked");
        assert!(!should_check(false, Some(Duration::from_secs(1)), false), "just checked");
        assert!(should_check(false, Some(RECHECK), false), "stale check");
        assert!(should_check(false, Some(Duration::from_secs(1)), true), "forced on reaching ready");
        assert!(!should_check(true, None, true), "never twice at once");
    }

    #[test]
    fn diff_report_ordering_and_decisions() {
        assert_eq!(diff_outcome(false, false), DiffOutcome::Report, "ready card, not merged");
        assert_eq!(diff_outcome(false, true), DiffOutcome::Report);
        assert_eq!(diff_outcome(true, true), DiffOutcome::AlreadyMerged, "merged into the base: silent");
        assert_eq!(diff_outcome(true, false), DiffOutcome::Empty, "really empty");
        assert!(settles_revision(&Ok(Computed::AlreadyMerged)), "stops the respawn loop");
        assert!(settles_revision(&Err("x".into())));
        assert!(!settles_revision(&Ok(Computed::Stored)));
        assert!(skip_diff_report(5, Some(5)), "mid-integrate: base is moving");
        assert!(!skip_diff_report(5, Some(6)));
        assert!(!skip_diff_report(5, None));
    }

    #[test]
    fn work_never_waits_forever_for_a_report() {
        assert!(proceeds_unreported(false, true, false), "gate off");
        assert!(proceeds_unreported(true, false, false), "no claude CLI");
        assert!(proceeds_unreported(true, true, true), "analysis failed");
        assert!(!proceeds_unreported(true, true, false), "report can still arrive");
    }
}
