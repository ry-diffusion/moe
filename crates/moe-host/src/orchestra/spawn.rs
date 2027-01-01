//! `spawn_worker` whole on the Host actor (card #533, ADR 0051, 0052, 0055). The refusals, the consequences gate, the worker's session, its
//! lease, the worktree and the brief are all decided and done here; the shell neither opens the session nor sends the brief. The session shows
//! in the sidebar through the snapshot. The caller (the MCP tool, or Autopilot on the Host) gets the answer through a channel.

use std::path::{Path, PathBuf};

use futures::channel::oneshot;
use moe_acp::AgentKind;
use moe_core::contract::Contract;
use serde_json::json;

use crate::edit::{Assign, SessionEdit};
use crate::host::Host;
use crate::store;
use super::model_pick::{ModelInputs, ModelSource, check_model_engine, choose_worker_model, is_design_card};
use super::queue::{preempt_victim, queue_enabled, resume_text, QueueMode};
use super::{MachineLoad, base_branch, ensure_worktree, project_key, role_pick, setup_worktree, wip_limit, worker_prompt, worktree_dir, LEASE};

/// What the Host starts a session with when nothing else says (what the user last picked in the window). The shell posts it when the
/// user changes it; a Host with no window keeps the defaults.
#[derive(Clone, Debug)]
pub struct NewSessionDefaults {
    pub agent: AgentKind,
    pub level: moe_core::Level,
    pub perm_mode: String,
    /// The folder a session starts in when nothing names one (the app's, the daemon's configured one).
    pub cwd: PathBuf,
}

impl Default for NewSessionDefaults {
    fn default() -> Self {
        Self { agent: AgentKind::Claude, level: moe_core::Level::default(), perm_mode: "default".into(), cwd: moe_db::home_dir() }
    }
}

/// A request to start a worker on a card.
#[derive(Clone, Debug)]
pub struct SpawnRequest {
    pub project: PathBuf,
    pub card: i64,
    pub brief: String,
    pub acknowledged: bool,
    pub agent: Option<AgentKind>,
    /// The model for the worker (card #745): wins over the card's model, the design default and the project's pick.
    pub model: Option<String>,
    /// The session that asked (an MCP caller); `None` for Autopilot.
    pub from: Option<u64>,
    /// Free bytes of Moe's data volume, when the caller read them.
    pub free: Option<u64>,
    /// With the project's start queue on and the slots full: where the card goes (card #737). `None` is the end of the queue.
    pub queue: Option<QueueMode>,
    /// What the worker may change (MOE-1522); `None`: all of its copy.
    pub contract: Option<Contract>,
}

/// The answer: the worker's JSON, or the text of a hold or a refusal.
pub type SpawnReply = Result<String, String>;

/// The user's go-ahead for a card that does not reach the gate now. Why it was not recorded, if it was not.
fn acknowledge_early(card: &moe_db::Card) -> Option<String> {
    let result = super::acknowledge_consequences(card);
    tracing::info!(card = card.id, ?result, "spawn_worker did not start the card; its acknowledgement");
    result.err()
}

impl Host {
    /// `spawn_worker`, decided on the actor. The answer arrives on the channel: at once for a refusal or a hold, after the lease for a start.
    pub fn spawn_worker(&mut self, req: SpawnRequest) -> oneshot::Receiver<SpawnReply> {
        let (tx, rx) = oneshot::channel();
        self.spawn_worker_to(req, tx);
        rx
    }

