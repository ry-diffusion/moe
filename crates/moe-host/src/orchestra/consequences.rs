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

use crate::host::Host;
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

/// What every go-ahead record starts with.
pub const ACK_PREFIX: &str = "consequences acknowledged ";

pub fn ack_mark(c: &Card) -> String {
    format!("{ACK_PREFIX}{}", spec_key(c))
}

/// Whether the user's go-ahead for this card's spec is already on its log.
pub fn ack_stored(c: &Card) -> bool {
    let mark = ack_mark(c);
    store::read("events", |db| db.events(c.id)).unwrap_or_default().iter().any(|e| e.kind == "decision" && e.text == mark)
}

/// Writes the go-ahead when the report gates the card and it is not there yet. Only the person gets here, on the card or with a plan
/// (`plan.rs`): no tool of an agent does (MOE-1575). True when it wrote.
pub fn record_ack(c: &Card, report: &Report, stored: bool) -> bool {
    if stored || !(report.irreversible || report.max_axis() >= cq::GATE_AT) {
        return false;
    }
    // Waited for: the card is shown again at once, and says that it was accepted.
    crate::store::with("ack", |db| db.log_by(c.id, "decision", &ack_mark(c), crate::comment::PERSON, ""));
    true
}

/// `AcknowledgeConsequences`: the user says go ahead without spawning anything; a later `spawn_worker` finds the mark.
pub fn acknowledge_consequences(c: &Card) -> Result<String, String> {
    let Some(report) = gate_report(c) else {
        return Err(format!("card {} has no consequences report yet; Moe is computing it. Try again then.", c.code()));
    };
    let wrote = record_ack(c, &report, ack_stored(c));
    Ok(if wrote { format!("consequences acknowledged on card {}", c.code()) } else { format!("card {} needs no acknowledgement (none pending)", c.code()) })
}

/// Whether the card waits for the user's go-ahead on its consequences.
pub fn needs_acknowledgement(c: &Card) -> bool {
    asks_for_it(c) && !ack_stored(c)
}

/// Whether the person gave the go-ahead its consequences ask for.
pub fn is_accepted(c: &Card) -> bool {
    asks_for_it(c) && ack_stored(c)
}

fn asks_for_it(c: &Card) -> bool {
    gate_report(c).is_some_and(|r| r.irreversible || r.max_axis() >= cq::GATE_AT)
}

pub fn spec_report(c: &Card) -> Option<Report> {
    load(c.id, "spec").filter(|(rev, _)| *rev == spec_key(c)).map(|(_, r)| r)
}

/// The report the gate reads for `c`: its own, except for a bundle (card #865), whose consequences are the highest among its members': each axis
/// takes the worst score, it is irreversible when a member is, and it lists what the members list. Starting the bundle then needs the same
/// yes the highest member would. A card that is not a bundle gets exactly [`spec_report`].
pub fn gate_report(c: &Card) -> Option<Report> {
    let own = spec_report(c)?;
    if !c.bundle {
        return Some(own);
    }
    let members = store::read("bundle members", |db| db.bundle_members(c.id)).unwrap_or_default();
    Some(merge_reports(own, members.iter().filter_map(spec_report)))
}

/// `own` raised to the worst of `others`, axis by axis.
pub fn merge_reports(mut own: Report, others: impl IntoIterator<Item = Report>) -> Report {
    for r in others {
        for (mine, theirs) in own.axes.iter_mut().zip(r.axes) {
            if theirs.score > mine.score {
                *mine = theirs;
            }
        }
        own.irreversible |= r.irreversible;
        for a in r.affected {
            if !own.affected.contains(&a) {
                own.affected.push(a);
            }
        }
        for m in r.mitigations {
            if !own.mitigations.contains(&m) {
                own.mitigations.push(m);
            }
        }
    }
    own
}

/// Whether the consequences gate alone holds `c` in `needs_you` (card #865): no worker (no session, no lease), and its note is the very question
/// the gate asked for the report of its current text. A question to the user, a failed gate or any other parking never matches. Reads `db` only,
/// so the bundle write can ask it inside the store's own call.
pub fn parked_by_gate_only(db: &moe_db::Db, c: &Card) -> bool {
    if c.lane != "needs_you" || c.bundle || c.pack_id.is_some() || c.session_key.is_some() || c.lease_until.is_some() {
        return false;
    }
    let Ok(Some((rev, json))) = db.consequences(c.id, "spec") else { return false };
    let Ok(report) = serde_json::from_str::<Report>(&json) else { return false };
    rev == spec_key(c) && matches!(cq::gate(&report, true, false), cq::Gate::Ask(q) if c.note.as_deref() == Some(q.as_str()))
}

