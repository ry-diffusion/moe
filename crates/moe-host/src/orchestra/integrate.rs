use std::path::Path;

use super::consequences::DiffRevision;
use super::hold::{Held, NotLanded};
use super::{base_branch, git, run_integrate_gates, GateConfig, short, HOST_DOWN, NO_SPACE};

pub const REFRESH_CONSEQUENCES: &str = "the base or card branch changed; recomputing the pre-integrate consequences report";

/// The pure half of [`Host::read_hold`]: the reasons from the report's rules, unless the log has the orchestrator's `leu o diff #<card>: ...`
/// decision made after the card last moved (a card sent back and made ready again needs a new one).
///
/// Only that decision lets a held card go. The report is written again each time the base moves, and the model that writes it may give the same
/// diff a lower score: that let a card go that nobody had read (MOE-1323). A decision that begins with `segurar` holds any card, also one that
/// was let go before it.
pub fn read_hold_for(report: Option<&moe_core::consequences::Report>, events: &[moe_db::CardEvent], id: i64) -> Vec<String> {
    let moved = events.iter().filter(|e| e.kind == "move").map(|e| e.id).max().unwrap_or(0);
    let since = || events.iter().filter(|e| e.id > moved);
    let last = |of: &dyn Fn(&moe_db::CardEvent) -> bool| since().filter(|e| of(e)).map(|e| e.id).max();
    let read = last(&|e| e.kind == "decision" && moe_core::consequences::parse_read_record(&e.text).is_some_and(|(card, _)| card.id == id));
    let asked = last(&|e| e.kind == "decision" && moe_core::consequences::asks_to_hold(&e.text));
    if asked > read {
        return vec!["the log asks to hold it".into()];
    }
    if read.is_some() {
        return vec![];
    }
    let mut why = moe_core::consequences::read_hold_reasons(report);
    if why.is_empty() && since().any(|e| e.kind == "note" && e.text.starts_with(super::autopilot::READ_HOLD_NOTE)) {
        why.push("an earlier report of this diff held it, and nobody has read it since".into());
    }
    why
}

/// Resolves trivial conflicts, then assesses the updated branch before retrying.
pub fn resolve_conflict_retry(r: Result<String, String>, branch: &str, worktree: Option<&Path>, base: Option<String>) -> Result<String, String> {
    match (&r, worktree, base) {
        (Err(e), Some(wt), Some(base)) if e.starts_with("merge conflict") && wt.is_dir() => match update_branch(wt, &base) {
            Ok(()) => {
                tracing::info!(branch, base, "merge conflict resolved; refreshing the consequences report before retrying");
                Err(REFRESH_CONSEQUENCES.into())
            }
            Err(e2) => {
                tracing::info!(branch, error = %e2, "merge conflict is not trivial; the card goes back to building");
                Err(e2)
            }
        },
        _ => r,
    }
}

/// What to do with a conflicted merge of the base into a card branch.
#[derive(Debug, PartialEq, Eq)]
pub enum ConflictAction {
    /// Nothing is left that a person must resolve: commit and retry the integrate.
    Retry,
    /// These files conflict for real: back to building with the list.
    SendBack(Vec<String>),
}

/// `unmerged` is (file, has `merge=union` in .gitattributes). Union files never need a person.
pub fn conflict_action(merged_cleanly: bool, unmerged: &[(String, bool)]) -> ConflictAction {
    let real: Vec<String> = unmerged.iter().filter(|(_, union)| !union).map(|(f, _)| f.clone()).collect();
    if merged_cleanly || real.is_empty() { ConflictAction::Retry } else { ConflictAction::SendBack(real) }
}

/// Merges `base` into the card branch checked out in `wt`; Err names the files left in conflict.
pub fn update_branch(wt: &Path, base: &str) -> Result<(), String> {
    let r = git(wt, &["merge", "--no-edit", base]);
    let merged = r.is_ok();
    // Failing without a merge in progress is not a conflict (local or untracked files in the way): never commit then.
    if let Err(e) = &r
        && git(wt, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_err()
    {
        return Err(format!("could not merge {base} into the card branch: {e}"));
    }
    let files = if merged { String::new() } else { git(wt, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default() };
    let unmerged: Vec<(String, bool)> = files.lines().map(|f| (f.to_string(), git(wt, &["check-attr", "merge", "--", f]).is_ok_and(|o| o.ends_with(": union")))).collect();
    match conflict_action(merged, &unmerged) {
        ConflictAction::Retry if merged => Ok(()),
        ConflictAction::Retry => git(wt, &["add", "-A"]).and_then(|_| git(wt, &["commit", "--no-edit"])).map(|_| ()).inspect_err(|_| {
            let _ = git(wt, &["merge", "--abort"]);
        }),
        ConflictAction::SendBack(real) => {
            let _ = git(wt, &["merge", "--abort"]);
            Err(format!("merge conflict with {base} in: {}", real.join(", ")))
        }
    }
}

/// The tree a card's own gate passed on, read from its `gates passed at <sha> tree <tree>` log line. Card #716, ADR 0043 amendment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatedTree {
    pub card: i64,
    pub tree: String,
    /// Unix seconds of the log line.
    pub at: i64,
}

/// The newest tree a card's gate passed on, from its events; none for lines written before the amendment.
pub fn gated_tree(card: i64, events: &[moe_db::CardEvent]) -> Option<GatedTree> {
    let e = events.iter().rev().find(|e| e.kind == "gate" && resume::parse_gates_passed(&e.text).is_some())?;
    let (_, tree) = resume::parse_gates_passed(&e.text)?;
    Some(GatedTree { card, tree: tree?.to_string(), at: e.at })
}

/// Whether the merge just made (`head` is the base before it) changed nothing but documentation, by the card gate's own criterion
/// (`scripts/affected.py`, ADR 0105: `mode=none`). Any doubt returns None and the whole integrate gate runs: no script, a diff that touches
/// `scripts/` (the script itself could be what changed), a failed run, any answer other than exactly `mode=none`.
pub(super) fn docs_only_merge(project: &Path, head: &str) -> Option<String> {
    let script = project.join("scripts/affected.py");
    if !script.is_file() {
        return None;
    }
    let files = git(project, &["diff", "--name-only", head, "HEAD"]).ok()?;
    if files.is_empty() || files.lines().any(|f| f.starts_with("scripts/")) {
        return None;
    }
    let out = std::process::Command::new("python3").arg("-I").arg(&script).arg("--cwd").arg(project).arg("--base").arg(head).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let value = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}=")).map(str::to_string));
    (value("mode").as_deref() == Some("none")).then(|| value("reason").filter(|r| !r.is_empty()).unwrap_or_else(|| "mode=none".into()))
}

/// Start of the note of an integrate that skipped its gate because the merge only changed documentation; the job logs it on the card.
const DOCS_ONLY_SKIP: &str = "gate do integrate pulada";

/// pt-BR "how long ago" for the skip note.
fn ago(secs: i64) -> String {
    match secs.max(0) {
        s if s < 90 => format!("há {s} s"),
        s if s < 5400 => format!("há {} min", s / 60),
        s => format!("há {} h", s / 3600),
    }
}

pub fn integrate_with(project: &Path, branch: &str, base: Option<String>, revision: Option<&DiffRevision>, gates: impl FnOnce(&Path) -> (bool, String)) -> Result<String, String> {
    integrate_with_gated(project, branch, base, revision, None, gates)
}

/// Whether merging `tip` into `base` gives the very tree the card's gate passed on: the card already held the base (ADR 0094). Nothing is
/// left to run, so the merge waits for no slot.
pub fn already_proved(project: &Path, base: &str, tip: &str, gated: Option<&GatedTree>) -> bool {
    gated.is_some_and(|g| git(project, &["merge-base", "--is-ancestor", base, tip]).is_ok() && git(project, &["rev-parse", &format!("{tip}^{{tree}}")]).is_ok_and(|t| t == g.tree))
}

