//! Ready cards integrate as a batch with one gate, split in halves on failure (card #971, ADR 0126). On only with `integrate_batch = N`
//! in `.moe/worktree.toml`; with the key absent every card takes the path in [`super::integrate`], untouched.
//!
//! The first step closes its list of cards only when it gets the gate slot (card #979): whoever became ready while it waited joins
//! ([`Host::batch_join`]). A ready card waits a little for another one that only misses its review ([`Host::batch_waits`]), and gives the
//! slot back when it wins it at such a moment: the slot often opens because that other card's gate just passed.
//!
//! A batch is a chain of steps: the whole batch first, then, after a failed gate, its halves, depth first, one at a time. Each step is one
//! [`BatchJob`] on a gate slot (merges, one gate, undo on failure) and one actor message that applies its [`BatchReport`]. The pending
//! halves live only here: a restart leaves the cards ready and Autopilot forms the batch again. What survives a restart is the pre-merge
//! marker of the step that was running ([`super::resume::pending_batch`]).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use moe_db::Card;

use super::consequences::DiffRevision;
use super::hold::{Held, NotLanded};
use super::integrate::{already_proved, docs_only_merge, gated_tree, landing, tip_in_base, GatedTree, IntegrateEnd, Landing, Sweep};
use super::{base_branch, git, resume, run_integrate_gates, short, GateConfig, HOST_DOWN, NO_SPACE};
use crate::agent_event::UiEffect;
use crate::host::Host;

/// At most this many cards in one batch, whatever the file says.
pub const MAX_BATCH: usize = 5;

/// Start of the log line of a card that left a batch and from now on integrates alone, until it changes lane.
pub const LEFT_BATCH: &str = "saiu do lote: ";

/// How long a ready card waits for others that are about to be ready.
pub const JOIN_WAIT: Duration = Duration::from_mins(10);

/// The gate of a step, given by a test; the app runs the project's.
pub type BatchGate = Arc<dyn Fn(&Path) -> (bool, String) + Send + Sync>;

/// How many cards one batch may take (`integrate_batch`, read from the base checkout). 1 is off.
pub fn batch_limit(project: &Path) -> usize {
    super::worktree::worktree_scripts(project).and_then(|s| s.integrate_batch).map_or(1, |n| (n as usize).clamp(1, MAX_BATCH))
}

/// The first path of `files` (a `git diff --name-only`) that makes its card integrate alone: it changes how things are built, checked or
/// stored for everyone.
pub fn alone_path(files: &str) -> Option<&str> {
    let dirs = [".moe/", ".github/", ".config/", "scripts/", "migrations/"];
    files.lines().find(|path| {
        let name = path.rsplit('/').next().unwrap_or(path);
        name == "rust-toolchain" || name == "rust-toolchain.toml" || dirs.iter().any(|d| path.starts_with(d) || path.contains(&format!("/{d}")))
    })
}

/// Whether the log says this card left a batch since it last changed lane.
pub fn stays_alone(events: &[moe_db::CardEvent]) -> bool {
    let moved = events.iter().filter(|e| e.kind == "move").map(|e| e.id).max().unwrap_or(0);
    events.iter().any(|e| e.id > moved && e.kind == "gate" && e.text.starts_with(LEFT_BATCH))
}

/// The marker of a step (what a restart undoes) and the line people read, on every card of it.
fn log_step(base: &str, members: &[(i64, String)]) {
    let marker = format!("{}base={base} batch={}", resume::INTEGRATE_STARTED, members.iter().map(|(id, head)| format!("{id}:{head}")).collect::<Vec<_>>().join(","));
    let ids: Vec<i64> = members.iter().map(|m| m.0).collect();
    for &id in &ids {
        crate::store::log_card("gate log", id, "gate", &marker);
        if ids.len() > 1 {
            crate::store::log_card("gate log", id, "gate", &format!("lote de {}: {}", ids.len(), list(&ids)));
        }
    }
}

fn list(ids: &[i64]) -> String {
    ids.iter().map(crate::store::code_of).collect::<Vec<_>>().join(", ")
}

#[derive(Debug, Clone)]
pub struct BatchMember {
    pub card: i64,
    pub branch: String,
    /// The assessed commit: the one merged.
    pub head: String,
    /// The tree the card's own gate passed on (used only when one card is merged).
    pub gated: Option<GatedTree>,
}

/// The cards that join the first step; None: give the slot back and wait for one that is almost ready.
type JoinFn = Box<dyn FnOnce() -> Option<Vec<BatchMember>> + Send>;

/// One step of a batch: these cards, merged in order on `base`, then one gate.
pub struct BatchJob {
    pub project: PathBuf,
    /// The commit the checkout must be at before the first merge.
    pub base: String,
    pub members: Vec<BatchMember>,
    gate: Option<BatchGate>,
    /// Asked once the slot is won, on the first step only: the cards that became ready meanwhile.
    join: Option<JoinFn>,
}

/// Why a member was not part of the gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Left {
    /// It integrates alone later.
    Alone(String),
    /// Its branch moved since the report: the report is computed again.
    Stale,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StepEnd {
    /// Every merged card with whether all of its branch is in the base; `head` is the base the next step starts from.
    Passed { merged: Vec<(i64, bool)>, head: String, note: String },
    /// The gate failed and every merge of the step was undone.
    Failed { merged: Vec<i64>, out: String },
    /// The merges are still in the checkout and nobody confirmed them: a person looks.
    LeftIn { merged: Vec<i64>, why: String },
    /// Nothing landed: the checkout or its branch is not what the step expects. `stale`: it is at another commit.
    Aborted { why: String, stale: bool },
    /// No card was left to merge.
    Nothing,
}

#[derive(Debug)]
pub struct BatchReport {
    /// Every card the step's marker names.
    pub cards: Vec<i64>,
    pub left: Vec<(i64, Left)>,
    pub end: StepEnd,
    /// Seconds the gate ran.
    pub secs: u64,
}

/// The gate of a step: the whole suite, or, when every card is fast lane (ADR 0119), the card plan against the batch's base commit.
pub fn batch_gate_config(project: &Path, base: &str, members: &[BatchMember]) -> GateConfig {
    if super::environment(project).is_none() && super::fast_lane::enabled(project) && members.iter().all(|m| super::fast_lane::check(project, base, &m.head).is_ok()) {
        let mut config = GateConfig::read(project, project);
        config.extra_env.push((super::fast_lane::BASE_ENV.0, base.into()));
        for m in members {
            crate::store::log_card("gate log", m.card, "gate", "trilha rápida: todos os cards do lote são pequenos; a gate roda só o que o lote pode quebrar (ADR 0119)");
        }
        return config;
    }
    GateConfig::read_integrate(project, project)
}

fn cards_of(members: &[BatchMember]) -> Vec<i64> {
    members.iter().map(|m| m.card).collect()
}

impl BatchJob {
    /// Runs the step on a gate slot and waits for it without blocking the caller's thread.
    pub async fn run(self) -> BatchReport {
        let cards: Vec<i64> = self.members.iter().map(|m| m.card).collect();
        let lead = cards.first().copied().unwrap_or_default();
        let task = super::heavy::HeavyTask::new(crate::task_queue::Priority::Integrate, Some(lead), format!("integrate {}", list(&cards))).for_project(&self.project);
        let (project, base, only) = (self.project.clone(), self.base.clone(), self.members.first().filter(|_| cards.len() == 1).cloned());
        let task = task.proved_when(move || only.is_some_and(|m| already_proved(&project, &base, &m.head, m.gated.as_ref())));
        let waiting = cards.clone();
        let rx = super::run_in_heavy_slot(
            task,
            Some(super::slot_watchdog(&self.project, lead)),
            None,
            move || {
                let note = super::waiting_for_slot_note();
                for id in &waiting {
                    crate::store::log_card("gate log", *id, "gate", &note);
                }
            },
            move || self.merge_and_gate(),
        );
        rx.await.unwrap_or_else(|_| BatchReport { cards: cards.clone(), left: vec![], end: StepEnd::LeftIn { merged: cards, why: "the integrate thread died before finishing; check the project checkout".into() }, secs: 0 })
    }