/// Work never waits forever on a report: with the gate off, no claude CLI, or a failed analysis it proceeds.
pub fn proceeds_unreported(gate_on: bool, cli: bool, failed: bool) -> bool {
    !gate_on || !cli || failed
}

pub trait ConsequencesExt {
    fn unavailable(&self, id: i64, rev: &str) -> bool;
    /// [`ConsequencesExt::unavailable`] with the claude CLI's presence given, not looked up.
    fn unavailable_with(&self, cli: bool, id: i64, rev: &str) -> bool;
    fn pending(&self, c: &Card, revs: &Revs) -> bool;
    fn pending_with(&self, cli: bool, c: &Card, revs: &Revs) -> bool;
}

impl ConsequencesExt for Consequences {
    fn unavailable(&self, id: i64, rev: &str) -> bool {
        self.unavailable_with(moe_acp::which("claude").is_some(), id, rev)
    }

    fn unavailable_with(&self, cli: bool, id: i64, rev: &str) -> bool {
        proceeds_unreported(gate_enabled(), cli, self.failed.contains(&(id, rev.to_owned())))
    }

    /// A gated spawn waits only while a report can still arrive.
    fn pending(&self, c: &Card, revs: &Revs) -> bool {
        self.pending_with(moe_acp::which("claude").is_some(), c, revs)
    }

