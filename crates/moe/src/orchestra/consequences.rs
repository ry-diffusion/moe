//! Consequences reports (ADR 0030, card #153). The pure parts (prompt, parser, badge, gate) are
//! in moe-core; here: the model call, the cache, the triggers and the gate in front of workers.
//!
//! The model call is a one-shot `claude -p --model haiku` child process on a background thread
//! (no session, no tools, no MCP): it needs no window, no transcript and cannot touch the UI
//! thread. Failures are logged and never block work: a card with no report starts as before.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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
    /// Diff reports computed for the card's current ready cycle; reset before a new integrate pass.
    diff_ready: HashSet<i64>,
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

/// FSD hook (ADR 0029, card #152): the council decides a gated card here instead of the user.
/// `Some(true)` starts it, `Some(false)` keeps it out; `None` asks the user (needs_you).
pub fn council_decides(_project: &Path, _card: &Card, _question: &str) -> Option<bool> {
    None
}

// ---- cache -------------------------------------------------------------------------------

fn load(card: i64, kind: &str) -> Option<(String, Report)> {
    let (rev, json) = store::with("consequences", |db| db.consequences(card, kind)).flatten()?;
    Some((rev, serde_json::from_str(&json).ok()?))
}

fn spec_report(c: &Card) -> Option<Report> {
    load(c.id, "spec").filter(|(rev, _)| *rev == cq::spec_rev(&c.title, &c.spec)).map(|(_, r)| r)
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
    let bin = moe_acp::which("claude").ok_or("the claude CLI was not found")?;
    let mut child = Command::new(bin)
        .args(["-p", "--model", MODEL, "--effort", "low", "--output-format", "text", "--no-session-persistence", "--tools", "", "--strict-mcp-config", "--disable-slash-commands"])
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("claude: {e}"))?;
    let pid = child.id();
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let text = prompt.to_string();
    std::thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(TIMEOUT) {
        Ok(Ok(o)) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
        Ok(Ok(o)) => Err(short(&String::from_utf8_lossy(&o.stderr), 300)),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => {
            let _ = Command::new("kill").arg(pid.to_string()).status();
            Err(format!("timed out after {} s", TIMEOUT.as_secs()))
        }
    }
}

// ---- computing ---------------------------------------------------------------------------