    fn merge_and_gate(mut self) -> BatchReport {
        if let Some(join) = self.join.take().filter(|_| !self.lead_goes_alone()) {
            let Some(joined) = join() else {
                return BatchReport { cards: self.members.iter().map(|m| m.card).collect(), left: vec![], end: StepEnd::Nothing, secs: 0 };
            };
            self.members.extend(joined);
        }
        let cards = self.members.iter().map(|m| m.card).collect();
        let mut report = BatchReport { cards, left: vec![], end: StepEnd::Nothing, secs: 0 };
        report.end = self.step(&mut report.left, &mut report.secs);
        report
    }

    /// A lone card that changes how things are built takes nobody with it, nor does one with nothing left to run.
    fn lead_goes_alone(&self) -> bool {
        let [only] = self.members.as_slice() else { return false };
        already_proved(&self.project, &self.base, &only.head, only.gated.as_ref()) || git(&self.project, &["diff", "--name-only", &format!("{}...{}", self.base, only.head)]).map_or(true, |files| alone_path(&files).is_some())
    }

    fn step(&self, left: &mut Vec<(i64, Left)>, secs: &mut u64) -> StepEnd {
        let project = self.project.as_path();
        let aborted = |why: String| StepEnd::Aborted { why, stale: false };
        let Some(current) = super::hold::attached(project) else {
            return aborted("the project checkout is on no branch (detached HEAD)".into());
        };
        if let Some(base) = base_branch(project)
            && current != base
        {
            return aborted(format!("the project checkout is on {current}, not on the base branch {base}"));
        }
        match git(project, &["status", "--porcelain"]) {
            Ok(s) if s.is_empty() => {}
            Ok(_) => return aborted("the project checkout has uncommitted changes".into()),
            Err(e) => return aborted(e),
        }
        match git(project, &["rev-parse", "HEAD"]) {
            Ok(h) if h == self.base => {}
            Ok(_) => return StepEnd::Aborted { why: "the base moved since the batch was formed".into(), stale: true },
            Err(e) => return aborted(e),
        }
        let mut members = Vec::new();
        for m in &self.members {
            let tip = git(project, &["rev-parse", "--verify", &format!("refs/heads/{}^{{commit}}", m.branch)]).ok();
            if tip.as_deref() != Some(m.head.as_str()) {
                left.push((m.card, Left::Stale));
            } else if git(project, &["merge-base", "--is-ancestor", &m.head, "HEAD"]).is_ok() {
                left.push((m.card, Left::Alone("o branch já está na base".into())));
            } else if self.members.len() > 1
                && let Some(path) = git(project, &["diff", "--name-only", &format!("{}...{}", self.base, m.head)]).ok().as_deref().and_then(alone_path)
            {
                left.push((m.card, Left::Alone(format!("mexe em {path}"))));
            } else {
                members.push(m.clone());
            }
        }
        if members.is_empty() {
            return StepEnd::Nothing;
        }
        // The gate is read from the base checkout before the merges: after them the toml is the cards'.
        let config = self.gate.is_none().then(|| batch_gate_config(project, &self.base, &members));
        // The marker is on disk before the first merge: a restart undoes what follows.
        crate::store::flush();
        super::heavy::set_current_phase(super::heavy::Phase::Merging);
        // The base branch stays where it is until the gate passes (MOE-1180).
        let mut held = match Held::take(project, &current, &self.base) {
            Ok(held) => held,
            Err(e) => return aborted(e),
        };
        let mut merged: Vec<BatchMember> = Vec::new();
        for m in members {
            let Err(e) = held.merge(&m.head) else {
                merged.push(m);
                continue;
            };
            let _ = git(project, &["merge", "--abort"]);
            if git(project, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_ok() {
                return StepEnd::LeftIn { merged: merged.iter().map(|k| k.card).chain([m.card]).collect(), why: format!("a conflicted merge could not be aborted: {e}") };
            }
            tracing::info!(card = m.card, error = %e, "batch: the card does not merge; it leaves the batch");
            left.push((m.card, Left::Alone(format!("conflito de merge ({})", short(&e, 200)))));
        }
        super::heavy::set_current_phase(super::heavy::Phase::Running { step: None });
        let ids = cards_of(&merged);
        if merged.is_empty() {
            return held.undo().map_or_else(|why| StepEnd::LeftIn { merged: cards_of(&self.members), why }, |()| StepEnd::Nothing);
        }
        let head = match git(project, &["rev-parse", "HEAD"]) {
            Ok(h) => h,
            Err(e) => return StepEnd::LeftIn { merged: ids, why: e },
        };
        let passed = |held: Held, note: String| match held.land() {
            Ok(()) => StepEnd::Passed { merged: merged.iter().map(|m| (m.card, tip_in_base(project, &m.branch))).collect(), head: head.clone(), note },
            Err(NotLanded::Moved) => StepEnd::Aborted { why: "the base moved during the gate, so the merges were undone".into(), stale: true },
            Err(NotLanded::Stuck(why)) => StepEnd::LeftIn { merged: cards_of(&merged), why: format!("the gates passed, but {why}") },
        };
        // A lone card keeps today's skips (ADR 0094); docs only needs no gate either way (ADR 0106).
        if let [only] = merged.as_slice()
            && let Some(g) = &only.gated
            && git(project, &["merge-base", "--is-ancestor", &self.base, &only.head]).is_ok()
            && git(project, &["rev-parse", "HEAD^{tree}"]).is_ok_and(|t| t == g.tree)
        {
            return passed(held, format!("gate do integrate pulada: árvore idêntica a {} que já passou", g.tree));
        }
        if let Some(why) = docs_only_merge(project, &self.base) {
            return passed(held, format!("gate do integrate pulada: o merge só muda documentação ({why}); nada a compilar nem testar (ADR 0106)"));
        }
        let started = std::time::Instant::now();
        let (ok, out) = match (&self.gate, &config) {
            (Some(gate), _) => gate(project),
            (None, Some(config)) => run_integrate_gates(project, config),
            (None, None) => (false, "no gate configuration".into()),
        };
        *secs = started.elapsed().as_secs();
        if ok {
            return passed(held, out);
        }
        match held.undo() {
            Ok(()) => StepEnd::Failed { merged: ids, out },
            Err(why) => StepEnd::LeftIn { merged: ids, why: format!("gates failed after the merges, but {why}:\n{out}") },
        }
    }
}

/// A batch in progress: what is left to run and what each card was assessed at.
pub struct BatchRun {
    project: PathBuf,
    /// The halves waiting, next first.
    queue: VecDeque<Vec<i64>>,
    /// The commit the next step starts from: the base, then what the steps that passed left.
    expect: String,
    revs: HashMap<i64, DiffRevision>,
    /// Cards of the batch not settled yet: they count as being integrated.
    pub pending: Vec<i64>,
    gate: Option<BatchGate>,
}

impl Host {
    /// Whether card `id` is being integrated now, alone or in a batch.
    pub fn is_integrating(&self, id: i64) -> bool {
        self.integrating == Some(id) || self.batch.as_ref().is_some_and(|b| b.pending.contains(&id))
    }