    fn pending_with(&self, cli: bool, c: &Card, revs: &Revs) -> bool {
        revs.get(c.id, "spec") != Some(spec_key(c).as_str()) && !self.unavailable_with(cli, c.id, &spec_key(c))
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

/// Set by headless test harnesses: a board move in a test must not shell out to the real `claude`, which can sit
/// for the whole timeout on a machine with no network and stall every serial test behind it.
pub static NO_MODEL_CALLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A one-shot, tool-less `claude -p` call (also the FSD council's members, #152).
pub fn run_claude(model: &str, prompt: &str, timeout: Duration) -> Result<String, String> {
    if NO_MODEL_CALLS.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("model calls are off".into());
    }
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
                OtherWork { id: c.id, description: format!("{} {} ({}, {branch})", c.code(), c.title, c.lane), head }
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
        let left = git(&j.project, &["merge-base", &rev.base, &rev.head]).unwrap_or_else(|_| rev.base.clone());
        input.blast = Some(crate::changes::of_diff(&j.project, &dir, &files, &diff, Some(&left)).audit_prompt());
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

// ---- the host's decisions ----------------------------------------------------------------

/// A check the host agreed to start: the shell runs [`check_request`] off the UI thread with these.
pub struct CheckStart {
    pub key: (i64, &'static str),
    /// The revisions of this card whose model call failed.
    pub failed: HashSet<String>,
    pub spec_at_start: String,
}

/// What a finished background check asks the shell to do next.
pub enum CheckNext {
    Nothing,
    /// The card goes on without its report: tell the orchestrator once ([`Host::unreported_notice`]).
    Unreported { card: Card, kind: &'static str },
    /// Run the model call on a slot (already taken).
    Compute { kind: &'static str, diff: Option<DiffRevision>, rev: String },
}

/// What the gate in front of a worker decided.
#[derive(Debug, PartialEq, Eq)]
pub enum GateStep {
    /// Start the worker.
    Start,
    /// Start it, without a report (the analysis is unavailable): the orchestrator is told once.
    StartUnreported,
    /// No report yet: the shell requests it and the caller retries (the message says so).
    WaitForReport(String),
    /// Held: the card goes to `needs_you` with `question`; `council` says whether FSD's council may answer it
    /// (never when the impact is irreversible, ADR 0029). `reply` is what the caller is told.
    Hold { question: String, council: bool, reply: String },
}

/// The cards a board change looks at (inbox, and ready ones against git), never a worker's own worktree.
pub fn cards_to_check(all: &[Card]) -> impl Iterator<Item = (&Card, bool)> {
    // A bundle's members get no report of their own: the bundle's spec carries them, and its one report covers them together (card #696).
    all.iter().filter(|c| matches!(c.lane.as_str(), "inbox" | "ready") && c.pack_id.is_none()).filter(|c| !super::is_worker_worktree(Path::new(&c.project))).map(|c| (c, c.lane == "ready"))
}

impl Host {

    /// Whether a report check starts for `card` (unless cached, running, failed or too recent), and if so marks it running.
    /// The main thread does only the spec cache check (one read, none with preloaded `revs`).
    pub fn consequences_begin(&mut self, card: &Card, want_diff: bool, retry: bool, force: bool, revs: Option<&Revs>) -> Option<CheckStart> {
        let kind = if want_diff { "diff" } else { "spec" };
        let id = card.id;
        if want_diff && (skip_diff_report(id, self.integrating) || self.is_integrating(id)) {
            return None;
        }
        let key = (id, kind);
        let busy = self.consequences.checking.contains(&key) || self.consequences.inflight.contains(&key);
        let since = self.consequences.checked.get(&key).map(std::time::Instant::elapsed);
        if !should_check(busy, if want_diff { since } else { None }, force || retry) {
            return None;
        }
        if !want_diff {
            let rev = spec_key(card);
            let cached = match revs {
                Some(r) => r.get(id, kind).map(str::to_owned),
                None => load(id, kind).map(|(r, _)| r),
            };
            if !needs_work(cached.as_deref(), &rev, self.consequences.failed.contains(&(id, rev.clone())), false) {
                return None;
            }
        }
        self.consequences.checking.insert(key);
        self.consequences.checked.insert(key, std::time::Instant::now());
        let failed = self.consequences.failed.iter().filter(|(c, _)| *c == id).map(|(_, r)| r.clone()).collect();
        Some(CheckStart { key, failed, spec_at_start: spec_key(card) })
    }

    /// A background check ended. A stale result (the spec moved meanwhile) is not acted on; a card with no free slot is
    /// forgotten so the next board change retries.
    pub fn consequences_checked(&mut self, start: &CheckStart, want_diff: bool, resolved: Option<DiffRevision>, check: Check) -> CheckNext {
        let (id, _) = start.key;
        self.consequences.checking.remove(&start.key);
        if want_diff {
            match resolved {
                Some(diff) => self.consequences.resolved.insert(id, diff),
                None => self.consequences.resolved.remove(&id),
            };
        }
        let current = store::read("card", |db| db.card(id));
        let stale = current.as_ref().is_none_or(|c| spec_key(c) != start.spec_at_start);
        match check {
            Check::Skip => CheckNext::Nothing,
            Check::Unavailable { kind } => match current {
                Some(card) if !stale => CheckNext::Unreported { card, kind },
                _ => CheckNext::Nothing,
            },
            Check::Compute { kind, diff, rev } => {
                if stale || !slot_free(self.consequences.inflight.len()) {
                    self.consequences.checked.remove(&(id, kind));
                    return CheckNext::Nothing;
                }
                self.consequences.inflight.insert((id, kind));
                CheckNext::Compute { kind, diff, rev }
            }
        }
    }

    /// A model call ended: frees its slot and marks a settled revision. A failure of a current spec is returned with
    /// the card, so the orchestrator is told it goes on without a report.
    pub fn consequences_computed(&mut self, id: i64, spec_at_start: &str, outcome: Outcome) -> Option<(Card, &'static str, String)> {
        self.consequences.inflight.remove(&(id, outcome.kind));
        let current = store::read("card", |db| db.card(id));
        let stale = current.as_ref().is_none_or(|c| spec_key(c) != spec_at_start);
        let Outcome { kind, rev, result } = outcome;
        if settles_revision(&result) && !(stale && result.is_err()) {
            self.consequences.failed.insert((id, rev.clone()));
        }
        match result {
            Ok(Computed::Stored) => {
                self.consequences.failed.remove(&(id, rev));
                tracing::info!(card = id, kind, "consequences: report stored");
                None
            }
            Ok(Computed::AlreadyMerged) => {
                tracing::info!(card = id, kind, "consequences: already merged; settled without a report");
                None
            }
            Err(error) => {
                tracing::warn!(card = id, kind, error = %error, "consequences: report unavailable; work proceeds without it");
                current.filter(|_| !stale).map(|card| (card, kind, error))
            }
        }
    }

    /// The notice for the orchestrator that a card goes on without its report: told once per card and kind, never when the gate is off.
    pub fn unreported_notice(&mut self, card: &Card, kind: &'static str, why: &str) -> Option<String> {
        if !gate_enabled() || !self.consequences.told.insert((card.id, kind)) {
            return None;
        }
        tracing::warn!(card = card.id, kind, why, "consequences: no report; work proceeds without it");
        Some(format!("Consequences report unavailable for card {} ({kind}: {}); it proceeds without one.", card.code(), short(why, 160)))
    }

    /// The gate in front of a worker (`spawn_worker`, and so Autopilot; ADR 0030).
    pub fn consequences_gate_step(&mut self, card: &Card) -> GateStep {
        self.gate_step(card, moe_acp::which("claude").is_some())
    }

    pub fn gate_step(&mut self, card: &Card, cli: bool) -> GateStep {
        if !gate_enabled() {
            return GateStep::Start;
        }
        let Some(report) = gate_report(card) else {
            if self.consequences.unavailable_with(cli, card.id, &spec_key(card)) {
                return GateStep::StartUnreported;
            }
            return GateStep::WaitForReport(format!("card {} has no consequences report yet; Moe is computing it (a cheap model, about a minute). Try again then.", card.code()));
        };
        let cq::Gate::Ask(question) = cq::gate(&report, true, ack_stored(card)) else { return GateStep::Start };
        tracing::info!(card = card.id, max = report.max_axis(), irreversible = report.irreversible, "consequences gate: card goes to needs_you");
        let reply = format!("card {} was not started: its consequences are high (max friction {}/5{}), so it waits in needs_you for the user, and only they can accept them. Show them the plan with artifact (plan: true, cards: [\"{}\"]) in their language, with what changes for them and what can go wrong, and end your turn: Moe tells you their answer. Do not start it another way.", card.code(), report.max_axis(), if report.irreversible { ", irreversible" } else { "" }, card.code());
        GateStep::Hold { question, council: !report.irreversible, reply }
    }
}

// ---- the whole of it on the actor (card #511, ADR 0052) -------------------------------------

impl Host {
    /// Starts the report for a card unless it is cached, running or failed ([`Self::consequences_begin`] decides). The check (git, fs) and the
    /// model call run off the actor; each step lands back as one mailbox message and decides what is next. Nothing waits, and the shell
    /// hears only through [`crate::work::Done`]: a notice for the orchestrator, a board refresh.
    pub fn consequences_request(&mut self, card: &Card, want_diff: bool, retry: bool, force: bool, revs: Option<&Revs>) {
        let Some(start) = self.consequences_begin(card, want_diff, retry, force, revs) else { return };
        let Some(me) = self.mailbox.clone() else {
            // No actor to land on: the card must not stay "checking" for ever.
            self.consequences.checking.remove(&start.key);
            tracing::debug!("consequences check not started: the host has no mailbox");
            return;
        };
        let card = card.clone();
        self.runtime
            .spawn(async move {
                let (task_card, failed) = (card.clone(), start.failed.clone());
                let (check, resolved) = smol::unblock(move || check_request(&task_card, want_diff, &failed, retry)).await;
                me.post_named("consequences_checked", move |h| h.consequences_after_check(card, start, want_diff, resolved, check));
            })
            .detach();
    }

    /// The check ended: the card goes on unreported, or the model call starts off the actor.
    fn consequences_after_check(&mut self, card: Card, start: CheckStart, want_diff: bool, resolved: Option<DiffRevision>, check: Check) {
        match self.consequences_checked(&start, want_diff, resolved, check) {
            CheckNext::Nothing => {}
            CheckNext::Unreported { card, kind } => self.proceed_unreported(&card, kind, "the claude CLI was not found"),
            CheckNext::Compute { kind, diff, rev } => {
                let Some(me) = self.mailbox.clone() else {
                    self.consequences.inflight.remove(&(card.id, kind));
                    return;
                };
                let (id, spec_at_start) = (card.id, start.spec_at_start);
                // Who has the issue open reads that it is being thought about.
                if kind == "spec" {
                    self.talk_changed(id);
                }
                self.runtime
                    .spawn(async move {
                        let outcome = smol::unblock(move || run_compute(card, kind, diff, rev)).await;
                        me.post_named("consequences_computed", move |h| h.consequences_after_compute(id, &spec_at_start, outcome));
                    })
                    .detach();
            }
        }
    }

    /// The model call ended. A stale result (the spec changed meanwhile) is not acted on; the board is re-read either way.
    fn consequences_after_compute(&mut self, id: i64, spec_at_start: &str, outcome: Outcome) {
        let spec = outcome.kind == "spec";
        if let Some((card, kind, error)) = self.consequences_computed(id, spec_at_start, outcome) {
            self.proceed_unreported(&card, kind, &error);
        }
        if spec {
            self.comment_impact(id);
            self.talk_changed(id);
        }
        self.board_dirty();
    }

    /// The sentence of the impact, as a comment on the issue: once for each text it was read from (MOE-1590).
    pub(crate) fn comment_impact(&mut self, id: i64) {
        let Some((rev, report)) = load(id, "spec") else { return };
        let Some(line) = report.line.filter(|l| !l.trim().is_empty()) else { return };
        if crate::comment::comments_of(id).iter().any(|c| c.who == crate::comment::IMPACT && c.why == rev) {
            return;
        }
        let row = moe_db::comment::Comment { card_id: id, who: crate::comment::IMPACT.into(), text: line, state: moe_db::comment::SAID.into(), why: rev, ..Default::default() };
        self.add_comment(&row);
    }

    /// What the issue says of its impact while there is no report: `thinking`, or `failed`. `None`: there is one, or nothing reads it.
    pub(crate) fn impact_state(&self, card: &Card) -> Option<&'static str> {
        if !gate_enabled() || spec_report(card).is_some() {
            return None;
        }
        let key = (card.id, "spec");
        if self.consequences.checking.contains(&key) || self.consequences.inflight.contains(&key) {
            return Some("thinking");
        }
        self.consequences.failed.contains(&(card.id, spec_key(card))).then_some("failed")
    }

    /// The person asks for the impact again.
    pub(crate) fn retry_impact(&mut self, card: &Card) {
        self.consequences.failed.remove(&(card.id, spec_key(card)));
        self.consequences_request(card, false, true, true, None);
        self.talk_changed(card.id);
    }

    /// Tells the orchestrator once that a card goes on without its report (never a permanent hold): parked for the shell, which
    /// owns the orchestrator's session.
    pub fn proceed_unreported(&mut self, card: &Card, kind: &'static str, why: &str) {
        if let Some(text) = self.unreported_notice(card, kind, why) {
            self.park_coordinator_note(PathBuf::from(&card.project), text);
        }
    }

    /// Runs on every board change: one report request per card [`cards_to_check`] names, against the revisions the caller already read.
    pub fn consequences_ensure(&mut self, all: &[Card], revs: &Revs) {
        for (card, want_diff) in cards_to_check(all) {
            self.consequences_request(card, want_diff, false, false, Some(revs));
        }
    }

    /// Pre-integrate pass, when a card reaches ready or a report needs recomputing: reaching ready always checks git (the head just moved).
    pub fn consequences_before_integrate(&mut self, card: &Card, retry: bool) {
        if card.branch.is_some() {
            self.consequences_request(card, true, retry, true, None);
        }
    }

    /// The gate in front of a worker (`spawn_worker`, and so Autopilot; ADR 0030), whole on the actor. `Ok(None)`: start. `Ok(Some(msg))`: the card
    /// was held in `needs_you` (the move is parked for the shell, and FSD's council is asked unless the impact is irreversible, ADR 0029).
    /// `Err`: the report is not ready (it is requested now), retry.
    pub fn consequences_gate(&mut self, card: &Card) -> Result<Option<String>, String> {
        match self.consequences_gate_step(card) {
            GateStep::Start => Ok(None),
            GateStep::StartUnreported => {
                self.proceed_unreported(card, "spec", "analysis unavailable");
                Ok(None)
            }
            GateStep::WaitForReport(msg) => {
                self.consequences_request(card, false, false, false, None);
                Err(msg)
            }
            GateStep::Hold { question, council, reply } => {
                // The council sees the card as it is after this move (lane needs_you, current lease epoch).
                let moved = self.move_card_planned(card.id, "needs_you", Some(&question))?;
                let held = moved.card.clone();
                self.park_card_moved(moved);
                if council {
                    self.council_consider(held, super::council::Subject::Gate, question);
                }
                Ok(Some(reply))
            }
        }
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;
    use crate::host::tests::ONE_AT_A_TIME;

    fn card(id: i64, spec: &str) -> Card {
        Card { id, project: "/p".into(), title: "t".into(), spec: spec.into(), lane: "inbox".into(), ..Default::default() }
    }

    fn store_report(c: &Card, score: u8, irreversible: bool) {
        let mut r = Report { irreversible, ..Report::default() };
        r.axes[0].score = score;
        let (id, rev, json) = (c.id, spec_key(c), serde_json::to_string(&r).unwrap());
        store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("stored");
        store::flush();
    }

    #[test]
    fn a_high_friction_card_is_held_for_the_user_and_the_council_may_answer() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let c = card(880_001, "breaks everyone");
        store_report(&c, cq::GATE_AT, false);
        let GateStep::Hold { question, council, reply } = h.gate_step(&c, true) else { panic!("held") };
        assert!(!question.is_empty() && council);
        assert!(reply.contains("max friction 4/5") && reply.contains("only they can accept") && !reply.contains("irreversible"), "{reply}");
    }

    #[test]
    fn an_irreversible_card_is_held_without_the_council() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let c = card(880_002, "drops the table");
        store_report(&c, 1, true);
        let GateStep::Hold { council, reply, .. } = h.gate_step(&c, true) else { panic!("held") };
        assert!(!council && reply.contains(", irreversible"));
    }

    #[test]
    fn the_acknowledgement_lets_the_card_start_and_is_remembered() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let c = card(880_003, "risky but wanted");
        store_report(&c, 5, false);
        assert!(record_ack(&c, &gate_report(&c).expect("a report"), false));
        store::flush();
        assert_eq!(h.gate_step(&c, true), GateStep::Start, "the mark is on the log: a later spawn finds it");
        let other = card(880_003, "a different spec");
        store_report(&other, 5, false);
        assert!(matches!(h.gate_step(&other, true), GateStep::Hold { .. }), "the mark follows the spec text only");
    }

    #[test]
    fn a_low_friction_card_starts_and_a_card_without_a_report_waits_or_goes_on() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let low = card(880_004, "tiny");
        store_report(&low, 2, false);
        assert_eq!(h.gate_step(&low, true), GateStep::Start);
        let fresh = card(880_005, "no report yet");
        assert!(matches!(h.gate_step(&fresh, true), GateStep::WaitForReport(m) if m.contains("no consequences report yet")), "the report can still arrive");
        assert_eq!(h.gate_step(&fresh, false), GateStep::StartUnreported, "no claude CLI: never a permanent hold");
        h.consequences.failed.insert((880_005, spec_key(&fresh)));
        assert_eq!(h.gate_step(&fresh, true), GateStep::StartUnreported, "a failed analysis: same");
    }

    #[test]
    fn the_orchestrator_hears_once_that_a_card_goes_on_unreported() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let c = card(880_006, "s");
        let first = h.unreported_notice(&c, "spec", "analysis unavailable");
        assert!(first.is_some_and(|m| m.contains("#880006") && m.contains("proceeds without one")));
        assert!(h.unreported_notice(&c, "spec", "again").is_none(), "told once");
        assert!(h.unreported_notice(&c, "diff", "other kind").is_some());
    }

    #[test]
    fn a_board_change_checks_inbox_cards_and_ready_cards_against_git() {
        let c = |id, lane: &str, project: &str| Card { id, lane: lane.into(), project: project.into(), ..Default::default() };
        let all = [c(1, "inbox", "/p"), c(2, "ready", "/p"), c(3, "building", "/p"), c(4, "ready", "/p/.moe-worktrees/x")];
        let got: Vec<_> = cards_to_check(&all).map(|(c, diff)| (c.id, diff)).collect();
        assert!(got.starts_with(&[(1, false), (2, true)]) && !got.iter().any(|(id, _)| *id == 3), "{got:?}");
    }

    #[test]
    fn a_check_marks_itself_running_and_a_mid_integrate_card_gets_no_diff_report() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let c = card(880_007, "never reported");
        let revs = Revs::default();
        let start = h.consequences_begin(&c, false, false, false, Some(&revs)).expect("needs a report");
        assert_eq!(start.key, (880_007, "spec"));
        assert!(h.consequences_begin(&c, false, false, false, Some(&revs)).is_none(), "never twice at once");
        h.integrating = Some(880_007);
        assert!(h.consequences_begin(&c, true, false, true, None).is_none(), "its base is moving");
    }
}
