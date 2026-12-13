//! Every change the shell makes to a session, as a typed message (card #462, ADR 0055 stage (a), step 2).
//!
//! The shell used to reach into `host.sessions` with `session_mut` and change fields itself. Now it names the change
//! ([`SessionEdit`]) and the host applies it ([`Host::edit`]), so the mutation of session state lives in one place that
//! the actor of #500 can run on its own thread: the same enum becomes the mailbox message and `Edited` its reply. The
//! shell keeps no `&mut Session`. `Host::edit` is the only door; a ratchet in the shell's tests counts the old ones
//! and only lets the number go down (see `app/characterization/session_writes.rs`).
//!
//! Nothing here touches gpui, the screen, or the clock beyond what the session methods already did.

use std::collections::BTreeSet;
use std::path::PathBuf;

use moe_acp::AgentKind;
use moe_core::{Item, Level, Permission};
use serde_json::Value;

use crate::connect::idle_compact_allowed;
use crate::host::Host;
use crate::session::{AgentConnection, PendingMessage};

/// What the user did to an open `AskUserQuestion` card (what the closures of `Moe::ask` used to be).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskEdit {
    /// Next / Submit.
    Next,
    /// Skip: the question answers "[No preference]".
    Skip,
    /// Show question `n`.
    Go(usize),
    /// Pick option `o` of the question on screen.
    Pick(usize),
    /// Move the highlight.
    Cursor { down: bool },
    /// The "Other" text of the question on screen.
    SetOther(String),
}

/// Where a message waiting for the agent goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// After what is queued (a queued message, a steer waiting its turn).
    Back,
    /// Ahead of the queue, and the running turn is cancelled so it goes out next (an interrupt).
    FrontAndCancel,
}

/// A change of who a session is: role, title, level, card and the like. Only the fields that are `Some` change.
#[derive(Clone, Debug, Default)]
pub struct Assign {
    pub role: Option<&'static str>,
    pub title: Option<String>,
    pub level: Option<Level>,
    /// Kept as it is when `None` (a pick the user never made does not wipe the session's own).
    pub model: Option<String>,
    pub card_id: Option<i64>,
    pub branch_name: Option<String>,
    pub worktree: Option<PathBuf>,
    /// A side chat: no auto-approval, a small model on Claude.
    pub side_defaults: bool,
    /// The instructions ride on the next message and show as the first row of the conversation.
    pub brief: Option<String>,
    /// The instructions ride on the next message only (the conversation already shows them).
    pub preamble: Option<String>,
}