    /// The order the refusals always came in: caller, lane, disk, WIP, blockers, a live session, then the consequences gate and the base branch.
    fn spawn_worker_to(&mut self, req: SpawnRequest, tx: oneshot::Sender<SpawnReply>) {
        let SpawnRequest { project, card: id, brief, acknowledged, agent: agent_arg, model: model_arg, from, free, queue, contract } = req;
        let caller_role = from.and_then(|f| self.session(f)).map(|s| s.role.clone());
        if caller_role.as_deref() == Some("worker") {
            let _ = tx.send(Err("spawn depth is 1: a worker cannot spawn workers. Ask the orchestrator with a note on your card.".into()));
            return;
        }
        let Some(card) = self.cached_card(id) else {
            let _ = tx.send(Err("no such card".into()));
            return;
        };
        // The start queue (card #737): with it on and the slots full, the answer is a place in line, not a refusal.
        let full = match self.spawn_check(&project, &card, free) {
            Ok(full) => full,
            Err(e) => {
                // Refused, but the user's go-ahead stands: the card may start later from the line, without `acknowledged` (card #1156).
                if acknowledged && queue_enabled(&project) {
                    acknowledge_early(&card);
                }
                let _ = tx.send(Err(e.text));
                return;
            }
        };
        let mut paused = None;
        if full {
            store::log_card("brief", id, "brief", &brief);
            crate::contract::keep(id, contract.as_ref());
            let mode = queue.unwrap_or_default();
            if mode != QueueMode::Now {
                let _ = tx.send(self.queued_reply(&project, &card, mode, acknowledged, None));
                return;
            }
            // `now`: the lowest-priority building worker pauses; nobody to pause means the card takes the top of the line.
            let key = project_key(&project);
            let mine: Vec<moe_db::Card> = self.cards_sorted.iter().filter(|c| c.project == key).cloned().collect();
            match preempt_victim(&mine).map(|v| (v, self.pause_worker(v, id))) {
                Some((v, Ok(()))) => paused = Some(v),
                Some((v, Err(e))) => {
                    tracing::warn!(card = v, error = %e, "preemption refused");
                    let _ = tx.send(self.queued_reply(&project, &card, mode, acknowledged, Some("no worker could be paused")));
                    return;
                }
                None => {
                    let _ = tx.send(self.queued_reply(&project, &card, mode, acknowledged, Some("no worker could be paused (only gates, urgent or blocked cards are running)")));
                    return;
                }
            }
        }
        // Every refusal is behind us. Kept so Autopilot can re-spawn the card with its last brief, including after the gate below holds it.
        store::log_card("brief", id, "brief", &brief);
        crate::contract::keep(id, contract.as_ref());
        // One actor message: the gate and what follows it cannot be interleaved with another spawn, so the slot checked above is the slot taken.
        match self.consequences_gate(&card, acknowledged) {
            Err(e) => {
                let _ = tx.send(Err(e));
            }
            Ok(Some(held)) => {
                let _ = tx.send(Ok(held));
            }
            Ok(None) => self.spawn_worker_go(&project, &card, (brief, contract), (agent_arg, model_arg), from, paused, tx),
        }
    }

    /// Whether card `card` may start now: the refusal, or whether the slots are full and the project's queue answers with a place in line.
    pub(crate) fn spawn_check(&self, project: &Path, card: &moe_db::Card, free: Option<u64>) -> Result<bool, super::Refusal> {
        let full = queue_enabled(project) && self.wip_full(project);
        self.spawn_refusal_with(project, card, free, !full).map(|()| full)
    }

    /// Whether the project's worker slots are full (the number `wip_refusal` compares), or the ones of its machine are (card MOE-1175).
    pub fn wip_full(&self, project: &Path) -> bool {
        let key = project_key(project);
        let taken = self.cards_sorted.iter().filter(|c| c.project == key && c.in_wip()).count() as i64;
        moe_core::machines::is_full(taken, Some(wip_limit(project))) || MachineLoad::of(&self.cards_sorted, project).full()
    }

    /// The answer of a spawn that joined the queue: never an error, the place in line (and why, when the card could not start at once).
    /// `acknowledged` is written on the card now: whoever starts it later (Autopilot) does not carry it. Without a report there is nothing to
    /// acknowledge yet, and the answer says so. It is written before the card takes its place: a card in `needs_you` cannot queue, and that
    /// refusal must not lose the go-ahead (card #1156).
    fn queued_reply(&mut self, project: &Path, card: &moe_db::Card, mode: QueueMode, acknowledged: bool, why: Option<&str>) -> SpawnReply {
        let id = card.id;
        let unrecorded = if acknowledged { acknowledge_early(card).filter(|_| super::gate_enabled()) } else { None };
        let pos = self.queue_card(project, id, mode.place())?;
        let ack_note = unrecorded.map_or_default(|e| format!(". The acknowledgement was not recorded: {e}"));
        let autopilot = self.autopilot_on(project);
        let machine = MachineLoad::of(&self.cards_sorted, project).full_text();
        let why = why.or(machine.as_deref());
        let text = format!("queued: card {id_code} is number {pos} in line{}{}", why.map_or_default(|w| format!(" ({w})")), if autopilot { "; Autopilot starts it when a slot opens" } else { "; Autopilot is off for this project, so call spawn_worker again when a slot opens" }, id_code = store::code_of(id));
        tracing::info!(card = id, pos, "spawn_worker queued");
        Ok(json!({"queued": true, "card": id, "position": pos, "message": text + &ack_note}).to_string())
    }