    /// The checks of [`Host::request_integrate`] without the lock: the assessed revision of a card that could integrate now.
    fn batch_eligible(&self, card: &Card) -> Option<DiffRevision> {
        let in_bundle = card.pack_id.is_some_and(|p| self.cached_card(p).is_some_and(|k| k.lane != "done"));
        if card.lane != "ready" || card.branch.is_none() || in_bundle || super::blockers_list(card.id).is_some() {
            return None;
        }
        let revision = super::consequences::ready_diff_revision(card, &self.consequences)?;
        self.read_hold(card).is_empty().then_some(revision)
    }

    /// The assessed revision of card `id` when it may share a batch.
    fn batch_joins(&self, id: i64) -> Option<DiffRevision> {
        let rev = self.cached_card(id).filter(|c| !c.urgent).and_then(|c| self.batch_eligible(&c))?;
        let alone = crate::store::read("events", |db| db.events(id)).is_some_and(|ev| stays_alone(&ev));
        (!alone).then_some(rev)
    }

    /// Whether `lead`, ready to integrate now, waits before it queues for the slot. Not while a gate runs: it queues at once then, and the
    /// others join it when its turn comes.
    pub fn batch_waits(&mut self, lead: i64, cards: &[Card], max: usize) -> bool {
        self.autopilot.join_wait.retain(|id, _| *id == lead || self.cards_by_id.get(id).is_some_and(|c| c.lane == "ready"));
        max > 1 && super::gates_running() == 0 && self.batch_joins(lead).is_some() && self.waits_for_another(lead, cards)
    }

    /// Whether another card of the project (`cards`) is about to be ready: in review (its gate passed), or just ready and its report is
    /// being made. At most [`JOIN_WAIT`] for each lead, counted from its first wait.
    fn waits_for_another(&mut self, lead: i64, cards: &[Card]) -> bool {
        let coming = |c: &Card| match c.lane.as_str() {
            "validating" => self.card_flags.get(&c.id).is_some_and(|f| f.1),
            "ready" => c.branch.is_some() && super::blockers_list(c.id).is_none() && super::consequences::ready_diff_revision(c, &self.consequences).is_none(),
            _ => false,
        };
        let Some(next) = cards.iter().find(|c| c.id != lead && !c.urgent && coming(c)).map(|c| c.id) else { return false };
        let since = *self.autopilot.join_wait.entry(lead).or_insert_with(|| {
            crate::store::log_card("gate log", lead, "gate", &format!("espera até {} min para integrar junto com o {next_code}, que está quase pronto", JOIN_WAIT.as_secs() / 60, next_code = crate::store::code_of(next)));
            Instant::now()
        });
        since.elapsed() < JOIN_WAIT
    }

    /// The first step won its slot: the ready cards that may join it, up to `max` in all. The marker is written again on every member,
    /// so a restart finds the whole list. None when a lone card should give the slot back and wait ([`Self::waits_for_another`]): Autopilot
    /// starts it again.
    fn batch_join(&mut self, max: usize) -> Option<Vec<BatchMember>> {
        let Some(run) = &self.batch else { return Some(vec![]) };
        let (key, base, inside) = (super::project_key(&run.project), run.expect.clone(), run.pending.clone());
        let mut others: Vec<Card> = self.cards_by_id.values().filter(|c| c.project == key && !inside.contains(&c.id)).cloned().collect();
        others.sort_unstable_by_key(|c| c.id);
        let ready: Vec<i64> = others.iter().filter(|c| c.lane == "ready").map(|c| c.id).collect();
        let joined: Vec<(i64, DiffRevision)> = ready.into_iter().filter_map(|id| Some((id, self.batch_joins(id)?))).filter(|(_, rev)| rev.base == base).take(max.min(MAX_BATCH).saturating_sub(inside.len())).collect();
        if joined.is_empty() {
            let alone = if let [lead] = inside[..] { self.waits_for_another(lead, &others) } else { false };
            return (!alone).then(Vec::new);
        }
        tracing::info!(cards = ?joined.iter().map(|j| j.0).collect::<Vec<_>>(), "batch: cards that became ready while it waited join it");
        let ids: Vec<i64> = joined.iter().map(|j| j.0).collect();
        if let Some(run) = &mut self.batch {
            run.pending.extend(&ids);
            run.revs.extend(joined);
        }
        let new = self.members_of(ids);
        let all: Vec<(i64, String)> = inside.iter().filter_map(|id| Some((*id, self.batch.as_ref()?.revs.get(id)?.head.clone()))).chain(new.iter().map(|m| (m.card, m.head.clone()))).collect();
        log_step(&base, &all);
        Some(new)
    }

    /// Starts a batch of up to `max` cards, `lead` (what would integrate alone now) first and then `others` in their order; one card is
    /// enough, others may join while it waits for its slot. None when the lead goes alone: the caller then integrates it as usual.
    pub fn integrate_batch_start(&mut self, lead: i64, others: &[i64], project: &Path, max: usize, gate: Option<BatchGate>) -> Option<String> {
        if max < 2 || self.integrating.is_some() {
            return None;
        }
        let mut revs: HashMap<i64, DiffRevision> = HashMap::new();
        let mut ids = Vec::new();
        for &id in std::iter::once(&lead).chain(others.iter().filter(|id| **id != lead)) {
            if ids.len() >= max.min(MAX_BATCH) {
                break;
            }
            match self.batch_joins(id).filter(|rev| revs.values().all(|r| r.base == rev.base)) {
                Some(rev) => {
                    revs.insert(id, rev);
                    ids.push(id);
                }
                None if id == lead => return None,
                None => {}
            }
        }
        let expect = revs.get(&lead)?.base.clone();
        self.batch = Some(BatchRun { project: project.to_path_buf(), queue: VecDeque::new(), expect, revs, pending: ids.clone(), gate });
        if !self.start_step(ids.clone(), Some(max)) {
            self.batch = None;
            return None;
        }
        Some(format!("integrating a batch of {}: {}", ids.len(), list(&ids)))
    }

    /// The cards of `ids` that can still go, as the step merges them; the others are settled.
    fn members_of(&mut self, ids: Vec<i64>) -> Vec<BatchMember> {
        let mut members = Vec::new();
        for id in ids {
            let card = self.cached_card(id).filter(|c| c.lane == "ready" && super::blockers_list(id).is_none() && self.read_hold(c).is_empty());
            let head = self.batch.as_ref().and_then(|b| b.revs.get(&id)).map(|r| r.head.clone());
            if let (Some(branch), Some(head)) = (card.and_then(|c| c.branch), head) {
                let gated = crate::store::read("events", |db| db.events(id)).and_then(|ev| gated_tree(id, &ev));
                members.push(BatchMember { card: id, branch, head, gated });
            } else {
                crate::store::log_card("gate log", id, "gate", "fora deste lote: o card não está mais pronto para integrar");
                self.settle(id);
            }
        }
        members
    }