/// One change to one session.
pub enum SessionEdit {
    ToggleQueueCollapsed,
    SetConnecting(bool),
    /// Marks the session connecting and starts a new generation of its connection (ADR 0031/0033).
    BeginConnect,
    /// What the agent is told when it opens: the session's own choices. Also arms the Antigravity history drop.
    ConnectMeta,
    /// A background task woke the agent: counts as activity.
    TouchActivityIfAwake,
    /// Starts the silent idle `/compact` when allowed. `Edited::Started(true)` says the shell sends it.
    StartIdleCompaction {
        asleep: bool,
    },
    AnswerPermission {
        idx: usize,
        option: usize,
    },
    AnswerQuestions {
        idx: usize,
        answers: moe_proto::Answers,
        skipped_label: String,
    },
    Ask {
        idx: usize,
        edit: AskEdit,
    },
    /// The council's verdict on a permission request (only while nobody answered it).
    CouncilAnswer {
        idx: usize,
        yes: bool,
        note: String,
    },
    /// Marks suggestion `idx` sent and returns its prompt.
    TakeSuggestion {
        idx: usize,
    },
    FillSlot {
        slot: u64,
        blocks: Vec<Value>,
        first: bool,
    },
    Enqueue {
        message: PendingMessage,
        place: Place,
    },
    HaltAndArchive,
    SetChoice {
        model: Option<String>,
        effort: Option<String>,
    },
    /// /clear: the conversation and the agent go, an orchestrator keeps `instructions` for its next message.
    Clear {
        instructions: Option<String>,
    },
    /// The session's transcript is read from the db now. `Edited::Key` is the key to load, `None` when it is in or loading.
    BeginLoad,
    SetSleepCut(bool),
    Assign(Assign),
    /// The worker's brief never went out: takes the unsent row back so the resend does not show it twice.
    PopUnsentBrief,
    /// The queue's next message, when the agent is idle (`Host::next_queued`). `Edited::Next`.
    NextQueued {
        asleep: bool,
    },
    /// Starts a steer of queued message `mid`; `blocks_of` builds its content blocks. `Edited::Steer`.
    BeginSteer {
        mid: u64,
        blocks_of: fn(&PendingMessage) -> Vec<Value>,
    },
    /// The agent answered a steer (card #503: the continuation of the shell's spawn, typed). `Edited::SteerDone`.
    SteerReply {
        generation: u64,
        mid: u64,
        reply: Result<Value, moe_acp::AcpError>,
    },
    /// What the user's action on queued message `mid` needs next. `Edited::Plan`.
    PlanQueueAction {
        mid: u64,
        action: crate::queue::QueueAction,
    },
    /// The agent answered a change of steer. `Edited::ChangeDone`.
    ChangeReply {
        generation: u64,
        mid: u64,
        action: crate::queue::QueueAction,
        reply: Result<Value, moe_acp::AcpError>,
    },
    /// A message that cannot go out yet waits in the queue. `Edited::Done`.
    HoldMessage {
        text: String,
        images: Vec<moe_core::Img>,
        files: Vec<moe_core::FileRef>,
        system: Option<String>,
    },
    /// Builds the prompt of a user or system message and writes it in the transcript. `Edited::Built`.
    BuildPrompt {
        text: String,
        images: Vec<moe_core::Img>,
        files: Vec<moe_core::FileRef>,
        system: Option<String>,
        designs_text: String,
    },
    /// Where `blocks` go: now, or held while the transcript loads. `Edited::Route`.
    RouteBlocks {
        blocks: Vec<Value>,
        first: bool,
    },
    /// Takes `blocks` to the agent, or buffers them until it is connected. `Edited::Delivery`.
    BeginDelivery {
        blocks: Vec<Value>,
        first: bool,
    },
    /// The model config the prompt waited for was answered (the continuation of `deliver_blocks`). `Edited::Model`.
    ModelConfigReply {
        generation: u64,
        started: Option<std::time::Instant>,
        result: Result<(), moe_acp::AcpError>,
    },
    /// Asks the agent to cancel the turn. `Edited::Cancel` holds when the turn started (the stuck check's key).
    BeginCancel,
    /// 5 s after a cancel: is the turn that started at `started` still running? `Edited::Stuck`.
    TurnStuck {
        started: Option<std::time::Instant>,
    },
}

/// What a [`SessionEdit`] hands back, when it has something to.
pub enum Edited {
    Done,
    Started(bool),
    Key(Option<String>),
    Prompt(Option<String>),
    Slot(Vec<(Vec<Value>, bool)>),
    Ask(AskDone),
    Connect(ConnectStart),
    Meta(ConnectMeta),
    Next(Option<crate::queue::Next>),
    Steer(Option<crate::queue::SteerRequest>),
    SteerDone(crate::queue::SteerDone),
    Plan(crate::queue::QueuePlan),
    ChangeDone(crate::queue::ChangeDone),
    Built(Option<crate::send::BuiltPrompt>),
    Route(Result<Option<Vec<Value>>, crate::send::Hold>),
    Delivery(crate::send::Delivery),
    Model(crate::send::ModelStep),
    Cancel(Option<Option<std::time::Instant>>),
    Stuck(bool),
}

/// The result of an [`AskEdit`].
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AskDone {
    /// Every question has an answer: send them.
    pub send: bool,
    /// The question changed: its own "Other" text goes into the field.
    pub other_text: Option<String>,
    /// The pick landed on "Other": the keyboard goes to its field.
    pub picked_other: bool,
}

/// A connection attempt that has begun.
pub struct ConnectStart {
    pub generation: u64,
    pub connection: AgentConnection,
    pub agent: AgentKind,
    pub cwd: PathBuf,
    pub profile_id: Option<String>,
}

/// The session's own choices the agent is told when it opens.
#[derive(Debug)]
pub struct ConnectMeta {
    pub key: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub resume: Option<String>,
    pub perm_mode: String,
}