    /// Past the gate: the base branch, the session, the card's cache entry and the lease (an awaited write on moe-io, never on the actor).
    fn spawn_worker_go(&mut self, project: &Path, card: &moe_db::Card, (brief, contract): (String, Option<Contract>), (agent_arg, model_arg): (Option<AgentKind>, Option<String>), from: Option<u64>, paused: Option<i64>, tx: oneshot::Sender<SpawnReply>) {
        let id = card.id;
        let Some(base) = base_branch(project) else {
            let _ = tx.send(Err("no base branch yet: ask the user which branch the work starts from and merges into (suggest develop or main), then call set_base_branch".into()));
            return;
        };
        let Some(me) = self.mailbox.clone() else {
            let _ = tx.send(Err("the host has no mailbox".into()));
            return;
        };
        // Paths are known up front; the git work (worktree add) runs off the actor below.
        let (dir, branch) = (worktree_dir(project, id), super::worktree::card_branch(card));
        let caller_agent = from.and_then(|f| self.session(f)).map(|s| s.agent);
        // The user's pick for workers (project override, else global) wins over the orchestrator's.
        let (picked, raw_model) = role_pick(project, "worker");
        let card_agent = card.agent.as_deref().and_then(AgentKind::from_code);
        let agent = picked.or(agent_arg).or(card_agent).or(caller_agent).unwrap_or(self.new_session.agent);
        let project_model = raw_model.filter(|_| picked.is_some_and(|p| p == agent));
        // Card #745 (ADR 0106): the argument, the card's model, the design default, the project's pick. A design card has frames linked or a "Design" title.
        let has_frames = store::read("card frames", |db| db.card_frames(id)).is_some_and(|f| !f.is_empty());
        let (model, source) = choose_worker_model(ModelInputs {
            spawn_arg: model_arg.as_deref(),
            card_model: card.model.as_deref(),
            project_model: project_model.as_deref(),
            design: is_design_card(&card.title, has_frames),
            worker: Some(agent),
        });
        // A grade is an engine and a model of the person's own choice: it goes before their pick for workers.
        let (agent, model, source, why) = match self.grade(model.as_deref(), agent) {
            Some(g) => (g.agent, g.model, ModelSource::Grade, g.why),
            None => (agent, model, source, None),
        };
        // An explicit model is named for the engine the caller declared, else the orchestrator's.
        let named_for = if source == ModelSource::SpawnArg { agent_arg } else { card_agent }.or(caller_agent).unwrap_or(self.new_session.agent);
        if let Err(e) = check_model_engine(source, model.as_deref(), named_for, agent) {
            tracing::warn!(card = id, error = %e, "spawn_worker refused: model of another engine");
            let _ = tx.send(Err(e.to_string()));
            return;
        }
        tracing::info!(card = id, agent = agent.code(), model = model.as_deref().unwrap_or("default"), source = source.label(), "worker model chosen");
        store::log_card("spawn model", id, "note", &format!("worker model: {} ({}, {}){}", model.as_deref().unwrap_or("engine default"), source.label(), agent.code(), why.map_or_default(|w| format!(": {w}"))));
        // Autopilot spawns with no caller; the worker still nests under the orchestrator in the sidebar.
        let parent = from.or_else(|| self.coordinator(project));
        // A worker's worktree is never a project of its own (`add_project` skips it), so the sidebar's project list does not change here.
        let (level, mode) = (self.new_session.level, self.new_session.perm_mode.clone());
        // A card a preemption paused gets its own session back (card #737); one that is gone starts fresh in the same worktree.
        let resumed = card.paused_session.as_deref().and_then(|k| self.sessions.iter().find(|s| s.key == k && !s.archived)).map(|s| s.id);
        let sid = if let Some(sid) = resumed {
            sid
        } else {
            let sid = self.insert_session(agent, dir.clone(), parent, Some(branch.clone()), level, &mode);
            self.edit(sid, SessionEdit::Assign(Assign { role: Some("worker"), level: Some(moe_core::Level::Off), model, card_id: Some(id), branch_name: Some(branch.clone()), worktree: Some(dir.clone()), title: Some(format!("{id_code} {}", card.title, id_code = store::code_of(id))), ..Default::default() }));
            sid
        };
        self.set_contract(sid, contract);
        let skey = self.session(sid).map_or_default(|s| s.key.clone());
        self.save(sid);
        // Until the lease lands the cache already shows the holder (and the building lane): a second spawn sees the slot taken and the card as held.
        let mut held = card.clone();
        held.session_key = Some(skey.clone());
        // With no lease clock the card would read as the orchestrator's own (`orchestrator_holds`), which takes no slot.
        held.lease_until = Some(moe_db::now() + LEASE.as_secs() as i64);
        if held.lane == "inbox" {
            held.lane = "building".into();
        }
        self.put_card_in_cache(&held);
        let (project, prev_lane, dir_s, card2) = (project.to_path_buf(), card.lane.clone(), dir.display().to_string(), card.clone());
        let branch2 = branch.clone();
        self.runtime
            .spawn(async move {
                let skey2 = skey.clone();
                let epoch = store::call("lease", move |db| db.lease(id, &skey2, Some(&branch2), Some(&dir_s), LEASE)).await;
                // Before the brief is built: the worker's prompt carries its persona (ADR 0046). A write, so on moe-io too.
                if epoch.is_some() {
                    let _ = store::call("persona assign", move |db| super::personas::assign_in(db, &card2)).await;
                }
                me.post_named("worker_leased", move |h| h.worker_leased(WorkerLeased { sid, id, project, base, branch, dir, prev_lane, epoch, brief, skey, resumed: resumed.is_some(), paused }, tx));
            })
            .detach();
    }