    /// Writes the marker of a step and starts it. `open`: others may join when it wins its slot, up to that many in all. False when none
    /// of its cards can go anymore (or there is nobody to land the end on).
    fn start_step(&mut self, ids: Vec<i64>, open: Option<usize>) -> bool {
        let Some(run) = &self.batch else { return false };
        let (project, base, gate) = (run.project.clone(), run.expect.clone(), run.gate.clone());
        let members = self.members_of(ids);
        let (Some(first), Some(me)) = (members.first().map(|m| m.card), self.mailbox.clone()) else { return false };
        self.integrating = Some(first);
        log_step(&base, &members.iter().map(|m| (m.card, m.head.clone())).collect::<Vec<_>>());
        let join = open.map(|max| {
            let me = me.clone();
            // On the slot's own thread, never the actor's. No answer (Moe is closing): the step goes with the cards it has.
            Box::new(move || {
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                me.post_named("batch_join", move |h| {
                    let _ = tx.send(h.batch_join(max));
                });
                rx.recv().unwrap_or_else(|_| Some(vec![]))
            }) as JoinFn
        });
        let job = BatchJob { project, base, members, gate, join };
        self.runtime
            .spawn(async move {
                let report = job.run().await;
                me.post_named("integrate_batch_end", move |h| h.integrate_batch_end(report));
            })
            .detach();
        true
    }

    /// A card of the running batch is decided: it no longer counts as being integrated.
    fn settle(&mut self, id: i64) {
        if let Some(b) = &mut self.batch {
            b.pending.retain(|p| *p != id);
        }
    }

    /// A step ended (one actor message): the markers are closed first, then the cards move, then the next half starts or the batch ends.
    pub fn integrate_batch_end(&mut self, report: BatchReport) {
        let Some(project) = self.batch.as_ref().map(|b| b.project.clone()) else { return };
        let BatchReport { cards, left, end, secs } = report;
        for &id in &cards {
            crate::store::log_card("gate log", id, "gate", resume::INTEGRATE_FINISHED);
        }
        let (mut toasts, mut refresh) = (Vec::new(), Vec::new());
        for (id, why) in left {
            match why {
                Left::Alone(why) => crate::store::log_card("gate log", id, "gate", &format!("{LEFT_BATCH}{why}; o card continua pronto e integra sozinho")),
                Left::Stale => {
                    crate::store::log_card("gate log", id, "gate", &format!("fora deste lote: {}", super::integrate::REFRESH_CONSEQUENCES));
                    refresh.push(id);
                }
            }
            self.settle(id);
        }
        match end {
            StepEnd::Passed { merged, head, note } => {
                self.autopilot.nospace_free = None;
                if let Some(b) = &mut self.batch {
                    b.expect = head;
                }
                for (id, in_base) in merged {
                    crate::store::log_card("gate log", id, "gate", &format!("gate do lote passou em {secs} s"));
                    crate::store::log_card("gate log", id, "gate", &format!("integrated: {}", short(&note, 1500)));
                    self.settle(id);
                    let lane = self.cached_card(id).map_or_default(|c| c.lane);
                    match landing(&lane, in_base) {
                        Landing::Done => {
                            self.autopilot_landed(id, &project);
                            self.integrate_moves(id, "done", Some("merged and gates pass on the whole"));
                            self.bundle_landed(id);
                            if let Some(Sweep { project, worktree, branch }) = self.integrated_cleanup(id, &project) {
                                self.runtime.spawn(async move { smol::unblock(move || { let _ = super::remove_worktree(&project, &worktree, &branch, id); }).await }).detach();
                            }
                            toasts.push(UiEffect::Integrated { card: id, landed: true, note: String::new() });
                        }
                        Landing::TipMoved => refresh.push(id),
                        Landing::Reopened => {
                            let note = format!("the integrate merged the earlier commits, but the card was reopened ({lane}) while it ran: it stays in {lane} with its worktree; its newer commits are not in the base yet and integrate when it is ready again");
                            crate::store::log_card("gate log", id, "gate", &note);
                            toasts.push(UiEffect::Integrated { card: id, landed: false, note });
                        }
                    }
                }
            }
            StepEnd::Failed { merged, out } if out.contains(NO_SPACE) || out.contains(HOST_DOWN) => {
                // A full disk is nobody's fault: no split, the cards stay ready (the rule for one card).
                self.autopilot.nospace_free = super::autopilot::integrate_free_bytes(&project);
                let line = short(out.lines().find(|l| l.starts_with(NO_SPACE)).unwrap_or(&out), 300);
                let note = out.lines().find(|l| l.starts_with(HOST_DOWN)).map_or_else(
                    || format!("{NO_SPACE}: integrate of {} stopped (merges undone, the cards stay ready); free disk and integrate again. {line}", list(&merged)),
                    |l| format!("{}: integrate of {} stopped (merges undone, the cards stay ready); check the machine and integrate again", short(l, 300), list(&merged)),
                );
                for &id in &merged {
                    crate::store::log_card("no space note", id, "note", &note);
                    toasts.push(UiEffect::Integrated { card: id, landed: false, note: note.clone() });
                }
                self.batch_no_space(&project, note);
                self.stop_batch();
            }
            StepEnd::Failed { merged, out } => {
                if let [id] = merged[..] {
                    crate::store::log_card("gate log", id, "gate", &format!("integration failed: gates failed after the merge (merge undone):\n{}", short(&out, 1500)));
                    self.settle(id);
                    let note = format!("integration failed: {}", short(&format!("gates failed after the merge (merge undone):\n{out}"), 800));
                    self.integrate_moves(id, "building", Some(&note));
                    toasts.push(UiEffect::Integrated { card: id, landed: false, note });
                } else {
                    let (first, second) = merged.split_at(merged.len().div_ceil(2));
                    let line = format!("gate do lote falhou em {secs} s: lote desfeito e dividido em {} | {}", list(first), list(second));
                    for &id in &merged {
                        crate::store::log_card("gate log", id, "gate", &format!("{line}\n{}", short(&out, 800)));
                    }
                    if let Some(b) = &mut self.batch {
                        b.queue.push_front(second.to_vec());
                        b.queue.push_front(first.to_vec());
                    }
                }
            }
            StepEnd::LeftIn { merged, why } => {
                let note = format!("batch integrate of {} needs a person: {}", list(&merged), short(&why, 800));
                for &id in &merged {
                    crate::store::log_card("gate log", id, "gate", &note);
                    self.settle(id);
                    if self.cached_card(id).is_some_and(|c| c.lane == "ready") {
                        self.integrate_moves(id, "needs_you", Some(&note));
                    }
                    toasts.push(UiEffect::Integrated { card: id, landed: false, note: note.clone() });
                }
                self.park_coordinator_note(project.clone(), format!("[moe] {note}"));
                self.stop_batch();
            }
            StepEnd::Aborted { why, stale } => {
                for &id in &cards {
                    crate::store::log_card("gate log", id, "gate", &format!("lote interrompido: {why}; o card continua pronto"));
                }
                if stale {
                    refresh.extend(self.batch.as_ref().map_or_default(|b| b.pending.clone()));
                }
                self.stop_batch();
            }
            StepEnd::Nothing => {}
        }
        let adr_commits_started = self.next_step();
        // After the lock moved on: a card still being integrated gets no new report.
        for id in refresh {
            if let Some(card) = self.cached_card(id) {
                self.consequences_before_integrate(&card, false);
            }
        }
        let mut done = self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        done.integrated.push(IntegrateEnd { adr_commits_started });
        done.ui_effects.extend(toasts);
        drop(done);
        self.changes.notify(crate::host::Change::Done);
    }

    /// Drops what the batch still had to do; its cards stay where they are.
    fn stop_batch(&mut self) {
        if let Some(b) = &mut self.batch {
            b.queue.clear();
            b.pending.clear();
        }
    }

    /// Starts the next half, or releases the merge lock and commits the ADRs that waited. Returns how many commits it started.
    fn next_step(&mut self) -> usize {
        while let Some(ids) = self.batch.as_mut().and_then(|b| b.queue.pop_front()) {
            if self.start_step(ids, None) {
                return 0;
            }
        }
        self.batch = None;
        self.integrating = None;
        self.run_deferred_adr_commits().len()
    }