struct Job {
    kind: &'static str,
    project: PathBuf,
    card: Card,
    others: Vec<Card>,
    base: Option<String>,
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

/// Runs off the UI thread. Returns the revision it answered for and whether it failed.
fn compute(j: &Job) -> (String, Result<(), String>) {
    let mut input = cq::Input { title: j.card.title.clone(), spec: short(&j.card.spec, 4000), ..Default::default() };
    input.adrs = list_adrs(&j.project).into_iter().map(|(n, t, _, _)| format!("ADR {n:04} {t}")).collect();
    input.board = j
        .others
        .iter()
        .filter(|o| o.id != j.card.id && matches!(o.lane.as_str(), "building" | "validating" | "needs_you" | "ready"))
        .map(|o| {
            let files = o.branch.as_deref().map(|b| touched(&j.project, j.base.as_deref(), b)).unwrap_or_default();
            let branch = o.branch.as_deref().unwrap_or("no branch");
            format!("#{} {} ({branch}){}", o.id, o.title, if files.is_empty() { String::new() } else { format!(" touches {}", files.join(", ")) })
        })
        .collect();
    let rev = if j.kind == "diff" {
        let dir = j.card.worktree.as_deref().map_or_else(|| j.project.clone(), PathBuf::from);
        let (Some(base), Some(branch)) = (j.base.as_deref(), j.card.branch.as_deref()) else { return (String::new(), Err("no base or branch to diff".into())) };
        let range = format!("{base}...{branch}");
        let diff = match git(&dir, &["diff", &range]) {
            Ok(d) if !d.is_empty() => d,
            Ok(_) => return (String::new(), Err("empty diff".into())),
            Err(e) => return (String::new(), Err(e)),
        };
        let rev = cq::diff_rev(&diff);
        if load(j.card.id, "diff").is_some_and(|(r, _)| r == rev) {
            return (rev, Ok(()));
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
        rev
    } else {
        cq::spec_rev(&j.card.title, &j.card.spec)
    };
    let r = run_model(&cq::build_prompt(&input)).and_then(|t| cq::parse(&t).ok_or_else(|| format!("not a consequences report: {}", short(&t, 200))));
    let r = r.and_then(|rep| {
        let json = serde_json::to_string(&rep).map_err(|e| e.to_string())?;
        store::with("consequences", |db| db.set_consequences(j.card.id, j.kind, &rev, &json)).ok_or("could not store the report")?;
        if j.kind == "diff" && rep.badge() == cq::Badge::High {
            store::with("consequences note", |db| db.log(j.card.id, "note", &format!("Consequences before integrate: {}", rep.summary())));
        }
        Ok(())
    });
    (rev, r)
}

impl Moe {
    /// Starts the model call for a card unless its report is cached, running or failed.
    fn compute_consequences(&mut self, card: &Card, kind: &'static str, cx: &mut Context<Self>) {
        let project = PathBuf::from(&card.project);
        let spec_rev = cq::spec_rev(&card.title, &card.spec);
        if self.consequences.inflight.contains(&(card.id, kind)) || self.consequences.inflight.len() >= MAX_INFLIGHT {
            return;
        }
        if kind == "spec" && (spec_report(card).is_some() || self.consequences.failed.contains(&(card.id, spec_rev.clone()))) {
            return;
        }
        if kind == "diff" && self.consequences.failed.contains(&(card.id, String::new())) {
            return;
        }
        self.consequences.inflight.insert((card.id, kind));
        let job = Job { kind, project: project.clone(), card: card.clone(), others: Self::board_cards(&project), base: base_branch(&project) };
        let id = card.id;
        tracing::info!(card = id, kind, "consequences: computing");
        cx.spawn(async move |this, cx| {
            let (rev, r) = cx.background_executor().spawn(async move { compute(&job) }).await;
            let _ = this.update(cx, |this, cx| {
                this.consequences.inflight.remove(&(id, kind));
                match r {
                    Ok(()) => {
                        if kind == "diff" {
                            this.consequences.diff_ready.insert(id);
                        }
                        tracing::info!(card = id, kind, "consequences: report stored");
                    }
                    Err(e) => {
                        if kind == "diff" {
                            this.consequences.diff_ready.remove(&id);
                        }
                        tracing::warn!(card = id, kind, error = %e, "consequences: report unavailable; the card remains gated");
                        this.consequences.failed.insert((id, if kind == "spec" { rev } else { String::new() }));
                    }
                }
                this.board_changed(cx);
            });
        })
        .detach();
    }

    /// Spec pass for every inbox card that has no report for its current spec.
    pub(crate) fn ensure_consequences(&mut self, cx: &mut Context<Self>) {
        let todo: Vec<Card> = store::with("cards", |db| db.cards(None)).unwrap_or_default().into_iter().filter(|c| matches!(c.lane.as_str(), "inbox" | "ready") && !super::is_worker_worktree(Path::new(&c.project))).collect();
        for c in todo {
            if c.lane == "inbox" {
                self.compute_consequences(&c, "spec", cx);
            } else if c.branch.is_some() && !self.consequences.diff_ready.contains(&c.id) {
                self.consequences_before_integrate(&c, cx);
            }
        }
    }

    /// Pre-integrate pass, when a card reaches ready.
    pub(super) fn consequences_before_integrate(&mut self, card: &Card, cx: &mut Context<Self>) {
        self.consequences.diff_ready.remove(&card.id);
        self.compute_consequences(card, "diff", cx);
    }

    /// A failed diff pass is retried only when someone explicitly asks to integrate again.
    pub(super) fn retry_consequences_before_integrate(&mut self, card: &Card, cx: &mut Context<Self>) {
        self.consequences.diff_ready.remove(&card.id);
        self.consequences.failed.remove(&(card.id, String::new()));
        self.compute_consequences(card, "diff", cx);
    }

    /// Autopilot and the integrate tool wait for the off-thread pre-integrate pass.
    pub(super) fn consequences_diff_ready(&self, card: &Card) -> bool {
        self.consequences.diff_ready.contains(&card.id) && diff_report(card).is_some()
    }

    /// Whether Autopilot must wait: the gate is on and the report is still on its way.
    pub(super) fn consequences_pending(&self, c: &Card) -> bool {
        gate_enabled() && spec_report(c).is_none()
    }

    /// The gate in front of a worker (spawn_worker, and so Autopilot). `Ok(None)`: start. `Ok(Some(msg))`:
    /// the card was sent to needs_you. `Err`: the report is not ready, retry.
    pub(super) fn consequences_gate(&mut self, card: &Card, acknowledged: bool, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        if !gate_enabled() {
            return Ok(None);
        }
        let rev = cq::spec_rev(&card.title, &card.spec);
        let mark = format!("consequences acknowledged {rev}");
        let stored_ack = store::with("events", |db| db.events(card.id)).unwrap_or_default().iter().any(|e| e.kind == "decision" && e.text == mark);
        let Some(report) = spec_report(card) else {
            if self.consequences.failed.remove(&(card.id, rev.clone())) {
                self.compute_consequences(card, "spec", cx);
                return Err(format!("card #{} has no consequences report yet; a previous analysis failed and Moe is retrying it. Try again once the report appears.", card.id));
            }
            self.compute_consequences(card, "spec", cx);
            return Err(format!("card #{} has no consequences report yet; Moe is computing it (a cheap model, about a minute). Try again then.", card.id));
        };
        if acknowledged && !stored_ack && (report.irreversible || report.max_axis() >= cq::GATE_AT) {
            store::with("ack", |db| db.log(card.id, "decision", &mark));
        }
        let acked = acknowledged || stored_ack;
        let Gate::Ask(question) = cq::gate(&report, true, acked) else { return Ok(None) };
        // ADR 0029 reserves irreversible/outward-facing work for the user. The future council
        // hook may decide only reversible high-friction work.
        if !report.irreversible {
            match council_decides(Path::new(&card.project), card, &question) {
                Some(true) => return Ok(None),
                Some(false) | None => {}
            }
        }
        tracing::info!(card = card.id, max = report.max_axis(), irreversible = report.irreversible, "consequences gate: card goes to needs_you");
        self.move_card(card.id, "needs_you", None, Some(&question), cx)?;
        Ok(Some(format!("card #{} was not started: its consequences are high (max friction {}/5{}), so it waits in needs_you for the user. If the user says to go ahead, call spawn_worker again with acknowledged=true.", card.id, report.max_axis(), if report.irreversible { ", irreversible" } else { "" })))
    }
}