    /// The lease answered (one actor message): the brief goes out, or the spawn is undone.
    fn worker_leased(&mut self, l: WorkerLeased, tx: oneshot::Sender<SpawnReply>) {
        let WorkerLeased { sid, id, project, base, branch, dir, prev_lane, epoch, brief, skey, resumed, paused } = l;
        let Some(epoch) = epoch else {
            tracing::warn!(card = id, sid, "spawn_worker: could not lease the card");
            self.board_dirty();
            let _ = tx.send(Err("could not lease the card".into()));
            return;
        };
        // The lease moved the card inbox → building behind move_card's back: plugins hear it too.
        if let Some(card) = self.cached_card(id) {
            if let Some(from) = super::cards::moved_from(&prev_lane, &card) {
                self.plugins.card_moved(&card, from);
            }
            // The cache holds the epoch the lease took, so the turn end of this worker renews that lease (card #534): with no window nothing else
            // refreshes the cache from the database, and a heartbeat with the epoch the card had before the lease would renew nothing.
            if card.lease_epoch != epoch {
                let mut leased = card;
                leased.lease_epoch = epoch;
                self.put_card_in_cache(&leased);
            }
        }
        if resumed {
            // The same session, the same conversation: no brief again, only the new epoch (card #737).
            self.send_system(sid, resume_text(epoch, &base), "worker");
        } else {
            self.start_worker_brief(sid, id, project, base, epoch, brief);
        }
        self.board_dirty();
        tracing::info!(card = id, sid, %branch, epoch, resumed, "worker spawned");
        // The engine the person picked for workers goes before the one that was asked for: who asked reads here which it got.
        let (agent, model) = self.session(sid).map(|s| (s.agent.code(), s.model.clone())).unzip();
        let mut reply = json!({"session_id": skey, "card": id, "branch": branch, "worktree": dir, "epoch": epoch, "agent": agent, "model": model.flatten()});
        if resumed {
            reply["resumed"] = json!(true);
        }
        if let Some(v) = paused {
            reply["paused"] = json!(v);
            reply["message"] = json!(format!("started; {v_code} was paused and is next in line", v_code = store::code_of(v)));
        }
        let _ = tx.send(Ok(reply.to_string()));
    }

