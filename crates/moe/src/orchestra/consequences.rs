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
    inflight: HashSet<(i64, &'static str)>,
    /// Revisions whose model call failed: held until a user retry or app restart.
    failed: HashSet<(i64, String)>,
    /// Cards whose report is expanded on the board.
    pub open: HashSet<i64>,
}

// ---- the setting -------------------------------------------------------------------------

/// The gate is on by default.
pub fn gate_enabled() -> bool {
    store::with("consequences gate", |db| db.setting("consequences_gate")).flatten().as_deref() != Some("0")
}

pub fn set_gate_enabled(on: bool) {
    tracing::info!(on, "consequences gate toggled");
    store::with("consequences gate", |db| db.set_setting("consequences_gate", if on { "1" } else { "0" }));
}

// ---- cache -------------------------------------------------------------------------------

fn load(card: i64, kind: &str) -> Option<(String, Report)> {
    let (rev, json) = store::with("consequences", |db| db.consequences(card, kind)).flatten()?;
    Some((rev, serde_json::from_str(&json).ok()?))
}

fn spec_report(c: &Card, context: &ReportContext) -> Option<Report> {
    load(c.id, "spec").filter(|(rev, _)| *rev == context.spec_key(c)).map(|(_, r)| r)
}

pub(super) fn report_pending(c: &Card, context: &ReportContext) -> bool {
    spec_report(c, context).is_none()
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
    // Display the latest report for the spec. Execution checks the full live context.
    let spec = cq::spec_rev(&c.title, &c.spec);
    load(c.id, "spec").filter(|(rev, _)| rev.split_once(':').is_some_and(|(key, _)| key == spec)).map(|(_, r)| ("spec", r))
}

pub fn report_json(c: &Card) -> Option<serde_json::Value> {
    let (stage, r) = shown_report(c)?;
    Some(serde_json::json!({"stage": stage, "badge": r.badge().code(), "max_axis": r.max_axis(), "irreversible": r.irreversible,
        "friction": cq::AXES.iter().zip(&r.axes).map(|(n, a)| (n.to_string(), serde_json::json!({"score": a.score, "reason": a.reason}))).collect::<serde_json::Map<_, _>>(),
        "affected": r.affected.iter().map(|a| serde_json::json!({"who": a.who, "how": a.how})).collect::<Vec<_>>(), "mitigations": r.mitigations}))
}

// ---- the model call ----------------------------------------------------------------------

fn run_model(prompt: &str) -> Result<String, String> {
    let bin = moe_acp::which("claude").ok_or("the claude CLI was not found")?;
    let mut command = Command::new(bin);
    command
        .args(["-p", "--model", MODEL, "--effort", "low", "--output-format", "text", "--no-session-persistence", "--tools", "", "--strict-mcp-config", "--disable-slash-commands"])
        .current_dir(std::env::temp_dir());
    let (status, stdout, stderr) = crate::platform::run_in_process_group_with_input(command, "claude", TIMEOUT, Some(prompt.to_owned()))?;
    if status.success() {
        Ok(stdout)
    } else {
        Err(short(&stderr, 300))
    }
}

// ---- computing ---------------------------------------------------------------------------