/// [`integrate_with`], skipping the gates when the merge's tree is exactly `gated` and the card already contained the base (ADR 0043,
/// amended: a result is tied to the tree it tested). Any other tree, or a base that moved since the card's gate, runs the gates as always.
pub fn integrate_with_gated(project: &Path, branch: &str, base: Option<String>, revision: Option<&DiffRevision>, gated: Option<&GatedTree>, gates: impl FnOnce(&Path) -> (bool, String)) -> Result<String, String> {
    let Some(current) = super::hold::attached(project) else {
        return Err("the project checkout is on no branch (detached HEAD), so Moe will not merge there: switch it back to the base branch (git switch <branch>), keeping first any commit made there".into());
    };
    if let Some(base) = base
        && current != base
    {
        return Err(format!("the project checkout is on {current}, not on the base branch {base}; Moe will not merge elsewhere or switch your checkout. Ask the user to switch to {base} (or change the base branch)"));
    }
    if !git(project, &["status", "--porcelain"])?.is_empty() {
        return Err("the project checkout has uncommitted changes; commit or stash them first, Moe will not merge over them".into());
    }
    let head = git(project, &["rev-parse", "HEAD"])?;
    let target = if let Some(revision) = revision {
        let current_tip = git(project, &["rev-parse", "--verify", &format!("refs/heads/{branch}^{{commit}}")]).ok();
        if revision.base != head || current_tip.as_deref() != Some(revision.head.as_str()) {
            return Err(REFRESH_CONSEQUENCES.into());
        }
        revision.head.as_str()
    } else {
        branch
    };
    // A restart mid-integrate leaves the merge in without its gates having been checked.
    if git(project, &["merge-base", "--is-ancestor", target, "HEAD"]).is_ok() {
        return Err(format!("{branch} is already merged into {current}; gates not verified, check by hand"));
    }
    super::heavy::set_current_phase(super::heavy::Phase::Merging);
    // The base branch stays where it is until the gate passes (MOE-1180).
    let mut held = Held::take(project, &current, &head)?;
    let merge = held.merge(target);
    super::heavy::set_current_phase(super::heavy::Phase::Running { step: None });
    if let Err(e) = merge {
        let _ = git(project, &["merge", "--abort"]);
        return Err(format!("merge conflict: {e}"));
    }
    // Skip only on exact tree equality, and only if the base had not moved: the card branch already held the base HEAD (ADR 0043, amended by docs/adr/0094-a-gate-result-is-tied-to-the-tested-tree-and-an-integrate-whose-merge-has-that-tree-skips-its-gate-amends-adr-0043.md).
    let (ok, out) = if let Some(g) = gated
        && git(project, &["merge-base", "--is-ancestor", &head, target]).is_ok()
        && git(project, &["rev-parse", "HEAD^{tree}"]).is_ok_and(|t| t == g.tree)
    {
        let note = format!("gate do integrate pulada: árvore idêntica a {} que passou {}", g.tree, ago(crate::limits::now_secs() - g.at));
        crate::store::log_card("gate log", g.card, "gate", &note);
        (true, note)
    } else if let Some(why) = docs_only_merge(project, &head) {
        (true, format!("{DOCS_ONLY_SKIP}: o merge só muda documentação ({why}); nada a compilar nem testar (ADR 0106)"))
    } else {
        gates(project)
    };
    if !ok {
        // Gates run for minutes: undone only if the checkout is still exactly as the merge left it, and never over local edits.
        return Err(match held.undo() {
            Ok(()) => format!("gates failed after the merge (merge undone):\n{out}"),
            Err(why) => format!("gates failed after the merge, but {why}:\n{out}"),
        });
    }
    match held.land() {
        Ok(()) => Ok(out),
        // As when it moves before the merge: the card stays ready and is assessed against the new base.
        Err(NotLanded::Moved) => Err(REFRESH_CONSEQUENCES.into()),
        Err(NotLanded::Stuck(why)) => Err(format!("the gates passed, but {why}")),
    }
}

/// What a merge that went through leads to (card #631). The merge took the commit the report assessed; the card may have been reopened
/// or have grown since, and then it must not go to done: its worktree and its newer commits are still the worker's.
#[derive(Debug, PartialEq, Eq)]
pub enum Landing {
    /// Still ready and every commit of its branch is in the base: done.
    Done,
    /// Still ready, but its branch has commits the base lacks: the report is assessed again.
    TipMoved,
    /// The card left ready while the integrate ran (reopened): it stays where it is, with its worktree.
    Reopened,
}

pub fn landing(lane: &str, tip_in_base: bool) -> Landing {
    match (lane, tip_in_base) {
        ("ready", true) => Landing::Done,
        ("ready", false) => Landing::TipMoved,
        _ => Landing::Reopened,
    }
}

/// Whether every commit of `branch` is in the project checkout's HEAD (ancestry, not a name or a log line). Runs git: off the actor.
pub fn tip_in_base(project: &Path, branch: &str) -> bool {
    git(project, &["merge-base", "--is-ancestor", &format!("refs/heads/{branch}"), "HEAD"]).is_ok()
}

/// An integrate that hit a full disk and whose merge was undone: the card stays ready.
pub fn is_no_space_undone(e: &str) -> bool {
    e.starts_with("gates failed after the merge (merge undone)") && (e.contains(NO_SPACE) || e.contains(HOST_DOWN))
}

// ---- the host's half of an integrate (card #451, group integrate) ----

use std::path::PathBuf;

use moe_db::Card;

use crate::host::Host;
use super::{Refusal, resume};
use moe_proto::Reason;

/// The merge a ready card asks for, once the host agreed to it. It runs on a gate slot thread, never on the UI.
#[derive(Debug, Clone)]
pub struct IntegrateJob {
    pub card: i64,
    pub project: PathBuf,
    pub branch: String,
    pub worktree: Option<PathBuf>,
    pub revision: DiffRevision,
    /// The tree the card's own gate passed on, when it logged one.
    pub gated: Option<GatedTree>,
}

impl IntegrateJob {
    /// Merges the assessed commit and runs the gates on the result, on a gate slot (a few at once, in order), and
    /// waits for it without blocking the caller's thread: await it from the shell's `cx.spawn` or, later, from the
    /// host runtime (card #454). Refuses a dirty checkout or a changed revision.
    pub async fn run(self) -> Result<String, String> {
        // The gate config is read from the base checkout before the merge: after it the toml is the card's.
        let (card, rev) = (self.card, self.revision.head.clone());
        self.run_inner(move |project| {
            let config = integrate_gate_config(project, card, &rev);
            move |p: &Path| run_integrate_gates(p, &config)
        })
        .await
    }

    /// [`Self::run`] with the gates given (a test passes a slow one).
    pub async fn run_with(self, gates: impl FnOnce(&Path) -> (bool, String) + Send + 'static) -> Result<String, String> {
        self.run_inner(move |_| gates).await
    }

    async fn run_inner<G: FnOnce(&Path) -> (bool, String) + Send + 'static>(self, make_gates: impl FnOnce(&Path) -> G + Send + 'static) -> Result<String, String> {
        let id = self.card;
        // Card #822: an integrate goes first in Moe's gate line and in the machine-wide heavy queue.
        let task = super::heavy::HeavyTask::new(crate::task_queue::Priority::Integrate, Some(id), format!("integrate {id_code}", id_code = crate::store::code_of(id))).for_project(&self.project);
        let (project, rev, gated) = (self.project.clone(), self.revision.clone(), self.gated.clone());
        let task = task.proved_when(move || already_proved(&project, &rev.base, &rev.head, gated.as_ref()));
        let rx = super::run_in_heavy_slot(
            task,
            Some(super::slot_watchdog(&self.project, id)),
            None,
            move || {
                let note = super::waiting_for_slot_note();
                crate::store::log_card("gate log", id, "gate", &note);
            },
            move || {
                let base = base_branch(&self.project);
                let gates = make_gates(&self.project);
                let r = integrate_with_gated(&self.project, &self.branch, base.clone(), Some(&self.revision), self.gated.as_ref(), gates);
                let r = resolve_conflict_retry(r, &self.branch, self.worktree.as_deref(), base);
                if let Ok(note) = &r
                    && note.starts_with(DOCS_ONLY_SKIP)
                    && note.contains("só muda documentação")
                {
                    crate::store::log_card("gate log", id, "gate", note);
                }
                r
            },
        );
        rx.await.unwrap_or_else(|_| Err("integrate thread died before finishing".into()))
    }
}

/// The integrate gate: the whole suite, or with the fast lane on and a small, low-risk diff (ADR 0119) the card plan, limited to what the
/// diff can break, with the merge's first parent as its base (`MOE_GATE_BASE=HEAD^1`). Runs git on the gate slot thread, before the merge.
pub fn integrate_gate_config(project: &Path, card: i64, rev: &str) -> GateConfig {
    // Another machine gets no base for a merge (only a card gate's, ADR 0134's amendment): its integrate runs the whole suite.
    if super::environment(project).is_none()
        && super::fast_lane::enabled(project)
        && let Some(base) = base_branch(project)
    {
        match super::fast_lane::check(project, &base, rev) {
            Ok(size) => {
                let mut config = GateConfig::read(project, project);
                let (k, v) = super::fast_lane::BASE_ENV;
                config.extra_env.push((k, v.into()));
                crate::store::log_card("gate log", card, "gate", &format!("trilha rápida: a gate do integrate roda só o que o diff ({size}) pode quebrar (ADR 0119)"));
                return config;
            }
            Err(why) => tracing::info!(card, why, "normal lane: the integrate gate runs the whole suite"),
        }
    }
    GateConfig::read_integrate(project, project)
}

/// Why an integrate did not start.
#[derive(Debug, PartialEq)]
pub enum IntegrateRefusal {
    /// The answer for the caller, and the rule behind it.
    Said(Refusal),
    /// The pre-integrate consequences report is missing: the shell asks for it, and the caller retries when it appears.
    NeedsReport(Box<Card>, String),
}

/// One thing an issue lacks to go in.
#[derive(Debug, Clone, PartialEq)]
pub struct Missing {
    pub what: &'static str,
    pub reason: Reason,
    pub text: String,
}

/// What an integrate's end leads to. The shell runs the moves, the notices and the background cleanups.
#[derive(Debug, PartialEq)]
pub enum IntegrateOutcome {
    /// Merged and the gates pass on the whole: the card goes to done, then [`Host::integrated_cleanup`].
    Landed { adr_commits: usize },
    /// The base or the card branch moved: the report is recomputed (the card stays ready).
    RefreshReport,
    /// A full disk undid the merge: the card stays ready; the private target is dropped and the coordinator hears it.
    NoSpace { note: String },
    /// The card goes back to building with this note.
    SendBack { note: String },
    /// The merge landed but the card left ready while it ran (reopened): it stays in `lane`, keeps its worktree and lease, and its newer commits integrate later (card #631).
    Reopened { lane: String },
}

/// A worktree to remove after the card landed.
#[derive(Debug, PartialEq)]
pub struct Sweep {
    pub project: PathBuf,
    pub worktree: PathBuf,
    pub branch: String,
}