    /// Sets the card's worktree up off the actor, then sends the worker its brief. Also run on launch for a worker whose first turn never
    /// started (Moe restarted seconds after the spawn).
    pub fn start_worker_brief(&mut self, sid: u64, id: i64, proj: PathBuf, base: String, epoch: i64, brief: String) {
        let Some(card) = self.cached_card(id) else { return };
        let Some(me) = self.mailbox.clone() else { return };
        let (dir, branch) = (worktree_dir(&proj, id), super::worktree::card_branch(&card));
        let (dir2, branch2) = (dir.clone(), branch.clone());
        // The consequences report's mitigations ride along with every brief (ADR 0030).
        let mitigations = super::shown_report(&card).map_or_default(|(_, r)| r.brief_block());
        // The orchestrator's decisions on the card come after the brief, whoever wrote it (card #635).
        let log = store::read("events", |db| db.events(id)).unwrap_or_default();
        let brief = if card.bundle {
            // A bundle's worker gets the bundle's brief, then each member in order with its own decisions (card #696).
            let members = store::read("bundle members", |db| db.bundle_members(id)).unwrap_or_default();
            let with_log: Vec<_> = members.into_iter().map(|m| { let l = store::read("events", |db| db.events(m.id)).unwrap_or_default(); (m, l) }).collect();
            super::bundle::bundle_brief(&brief, &log, &with_log)
        } else {
            super::autopilot::brief_with_decisions(&brief, &log, super::autopilot::BRIEF_CAP)
        };
        let contract = self.session(sid).and_then(crate::session::Session::held).map_or_default(|c| format!("\n\n{}", c.words()));
        let (brief, persona) = (format!("{brief}{mitigations}{contract}"), super::personas::for_card(id));
        // FigCraft is read alongside the worktree setup, with its own timeout: it never delays or blocks the spawn.
        let frames = store::read("card frames", |db| db.card_frames(id)).unwrap_or_default();
        self.runtime
            .spawn(async move {
                let design_project = proj.clone();
                let design = smol::unblock(move || crate::design_link::design_section(&design_project, &frames));
                let r = smol::unblock(move || {
                    ensure_worktree(&proj, id, &branch, &base).map(|(_, created)| {
                        let failed = setup_worktree(&proj, &dir, &branch, id, created);
                        // Only a reused worktree can be behind: a new one was just cut from the base.
                        let sync = if created { super::BaseSync::default() } else { super::sync_with_base(&dir, &branch, &base, id) };
                        (failed, sync)
                    })
                })
                .await;
                match r {
                    Ok((failed, sync)) => {
                        if let Some(e) = failed {
                            store::log_card("setup note", id, "note", &e);
                        }
                        if let Some(n) = &sync.note {
                            store::log_card("base sync note", id, "note", n);
                        }
                        // Built after the base sync: the memory block is read from the tree the worker will see.
                        let prompt = worker_prompt(&card, &dir2, &branch2, epoch, &brief, persona.as_ref());
                        let prompt = prompt + &sync.brief_line.unwrap_or_default() + &design.await;
                        me.post_named("worker_brief", move |h| h.send_system(sid, prompt, "worker"));
                    }
                    Err(e) => me.post_named("worker_not_started", move |h| h.worker_not_started(sid, id, &e)),
                }
            })
            .detach();
    }

    /// The worktree could not be made: the worker never started, so its lease and session go and the card returns to the inbox with the reason.
    pub fn worker_not_started(&mut self, sid: u64, card: i64, err: &str) {
        tracing::error!(sid, card, error = %err, "worker worktree failed; spawn undone");
        // Autopilot must not retry this card in a loop; the orchestrator hears it through the move below.
        self.autopilot.spawn_failed.insert(card);
        if let Some(s) = self.session(sid) {
            store::delete(&s.key.clone());
        }
        self.sessions.retain(|s| s.id != sid);
        store::send("release", move |db| db.release(card));
        match self.move_card_planned(card, "inbox", Some(&format!("worker could not start: {err}"))) {
            Ok(moved) => self.park_card_moved(moved),
            Err(e) => tracing::warn!(card, error = %e, "worker_not_started: the card was not moved"),
        }
        self.board_dirty();
    }