    fn batch_no_space(&mut self, project: &Path, note: String) {
        let (p, told, me) = (project.to_path_buf(), project.to_path_buf(), self.mailbox.clone());
        self.runtime
            .spawn(async move {
                smol::unblock(move || super::clean_integrate_target(&p)).await;
                if let Some(me) = me {
                    me.post_named("integrate_no_space", move |h| h.park_coordinator_note(told, format!("[moe] {note}")));
                }
            })
            .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::actor::{HostActor, HostHandle};
    use crate::orchestra::autopilot::{ProbeExt as _, ProbeRequest};
    use crate::orchestra::integrate::REFRESH_CONSEQUENCES;
    use crate::orchestra::state::ProjectProbe;

    fn sh(d: &Path, args: &[&str]) -> String {
        git(d, &[&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"], args].concat()).unwrap()
    }

    fn commit(d: &Path, path: &str, text: &str) {
        std::fs::create_dir_all(d.join(path).parent().unwrap()).unwrap();
        std::fs::write(d.join(path), text).unwrap();
        sh(d, &["add", "."]);
        sh(d, &["commit", "-qm", path]);
    }

    /// main with a file, and one branch per `(name, path, text)` off it.
    fn repo(name: &str, branches: &[(&str, &str, &str)]) -> moe_tmp::TempPath {
        let d = moe_tmp::TempPath::new(&format!("moe-batch-{name}"), "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        sh(&d, &["init", "-q", "-b", "main"]);
        sh(&d, &["config", "user.name", "Test"]);
        sh(&d, &["config", "user.email", "test@example.invalid"]);
        sh(&d, &["config", "commit.gpgsign", "false"]);
        commit(&d, "a", "a");
        for (branch, path, text) in branches {
            sh(&d, &["checkout", "-qb", branch, "main"]);
            commit(&d, path, text);
        }
        sh(&d, &["checkout", "-q", "main"]);
        super::super::set_base_branch(&d, "main");
        d
    }

    fn head(d: &Path) -> String {
        sh(d, &["rev-parse", "HEAD"])
    }

    /// A ready card with its stored report, as the Host needs it to agree to integrate.
    fn ready(d: &Path, branch: &str, urgent: bool, sensitive: bool) -> (Card, DiffRevision) {
        let new = moe_db::NewCard { project: d.display().to_string(), title: branch.into(), lane: Some("ready".into()), urgent, ..Default::default() };
        let id = crate::store::with("test: add card", move |db| db.add_card(&new)).expect("card added");
        let mut card = crate::store::with("test: card", move |db| db.card(id)).expect("card");
        card.branch = Some(branch.into());
        let revision = DiffRevision::for_branches(d, "main", branch).unwrap();
        let report = moe_core::consequences::Report { sensitive: Some(sensitive), ..Default::default() };
        let (key, json) = (revision.key(), serde_json::to_string(&report).unwrap());
        crate::store::with("test: report", move |db| db.set_consequences(id, "diff", &key, &json)).expect("report stored");
        (card, revision)
    }

    struct Run {
        moves: Vec<(i64, String)>,
        started: Option<String>,
    }

    /// Puts the cards in a Host on its actor, starts a batch of up to 4 led by the first, and waits for the whole chain.
    fn run_batch(d: &Path, cards: &[(Card, DiffRevision)], gate: BatchGate) -> (Run, HostActor) {
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
        let (cards, project) = (cards.to_vec(), d.to_path_buf());
        let started = h
            .test_call("batch", move |host| {
                let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
                for (card, rev) in cards {
                    host.consequences.resolved.insert(card.id, rev);
                    host.put_card_in_cache(&card);
                }
                host.integrate_batch_start(ids[0], &ids, &project, 4, Some(gate))
            })
            .unwrap();
        let mut moves = vec![];
        if started.is_some() {
            use futures::StreamExt as _;
            loop {
                let Some(crate::host::Change::Done) = futures::executor::block_on(changes.next()) else { continue };
                moves.extend(h.test_read("take", Host::take_done).unwrap().card_moves.into_iter().map(|m| (m.card.id, m.card.lane)));
                if h.test_read("over", |host| host.batch.is_none()).unwrap() {
                    break;
                }
            }
        }
        crate::store::flush();
        (Run { moves, started }, actor)
    }

    fn log_of(id: i64) -> Vec<moe_db::CardEvent> {
        crate::store::with("test: events", move |db| db.events(id)).unwrap()
    }

    fn logged(id: i64, part: &str) -> bool {
        log_of(id).iter().any(|e| e.text.contains(part))
    }

    fn lane_of(h: &HostHandle, id: i64) -> String {
        h.test_read("lane", move |host| host.cached_card(id).map(|c| c.lane)).unwrap().unwrap()
    }

    /// A gate that counts its runs and fails while the file `bad` is in the checkout.
    fn gate_failing_on_bad() -> (BatchGate, Arc<AtomicUsize>) {
        let runs = Arc::new(AtomicUsize::new(0));
        let n = runs.clone();
        (Arc::new(move |p: &Path| {
            n.fetch_add(1, Ordering::SeqCst);
            (!p.join("bad").exists(), "gate output".into())
        }), runs)
    }

    fn three(name: &str) -> (moe_tmp::TempPath, Vec<(Card, DiffRevision)>) {
        let d = repo(name, &[("c1", "f1", "1"), ("c2", "f2", "2"), ("c3", "f3", "3")]);
        let cards = ["c1", "c2", "c3"].map(|b| ready(&d, b, false, false)).to_vec();
        (d, cards)
    }

    #[test]
    fn a_batch_of_three_passes_with_one_gate() {
        let _q = super::super::gates::queue_test_lock();
        let (d, cards) = three("pass");
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let (gate, runs) = gate_failing_on_bad();
        let (run, actor) = run_batch(&d, &cards, gate);
        assert!(run.started.is_some());
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert_eq!(run.moves, ids.iter().map(|id| (*id, "done".to_string())).collect::<Vec<_>>());
        assert_eq!(sh(&d, &["rev-list", "--merges", "--count", "HEAD"]), "3", "each card keeps its own merge");
        assert_eq!(actor.handle().snapshot().integrating, None);
        assert_eq!(actor.handle().snapshot().integrating_batch, [] as [i64; 0]);
        let lote = format!("lote de 3: {}", list(&ids));
        for id in ids {
            assert!(logged(id, &lote) && logged(id, "gate do lote passou em") && logged(id, "integrated: "), "{:?}", log_of(id));
        }
    }

    #[test]
    fn every_member_counts_as_integrating_while_the_gate_runs() {
        let _q = super::super::gates::queue_test_lock();
        let (d, cards) = three("members");
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let gate = Arc::new(std::sync::Barrier::new(2));
        let g = gate.clone();
        let project = d.to_path_buf();
        let cards2 = cards.clone();
        h.test_call("batch", move |host| {
            let ids: Vec<i64> = cards2.iter().map(|c| c.0.id).collect();
            for (card, rev) in cards2 {
                host.consequences.resolved.insert(card.id, rev);
                host.put_card_in_cache(&card);
            }
            host.integrate_batch_start(ids[0], &ids, &project, 4, Some(Arc::new(move |_: &Path| {
                g.wait();
                (true, "ok".into())
            })))
        })
        .unwrap()
        .unwrap();
        let snap = h.snapshot();
        assert_eq!((snap.integrating, snap.integrating_batch.clone()), (Some(ids[0]), ids.clone()));
        let all = ids.clone();
        assert!(h.test_read("members", move |host| all.iter().all(|id| host.is_integrating(*id))).unwrap());
        let other = ids[1];
        let refused = h.test_call("single", move |host| host.request_integrate(other, Path::new("/tmp/x")).err()).unwrap();
        assert!(format!("{refused:?}").contains("another card is being integrated"), "{refused:?}");
        gate.wait();
    }

    #[test]
    fn one_bad_card_of_four_is_found_and_the_other_three_land() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("split", &[("c1", "f1", "1"), ("c2", "f2", "2"), ("c3", "bad", "3"), ("c4", "f4", "4")]);
        let cards = ["c1", "c2", "c3", "c4"].map(|b| ready(&d, b, false, false)).to_vec();
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let (gate, runs) = gate_failing_on_bad();
        let (run, actor) = run_batch(&d, &cards, gate);
        // [1234] fails, [12] passes, [34] fails, [3] fails, [4] passes.
        assert_eq!(runs.load(Ordering::SeqCst), 5);
        let h = actor.handle();
        assert_eq!(ids.iter().map(|id| lane_of(&h, *id)).collect::<Vec<_>>(), ["done", "done", "building", "done"]);
        assert_eq!(run.moves.iter().filter(|m| m.1 == "building").count(), 1, "only the card that failed alone goes back");
        assert!(!d.join("bad").exists() && d.join("f1").exists() && d.join("f2").exists() && d.join("f4").exists());
        assert_eq!(git(&d, &["status", "--porcelain"]).unwrap(), "");
        assert!(logged(ids[0], "lote desfeito e dividido em") && logged(ids[2], "integration failed"));
        assert!(!logged(ids[0], "integration failed"));
    }

    #[test]
    fn a_conflict_takes_only_its_card_out() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("conflict", &[("c1", "x", "one"), ("c2", "x", "two"), ("c3", "f3", "3")]);
        let cards = ["c1", "c2", "c3"].map(|b| ready(&d, b, false, false)).to_vec();
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let (gate, runs) = gate_failing_on_bad();
        let (_, actor) = run_batch(&d, &cards, gate);
        let h = actor.handle();
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert_eq!(ids.iter().map(|id| lane_of(&h, *id)).collect::<Vec<_>>(), ["done", "ready", "done"]);
        assert!(logged(ids[1], "saiu do lote: conflito de merge"));
        assert!(stays_alone(&log_of(ids[1])), "it integrates alone from now on");
        assert!(!stays_alone(&log_of(ids[0])));
        assert_eq!(git(&d, &["status", "--porcelain"]).unwrap(), "");
    }

    #[test]
    fn urgent_and_held_and_alone_cards_do_not_lead_a_batch() {
        let d = repo("out", &[("c1", "f1", "1"), ("c2", "f2", "2"), ("c3", "f3", "3"), ("c4", "f4", "4")]);
        let cards = vec![ready(&d, "c1", false, false), ready(&d, "c2", true, false), ready(&d, "c3", false, true), ready(&d, "c4", false, false)];
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let mut host = Host::new();
        for (card, rev) in &cards {
            host.consequences.resolved.insert(card.id, rev.clone());
            host.put_card_in_cache(card);
        }
        assert_eq!(host.integrate_batch_start(ids[1], &ids, &d, 4, None), None, "an urgent lead goes alone");
        assert_eq!(host.integrate_batch_start(ids[2], &ids, &d, 4, None), None, "a held lead is not batched");
        assert_eq!(host.integrate_batch_start(ids[0], &ids, &d, 1, None), None, "without the key");
        assert!(host.batch.is_none() && host.integrating.is_none());
        crate::store::log_card("test: left", ids[3], "gate", &format!("{LEFT_BATCH}conflito"));
        crate::store::flush();
        assert_eq!(host.integrate_batch_start(ids[3], &ids, &d, 4, None), None, "a card that left a batch goes alone");
        assert_eq!(batch_limit(&d), 1, "no key: one at a time");
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "integrate_batch = 9\n").unwrap();
        assert_eq!(batch_limit(&d), MAX_BATCH);
        let probe = ProjectProbe::gather(&ProbeRequest { project: d.to_path_buf(), base: Some("main".into()), has_ready: true });
        assert_eq!(probe.batch, MAX_BATCH, "Autopilot reads the key with the checkout");
    }

    /// A Host that knows these cards and their reports.
    fn host_with(cards: &[(Card, DiffRevision)]) -> Host {
        let mut host = Host::new();
        for (card, rev) in cards {
            host.consequences.resolved.insert(card.id, rev.clone());
            host.put_card_in_cache(card);
        }
        host
    }

    /// Starts a batch with the first card, makes the others ready and waits for the end. Both in one message: the tests have a second gate
    /// slot, so the batch may win it at once, and what it asks then ([`Host::batch_join`]) is a message that comes after this one.
    fn join_while_waiting(d: &Path, cards: &[(Card, DiffRevision)], gate: BatchGate) -> HostActor {
        let actor = HostActor::start(host_with(&cards[..1]));
        let h = actor.handle();
        let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
        let (lead, project) = (cards[0].0.id, d.to_path_buf());
        let late = cards[1..].to_vec();
        let started = h.test_call("batch", move |host| {
            let started = host.integrate_batch_start(lead, &[lead], &project, 4, Some(gate));
            for (card, rev) in late {
                host.consequences.resolved.insert(card.id, rev);
                host.put_card_in_cache(&card);
            }
            started
        });
        assert!(started.unwrap().is_some());
        while !h.test_read("over", |host| host.batch.is_none()).unwrap() {
            use futures::StreamExt as _;
            let _ = futures::executor::block_on(changes.next());
        }
        crate::store::flush();
        actor
    }

    #[test]
    fn cards_that_become_ready_while_it_waits_for_the_slot_join() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("join", &[("c1", "f1", "1"), ("c2", "f2", "2"), ("c3", "f3", "3")]);
        let cards = vec![ready(&d, "c1", false, false), ready(&d, "c2", false, false), ready(&d, "c3", true, false)];
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let (gate, runs) = gate_failing_on_bad();
        let actor = join_while_waiting(&d, &cards, gate);
        let h = actor.handle();
        assert_eq!(ids.iter().map(|id| lane_of(&h, *id)).collect::<Vec<_>>(), ["done", "done", "ready"], "the urgent one goes alone");
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        let marker = format!("batch={}:{},{}:{}", ids[0], cards[0].1.head, ids[1], cards[1].1.head);
        for id in &ids[..2] {
            assert!(logged(*id, &marker) && logged(*id, &format!("lote de 2: {}", list(&ids[..2]))), "{:?}", log_of(*id));
        }
    }