impl Host {
    /// Everything that keeps `card` from being integrated now, in the order it is refused by (MOE-1591, docs/state-machines/review.md). The one
    /// account of it: [`Self::integrate_check`] refuses by the first, and the batches, Autopilot and the screen ask the same.
    pub fn integrate_missing(&self, card: &Card) -> Vec<Missing> {
        let mut out = self.missing_besides_impact(card);
        if card.branch.is_some() && super::consequences::ready_diff_revision(card, &self.consequences).is_none() {
            let text = format!("card {} is waiting for its pre-integrate consequences report; Moe is computing it in the background. Try integrate again when it appears on the card.", crate::store::code_of(card.id));
            let at = out.iter().position(|m| !matches!(m.what, "bundle" | "lane" | "blocked" | "busy" | "branch")).unwrap_or(out.len());
            out.insert(at, Missing { what: "impact", reason: Reason::ReportPending, text });
        }
        out
    }

    /// [`Self::integrate_missing`] without the report of this very change, for who read its revision already.
    pub(super) fn missing_besides_impact(&self, card: &Card) -> Vec<Missing> {
        let (id, code) = (card.id, crate::store::code_of(card.id));
        let mut out = Vec::new();
        let mut lacks = |what, reason, text| out.push(Missing { what, reason, text });
        if let Some(pack) = card.pack_id.filter(|p| self.cached_card(*p).is_some_and(|k| k.lane != "done")) {
            lacks("bundle", Reason::CardInBundle, format!("card {code} is a member of bundle {pack_code}: members are not integrated alone. Integrate the bundle ({pack_code}); its completed members go to done with it", pack_code = crate::store::code_of(pack)));
        }
        if card.lane != "ready" {
            lacks("lane", Reason::CardWrongLane, format!("card {code} is in {}, not ready: only ready cards are integrated", card.lane));
        }
        if let Some(list) = super::blockers_list(id) {
            lacks("blocked", Reason::CardBlocked, format!("card {code} cannot be integrated while blocked by {list}"));
        }
        if self.integrating.is_some() {
            lacks("busy", Reason::IntegrateBusy, "another card is being integrated; merges are serial. Try again when it is done.".into());
        }
        if card.branch.is_none() {
            lacks("branch", Reason::NoBranch, "this card has no branch to merge".into());
        }
        let why = self.read_hold(card);
        if !why.is_empty() {
            let record = moe_core::consequences::read_record(&code, "<your decision>");
            lacks("read", Reason::NeedsRead, format!("card {code} is held until the orchestrator reads its diff ({}). Read it, then board_decide card={code} text \"{record}\"; integrate works after that.", why.join("; ")));
        }
        for (what, text) in self.review_lacks(id) {
            lacks(what, if what == "comments" { Reason::CommentsOpen } else { Reason::ReviewMissing }, text);
        }
        out
    }

    /// Why card `id` may not be integrated now, or what its integrate merges. Changes nothing: [`Self::request_integrate`] and the screen's
    /// button (card #1125) ask the same question.
    pub fn integrate_check(&self, id: i64) -> Result<(Card, String, DiffRevision), IntegrateRefusal> {
        let said = |reason, text: String| IntegrateRefusal::Said(Refusal::new(reason, text));
        let card = self.cached_card(id).ok_or_else(|| said(Reason::CardNotFound, "no such card".into()))?;
        if let Some(first) = self.integrate_missing(&card).into_iter().next() {
            return Err(if first.what == "impact" { IntegrateRefusal::NeedsReport(Box::new(card), first.text) } else { said(first.reason, first.text) });
        }
        // Nothing is missing, so both are there.
        let branch = card.branch.clone().ok_or_else(|| said(Reason::NoBranch, "this card has no branch to merge".into()))?;
        let revision = super::consequences::ready_diff_revision(&card, &self.consequences).ok_or_else(|| said(Reason::ReportPending, "the consequences report is gone".into()))?;
        Ok((card, branch, revision))
    }

    /// Decides whether card `id` may be integrated now and, if so, marks the host as merging (merges are serial).
    /// The pre-merge marker is written first: a crash mid-integrate is found from it and the checkout.
    /// `project` is the path the caller named (the merge, the notices and the sweep use it as given).
    pub fn request_integrate(&mut self, id: i64, project: &Path) -> Result<IntegrateJob, IntegrateRefusal> {
        let (card, branch, revision) = self.integrate_check(id)?;
        let gated = crate::store::read("events", |db| db.events(id)).and_then(|ev| gated_tree(id, &ev));
        self.integrating = Some(id);
        crate::store::log_card("gate log", id, "gate", &format!("{}base={} head={}", resume::INTEGRATE_STARTED, revision.base, revision.head));
        // Who shows it hears that it began: the next word is that it ended (MOE-1592).
        self.talk_changed(id);
        Ok(IntegrateJob { card: id, project: project.to_path_buf(), worktree: card.worktree.clone().map(PathBuf::from), branch, revision, gated })
    }

    /// Why a ready card waits for the orchestrator to read its diff (card #618); empty when it is common or already decided. The one gate
    /// Autopilot and the `integrate` tool both pass, on the desktop and in the daemon alike.
    pub fn read_hold(&self, card: &Card) -> Vec<String> {
        let report = self.consequences.resolved.get(&card.id).and_then(|rev| super::consequences::load(card.id, "diff").filter(|(key, _)| *key == rev.key())).map(|(_, r)| r);
        // A log that can not be read says nothing of what holds the card.
        match crate::store::read("events", |db| db.events(card.id)) {
            Some(events) => read_hold_for(report.as_ref(), &events, card.id),
            None => vec!["the card's log could not be read".into()],
        }
    }

    /// Applies an integrate's end to the host: the merge lock is released, the autopilot's disk watch is updated and
    /// the log says what happened. The ADR commits that waited for the checkout come back through [`Self::take_adr_commits`].
    pub fn integrated(&mut self, id: i64, project: &Path, r: Result<String, String>) -> IntegrateOutcome {
        self.integrating = None;
        crate::store::log_card("gate log", id, "gate", resume::INTEGRATE_FINISHED);
        // One that did not go in may stay where it was, and who shows it has to hear that it ended.
        self.talk_changed(id);
        let adr_commits = self.adr_deferred.len();
        match r {
            Ok(out) => {
                self.autopilot.nospace_free = None;
                crate::store::log_card("gate log", id, "gate", &format!("integrated: {}", short(&out, 1500)));
                IntegrateOutcome::Landed { adr_commits }
            }
            Err(e) if e == REFRESH_CONSEQUENCES => {
                crate::store::log_card("gate log", id, "gate", &e);
                IntegrateOutcome::RefreshReport
            }
            Err(e) => {
                crate::store::log_card("gate log", id, "gate", &format!("integration failed: {}", short(&e, 1500)));
                // A full disk is not a code error: only when the merge was undone (a left-in merge goes the normal way)
                // the card stays ready and Autopilot retries once there is room.
                if is_no_space_undone(&e) {
                    // Retry only once free space has grown past what it was at the failure.
                    self.autopilot.nospace_free = super::autopilot::integrate_free_bytes(project);
                    tracing::warn!(card = id, "integrate stopped: {}", short(&e, 200));
                    let note = if let Some(line) = e.lines().find(|l| l.starts_with(HOST_DOWN)) {
                        // shortcut: Autopilot tries again by the same rule as a full disk (when space here grows); its own probe when a machine is often down.
                        format!("{}: integrate of card {id_code} stopped (merge undone, card stays ready); check the machine and integrate again", short(line, 300), id_code = crate::store::code_of(id))
                    } else { format!("{NO_SPACE}: integrate of card {id_code} stopped (merge undone, card stays ready); free disk and integrate again. {}", short(e.lines().find(|l| l.starts_with(NO_SPACE)).unwrap_or(&e), 300), id_code = crate::store::code_of(id)) };
                    crate::store::log_card("no space note", id, "note", &note);
                    return IntegrateOutcome::NoSpace { note };
                }
                IntegrateOutcome::SendBack { note: format!("integration failed: {}", short(&e, 800)) }
            }
        }
    }

    /// A written ADR: committed right now off the actor, or kept for after the integrate that holds the checkout (ADR 0041). The
    /// decision reads `integrating` on the actor itself, so a stale view in the shell can never commit in the middle of a merge (card #513).
    /// Returns true when it was deferred.
    pub fn adr_written(&mut self, project: PathBuf, card: Option<i64>, commit: super::AdrCommit) -> bool {
        if super::adr::adr_decision(self.integrating) == super::adr::AdrDecision::Defer {
            self.adr_deferred.push((project, card, commit));
            return true;
        }
        spawn_adr_commit(project, card, commit);
        false
    }

    /// The ADR commits that waited behind the integrate: the checkout is free again.
    pub fn take_adr_commits(&mut self) -> Vec<(PathBuf, Option<i64>, super::AdrCommit)> {
        std::mem::take(&mut self.adr_deferred)
    }

    /// Runs the ADR commits that waited behind an integrate, on the Host (card #562, ADR 0067): each one on its own thread, off the actor,
    /// so the app and the daemon commit the same files. Draining the list is what makes it idempotent: a second end finds nothing to commit.
    /// Returns the threads, for a test to join; an end drops them.
    pub fn run_deferred_adr_commits(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        self.take_adr_commits().into_iter().filter_map(|(project, card, commit)| spawn_adr_commit(project, card, commit)).collect()
    }

    /// After the card reached done: its lease is released and its worktree is swept (by the shell, off the UI thread).
    pub fn integrated_cleanup(&mut self, id: i64, project: &Path) -> Option<Sweep> {
        let c = self.cached_card(id)?;
        crate::store::send("release", move |db| db.release(id));
        let worktree = PathBuf::from(c.worktree?);
        Some(Sweep { project: project.to_path_buf(), worktree, branch: c.branch.unwrap_or_default() })
    }
}