fn brief_row(text: &str) -> Item {
    Item::User {
        text: text.to_string(),
        images: vec![],
        files: vec![],
        at: moe_db::now() as u64,
        system: Some("orchestrator".into()),
    }
}

impl Host {
    /// Applies `edit` to session `sid`. `None` when there is no such session.
    pub fn edit(&mut self, sid: u64, edit: SessionEdit) -> Option<Edited> {
        // The queue's edits are the Host's own logic (`queue.rs`), which takes the whole Host.
        let edit = match edit {
            SessionEdit::NextQueued { asleep } => {
                return self
                    .session(sid)
                    .is_some()
                    .then(|| Edited::Next(self.next_queued(sid, asleep)));
            }
            SessionEdit::BeginSteer { mid, blocks_of } => {
                return self
                    .session(sid)
                    .is_some()
                    .then(|| Edited::Steer(self.begin_steer(sid, mid, blocks_of)));
            }
            SessionEdit::SteerReply {
                generation,
                mid,
                reply,
            } => {
                return self
                    .session(sid)
                    .is_some()
                    .then(|| Edited::SteerDone(self.finish_steer(sid, generation, mid, reply)));
            }
            SessionEdit::PlanQueueAction { mid, action } => {
                return self
                    .session(sid)
                    .is_some()
                    .then(|| Edited::Plan(self.plan_queue_action(sid, mid, action)));
            }
            SessionEdit::ChangeReply {
                generation,
                mid,
                action,
                reply,
            } => {
                return self.session(sid).is_some().then(|| {
                    Edited::ChangeDone(self.finish_change(sid, generation, mid, action, reply))
                });
            }
            SessionEdit::HoldMessage {
                text,
                images,
                files,
                system,
            } => {
                self.hold_message(sid, text, images, files, system.as_deref());
                return Some(Edited::Done);
            }
            SessionEdit::BuildPrompt {
                text,
                images,
                files,
                system,
                designs_text,
            } => {
                return Some(Edited::Built(self.build_prompt(
                    sid,
                    text,
                    images,
                    files,
                    system.as_deref(),
                    designs_text,
                )));
            }
            SessionEdit::RouteBlocks { blocks, first } => {
                return Some(Edited::Route(self.route_blocks(sid, blocks, first)));
            }
            SessionEdit::BeginDelivery { blocks, first } => {
                return Some(Edited::Delivery(self.begin_delivery(sid, blocks, first)));
            }
            SessionEdit::ModelConfigReply {
                generation,
                started,
                result,
            } => {
                return Some(Edited::Model(
                    self.after_model_config(sid, generation, started, result),
                ));
            }
            SessionEdit::BeginCancel => return Some(Edited::Cancel(self.begin_cancel(sid))),
            SessionEdit::TurnStuck { started } => {
                return Some(Edited::Stuck(self.turn_is_stuck(sid, started)));
            }
            other => other,
        };
        let s = self.sessions.iter_mut().find(|s| s.id == sid)?;
        Some(match edit {
            SessionEdit::ToggleQueueCollapsed => {
                s.queue_collapsed = !s.queue_collapsed;
                Edited::Done
            }
            SessionEdit::SetConnecting(on) => {
                s.connecting = on;
                Edited::Done
            }
            SessionEdit::BeginConnect => {
                s.connecting = true;
                let generation = s.connection.advance();
                Edited::Connect(ConnectStart {
                    generation,
                    connection: s.connection.clone(),
                    agent: s.agent,
                    cwd: s.cwd.clone(),
                    profile_id: s.profile_id.clone(),
                })
            }
            SessionEdit::ConnectMeta => {
                // Antigravity resumes with session/load and replays its history: drop the replay.
                s.replaying = s.agent == AgentKind::Agy && s.t.resume.is_some();
                Edited::Meta(ConnectMeta {
                    key: s.key.clone(),
                    model: s.model.clone(),
                    effort: s.effort.clone(),
                    resume: s.t.resume.clone(),
                    perm_mode: s.perm_mode.clone(),
                })
            }
            SessionEdit::TouchActivityIfAwake => {
                if s.t.awake.is_some() {
                    s.last_activity = std::time::SystemTime::now();
                }
                Edited::Done
            }
            SessionEdit::StartIdleCompaction { asleep } => {
                if !idle_compact_allowed(
                    s.running,
                    s.connecting,
                    s.client.is_some() && s.acp_id.is_some(),
                    s.idle_compacting,
                    asleep,
                ) {
                    return Some(Edited::Started(false));
                }
                tracing::info!(sid, key = %s.key, "starting idle compaction before prompt cache expires");
                s.idle_compacting = true;
                if s.idle_compacted_at != Some(s.last_activity) {
                    s.idle_compact_failures = 0;
                    s.idle_compact_failed_at = None;
                }
                s.idle_compacted_at = Some(s.last_activity);
                if !s
                    .t
                    .items
                    .iter()
                    .rev()
                    .take(3)
                    .any(|it| matches!(it, Item::Compact { done: false, .. }))
                {
                    s.t.items.push(Item::Compact {
                        done: false,
                        from: 0,
                        to: None,
                        idle: true,
                    });
                }
                Edited::Started(true)
            }
            SessionEdit::AnswerPermission { idx, option } => {
                let client = s.client.clone();
                if let Some(Item::Permission(p)) = s.t.items.get_mut(idx)
                    && p.answer.is_none()
                    && let Some(o) = p.options.get(option)
                {
                    tracing::info!(sid, option = %o.kind, "permission answered");
                    if let Some(c) = client {
                        c.respond(p.rpc_id.to_json(), moe_acp::permission_selected(&o.id));
                    }
                    p.answer = Some(o.name.clone());
                }
                Edited::Done
            }
            SessionEdit::AnswerQuestions {
                idx,
                answers,
                skipped_label,
            } => {
                let client = s.client.clone();
                if let Some(Item::Permission(p)) = s.t.items.get_mut(idx)
                    && p.answer.is_none()
                {
                    tracing::info!(sid, questions = answers.len(), "questions answered");
                    p.answer = Some(
                        answers
                            .iter()
                            .map(|(_, c)| c.joined())
                            .map(|a| {
                                if a == moe_core::NO_PREFERENCE {
                                    skipped_label.clone()
                                } else {
                                    a
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" · "),
                    );
                    if let Some(c) = client {
                        c.respond(
                            p.rpc_id.to_json(),
                            moe_acp::permission_answered(&Value::Object(
                                answers
                                    .iter()
                                    .map(|(q, c)| (q.clone(), serde_json::json!(c)))
                                    .collect(),
                            )),
                        );
                    }
                }
                Edited::Done
            }
            SessionEdit::Ask { idx, edit } => {
                let Some(Item::Permission(p)) =
                    s.t.items
                        .get_mut(idx)
                        .filter(|it| matches!(it, Item::Permission(p) if p.answer.is_none()))
                else {
                    return Some(Edited::Ask(AskDone::default()));
                };
                Edited::Ask(apply_ask(p, edit))
            }
            SessionEdit::CouncilAnswer { idx, yes, note } => {
                if matches!(s.t.items.get(idx), Some(Item::Permission(p)) if p.answer.is_none()) {
                    crate::perm::answer_permission_by_council(s, idx, yes, note);
                }
                Edited::Done
            }
            SessionEdit::TakeSuggestion { idx } => {
                use moe_core::Decision;
                let prompt = match s.t.items.get_mut(idx) {
                    Some(Item::Orchestrator {
                        decision: Decision::Continue(next),
                        sent,
                    }) if !*sent => {
                        *sent = true;
                        Some(next.prompt())
                    }
                    _ => None,
                };
                if prompt.is_some() {
                    s.rounds = 0;
                }
                Edited::Prompt(prompt)
            }
            SessionEdit::FillSlot {
                slot,
                blocks,
                first,
            } => Edited::Slot(s.fill_slot(slot, blocks, first)),
            SessionEdit::Enqueue { message, place } => {
                match place {
                    Place::Back => s.queued.push(message),
                    // Ahead of the queue: turn_done's send_queued runs it once the cancel lands.
                    Place::FrontAndCancel => {
                        s.queued.insert(0, message);
                        if let (Some(c), Some(a)) = (&s.client, &s.acp_id) {
                            c.cancel(a);
                        }
                    }
                }
                Edited::Done
            }
            SessionEdit::HaltAndArchive => {
                s.halt_and_archive();
                Edited::Done
            }
            SessionEdit::SetChoice { model, effort } => {
                s.model = model;
                s.effort = effort;
                Edited::Done
            }
            SessionEdit::Clear { instructions } => {
                s.halt_agent();
                s.idle_compacting = false;
                s.idle_compacted_at = None;
                s.queue.clear();
                s.queued.clear();
                s.last_seq = 0;
                s.t = moe_core::Transcript::default();
                if let Some(text) = instructions {
                    s.t.items.push(brief_row(&text));
                    s.preamble = Some(text);
                }
                Edited::Done
            }
            SessionEdit::BeginLoad => {
                if s.transcript_loaded || s.transcript_loading {
                    return Some(Edited::Key(None));
                }
                s.transcript_loading = true;
                Edited::Key(Some(s.key.clone()))
            }
            SessionEdit::SetSleepCut(on) => {
                s.sleep_cut = on;
                Edited::Done
            }
            SessionEdit::Assign(a) => {
                if let Some(role) = a.role {
                    s.role = role.into();
                }
                if let Some(title) = a.title {
                    s.title = title;
                }
                if let Some(level) = a.level {
                    s.level = level;
                }
                if a.model.is_some() {
                    s.model = a.model;
                }
                if a.card_id.is_some() {
                    s.card_id = a.card_id;
                }
                if a.branch_name.is_some() {
                    s.branch_name = a.branch_name;
                }
                if a.worktree.is_some() {
                    s.worktree = a.worktree;
                }
                if a.side_defaults {
                    if s.agent == AgentKind::Claude {
                        s.model = Some("haiku".into());
                    }
                    if matches!(s.perm_mode.as_str(), "auto" | "bypassPermissions") {
                        s.perm_mode = "default".into();
                    }
                }
                if let Some(text) = a.brief {
                    s.t.items.push(brief_row(&text));
                    s.preamble = Some(text);
                }
                if a.preamble.is_some() {
                    s.preamble = a.preamble;
                }
                Edited::Done
            }
            SessionEdit::PopUnsentBrief => {
                if matches!(s.t.items.last(), Some(Item::User { system: Some(k), .. }) if k == "worker")
                {
                    s.t.items.pop();
                }
                Edited::Done
            }
            // Taken above, before the session is borrowed.
            SessionEdit::NextQueued { .. }
            | SessionEdit::BeginSteer { .. }
            | SessionEdit::SteerReply { .. }
            | SessionEdit::PlanQueueAction { .. }
            | SessionEdit::ChangeReply { .. }
            | SessionEdit::HoldMessage { .. }
            | SessionEdit::BuildPrompt { .. }
            | SessionEdit::RouteBlocks { .. }
            | SessionEdit::BeginDelivery { .. }
            | SessionEdit::ModelConfigReply { .. }
            | SessionEdit::BeginCancel
            | SessionEdit::TurnStuck { .. } => unreachable!("handled before the borrow"),
        })
    }

    /// Marks the sessions a previous run left cut (called once after the sessions load).
    pub fn restore_cuts(&mut self, keys: &[String]) {
        for s in self.sessions.iter_mut().filter(|s| keys.contains(&s.key)) {
            s.sleep_cut = true;
        }
    }

    /// `(agent, profile)` fell asleep on its plan limit: its live sessions are cut mid-turn when a turn was active.
    /// Returns how many sessions that is and the projects of the cards its workers and reviewers hold.
    pub fn cut_sessions_asleep(
        &mut self,
        agent: AgentKind,
        profile: Option<&str>,
    ) -> (usize, BTreeSet<PathBuf>) {
        let mut projects = BTreeSet::new();
        let mut n = 0;
        for s in self.sessions.iter_mut().filter(|s| {
            !s.archived
                && s.role != "side"
                && s.agent == agent
                && s.profile_id.as_deref() == profile
        }) {
            n += 1;
            s.sleep_cut |= s.turn_active();
            if let Some(c) = s
                .card_id
                .and_then(|c| crate::store::read("card", |db| db.card(c)))
                && matches!(s.role.as_str(), "worker" | "reviewer")
            {
                projects.insert(PathBuf::from(c.project));
            }
        }
        (n, projects)
    }

    /// The transcripts of `keys` are being read in the background.
    pub fn mark_loading(&mut self, keys: &[String]) {
        for s in self.sessions.iter_mut().filter(|s| keys.contains(&s.key)) {
            s.transcript_loading = true;
        }
    }

    /// A background read came back: every session is done loading, and what was read is applied. Returns the ids
    /// whose transcript came in.
    pub fn apply_loaded(&mut self, loaded: Vec<crate::store::LoadedTranscript>) -> Vec<u64> {
        let mut ids = vec![];
        for l in loaded {
            if let Some(s) = self.sessions.iter_mut().find(|s| s.key == l.key) {
                // What the load read is on disk as it is: a restart need not save it again (card #336).
                if s.apply_transcript(l.t)
                    && let Some(seed) = l.seed
                {
                    crate::store::seed_loaded(&s.key, &s.t, seed);
                }
                ids.push(s.id);
            }
        }
        // A session that was not found in the database stays unloaded and unsaved: nothing to overwrite.
        for s in &mut self.sessions {
            s.transcript_loading = false;
        }
        ids
    }
}

fn apply_ask(p: &mut Permission, edit: AskEdit) -> AskDone {
    let page = p.page;
    let mut done = AskDone::default();
    match edit {
        AskEdit::Next => done.send = p.next(),
        AskEdit::Skip => done.send = p.skip(),
        AskEdit::Go(n) => p.go(n),
        AskEdit::Pick(o) => {
            done.picked_other = p
                .questions
                .get(p.page)
                .is_some_and(|x| x.options.len() == o)
                && !(p.questions[p.page].multi && p.is_picked(p.page, o));
            p.pick(p.page, o);
        }
        AskEdit::Cursor { down } => p.move_cursor(down),
        AskEdit::SetOther(text) => p.set_other(p.page, &text),
    }
    done.other_text = (p.page != page).then(|| p.other_of(p.page).to_string());
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;

    fn host_with(id: u64) -> Host {
        let mut h = Host::new();
        h.sessions.push(Session::new(
            id,
            AgentKind::Claude,
            "/tmp".into(),
            Level::default(),
        ));
        h
    }

    fn ask_item() -> Item {
        let p: Permission = serde_json::from_value(serde_json::json!({
            "rpc_id": 5, "title": "q", "command": null, "options": [], "answer": null,
            "questions": [
                {"header": "h", "question": "A?", "multi": false, "options": [["x", "d"], ["y", "d"]]},
                {"header": "h", "question": "B?", "multi": false, "options": [["z", "d"]]}
            ]
        }))
        .expect("a permission");
        Item::Permission(p)
    }

    #[test]
    fn a_missing_session_is_none_and_changes_nothing() {
        let mut h = host_with(1);
        assert!(h.edit(2, SessionEdit::ToggleQueueCollapsed).is_none());
        assert!(!h.sessions[0].queue_collapsed);
        assert!(h.edit(1, SessionEdit::ToggleQueueCollapsed).is_some());
        assert!(h.sessions[0].queue_collapsed);
    }

    /// ADR 0031/0033: each connect starts a new generation, and the connection the shell gets back is the session's own.
    #[test]
    fn begin_connect_marks_connecting_and_advances_the_generation() {
        let mut h = host_with(1);
        let Some(Edited::Connect(a)) = h.edit(1, SessionEdit::BeginConnect) else {
            panic!("connect")
        };
        let Some(Edited::Connect(b)) = h.edit(1, SessionEdit::BeginConnect) else {
            panic!("connect")
        };
        assert!(h.sessions[0].connecting);
        assert_eq!(b.generation, a.generation + 1);
        assert!(crate::connect::is_current_connection(
            &h.sessions,
            1,
            b.generation
        ));
        assert!(
            !crate::connect::is_current_connection(&h.sessions, 1, a.generation),
            "the older attempt is superseded"
        );
    }

    /// Steer priority as before: a queued message goes behind, an interrupt goes ahead of the queue.
    #[test]
    fn enqueue_places_a_message_behind_or_ahead() {
        let mut h = host_with(1);
        let m = |t: &str| PendingMessage::new(t.into(), vec![], None);
        h.edit(
            1,
            SessionEdit::Enqueue {
                message: m("one"),
                place: Place::Back,
            },
        );
        h.edit(
            1,
            SessionEdit::Enqueue {
                message: m("two"),
                place: Place::Back,
            },
        );
        h.edit(
            1,
            SessionEdit::Enqueue {
                message: m("now"),
                place: Place::FrontAndCancel,
            },
        );
        let order: Vec<&str> = h.sessions[0]
            .queued
            .iter()
            .map(|q| q.text.as_str())
            .collect();
        assert_eq!(order, ["now", "one", "two"]);
    }

    #[test]
    fn ask_edits_move_pages_and_report_the_other_text() {
        let mut h = host_with(1);
        h.sessions[0].t.items.push(ask_item());
        let done = |h: &mut Host, e| match h.edit(1, SessionEdit::Ask { idx: 0, edit: e }) {
            Some(Edited::Ask(d)) => d,
            _ => panic!("an ask edit answers with AskDone"),
        };
        assert!(
            !done(&mut h, AskEdit::Next).send,
            "an unanswered page does not move on"
        );
        let d = done(&mut h, AskEdit::Pick(2));
        assert!(d.picked_other, "option 2 is Other on a two-option question");
        assert_eq!(
            done(&mut h, AskEdit::SetOther("typed".into())),
            AskDone::default()
        );
        let d = done(&mut h, AskEdit::Next);
        assert_eq!(
            d.other_text.as_deref(),
            Some(""),
            "the second question's own Other text goes to the field"
        );
        let Item::Permission(p) = &h.sessions[0].t.items[0] else {
            panic!("permission")
        };
        assert_eq!((p.page, p.other_of(0)), (1, "typed"));
        // An answered card takes no more edits.
        done(&mut h, AskEdit::Pick(0));
        h.sessions[0].t.items.iter_mut().for_each(|i| {
            if let Item::Permission(p) = i {
                p.answer = Some("done".into());
            }
        });
        assert_eq!(done(&mut h, AskEdit::Go(0)), AskDone::default());
        let Item::Permission(p) = &h.sessions[0].t.items[0] else {
            panic!("permission")
        };
        assert_eq!(p.page, 1);
    }

    #[test]
    fn clear_empties_the_conversation_and_keeps_the_briefing() {
        let mut h = host_with(1);
        h.sessions[0].t.push_user("hello".into(), vec![]);
        h.sessions[0]
            .queued
            .push(PendingMessage::new("later".into(), vec![], None));
        h.edit(
            1,
            SessionEdit::Clear {
                instructions: Some("be the boss".into()),
            },
        );
        let s = &h.sessions[0];
        assert!(s.queued.is_empty());
        assert_eq!(s.t.items.len(), 1);
        assert_eq!(s.preamble.as_deref(), Some("be the boss"));
        h.edit(1, SessionEdit::Clear { instructions: None });
        assert!(h.sessions[0].t.items.is_empty());
    }

    #[test]
    fn a_load_begins_once_and_assign_keeps_what_it_is_not_given() {
        let mut h = host_with(1);
        h.sessions[0].transcript_loaded = false;
        assert!(matches!(
            h.edit(1, SessionEdit::BeginLoad),
            Some(Edited::Key(Some(_)))
        ));
        assert!(
            matches!(h.edit(1, SessionEdit::BeginLoad), Some(Edited::Key(None))),
            "already loading"
        );
        h.sessions[0].model = Some("picked".into());
        h.edit(
            1,
            SessionEdit::Assign(Assign {
                role: Some("worker"),
                card_id: Some(7),
                title: Some("#7 t".into()),
                ..Default::default()
            }),
        );
        let s = &h.sessions[0];
        assert_eq!(
            (
                s.role.as_str(),
                s.card_id,
                s.title.as_str(),
                s.model.as_deref()
            ),
            ("worker", Some(7), "#7 t", Some("picked"))
        );
        // The worker's unsent brief comes back out; anything else stays.
        h.sessions[0].t.items.push(Item::User {
            text: "brief".into(),
            images: vec![],
            files: vec![],
            at: 1,
            system: Some("worker".into()),
        });
        h.edit(1, SessionEdit::PopUnsentBrief);
        assert!(h.sessions[0].t.items.is_empty());
        h.sessions[0].t.push_user("mine".into(), vec![]);
        h.edit(1, SessionEdit::PopUnsentBrief);
        assert_eq!(h.sessions[0].t.items.len(), 1);
    }
}