#[derive(Clone)]
pub(super) struct ReportContext {
    base: Option<String>,
    adrs: Vec<String>,
    adr_rev: String,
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
        let (adrs, adr_inputs): (Vec<_>, Vec<_>) = list_adrs(project).into_iter().filter_map(|(n, title, status, path)| {
            let text = std::fs::read_to_string(path).ok()?;
            let decision = text.split_once("\n## Decision").map_or("", |(_, rest)| rest.split("\n## ").next().unwrap_or_default().trim());
            Some((format!("ADR {n:04} {title} ({status})\n{}", short(decision, 700)), text))
        }).unzip();
        let adr_rev = cq::context_rev("", &[], &adr_inputs);
        let mut work: Vec<_> = cards.iter()
            .filter(|c| matches!(c.lane.as_str(), "building" | "validating" | "needs_you" | "ready"))
            .map(|c| {
                let branch = c.branch.as_deref().unwrap_or("no branch");
                let head = refs.get(branch).map(ToString::to_string);
                OtherWork { id: c.id, description: format!("#{} {} ({}, {branch})", c.id, c.title, c.lane), head }
            })
            .collect();
        work.sort_unstable_by_key(|c| c.id);
        Self { base, adrs, adr_rev, work }
    }

    fn spec_key(&self, card: &Card) -> String {
        let work: Vec<_> = self.work.iter().filter(|c| c.id != card.id)
            .map(|c| format!("{} {}", c.description, c.head.as_deref().unwrap_or_default())).collect();
        let spec = cq::spec_rev(&card.title, &card.spec);
        let context = cq::context_rev(self.base.as_deref().unwrap_or_default(), &work, std::slice::from_ref(&self.adr_rev));
        format!("{spec}:{context}")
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

pub(super) fn ready_diff_revision(card: &Card) -> Option<DiffRevision> {
    let rev = DiffRevision::resolve(Path::new(&card.project), card.branch.as_deref()?)?;
    load(card.id, "diff").filter(|(key, _)| *key == rev.key()).map(|_| rev)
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

/// Check out no files while analyzing: the diff and overlap inputs use captured commit IDs.
fn compute(j: &Job) -> Result<(), String> {
    let mut input = cq::Input { title: j.card.title.clone(), spec: short(&j.card.spec, 4000), ..Default::default() };
    input.adrs.clone_from(&j.context.adrs);
    input.board = j.context.work.iter().filter(|c| c.id != j.card.id).map(|c| {
        let files = c.head.as_deref().map(|head| touched(&j.project, j.context.base.as_deref(), head)).unwrap_or_default();
        if files.is_empty() { c.description.clone() } else { format!("{} touches {}", c.description, files.join(", ")) }
    }).collect();
    if let Some(rev) = &j.diff {
        let dir = j.card.worktree.as_deref().map_or_else(|| j.project.clone(), PathBuf::from);
        let range = format!("{}...{}", rev.base, rev.head);
        let diff = git(&dir, &["diff", &range])?;
        if diff.is_empty() {
            return Err("empty diff".into());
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
    let r = run_model(&cq::build_prompt(&input)).and_then(|t| cq::parse(&t).ok_or_else(|| format!("not a consequences report: {}", short(&t, 200))));
    r.and_then(|rep| {
        let json = serde_json::to_string(&rep).map_err(|e| e.to_string())?;
        store::with("consequences", |db| db.set_consequences(j.card.id, j.kind, &j.rev, &json)).ok_or("could not store the report")?;
        if j.kind == "diff" && rep.badge() == cq::Badge::High {
            store::with("consequences note", |db| db.log(j.card.id, "note", &format!("Consequences before integrate: {}", rep.summary())));
        }
        Ok(())
    })
}

impl Moe {
    /// Starts the model call for a card unless its report is cached, running or failed.
    fn compute_consequences(&mut self, card: &Card, context: &ReportContext, diff: Option<DiffRevision>, cx: &mut Context<Self>) {
        let kind = if diff.is_some() { "diff" } else { "spec" };
        let id = card.id;
        if self.consequences.inflight.contains(&(id, kind)) || self.consequences.inflight.len() >= MAX_INFLIGHT {
            return;
        }
        let rev = diff.as_ref().map_or_else(|| context.spec_key(card), DiffRevision::key);
        if load(id, kind).is_some_and(|(cached, _)| cached == rev) || self.consequences.failed.contains(&(id, rev.clone())) {
            return;
        }
        self.consequences.inflight.insert((id, kind));
        let job = Job { kind, project: PathBuf::from(&card.project), card: card.clone(), context: context.clone(), diff, rev: rev.clone() };
        tracing::info!(card = id, kind, "consequences: computing");
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { compute(&job) }).await;
            let _ = this.update(cx, |this, cx| {
                this.consequences.inflight.remove(&(id, kind));
                match r {
                    Ok(()) => tracing::info!(card = id, kind, "consequences: report stored"),
                    Err(e) => {
                        tracing::warn!(card = id, kind, error = %e, "consequences: report unavailable; the card remains gated");
                        this.consequences.failed.insert((id, rev));
                    }
                }
                this.board_changed(cx);
            });
        })
        .detach();
    }

    pub(crate) fn ensure_consequences(&mut self, cx: &mut Context<Self>) {
        let all = store::with("cards", |db| db.cards(None)).unwrap_or_default();
        let mut contexts = HashMap::new();
        for card in all.iter().filter(|c| matches!(c.lane.as_str(), "inbox" | "ready")) {
            let project = Path::new(&card.project);
            if super::is_worker_worktree(project) || self.consequences.inflight.len() >= MAX_INFLIGHT {
                continue;
            }
            let diff = if card.lane == "ready" {
                let Some(diff) = card.branch.as_deref().and_then(|branch| DiffRevision::resolve(project, branch)) else { continue };
                Some(diff)
            } else {
                None
            };
            let context = contexts.entry(project).or_insert_with(|| {
                let cards: Vec<_> = all.iter().filter(|c| c.project == card.project).cloned().collect();
                ReportContext::capture(project, &cards)
            });
            self.compute_consequences(card, context, diff, cx);
        }
    }

    /// Pre-integrate pass, when a card reaches ready or a report needs recomputing.
    pub(super) fn consequences_before_integrate(&mut self, card: &Card, retry: bool, cx: &mut Context<Self>) {
        let project = Path::new(&card.project);
        let Some(diff) = card.branch.as_deref().and_then(|branch| DiffRevision::resolve(project, branch)) else { return };
        if retry {
            self.consequences.failed.remove(&(card.id, diff.key()));
        }
        let context = ReportContext::capture(project, &Self::board_cards(project));
        self.compute_consequences(card, &context, Some(diff), cx);
    }

    /// The gate in front of a worker (`spawn_worker`, and so Autopilot). `Ok(None)`: start. `Ok(Some(msg))`:
    /// the card was sent to `needs_you`. `Err`: the report is not ready, retry.
    pub(super) fn consequences_gate(&mut self, card: &Card, acknowledged: bool, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        if !gate_enabled() {
            return Ok(None);
        }
        let project = Path::new(&card.project);
        let context = ReportContext::capture(project, &Self::board_cards(project));
        let rev = context.spec_key(card);
        let mark = format!("consequences acknowledged {rev}");
        let stored_ack = store::with("events", |db| db.events(card.id)).unwrap_or_default().iter().any(|e| e.kind == "decision" && e.text == mark);
        let Some(report) = spec_report(card, &context) else {
            if self.consequences.failed.remove(&(card.id, rev.clone())) {
                self.compute_consequences(card, &context, None, cx);
                return Err(format!("card #{} has no consequences report yet; a previous analysis failed and Moe is retrying it. Try again once the report appears.", card.id));
            }
            self.compute_consequences(card, &context, None, cx);
            return Err(format!("card #{} has no consequences report yet; Moe is computing it (a cheap model, about a minute). Try again then.", card.id));
        };
        if acknowledged && !stored_ack && (report.irreversible || report.max_axis() >= cq::GATE_AT) {
            store::with("ack", |db| db.log(card.id, "decision", &mark));
        }
        let acked = acknowledged || stored_ack;
        let Gate::Ask(question) = cq::gate(&report, true, acked) else { return Ok(None) };
        // FSD (#152) will route eligible questions to its council. Until then, ask the user.
        tracing::info!(card = card.id, max = report.max_axis(), irreversible = report.irreversible, "consequences gate: card goes to needs_you");
        self.move_card(card.id, "needs_you", None, Some(&question), cx)?;
        Ok(Some(format!("card #{} was not started: its consequences are high (max friction {}/5{}), so it waits in needs_you for the user. If the user says to go ahead, call spawn_worker again with acknowledged=true.", card.id, report.max_axis(), if report.irreversible { ", irreversible" } else { "" })))
    }
}