/// Commits one ADR on its own thread (retrying once on a lock); a failure is a note on the card, never a panic.
fn spawn_adr_commit(project: PathBuf, card: Option<i64>, commit: super::AdrCommit) -> Option<std::thread::JoinHandle<()>> {
    let spawned = std::thread::Builder::new().name("moe-adr-commit".into()).spawn(move || {
        if let Err(e) = super::adr::commit_adr_retrying(&project, &commit) {
            tracing::warn!(error = %e, "ADR commit failed");
            if let Some(c) = card {
                crate::store::log_card("adr note", c, "note", &format!("ADR commit failed, commit it by hand: {e}"));
            }
        }
    });
    spawned.map_err(|e| tracing::error!(error = %e, "ADR commit thread did not start")).ok()
}

/// How the Host runs the merge and the gates of an [`IntegrateJob`]: the real one is [`IntegrateJob::run`] (a gate slot thread); a test gives a gate it controls.
pub type IntegrateRunner = Box<dyn FnOnce(IntegrateJob) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send>> + Send>;

/// What an integrate's end tells the shell (card #511): it ended, repaint. The Host already decided and did the rest (the moves, the cleanups,
/// the report, and since card #562 the ADR commits): nothing is left that only a window can run.
#[derive(Default)]
pub struct IntegrateEnd {
    /// How many ADR commits the Host started at this end.
    pub adr_commits_started: usize,
}

impl Host {
    /// The whole of `integrate` on the actor (card #511, ADR 0051): the Host decides (refusals, the serial lock, the pre-merge marker), starts
    /// the merge and the gates on its runtime and answers at once. The end lands back as a mailbox message ([`Self::integrate_end`]); the shell
    /// hears it through [`crate::work::Done`] and a toast, and the UI never waits for it.
    /// `Err` is what the caller is told; a missing pre-integrate report is requested here and the caller retries when it appears.
    pub fn integrate_start(&mut self, id: i64, project: &Path) -> Result<String, Refusal> {
        self.integrate_start_with(id, project, Box::new(|job| Box::pin(job.run())))
    }

    /// [`Self::integrate_start`] with the runner given (a test passes a slow or a gated one).
    pub fn integrate_start_with(&mut self, id: i64, project: &Path, runner: IntegrateRunner) -> Result<String, Refusal> {
        let job = match self.request_integrate(id, project) {
            Ok(job) => job,
            Err(IntegrateRefusal::Said(e)) => return Err(e),
            Err(IntegrateRefusal::NeedsReport(card, msg)) => {
                self.consequences_before_integrate(&card, true);
                return Err(Refusal::new(Reason::ReportPending, msg));
            }
        };
        let Some(me) = self.mailbox.clone() else {
            // Nobody to land the end on: the lock is released at once, as the end would have.
            self.integrating = None;
            return Err(Refusal::new(Reason::Refused, "the host has no mailbox"));
        };
        let (branch, project) = (job.branch.clone(), job.project.clone());
        let branch_for_note = branch.clone();
        self.runtime
            .spawn(async move {
                let r = runner(job).await;
                // Read off the actor, after the merge: the branch may have grown while the gates ran (card #631).
                let tip = match r {
                    Ok(_) => {
                        let (p, br) = (project.clone(), branch.clone());
                        smol::unblock(move || tip_in_base(&p, &br)).await
                    }
                    Err(_) => true,
                };
                me.post_named("integrate_end", move |h| h.integrate_end(id, &project, r, tip));
            })
            .detach();
        Ok(format!("integrating card {id_code}: merging {branch_for_note} and running the gates; you will get a [moe] note", id_code = crate::store::code_of(id)))
    }

    /// An integrate ended (one actor message): the host applies it, then does what follows in the order the shell used to: the card moves, the
    /// autopilot hears a landing, the worktree and the private target are swept off the actor, a stale report is asked again, the orchestrator is
    /// told. The shell gets the ADR commits, the card moves and a toast, all parked.
    pub fn integrate_end(&mut self, id: i64, project: &Path, r: Result<String, String>, tip_in_base: bool) {
        let mut outcome = self.integrated(id, project, r);
        // A merge that landed is not the card's end if it was reopened or grew meanwhile: never done, never swept (card #631).
        if matches!(outcome, IntegrateOutcome::Landed { .. }) {
            let lane = self.cached_card(id).map_or_default(|c| c.lane);
            match landing(&lane, tip_in_base) {
                Landing::Done => {}
                Landing::TipMoved => outcome = IntegrateOutcome::RefreshReport,
                Landing::Reopened => outcome = IntegrateOutcome::Reopened { lane },
            }
        }
        let end = IntegrateEnd { adr_commits_started: self.run_deferred_adr_commits().len() };
        let mut toast = None;
        match outcome {
            IntegrateOutcome::Landed { .. } => {
                self.autopilot_landed(id, project);
                self.integrate_moves(id, "done", Some("merged and gates pass on the whole"));
                // A bundle lands as one: its completed members follow it to done, the others go back to the inbox (card #696).
                self.bundle_landed(id);
                if let Some(Sweep { project, worktree, branch }) = self.integrated_cleanup(id, project) {
                    self.runtime.spawn(async move { smol::unblock(move || { let _ = super::remove_worktree(&project, &worktree, &branch, id); }).await }).detach();
                }
                toast = Some(crate::agent_event::UiEffect::Integrated { card: id, landed: true, note: String::new() });
            }
            IntegrateOutcome::Reopened { lane } => {
                let note = format!("the integrate merged the earlier commits, but the card was reopened ({lane}) while it ran: it stays in {lane} with its worktree; its newer commits are not in the base yet and integrate when it is ready again");
                crate::store::log_card("gate log", id, "gate", &note);
                toast = Some(crate::agent_event::UiEffect::Integrated { card: id, landed: false, note });
            }
            IntegrateOutcome::RefreshReport => {
                if let Some(card) = self.cached_card(id) {
                    self.consequences_before_integrate(&card, false);
                }
            }
            IntegrateOutcome::NoSpace { note } => {
                // The private target is the biggest thing Moe owns here: drop it so the room comes back (ADR 0041), then tell the orchestrator.
                let (p, me) = (project.to_path_buf(), self.mailbox.clone());
                let (told, note2) = (project.to_path_buf(), note.clone());
                self.runtime
                    .spawn(async move {
                        smol::unblock(move || super::clean_integrate_target(&p)).await;
                        if let Some(me) = me {
                            me.post_named("integrate_no_space", move |h| h.park_coordinator_note(told, format!("[moe] {note2}")));
                        }
                    })
                    .detach();
                toast = Some(crate::agent_event::UiEffect::Integrated { card: id, landed: false, note });
            }
            IntegrateOutcome::SendBack { note } => {
                self.integrate_moves(id, "building", Some(&note));
                toast = Some(crate::agent_event::UiEffect::Integrated { card: id, landed: false, note });
            }
        }
        let mut done = self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        done.integrated.push(end);
        done.ui_effects.extend(toast);
        drop(done);
        self.changes.notify(crate::host::Change::Done);
    }

    /// The integrate's move of its card: the Host moves and plans, the shell runs what follows (parked).
    pub(super) fn integrate_moves(&mut self, id: i64, lane: &str, note: Option<&str>) {
        match self.move_card_planned(id, lane, note) {
            Ok(moved) => self.park_card_moved(moved),
            Err(e) => tracing::warn!(card = id, lane, error = %e, "integrate: the card was not moved"),
        }
    }

    /// A notice for a project's orchestrator (card #512: the Host queues and sends it itself).
    pub fn park_coordinator_note(&mut self, project: PathBuf, text: String) {
        self.notify_coordinator(&project, text, false);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn enospc_stops_integrate_only_when_the_merge_was_undone() {
        let full = format!("{NO_SPACE}: 1.0 GB livres (gates: x)");
        assert!(super::is_no_space_undone(&format!("gates failed after the merge (merge undone):\n{full}")));
        assert!(!super::is_no_space_undone(&format!("gates failed after the merge, but the checkout changed meanwhile so the merge abc was left in:\n{full}")));
        assert!(!super::is_no_space_undone("gates failed after the merge (merge undone):\nerror[E0308]"));
    }

    use super::*;

    fn sh(d: &Path, args: &[&str]) -> String {
        git(d, &[&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"], args].concat()).unwrap()
    }

    /// main with a file, and a `feat` branch with one more commit.
    fn repo(name: &str) -> moe_tmp::TempPath {
        let d = moe_tmp::TempPath::new(&format!("moe-integrate-{name}"), "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        sh(&d, &["init", "-q", "-b", "main"]);
        sh(&d, &["config", "user.name", "Test"]);
        sh(&d, &["config", "user.email", "test@example.invalid"]);
        sh(&d, &["config", "commit.gpgsign", "false"]);
        std::fs::write(d.join("a"), "a").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "a"]);
        sh(&d, &["checkout", "-qb", "feat"]);
        std::fs::write(d.join("b"), "b").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "b"]);
        sh(&d, &["checkout", "-q", "main"]);
        d
    }