    /// A session Moe starts on its own (the clean-context reviewer; the worker's is `spawn_worker_go`, card #533): it takes neither the screen nor
    /// the model the user is picking. `branch` is the one the caller knows (a card's), so no git runs here (card #534).
    pub fn create_background_session(&mut self, agent: AgentKind, cwd: PathBuf, parent: Option<u64>, branch: Option<String>) -> u64 {
        // The user's worktrees are listed under their project, not as projects of their own (`add_project` skips a worker's worktree).
        if !self.in_worktree(&cwd) && self.add_project(cwd.clone()) {
            self.park_ui_effect(crate::agent_event::UiEffect::ProjectAdded(cwd.clone()));
        }
        // Workers and reviewers too: an agent Moe starts works in the mode the user chose.
        let (level, mode) = (self.new_session.level, self.new_session.perm_mode.clone());
        self.insert_session(agent, cwd, parent, branch, level, &mode)
    }

    /// The gates passed: a reviewer with a clean context reads the diff (card #534, whole on the actor). With no worktree to read, the card goes
    /// to `ready`. The reviewer's session shows in the sidebar through the snapshot, and its brief goes out like any message.
    pub fn spawn_reviewer(&mut self, card: &moe_db::Card) {
        let Some(dir) = card.worktree.clone().map(PathBuf::from).filter(|d| d.is_dir()) else {
            match self.move_card_planned(card.id, "ready", Some("gates passed (no worktree to review)")) {
                Ok(moved) => self.park_card_moved(moved),
                Err(e) => tracing::warn!(card = card.id, error = %e, "the card without a worktree was not moved to ready"),
            }
            return;
        };
        let project = PathBuf::from(&card.project);
        let base = base_branch(&project).unwrap_or_else(|| "HEAD~1".into());
        let frames = store::read("card frames", |db| db.card_frames(card.id)).unwrap_or_default();
        // Fast lane (ADR 0119): a small, low-risk diff goes to ready without the reviewer. One quick `git diff --numstat` on the actor.
        if !card.bundle && frames.is_empty() && super::fast_lane::enabled(&project) {
            match super::fast_lane::check(&dir, &base, "HEAD") {
                Ok(size) => {
                    let note = format!("trilha rápida: gates passaram e o diff é pequeno ({size}); sem revisor (ADR 0119)");
                    match self.move_card_planned(card.id, "ready", Some(&note)) {
                        Ok(moved) => self.park_card_moved(moved),
                        Err(e) => tracing::warn!(card = card.id, error = %e, "the fast-lane card was not moved to ready"),
                    }
                    return;
                }
                Err(why) => tracing::info!(card = card.id, why, "normal lane: the reviewer reads the diff"),
            }
        }
        let parent = self.coordinator(&project);
        let orch = parent.and_then(|c| self.session(c)).map_or(self.new_session.agent, |s| s.agent);
        let (agent, model) = super::cards::reviewer_pick(super::project_pick(&project, "reviewer_agent").as_deref(), super::project_pick(&project, "reviewer_model"), orch);
        let sid = self.create_background_session(agent, dir, parent, card.branch.clone());
        self.edit(sid, SessionEdit::Assign(Assign { role: Some("reviewer"), model, level: Some(moe_core::Level::Off), card_id: Some(card.id), title: Some(format!("{} {}", card.code(), card.title)), ..Default::default() }));
        self.save(sid);
        tracing::info!(card = card.id, sid, "clean-context reviewer started");
        let prompt = super::reviewer_prompt(card, &base, card.lease_epoch, &super::consequences::spec_mitigations(card), super::personas::for_card(card.id).as_ref().map(|p| p.name.as_str())) + &crate::design_link::review_instructions(&frames);
        let prompt = if card.bundle { prompt + &super::bundle::reviewer_block(&store::read("bundle members", |db| db.bundle_members(card.id)).unwrap_or_default()) } else { prompt };
        self.send_system(sid, prompt, "worker");
        self.board_dirty();
    }

    /// The defaults a new session starts with (what the user last picked): posted by the shell.
    pub fn set_new_session_defaults(&mut self, defaults: NewSessionDefaults) {
        self.new_session = defaults;
    }
}

struct WorkerLeased {
    sid: u64,
    id: i64,
    project: PathBuf,
    base: String,
    branch: String,
    dir: PathBuf,
    prev_lane: String,
    epoch: Option<i64>,
    brief: String,
    skey: String,
    /// The card's paused session came back: it is told to continue, not briefed again.
    resumed: bool,
    /// The card whose worker was paused to make room.
    paused: Option<i64>,
}