    #[test]
    fn a_lone_card_that_touches_scripts_takes_nobody_with_it() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("join-alone", &[("c1", "scripts/x.sh", "1"), ("c2", "f2", "2")]);
        let cards = vec![ready(&d, "c1", false, false), ready(&d, "c2", false, false)];
        let (gate, _) = gate_failing_on_bad();
        let actor = join_while_waiting(&d, &cards, gate);
        let h = actor.handle();
        assert_eq!([lane_of(&h, cards[0].0.id), lane_of(&h, cards[1].0.id)], ["done", "ready"]);
    }

    #[test]
    fn a_lone_card_gives_the_slot_back_while_another_is_in_review() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("give-back", &[("c1", "f1", "1"), ("c2", "f2", "2")]);
        let mut cards = vec![ready(&d, "c1", false, false), ready(&d, "c2", false, false)];
        cards[1].0.lane = "validating".into();
        let (lead, other) = (cards[0].0.id, cards[1].0.id);
        let actor = HostActor::start(host_with(&cards));
        let h = actor.handle();
        let (gate, runs) = gate_failing_on_bad();
        let go = |h: &HostHandle| {
            let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
            let (gate, project) = (gate.clone(), d.to_path_buf());
            assert!(h.test_call("batch", move |host| host.integrate_batch_start(lead, &[lead], &project, 4, Some(gate))).unwrap().is_some());
            while !h.test_read("over", |host| host.batch.is_none()).unwrap() {
                use futures::StreamExt as _;
                let _ = futures::executor::block_on(changes.next());
            }
        };
        h.test_call("review", move |host| host.card_flags = Arc::new(HashMap::from([(other, (false, true))]))).unwrap();
        go(&h);
        assert_eq!((lane_of(&h, lead).as_str(), runs.load(Ordering::SeqCst)), ("ready", 0), "nothing merged, no gate");
        assert_eq!(sh(&d, &["rev-list", "--merges", "--count", "HEAD"]), "0");
        assert_eq!(h.snapshot().integrating, None, "the merge lock is free");
        // Its wait is over: it goes, although the other is still in review.
        let Some(long_ago) = Instant::now().checked_sub(JOIN_WAIT) else { return };
        h.test_call("late", move |host| host.autopilot.join_wait.insert(lead, long_ago)).unwrap();
        go(&h);
        assert_eq!((lane_of(&h, lead).as_str(), runs.load(Ordering::SeqCst)), ("done", 1));
    }

    #[test]
    fn a_ready_card_waits_a_little_for_one_in_review() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("wait", &[("c1", "f1", "1"), ("c2", "f2", "2"), ("c3", "f3", "3")]);
        let mut cards = vec![ready(&d, "c1", false, false), ready(&d, "c2", false, false), ready(&d, "c3", true, false)];
        cards[1].0.lane = "validating".into();
        let mut host = host_with(&cards);
        let (lead, other, urgent) = (cards[0].0.id, cards[1].0.id, cards[2].0.id);
        let all: Vec<Card> = cards.iter().map(|c| c.0.clone()).collect();
        let review = |host: &mut Host, on: bool| host.card_flags = Arc::new(HashMap::from([(other, (false, on))]));
        review(&mut host, false);
        assert!(!host.batch_waits(lead, &all, 4), "its gate has not passed yet");
        review(&mut host, true);
        assert!(host.batch_waits(lead, &all, 4));
        assert!(!host.batch_waits(lead, &all, 1), "without the key nobody waits");
        assert!(!host.batch_waits(urgent, &all, 4), "an urgent card never waits");
        assert!(host.batch_waits(lead, &all, 4));
        let Some(long_ago) = Instant::now().checked_sub(JOIN_WAIT) else { return };
        host.autopilot.join_wait.insert(lead, long_ago);
        assert!(!host.batch_waits(lead, &all, 4), "ten minutes at most");
        // Reviewed and ready, its report still being made: the wait goes on until it can join.
        host.autopilot.join_wait.clear();
        let mut now_ready = all.clone();
        now_ready[1].lane = "ready".into();
        host.put_card_in_cache(&now_ready[1]);
        assert!(!host.batch_waits(lead, &now_ready, 4), "it can join now");
        host.consequences.resolved.remove(&other);
        assert!(host.batch_waits(lead, &now_ready, 4));
    }

    #[test]
    fn a_card_that_touches_scripts_leaves_the_batch() {
        let _q = super::super::gates::queue_test_lock();
        let d = repo("scripts", &[("c1", "f1", "1"), ("c2", "scripts/x.sh", "2"), ("c3", "f3", "3")]);
        let cards = ["c1", "c2", "c3"].map(|b| ready(&d, b, false, false)).to_vec();
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let (gate, _) = gate_failing_on_bad();
        let (_, actor) = run_batch(&d, &cards, gate);
        let h = actor.handle();
        assert_eq!(ids.iter().map(|id| lane_of(&h, *id)).collect::<Vec<_>>(), ["done", "ready", "done"]);
        assert!(logged(ids[1], "saiu do lote: mexe em scripts/x.sh") && !d.join("scripts/x.sh").exists());
    }

    #[test]
    fn paths_that_integrate_alone() {
        for p in [".moe/worktree.toml", ".github/workflows/ci.yml", ".config/nextest.toml", "scripts/a.py", "crates/db/migrations/1.sql", "rust-toolchain.toml", "rust-toolchain"] {
            assert_eq!(alone_path(&format!("src/a.rs\n{p}")), Some(p));
        }
        assert_eq!(alone_path("src/scripts.rs\ndocs/adr/0001.md\nCargo.toml"), None);
    }

    #[test]
    fn a_card_that_grows_during_the_gate_does_not_go_to_done() {
        let _q = super::super::gates::queue_test_lock();
        let (d, cards) = three("grows");
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let gate: BatchGate = Arc::new(|p: &Path| {
            let more = sh(p, &["commit-tree", "c2^{tree}", "-p", "c2", "-m", "more"]);
            sh(p, &["update-ref", "refs/heads/c2", &more]);
            (true, "ok".into())
        });
        let (_, actor) = run_batch(&d, &cards, gate);
        let h = actor.handle();
        assert_eq!(ids.iter().map(|id| lane_of(&h, *id)).collect::<Vec<_>>(), ["done", "ready", "done"]);
    }

    #[test]
    fn a_checkout_touched_during_the_gate_is_left_alone() {
        let _q = super::super::gates::queue_test_lock();
        let (d, cards) = three("touched");
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let gate: BatchGate = Arc::new(|p: &Path| {
            commit(p, "user", "mine");
            (false, "red".into())
        });
        let (_, actor) = run_batch(&d, &cards, gate);
        let h = actor.handle();
        assert!(d.join("user").exists() && d.join("f1").exists() && d.join("f3").exists(), "nothing was undone");
        for id in ids {
            assert_eq!(lane_of(&h, id), "needs_you");
            assert!(logged(id, "needs a person"));
        }
    }

    /// MOE-1180: somebody moves the base branch while the gate runs. The gate passed, but not on that: nothing is overwritten.
    #[test]
    fn a_base_that_moves_during_the_gate_is_not_overwritten() {
        let _q = super::super::gates::queue_test_lock();
        let (d, cards) = three("moves-in-gate");
        let gate: BatchGate = Arc::new(|p: &Path| {
            let new = sh(p, &["commit-tree", "main^{tree}", "-p", "main", "-m", "theirs"]);
            sh(p, &["update-ref", "refs/heads/main", &new]);
            (true, "ok".into())
        });
        let (run, actor) = run_batch(&d, &cards, gate);
        assert!(run.moves.is_empty());
        assert_eq!((crate::orchestra::hold::attached(&d).as_deref(), sh(&d, &["log", "-1", "--format=%s"]).as_str()), (Some("main"), "theirs"));
        assert!(!d.join("f1").exists() && git(&d, &["status", "--porcelain"]).unwrap().is_empty());
        for (card, _) in &cards {
            assert_eq!(lane_of(&actor.handle(), card.id), "ready");
            assert!(logged(card.id, "the base moved during the gate"));
        }
    }

    #[test]
    fn a_full_disk_undoes_the_batch_without_splitting() {
        let _q = super::super::gates::queue_test_lock();
        let (d, cards) = three("nospace");
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let before = head(&d);
        let runs = Arc::new(AtomicUsize::new(0));
        let n = runs.clone();
        let (run, actor) = run_batch(&d, &cards, Arc::new(move |_: &Path| {
            n.fetch_add(1, Ordering::SeqCst);
            (false, format!("{NO_SPACE}: 1.0 GB livres"))
        }));
        assert_eq!((runs.load(Ordering::SeqCst), run.moves.len(), head(&d)), (1, 0, before));
        assert!(ids.iter().all(|id| lane_of(&actor.handle(), *id) == "ready"));
    }

    #[test]
    fn a_base_that_moved_merges_nothing() {
        let _q = super::super::gates::queue_test_lock();
        let (d, cards) = three("moved");
        commit(&d, "new", "base moved");
        let before = head(&d);
        let (run, actor) = run_batch(&d, &cards, Arc::new(|_: &Path| panic!("a stale batch reached the gate")));
        assert!(run.moves.is_empty() && head(&d) == before);
        assert_eq!(actor.handle().snapshot().integrating, None);
        assert!(logged(cards[0].0.id, "lote interrompido"), "{REFRESH_CONSEQUENCES}");
    }

    #[test]
    fn a_batch_of_small_cards_gates_against_the_batch_base() {
        let (d, cards) = three("fast");
        let base = head(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "fast_lane = true\ngate_steps_on = true\ngate_steps = [[\"card: echo card\"]]\nintegrate_gate_steps = [[\"full: echo full\"]]\n").unwrap();
        let members: Vec<BatchMember> = cards.iter().map(|(c, r)| BatchMember { card: c.id, branch: c.branch.clone().unwrap(), head: r.head.clone(), gated: None }).collect();
        let has_base = |c: &GateConfig| c.extra_env.iter().any(|(k, v)| *k == "MOE_GATE_BASE" && *v == base);
        let small = batch_gate_config(&d, &base, &members);
        assert!(small.phase == super::super::gates::GatePhase::Card && has_base(&small));
        sh(&d, &["checkout", "-q", "c3"]);
        commit(&d, "big", &"x\n".repeat(200));
        let tip = head(&d);
        sh(&d, &["checkout", "-q", "main"]);
        let mut members = members;
        members[2].head = tip;
        let mixed = batch_gate_config(&d, &base, &members);
        assert!(mixed.phase == super::super::gates::GatePhase::Integrate && !has_base(&mixed), "one big card: the whole suite");
    }

    // ---- restart at every step ----

    /// The checkout a restart can find, each settled or left alone by `undo_batch`.
    #[test]
    fn a_restart_at_every_step_of_the_merges_is_undone_to_the_base() {
        let (d, cards) = three("restart");
        let base = head(&d);
        let heads: Vec<String> = cards.iter().map(|c| c.1.head.clone()).collect();
        let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
        let undo = || resume::undo_batch(&d, Some("main"), &base, &heads);
        let detach = || sh(&d, &["switch", "-q", "--detach"]);
        let at_base = || head(&d) == base && crate::orchestra::hold::attached(&d).as_deref() == Some("main") && git(&d, &["status", "--porcelain"]).unwrap().is_empty();
        // After the marker, before any merge; and after the reset.
        assert!(undo().unwrap().contains("never started") && at_base());
        detach();
        assert!(undo().unwrap().contains("never started") && at_base());
        // In the middle of the first merge, and of a later one.
        detach();
        sh(&d, &["merge", "--no-ff", "--no-commit", heads[0]]);
        assert!(undo().unwrap().contains("aborted") && at_base());
        detach();
        sh(&d, &["merge", "--no-ff", "--no-edit", heads[0]]);
        sh(&d, &["merge", "--no-ff", "--no-commit", heads[1]]);
        undo().unwrap();
        assert!(at_base());
        // During the gate: all merges in.
        detach();
        for h in &heads {
            sh(&d, &["merge", "--no-ff", "--no-edit", h]);
        }
        assert!(undo().unwrap().contains("undone") && at_base());
        // Local changes on the merges: left alone.
        detach();
        sh(&d, &["merge", "--no-ff", "--no-edit", heads[0]]);
        std::fs::write(d.join("a"), "mine").unwrap();
        assert!(undo().is_err() && head(&d) != base);
        sh(&d, &["checkout", "-q", "a"]);
        // Somebody's commit on top: left alone.
        commit(&d, "user", "mine");
        let theirs = head(&d);
        assert!(undo().is_err() && head(&d) == theirs);
        // The gate had passed and the branch moved, but Moe closed before HEAD was back on it: the merges stay.
        sh(&d, &["reset", "-q", "--keep", "HEAD~1"]);
        let landed = head(&d);
        sh(&d, &["update-ref", "refs/heads/main", &landed]);
        assert!(undo().unwrap_err().contains("already in the base branch"));
        assert_eq!((crate::orchestra::hold::attached(&d).as_deref(), head(&d)), (Some("main"), landed));
        sh(&d, &["reset", "-q", "--keep", &base]);
        // A merge of something that is not a member: left alone.
        sh(&d, &["checkout", "-qb", "other"]);
        commit(&d, "other", "o");
        sh(&d, &["checkout", "-q", "main"]);
        sh(&d, &["merge", "--no-ff", "--no-commit", "other"]);
        assert!(undo().is_err());
        assert_ne!(git(&d, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).unwrap(), "");
    }

    #[test]
    fn the_batch_marker_is_read_until_the_step_ends() {
        let ev = |t: &str| ("gate".to_string(), t.to_string());
        let marker = ev("integrate started base=b batch=1:h1,2:h2");
        let want = Some(("b".to_string(), vec![(1, "h1".to_string()), (2, "h2".to_string())]));
        assert_eq!(resume::pending_batch(&[marker.clone(), ev("lote de 2: #1, #2")]), want);
        assert_eq!(resume::pending_integrate(std::slice::from_ref(&marker)), None, "not a lone integrate");
        assert_eq!(resume::pending_batch(&[marker, ev("integrate finished")]), None, "between the halves: nothing pending");
        assert_eq!(resume::pending_batch(&[ev("integrate started base=b head=h")]), None);
    }

    /// The whole launch: a batch cut during its gate is undone once, no card moves to done, and a second launch finds nothing.
    #[test]
    fn launch_resume_undoes_a_cut_batch() {
        let (d, cards) = three("launch");
        let base = head(&d);
        let ids: Vec<i64> = cards.iter().map(|c| c.0.id).collect();
        let marker = format!("{}base={base} batch={}", resume::INTEGRATE_STARTED, cards.iter().map(|c| format!("{}:{}", c.0.id, c.1.head)).collect::<Vec<_>>().join(","));
        sh(&d, &["switch", "-q", "--detach"]);
        for (card, rev) in &cards {
            crate::store::log_card("test: marker", card.id, "gate", &marker);
            sh(&d, &["merge", "--no-ff", "--no-edit", &rev.head]);
        }
        crate::store::flush();
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        h.test_call("resume", Host::resume_on_launch).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !ids.iter().all(|id| logged(*id, "the merges left by the interrupted batch were undone")) {
            assert!(std::time::Instant::now() < deadline, "{:?}", log_of(ids[0]));
            std::thread::yield_now();
        }
        assert_eq!((crate::orchestra::hold::attached(&d).as_deref(), head(&d)), (Some("main"), base));
        for id in ids {
            assert_eq!(crate::store::with("test: card", move |db| db.card(id)).unwrap().lane, "ready");
            assert_eq!(resume::pending_batch(&log_of(id).into_iter().map(|e| (e.kind, e.text)).collect::<Vec<_>>()), None);
        }
    }
}