    /// Card #839 (ADR 0119): with the fast lane on, a small diff gets the card plan with the merge's first parent as base; a big diff, or
    /// the lane off, the whole suite.
    #[test]
    fn the_fast_lane_picks_the_card_plan_for_a_small_diff_only() {
        let d = repo("fast-lane");
        super::super::set_base_branch(&d, "main");
        let plan = "gate_steps_on = true\ngate_steps = [[\"card: echo card\"]]\nintegrate_gate_steps = [[\"full: echo full\"]]\n";
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), plan).unwrap();
        let has_base = |c: &GateConfig| c.extra_env.iter().any(|(k, v)| *k == "MOE_GATE_BASE" && v == "HEAD^1");
        let off = integrate_gate_config(&d, 839, "feat");
        assert!(off.phase == super::super::gates::GatePhase::Integrate && !has_base(&off), "the lane is off by default");
        std::fs::write(d.join(".moe/worktree.toml"), format!("fast_lane = true\n{plan}")).unwrap();
        let fast = integrate_gate_config(&d, 839, "feat");
        assert!(fast.phase == super::super::gates::GatePhase::Card && has_base(&fast), "a one-line diff takes the fast lane");
        assert!(fast.plan.as_ref().is_some_and(|p| p.script().contains("echo card")), "the card plan runs");
        sh(&d, &["checkout", "-q", "feat"]);
        std::fs::write(d.join("b"), "x\n".repeat(200)).unwrap();
        sh(&d, &["commit", "-qam", "big"]);
        sh(&d, &["checkout", "-q", "main"]);
        let big = integrate_gate_config(&d, 839, "feat");
        assert!(big.phase == super::super::gates::GatePhase::Integrate && !has_base(&big), "a big diff runs the whole suite");
    }

    #[test]
    fn conflict_retry_decision() {
        let f = |n: &str, u: bool| (n.to_string(), u);
        assert_eq!(conflict_action(true, &[]), ConflictAction::Retry);
        assert_eq!(conflict_action(false, &[f("a.ftl", true)]), ConflictAction::Retry, "union only");
        assert_eq!(conflict_action(false, &[f("a.ftl", true), f("b.rs", false)]), ConflictAction::SendBack(vec!["b.rs".into()]));
        assert_eq!(conflict_action(false, &[]), ConflictAction::Retry, "git resolved it on its own");
    }

    #[test]
    fn updating_a_branch_names_real_conflicts_and_merges_the_rest() {
        let d = repo("update");
        // main and feat both change `a`: a real conflict.
        std::fs::write(d.join("a"), "main side").unwrap();
        sh(&d, &["commit", "-qam", "main a"]);
        sh(&d, &["checkout", "-q", "feat"]);
        std::fs::write(d.join("a"), "feat side").unwrap();
        sh(&d, &["commit", "-qam", "feat a"]);
        let e = update_branch(&d, "main").unwrap_err();
        assert!(e.contains("in: a"), "{e}");
        assert!(git(&d, &["status", "--porcelain"]).unwrap().is_empty(), "merge aborted");
        // A non-overlapping change merges cleanly.
        sh(&d, &["reset", "-q", "--hard", "HEAD~1"]);
        std::fs::write(d.join("c"), "c").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "feat c"]);
        update_branch(&d, "main").unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a")).unwrap(), "main side");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_merge_blocked_by_untracked_files_commits_nothing() {
        let d = repo("untracked");
        sh(&d, &["checkout", "-q", "main"]);
        std::fs::write(d.join("n"), "from main").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "main n"]);
        sh(&d, &["checkout", "-q", "feat"]);
        std::fs::write(d.join("n"), "stray").unwrap();
        let head = sh(&d, &["rev-parse", "HEAD"]);
        let e = update_branch(&d, "main").unwrap_err();
        assert!(e.contains("could not merge"), "{e}");
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), head, "no commit");
        assert_eq!(std::fs::read_to_string(d.join("n")).unwrap(), "stray");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn assessed_diff_cannot_merge_against_a_new_base() {
        let d = repo("assessed-base");
        let revision = DiffRevision::for_branches(&d, "main", "feat").unwrap();
        sh(&d, &["commit", "--allow-empty", "-qm", "new base"]);
        let head = sh(&d, &["rev-parse", "HEAD"]);
        let result = integrate_with(&d, "feat", Some("main".into()), Some(&revision), |_| panic!("stale assessment reached the gates"));
        assert_eq!(result.unwrap_err(), REFRESH_CONSEQUENCES);
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), head);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn assessed_diff_cannot_merge_a_new_card_tip() {
        let d = repo("assessed-tip");
        let revision = DiffRevision::for_branches(&d, "main", "feat").unwrap();
        sh(&d, &["checkout", "-q", "feat"]);
        sh(&d, &["commit", "--allow-empty", "-qm", "new tip"]);
        sh(&d, &["checkout", "-q", "main"]);
        let result = integrate_with(&d, "feat", Some("main".into()), Some(&revision), |_| panic!("stale assessment reached the gates"));
        assert_eq!(result.unwrap_err(), REFRESH_CONSEQUENCES);
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), revision.base);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn gated(d: &Path, rev: &str) -> GatedTree {
        GatedTree { card: 4, tree: sh(d, &["rev-parse", &format!("{rev}^{{tree}}")]), at: crate::limits::now_secs() - 120 }
    }

    #[test]
    fn a_merge_with_the_gated_tree_skips_the_second_gate() {
        let d = repo("skip");
        let g = gated(&d, "feat");
        assert!(already_proved(&d, "main", "feat", Some(&g)), "nothing left to run: it takes no slot");
        assert!(!already_proved(&d, "main", "feat", None) && !already_proved(&d, "main", "feat", Some(&gated(&d, "main"))), "no gate, or one of another tree");
        let out = integrate_with_gated(&d, "feat", Some("main".into()), None, Some(&g), |_| panic!("the gate must be skipped")).unwrap();
        assert!(out.contains(&format!("árvore idêntica a {}", g.tree)) && out.contains("há 2 min"), "{out}");
        assert_ne!(sh(&d, &["rev-parse", "HEAD"]), sh(&d, &["rev-parse", "feat"]), "the merge commit is still made");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A repo with a one-crate workspace, the real affected.py, and a `feat` branch that adds `files` (path, content).
    fn crate_repo(name: &str, files: &[(&str, &str)]) -> moe_tmp::TempPath {
        let d = moe_tmp::TempPath::new(&format!("moe-integrate-{name}"), "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("crates/x/src")).unwrap();
        std::fs::create_dir_all(d.join("scripts")).unwrap();
        std::fs::write(d.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/x\"]\nresolver = \"2\"\n").unwrap();
        std::fs::write(d.join("crates/x/Cargo.toml"), "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n").unwrap();
        std::fs::write(d.join("crates/x/src/lib.rs"), "").unwrap();
        std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/affected.py"), d.join("scripts/affected.py")).unwrap();
        sh(&d, &["init", "-q", "-b", "main"]);
        sh(&d, &["config", "user.name", "Test"]);
        sh(&d, &["config", "user.email", "test@example.invalid"]);
        sh(&d, &["config", "commit.gpgsign", "false"]);
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "base"]);
        sh(&d, &["checkout", "-qb", "feat"]);
        for (path, text) in files {
            std::fs::create_dir_all(d.join(path).parent().unwrap()).unwrap();
            std::fs::write(d.join(path), text).unwrap();
        }
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "feat"]);
        sh(&d, &["checkout", "-q", "main"]);
        d
    }

    #[test]
    fn a_merge_that_only_touches_design_or_docs_skips_the_integrate_gate() {
        let d = crate_repo("docs-only", &[("design/moe.figcraft", "{}"), ("docs/x.md", "x")]);
        let out = integrate_with(&d, "feat", Some("main".into()), None, |_| panic!("a docs-only merge must not run the gate")).unwrap();
        assert!(out.contains("só muda documentação"), "{out}");
        assert!(d.join("design/moe.figcraft").exists(), "the merge is kept");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_merge_mixing_docs_with_a_crate_still_runs_the_full_gate() {
        let d = crate_repo("docs-mixed", &[("docs/x.md", "x"), ("crates/x/src/lib.rs", "pub fn f() {}")]);
        let ran = std::cell::Cell::new(false);
        integrate_with(&d, "feat", Some("main".into()), None, |_| {
            ran.set(true);
            (true, "ok".into())
        })
        .unwrap();
        assert!(ran.get(), "docs plus crates/ runs the gate");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_docs_only_merge_with_a_failing_affected_script_runs_the_full_gate() {
        let d = crate_repo("docs-uncertain", &[("docs/x.md", "x")]);
        std::fs::remove_file(d.join("Cargo.toml")).unwrap();
        sh(&d, &["commit", "-qam", "no manifest"]);
        let ran = std::cell::Cell::new(false);
        integrate_with(&d, "feat", Some("main".into()), None, |_| {
            ran.set(true);
            (true, "ok".into())
        })
        .unwrap();
        assert!(ran.get(), "cargo metadata fails: uncertain means the whole gate");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn develop_ahead_of_the_gated_card_runs_the_gate() {
        let d = repo("ahead");
        let g = gated(&d, "feat");
        std::fs::write(d.join("c"), "c").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "develop moved"]);
        assert!(!already_proved(&d, "main", "feat", Some(&g)), "the merge is of files no gate saw together");
        let ran = std::cell::Cell::new(false);
        integrate_with_gated(&d, "feat", Some("main".into()), None, Some(&g), |_| {
            ran.set(true);
            (true, "ok".into())
        })
        .unwrap();
        assert!(ran.get(), "develop moved since the card's gate: the full gate runs");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gated_tree_comes_from_the_latest_gate_pass_line() {
        let ev = |at, text: &str| moe_db::CardEvent { id: at, card_id: 4, at, kind: "gate".into(), text: text.into(), ..Default::default() };
        assert_eq!(gated_tree(4, &[ev(1, "gates passed at a tree t1"), ev(2, "gates passed at b tree t2"), ev(3, "gates passed; clean-context review started")]), Some(GatedTree { card: 4, tree: "t2".into(), at: 2 }));
        assert_eq!(gated_tree(4, &[ev(1, "gates passed at a")]), None);
    }

    #[test]
    fn failed_gates_undo_the_merge_when_nothing_else_happened() {
        let d = repo("undo");
        let before = sh(&d, &["rev-parse", "HEAD"]);
        let e = integrate_with(&d, "feat", Some("main".into()), None, |_| (false, "red".into())).unwrap_err();
        assert!(e.contains("merge undone"), "{e}");
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_gates_keep_a_commit_made_after_the_merge() {
        let d = repo("keep");
        let e = integrate_with(&d, "feat", Some("main".into()), None, |p| {
            std::fs::write(p.join("adr"), "adr").unwrap();
            sh(p, &["add", "."]);
            sh(p, &["commit", "-qm", "adr"]);
            (false, "red".into())
        })
        .unwrap_err();
        assert!(e.contains("by hand"), "{e}");
        assert_eq!(sh(&d, &["log", "-1", "--format=%s"]), "adr", "the commit survives");
        assert!(d.join("b").exists(), "the merge was left in");
        assert_eq!(sh(&d, &["log", "-1", "--format=%s", "main"]), "a", "and the base branch has neither");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// MOE-1180: what others do to the checkout or the base branch during a gate that passes is never overwritten nor dropped.
    #[test]
    fn a_passed_gate_never_overwrites_what_happened_meanwhile() {
        let branch = |d: &Path| super::super::hold::attached(d);
        let run = |d: &Path, during: &dyn Fn(&Path)| {
            integrate_with(d, "feat", Some("main".into()), None, |p| {
                during(p);
                (true, "ok".into())
            })
        };
        // The base branch moved: the checkout is on it, and the card is assessed again.
        let d = repo("moved-in-gate");
        let r = run(&d, &|p| {
            let new = sh(p, &["commit-tree", "main^{tree}", "-p", "main", "-m", "theirs"]);
            sh(p, &["update-ref", "refs/heads/main", &new]);
        });
        assert_eq!(r.unwrap_err(), REFRESH_CONSEQUENCES);
        assert_eq!((branch(&d).as_deref(), sh(&d, &["log", "-1", "--format=%s"]).as_str()), (Some("main"), "theirs"));
        assert!(!d.join("b").exists() && sh(&d, &["status", "--porcelain"]).is_empty());
        // A commit on the detached HEAD: kept there, said, and not in the base branch; no other integrate starts on it.
        let d = repo("commit-in-gate");
        let base = sh(&d, &["rev-parse", "main"]);
        let e = run(&d, &|p| drop(sh(p, &["commit", "--allow-empty", "-qm", "mine"]))).unwrap_err();
        assert!(e.contains("the gates passed, but") && e.contains("git switch main"), "{e}");
        assert_eq!((branch(&d), sh(&d, &["log", "-1", "--format=%s"]).as_str(), sh(&d, &["rev-parse", "main"])), (None, "mine", base));
        assert!(run(&d, &|_| panic!("merged on a detached HEAD")).unwrap_err().contains("detached HEAD"));
        // An edit that is not committed stays, and the merge lands.
        let d = repo("edit-in-gate");
        run(&d, &|p| std::fs::write(p.join("a"), "edited").unwrap()).unwrap();
        assert_eq!((branch(&d).as_deref(), std::fs::read_to_string(d.join("a")).unwrap().as_str()), (Some("main"), "edited"));
        assert_eq!(sh(&d, &["log", "-1", "--format=%s", "main"]), "Merge branch 'feat'", "the message it has on the branch");
    }

    /// A gate that dies leaves the checkout on its branch too.
    #[test]
    fn a_gate_that_panics_leaves_the_checkout_on_its_branch() {
        let d = repo("panic");
        let base = sh(&d, &["rev-parse", "main"]);
        let dir = d.to_path_buf();
        assert!(std::panic::catch_unwind(move || integrate_with(&dir, "feat", Some("main".into()), None, |_| panic!("the gate died"))).is_err());
        assert_eq!((super::super::hold::checked_out(&d).as_deref(), sh(&d, &["rev-parse", "HEAD"])), (Some("main"), base));
    }

    #[test]
    fn failed_gates_never_overwrite_local_edits() {
        let d = repo("edits");
        let e = integrate_with(&d, "feat", Some("main".into()), None, |p| {
            std::fs::write(p.join("a"), "edited").unwrap();
            (false, "red".into())
        })
        .unwrap_err();
        assert!(e.contains("by hand") || e.contains("merge undone"), "{e}");
        assert_eq!(std::fs::read_to_string(d.join("a")).unwrap(), "edited", "--keep leaves the edit");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_already_merged_branch_is_refused() {
        let d = repo("merged");
        sh(&d, &["merge", "-q", "--no-ff", "--no-edit", "feat"]);
        let e = integrate_with(&d, "feat", Some("main".into()), None, |_| panic!("gates must not run")).unwrap_err();
        assert!(e.contains("already merged"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn job_for(d: &Path) -> IntegrateJob {
        let revision = DiffRevision { base: git(d, &["rev-parse", "HEAD"]).unwrap(), head: git(d, &["rev-parse", "feat"]).unwrap() };
        IntegrateJob { card: 4, project: d.to_path_buf(), branch: "feat".into(), worktree: None, revision, gated: None }
    }

    /// Card #451: integrate never blocks the UI. The merge and a slow gate run on a gate slot thread, the caller's
    /// thread (standing in for the UI) keeps answering while they run, and the result comes back when they end.
    #[test]
    fn a_slow_gate_does_not_block_the_caller() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("slow-gate");
        let host = Host::new();
        let job = job_for(&d);
        let (started, ran) = (std::time::Instant::now(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let ran2 = ran.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        host.runtime
            .spawn(async move {
                let r = job
                    .run_with(move |_| {
                        std::thread::sleep(std::time::Duration::from_millis(600));
                        ran2.store(true, std::sync::atomic::Ordering::SeqCst);
                        (true, "slow gates passed".into())
                    })
                    .await;
                tx.send(r).ok();
            })
            .detach();
        assert!(started.elapsed() < std::time::Duration::from_millis(300), "starting the integrate returns at once");
        // The "UI thread" keeps working while the gates run: many calls into the host, none of them waiting for the gate.
        let mut answers = 0;
        while rx.try_recv().is_err() && started.elapsed() < std::time::Duration::from_secs(30) {
            let _ = host.cached_card(404);
            answers += 1;
            std::thread::sleep(std::time::Duration::from_millis(5));
            if ran.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
        }
        assert!(answers > 10, "the caller stayed responsive while the gate ran ({answers} answers)");
        // The result arrives, and the merge is in.
        let r = rx.recv_timeout(std::time::Duration::from_secs(30)).expect("integrate finished");
        assert_eq!(r.as_deref(), Ok("slow gates passed"));
        assert!(d.join("b").exists(), "the card's work is merged into the base");
    }

    #[test]
    fn a_failing_gate_undoes_the_merge_through_the_job() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("job-fails");
        let job = job_for(&d);
        let r = smol::block_on(job.run_with(|_| (false, "boom".into())));
        assert!(r.unwrap_err().starts_with("gates failed after the merge (merge undone)"));
        assert!(!d.join("b").exists());
    }

    #[test]
    fn the_host_serialises_merges_and_maps_every_end_to_an_outcome() {
        let mut h = Host::new();
        let project = Path::new("/tmp/integrate-host");
        assert_eq!(h.request_integrate(404, project).unwrap_err(), IntegrateRefusal::Said(Refusal::new(Reason::CardNotFound, "no such card")));
        let mut card = Card { id: 31, project: "/tmp/integrate-host".into(), lane: "building".into(), branch: Some("moe/card-31".into()), ..Default::default() };
        h.put_card_in_cache(&card);
        let IntegrateRefusal::Said(e) = h.request_integrate(31, project).unwrap_err() else { panic!("a lane refusal says so") };
        assert!(e.contains("not ready"), "{e}");
        card.lane = "ready".into();
        h.put_card_in_cache(&card);
        // Ready but no assessed revision yet: the shell must ask for the report, and nothing is locked.
        assert!(matches!(h.request_integrate(31, project).unwrap_err(), IntegrateRefusal::NeedsReport(..)));
        assert_eq!(h.integrating, None);
        // Ends: the lock is always released.
        h.integrating = Some(31);
        h.adr_deferred = vec![];
        assert_eq!(h.integrated(31, project, Ok("fine".into())), IntegrateOutcome::Landed { adr_commits: 0 });
        assert_eq!(h.integrating, None);
        assert_eq!(h.integrated(31, project, Err(REFRESH_CONSEQUENCES.into())), IntegrateOutcome::RefreshReport);
        let full = format!("gates failed after the merge (merge undone):\n{NO_SPACE}: 1.0 GB livres (gates: x)");
        assert!(matches!(h.integrated(31, project, Err(full)), IntegrateOutcome::NoSpace { .. }));
        assert_eq!(h.integrated(31, project, Err("merge conflict: x".into())), IntegrateOutcome::SendBack { note: "integration failed: merge conflict: x".into() });
        // A merge in progress refuses a second one.
        h.integrating = Some(30);
        let IntegrateRefusal::Said(e) = h.request_integrate(31, project).unwrap_err() else { panic!("serial") };
        assert!(e.contains("another card is being integrated"), "{e}");
    }
    /// Card #502: the same, with the Host on its own thread. The shell asks the mailbox (as a handler would) while the gate runs,
    /// no answer waits for it, and the result comes back as a message the shell is handed (an Event), never as a return value
    /// the UI waits on. The gate runs on the Host's runtime, off the actor thread.
    #[test]
    fn integrate_on_the_actor_never_blocks_the_ui_and_the_result_arrives_by_event() {
        use crate::actor::HostActor;
        let _q = super::super::gates::queue_test_lock();
        let d = repo("actor-slow-gate");
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let job = job_for(&d);
        let (tx, rx) = std::sync::mpsc::channel();
        // Card #568: no clock. The fake gate is held on a channel until the test lets it go, so "the mailbox answers while the gate
        // runs" is proved by order: each read below returns while the gate is provably still held (the result cannot exist yet).
        let (release, held) = std::sync::mpsc::channel::<()>();
        // The shell's one message: "integrate this". The actor starts the job on its runtime and answers at once.
        h.test_call("integrate", move |host| {
            host.runtime
                .spawn(async move {
                    let r = job.run_with(move |_| {
                        held.recv().ok();
                        (true, "slow gates passed".into())
                    })
                    .await;
                    tx.send(r).ok();
                })
                .detach();
        })
        .unwrap();
        // The message returned with the gate still held. The shell asks the mailbox meanwhile; every answer comes back before the gate ends.
        for answer in 0..20 {
            h.test_read("ui keeps asking", |host| host.cached_card(404)).unwrap();
            assert!(rx.try_recv().is_err(), "the gate is still held after answer {answer}, so no result can have arrived");
        }
        release.send(()).unwrap();
        // The result is a message handed to the shell, as an Event would be.
        let result = rx.recv().expect("integrate finished");
        assert_eq!(result.as_deref(), Ok("slow gates passed"));
        assert!(d.join("b").exists(), "the card's work is merged into the base");
    }

    /// ADR 0043 on the actor: a gate result is tied to the HEAD it tested. An assessment made against another base, or another card
    /// tip, is refused with the refresh marker before any gate runs, and the checkout is left where it was.
    #[test]
    fn the_gate_is_tied_to_the_head_it_tested_through_the_actor() {
        use crate::actor::HostActor;
        let d = repo("actor-head");
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let revision = DiffRevision::for_branches(&d, "main", "feat").unwrap();
        sh(&d, &["commit", "--allow-empty", "-qm", "new base"]);
        let head = sh(&d, &["rev-parse", "HEAD"]);
        let dir = d.to_path_buf();
        let (r, was) = h
            .test_call("integrate stale", move |_| {
                let r = integrate_with(&dir, "feat", Some("main".into()), Some(&revision), |_| panic!("a stale assessment reached the gates"));
                (r, sh(&dir, &["rev-parse", "HEAD"]))
            })
            .unwrap();
        assert_eq!(r.unwrap_err(), REFRESH_CONSEQUENCES);
        assert_eq!(was, head, "nothing was merged");
    }

    #[test]
    fn landing_is_done_only_for_a_ready_card_whose_branch_is_in_the_base() {
        assert_eq!(landing("ready", true), Landing::Done);
        assert_eq!(landing("ready", false), Landing::TipMoved);
        for lane in ["building", "validating", "needs_you", "inbox", "done"] {
            assert_eq!(landing(lane, true), Landing::Reopened, "{lane}");
            assert_eq!(landing(lane, false), Landing::Reopened, "{lane}");
        }
    }

    /// Card #631, the whole path on real git: integrate, the landing sweeps the worktree, the card is reopened (the worktree comes back from its
    /// branch with every commit), a new commit, the gates' worktree exists, and the second integrate brings the new commit into the base.
    #[test]
    fn a_reopened_card_gets_its_worktree_back_and_its_new_commits_reach_the_base() {
        let d = repo("reopen-cycle");
        // A branch from before the codes: the card keeps it.
        let project = d.display().to_string();
        let (card, branch) = crate::store::with("test: card with an old branch", move |db| {
            let id = db.add_card(&moe_db::NewCard { project, title: "reopened".into(), ..Default::default() })?;
            let branch = format!("moe/card-{id}");
            db.lease(id, "sess-631", Some(&branch), None, std::time::Duration::from_secs(600))?;
            Ok((id, branch))
        })
        .unwrap();
        super::super::set_base_branch(&d, "main");
        sh(&d, &["branch", "-m", "feat", &branch]);
        // First integrate: lands.
        integrate_with(&d, &branch, Some("main".into()), None, |_| (true, "ok".into())).unwrap();
        assert!(tip_in_base(&d, &branch));
        // The landing swept the worktree (there is none); reopening recreates it from the branch.
        let wt = super::super::worktree_dir(&d, card);
        let _ = std::fs::remove_dir_all(&wt);
        assert!(super::super::recreate_worktree(&d, card, &wt).unwrap(), "created from the branch");
        assert!(wt.join("b").exists(), "the earlier commits are in it");
        assert!(!super::super::recreate_worktree(&d, card, &wt).unwrap(), "a second call finds it");
        // The worker's new commit: not in the base yet, so the card must not count as landed.
        std::fs::write(wt.join("new"), "n").unwrap();
        sh(&wt, &["add", "."]);
        sh(&wt, &["commit", "-qm", "new"]);
        assert!(!tip_in_base(&d, &branch), "new commits are not in the base");
        assert!(integrate_with(&d, &branch, Some("main".into()), None, |_| (true, "ok".into())).is_ok());
        assert!(d.join("new").exists(), "the new commit reached the base");
        assert!(tip_in_base(&d, &branch));
        let _ = super::super::remove_worktree(&d, &wt, &branch, card);
    }

    /// Card #631 through the actor: the card is reopened while its integrate runs. The merge lands, but the card stays in building,
    /// is not sent to done and its worktree is not swept.
    #[test]
    fn a_card_reopened_while_its_integrate_runs_stays_reopened() {
        use crate::actor::HostActor;
        let _q = super::super::gates::queue_test_lock();
        let d = repo("actor-reopened");
        let (id, card, revision) = ready_card(&d);
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
        let (started, release) = (std::sync::Arc::new(std::sync::Barrier::new(2)), std::sync::Arc::new(std::sync::Barrier::new(2)));
        let (s, r, project) = (started.clone(), release.clone(), d.to_path_buf());
        h.test_call("integrate", move |host| {
            host.put_card_in_cache(&card);
            host.consequences.resolved.insert(id, revision);
            host.integrate_start_with(id, &project, Box::new(move |job| Box::pin(job.run_with(move |_| {
                s.wait();
                r.wait();
                (true, "gates passed".into())
            }))))
        })
        .unwrap()
        .unwrap();
        started.wait();
        // The orchestrator reopens the card while the gates run.
        h.test_call("reopen", move |host| {
            let mut c = host.cached_card(id).unwrap();
            c.lane = "building".into();
            host.put_card_in_cache(&c);
        })
        .unwrap();
        release.wait();
        let done = wait_done(&h, &mut changes, |d| !d.integrated.is_empty());
        assert!(done.card_moves.iter().all(|m| m.card.lane != "done"), "the card is not moved to done: {:?}", done.card_moves.iter().map(|m| m.card.lane.clone()).collect::<Vec<_>>());
        assert_eq!(h.test_read("lane", move |host| host.cached_card(id).map(|c| c.lane)).unwrap().as_deref(), Some("building"));
        assert!(matches!(done.ui_effects.as_slice(), [crate::agent_event::UiEffect::Integrated { landed: false, .. }]));
    }

    // ---- card #511: the whole integrate on the actor ----

    /// A ready card the Host will agree to integrate: in the cache with its branch, the revision its check resolved and the report stored.
    fn ready_card(d: &Path) -> (i64, Card, DiffRevision) {
        ready_card_with(d, common_report())
    }

    /// A report no hold rule fires on (card #618): flagged not sensitive.
    fn common_report() -> moe_core::consequences::Report {
        moe_core::consequences::Report { sensitive: Some(false), ..Default::default() }
    }

    fn ready_card_with(d: &Path, report: moe_core::consequences::Report) -> (i64, Card, DiffRevision) {
        let id = crate::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: d.display().to_string(), title: "ready".into(), ..Default::default() })).expect("card added");
        let mut card = crate::store::with("test: card", |db| db.card(id)).expect("card");
        card.lane = "ready".into();
        card.branch = Some("feat".into());
        let revision = DiffRevision::for_branches(d, "main", "feat").unwrap();
        let (key, json) = (revision.key(), serde_json::to_string(&report).unwrap());
        crate::store::with("test: report", move |db| db.set_consequences(id, "diff", &key, &json)).expect("report stored");
        (id, card, revision)
    }

    fn wait_done(h: &crate::actor::HostHandle, changes: &mut futures::channel::mpsc::UnboundedReceiver<crate::host::Change>, until: impl Fn(&crate::work::Done) -> bool) -> crate::work::Done {
        use futures::StreamExt as _;
        loop {
            let Some(crate::host::Change::Done) = futures::executor::block_on(changes.next()) else { continue };
            let done = h.test_read("take", Host::take_done).unwrap();
            if until(&done) {
                return done;
            }
        }
    }

    /// The integrate runs on the actor: the message that starts it answers at once while the gate is still held, the actor keeps answering the
    /// UI, and the end (the card in `done`, the toast, the ADR commits) arrives by `Done`, never as a return value the UI waits on. The gate is
    /// held by a `std::sync::Barrier` the test passes, so the order is exact and nothing sleeps.
    #[test]
    fn integrate_starts_at_once_and_the_end_arrives_by_done() {
        use crate::actor::HostActor;
        let _q = super::super::gates::queue_test_lock();
        let d = repo("actor-done");
        let (id, card, revision) = ready_card(&d);
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let (g, project) = (gate.clone(), d.to_path_buf());
        let said = h
            .test_call("integrate", move |host| {
                host.put_card_in_cache(&card);
                host.consequences.resolved.insert(id, revision);
                host.integrate_start_with(id, &project, Box::new(move |job| Box::pin(job.run_with(move |_| {
                    g.wait();
                    (true, "gates passed".into())
                }))))
            })
            .unwrap();
        assert!(said.is_ok_and(|m| m.contains("integrating card")), "the Host agreed and started it");
        assert_eq!(h.snapshot().integrating, Some(id), "the merge lock is published");
        // The gate is held: the UI's questions are answered meanwhile, and the result has not arrived.
        assert_eq!(h.test_read("ui", move |host| host.cached_card(id).map(|c| c.lane)).unwrap().as_deref(), Some("ready"));
        assert!(h.test_read("take", Host::take_done).unwrap().integrated.is_empty(), "no end yet");
        gate.wait();
        let done = wait_done(&h, &mut changes, |d| !d.integrated.is_empty());
        assert_eq!(done.card_moves.last().map(|m| (m.card.id, m.card.lane.as_str())), Some((id, "done")));
        assert_eq!(done.ui_effects, [crate::agent_event::UiEffect::Integrated { card: id, landed: true, note: String::new() }]);
        assert_eq!(h.snapshot().integrating, None, "the lock is released");
        assert!(d.join("b").exists(), "the card's work is merged into the base");
    }

    /// ADR 0043 through the whole path: a gate result is tied to the HEAD it tested. The base moved after the report was made, so the gates never
    /// run, the checkout stays where it was, the card is not moved and the Host asks for the report again (the shell sees no move and no toast).
    #[test]
    fn a_gate_of_an_old_head_does_not_count_and_the_card_stays_ready() {
        use crate::actor::HostActor;
        let _q = super::super::gates::queue_test_lock();
        let d = repo("actor-stale");
        let (id, card, revision) = ready_card(&d);
        sh(&d, &["commit", "--allow-empty", "-qm", "the base moved"]);
        let head = sh(&d, &["rev-parse", "HEAD"]);
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
        let project = d.to_path_buf();
        h.test_call("integrate", move |host| {
            host.put_card_in_cache(&card);
            host.consequences.resolved.insert(id, revision);
            host.integrate_start_with(id, &project, Box::new(|job| Box::pin(job.run_with(|_| panic!("a gate of an old head reached the gates")))))
        })
        .unwrap()
        .unwrap();
        let done = wait_done(&h, &mut changes, |d| !d.integrated.is_empty());
        assert!(done.card_moves.iter().all(|m| m.card.lane == "ready") && done.ui_effects.is_empty(), "the card did not move and nothing was announced");
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), head, "nothing was merged");
        assert_eq!(h.snapshot().integrating, None);
    }

    /// ADR 0041: a full disk undoes the merge and drops the Moe-private integrate target so the room comes back; the Host does it off the actor
    /// and tells the orchestrator after it is gone.
    #[test]
    fn a_full_disk_drops_the_private_integrate_target_and_tells_the_orchestrator() {
        use crate::actor::HostActor;
        let d = repo("actor-nospace");
        let target = super::super::integrate_target_dir(&d);
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("big"), "x").unwrap();
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
        let (project, err) = (d.to_path_buf(), format!("gates failed after the merge (merge undone):\n{NO_SPACE}: 1.0 GB livres (gates: x)"));
        h.post(move |host| {
            // A coordinator mid-turn: the notice waits in its queue instead of going out.
            let mut s = crate::session::Session::new(2, moe_acp::AgentKind::Claude, project.clone(), moe_core::Level::default());
            s.role = "coordinator".into();
            s.key = "coord-512".into();
            s.running = true;
            host.sessions.push(s);
            host.integrating = Some(9);
            host.integrate_end(9, &project, Err(err), true);
        });
        // The end is parked in the actor's message; the note comes after the sweep, as a second message.
        let end = wait_done(&h, &mut changes, |d| !d.integrated.is_empty());
        assert!(matches!(end.ui_effects.as_slice(), [crate::agent_event::UiEffect::Integrated { landed: false, .. }]));
        assert!(end.card_moves.iter().all(|m| m.card.lane == "ready"), "a full disk leaves the card ready");
        // The notice is queued for the coordinator by the message that follows the sweep: there is no Change for it, so the test asks the
        // mailbox (a read answers after everything before it) until the queue holds it.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let told = loop {
            let q = h.test_read("queue", |host| host.coord_queue.get(&2).cloned().unwrap_or_default()).unwrap();
            if !q.is_empty() || std::time::Instant::now() > deadline {
                break q;
            }
            std::thread::yield_now();
        };
        assert!(!target.exists(), "the private target is gone before the orchestrator hears of it");
        assert!(told.first().is_some_and(|n| n.contains(NO_SPACE)), "{told:?}");
    }


    fn decide_read(id: i64, text: &str) {
        crate::store::log_card("test: decision", id, "decision", text);
        crate::store::flush();
    }

    /// Card #618: a sensitive card stays ready (refused with the way out) until the orchestrator's `leu o diff` record, then integrates.
    #[test]
    fn a_sensitive_card_is_held_until_the_orchestrator_records_that_it_read_the_diff() {
        use crate::actor::HostActor;
        let _q = super::super::gates::queue_test_lock();
        let d = repo("read-hold");
        let report = moe_core::consequences::Report { sensitive: Some(true), ..common_report() };
        let (id, card, revision) = ready_card_with(&d, report);
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
        let start = |h: &crate::actor::HostHandle| {
            let (card, revision, project) = (card.clone(), revision.clone(), d.to_path_buf());
            h.test_call("integrate", move |host| {
                host.put_card_in_cache(&card);
                host.consequences.resolved.insert(id, revision);
                host.integrate_start_with(id, &project, Box::new(|job| Box::pin(job.run_with(|_| (true, "gates passed".into())))))
            })
            .unwrap()
        };
        let refused = start(&h).expect_err("held");
        assert!(refused.contains("held until the orchestrator reads its diff") && refused.contains("sensitive") && refused.contains(&format!("leu o diff {id_code}:", id_code = crate::store::code_of(id))), "{refused}");
        assert_eq!(h.snapshot().integrating, None, "nothing started");
        decide_read(id, "decided to ship it");
        assert!(start(&h).is_err(), "free text is not the record");
        decide_read(id, &format!("leu o diff #{}: fine", id + 1));
        assert!(start(&h).is_err(), "a record for another card is not this card's");
        decide_read(id, &moe_core::consequences::read_record(&crate::store::code_of(id), "read it, the pairing check is intact"));
        assert!(start(&h).is_ok_and(|m| m.contains("integrating card")), "integrates after the decision");
        let done = wait_done(&h, &mut changes, |d| !d.integrated.is_empty());
        assert_eq!(done.card_moves.last().map(|m| (m.card.id, m.card.lane.as_str())), Some((id, "done")));
    }

    /// A decision made before the card last moved (sent back and made ready again) does not release it.
    #[test]
    fn a_read_record_older_than_the_last_move_does_not_count() {
        let ev = |id, kind: &str, text: &str| moe_db::CardEvent { id, card_id: 3, at: 0, kind: kind.into(), text: text.into(), ..Default::default() };
        let flagged = moe_core::consequences::Report { sensitive: Some(true), ..common_report() };
        let events = [ev(1, "decision", "leu o diff #3: ok"), ev(2, "move", "building → ready")];
        assert_eq!(read_hold_for(Some(&flagged), &events, 3), ["the report flags it sensitive"]);
        let events = [ev(1, "move", "building → ready"), ev(2, "decision", "leu o diff #3: ok")];
        assert_eq!(read_hold_for(Some(&flagged), &events, 3), Vec::<String>::new());
        assert_eq!(read_hold_for(Some(&common_report()), &[], 3), Vec::<String>::new(), "a common card needs no record");
        assert_eq!(read_hold_for(None, &events[..1], 3), ["there is no consequences report"], "no report: fail closed");

        // MOE-1323: the base moved, the report was written again and found the same diff common.
        let held = format!("{}: review 4/5", super::super::autopilot::READ_HOLD_NOTE);
        let mut events = vec![ev(1, "move", "validating → ready"), ev(2, "note", &held)];
        assert!(!read_hold_for(Some(&common_report()), &events, 3).is_empty(), "a better score is not a reading");
        // What only talks of the reading is not the record of one.
        events.push(ev(3, "decision", "Orquestrador: o diff já foi lido e está bom, falta um ok"));
        events.push(ev(4, "decision", "CONTINUA SEGURO: leu o diff #3: bom"));
        assert!(!read_hold_for(Some(&common_report()), &events, 3).is_empty());
        events.push(ev(5, "decision", "leu o diff #3: ok"));
        assert_eq!(read_hold_for(Some(&flagged), &events, 3), Vec::<String>::new());
        // Asked to hold after it was let go, and let go again.
        events.push(ev(6, "decision", "SEGURAR: falta o ok no texto novo"));
        assert_eq!(read_hold_for(Some(&common_report()), &events, 3), ["the log asks to hold it"]);
        events.push(ev(7, "decision", "leu o diff #3: ok, texto aprovado"));
        assert_eq!(read_hold_for(Some(&common_report()), &events, 3), Vec::<String>::new());
        // Sent back and made ready again: what was said of the diff before does not count.
        events.extend([ev(8, "move", "ready → building"), ev(9, "move", "building → ready")]);
        assert_eq!(read_hold_for(Some(&common_report()), &events, 3), Vec::<String>::new());
        assert_eq!(read_hold_for(Some(&common_report()), &[ev(1, "decision", "segurar até amanhã")], 3), ["the log asks to hold it"], "also a common card");
    }
}
