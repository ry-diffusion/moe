//! Sending to an agent and ending its turn, the host's half (card #450; ADR 0031/0033, 0038). `Host` decides whether a
//! message goes out or waits, builds the prompt, marks the session running, and applies what the end of a turn means to
//! the session. The shell does what needs GPUI or a spawn: the checkpoint capture, the image encoding, the request itself
//! (`cx.spawn` stays until the host is an actor, card #454) and the repaint.

use std::path::PathBuf;
use std::time::Instant;

use moe_acp::{AcpError, AgentKind, Client};
use moe_core::orchestrator::{self, Decision};
use moe_core::{Img, Item, Level};
use serde_json::{Value, json};
use std::sync::Arc;

use crate::connect::auto_continue_allowed;
use crate::host::Host;
use crate::plugin_glue::{wit_decision, wit_session};
use crate::session::PendingMessage;

/// Why a prompt waits in the queue instead of going out.
#[derive(Debug, PartialEq, Eq)]
pub enum Hold {
    /// The transcript is still loading: the shell loads it, and the queue flushes when it is in.
    Loading,
}

/// A user or system message ready to go: its content blocks, and the side jobs the shell starts.
pub struct BuiltPrompt {
    pub blocks: Vec<Value>,
    /// A migration handoff goes ahead of anything buffered.
    pub handoff: bool,
    /// Images to encode off the UI thread, with the slot that keeps the send order.
    pub encode: Option<(Vec<Img>, u64)>,
    /// The worktree and the checkpoint ref name to capture before the turn (user messages only).
    pub checkpoint: Option<(PathBuf, String)>,
}

/// What delivering blocks to the agent needs.
pub enum Delivery {
    Gone,
    /// No agent connection yet: the prompt is buffered; the shell connects unless one is in flight.
    Buffered {
        connecting: bool,
    },
    /// The session is running; the shell sends the prompt on this connection.
    Send(Box<Outgoing>),
}

pub struct Outgoing {
    pub client: Arc<Client>,
    pub acp: String,
    pub blocks: Vec<Value>,
    pub meta: Value,
    /// Agy takes its model by a separate request first.
    pub configure_model: Option<String>,
    pub generation: u64,
    pub started: Option<Instant>,
}

/// What the shell does after a turn's end was recorded.
#[derive(Debug, PartialEq)]
pub enum AfterTurn {
    Gone,
    /// Nothing more (the session's level is off, or the plugins were told and that is all).
    Done,
    /// The orchestrator's round: the limit question to ask and/or an automatic prompt to send.
    Round {
        at_limit: bool,
        prompt: Option<String>,
    },
}

impl Host {
    /// Puts a message at the end of the queue, or first when it is a migration handoff.
    pub fn hold_message(
        &mut self,
        sid: u64,
        text: String,
        images: Vec<Img>,
        files: Vec<moe_core::FileRef>,
        system: Option<&str>,
    ) {
        let Some(s) = self.session_mut(sid) else {
            return;
        };
        let message = PendingMessage::new(text, images, system).with_files(files);
        if system == Some("migrate") {
            s.queued.insert(0, message);
        } else {
            s.queued.push(message);
        }
    }

    /// Whether a message must wait before anything else is done for it.
    pub fn must_wait_for_load(&self, sid: u64) -> bool {
        self.session(sid).is_some_and(|s| !s.can_send())
    }

    /// Builds the prompt of a user or system message and writes it in the transcript. `designs_text` is the text with
    /// its design references (the shell's), `fork_preamble` the conversation a fork carries.
    pub fn build_prompt(
        &mut self,
        sid: u64,
        text: String,
        images: Vec<Img>,
        files: Vec<moe_core::FileRef>,
        system: Option<&str>,
        designs_text: String,
    ) -> Option<BuiltPrompt> {
        let handoff = system == Some("migrate");
        let s = self.session_mut(sid)?;
        if s.title.is_empty() {
            s.title = text
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(70)
                .collect();
        }
        s.rounds = 0;
        let mut blocks: Vec<Value> = vec![];
        // A fork's first message carries the conversation it came from.
        let forked = std::mem::take(&mut s.fork_context);
        let sent = if forked {
            format!(
                "{}\n\n---\n\n{designs_text}",
                crate::sessions::fork_preamble(s)
            )
        } else {
            designs_text
        };
        // Memory goes into a chat's first message, and into the first one after a fork, rewind or migration.
        let fresh = s.t.items.is_empty() | forked | std::mem::take(&mut s.inject_memory);
        let mem = (s.role == "chat" && fresh)
            .then(|| crate::memory::context_block(&s.cwd))
            .flatten();
        let sent = match (s.preamble.take(), mem) {
            (Some(pre), _) => format!("{pre}\n\n---\n\n{sent}"),
            (None, Some(m)) => format!("{m}\n\n---\n\n{sent}"),
            (None, None) => sent,
        };
        if !sent.is_empty() {
            blocks.insert(0, json!({"type": "text", "text": sent}));
        }
        s.idle_compacted_at = None;
        let msg_idx = s.t.items.len();
        let checkpoint = system
            .is_none()
            .then(|| (s.cwd.clone(), crate::checkpoint::ref_name(&s.key, msg_idx)));
        let encode = (!images.is_empty()).then(|| (images.clone(), s.reserve_slot()));
        // Only the path goes to the agent: a `resource_link` per file, never the content (card #493).
        blocks.extend(files.iter().map(moe_core::FileRef::block));
        s.t.push_user_files(text, images, files);
        if let Some(kind) = system
            && let Some(Item::User { system, .. }) = s.t.items.last_mut()
        {
            *system = Some(kind.to_string());
        }
        Some(BuiltPrompt {
            blocks,
            handoff,
            encode,
            checkpoint,
        })
    }

    /// What `send_blocks_next` does with a prompt before delivering it: `Err(Hold::Loading)` buffers it (and the shell
    /// loads the transcript); `Ok(true)` means deliver now, `Ok(false)` that it joined an earlier image still encoding.
    pub fn route_blocks(
        &mut self,
        sid: u64,
        blocks: Vec<Value>,
        first: bool,
    ) -> Result<Option<Vec<Value>>, Hold> {
        let Some(s) = self.session_mut(sid) else {
            return Ok(None);
        };
        if !s.can_send() {
            s.queue.push_back(blocks);
            return Err(Hold::Loading);
        }
        // An earlier prompt is still encoding: this one goes out right after it.
        if !s.send_slots.is_empty() {
            let slot = s.reserve_slot();
            // Never ready yet: an earlier slot is still in front of it.
            let _ = s.fill_slot(slot, blocks, first);
            return Ok(None);
        }
        Ok(Some(blocks))
    }

    /// Marks the session running and says how to send, or buffers the prompt when no agent is connected.
    pub fn begin_delivery(&mut self, sid: u64, blocks: Vec<Value>, first: bool) -> Delivery {
        let Some(s) = self.session_mut(sid) else {
            return Delivery::Gone;
        };
        let (Some(client), Some(acp)) = (s.client.clone(), s.acp_id.clone()) else {
            s.buffer_prompt(blocks, first);
            return Delivery::Buffered {
                connecting: s.connecting,
            };
        };
        s.running = true;
        s.failed = false;
        s.turn_started = Some(Instant::now());
        s.last_activity = std::time::SystemTime::now();
        let meta = if s.choice_dirty {
            json!({"model": s.model, "effort": s.effort, "permission_mode": s.perm_mode})
        } else {
            json!({})
        };
        let configure_model = s
            .model
            .clone()
            .filter(|_| s.agent == AgentKind::Agy && s.choice_dirty);
        s.applying_model = configure_model.is_some();
        s.choice_dirty = false;
        Delivery::Send(Box::new(Outgoing {
            client,
            acp,
            blocks,
            meta,
            configure_model,
            generation: s.connection.generation(),
            started: s.turn_started,
        }))
    }

    /// After Agy's model request: whether the prompt may go (the connection and turn are still the ones that asked),
    /// or the turn must end (`Some(result)`).
    pub fn after_model_config(
        &mut self,
        sid: u64,
        generation: u64,
        started: Option<Instant>,
        result: Result<(), AcpError>,
    ) -> ModelStep {
        let Some(s) = self.session_mut(sid).filter(|s| {
            s.connection.is_current(generation) && s.running && s.turn_started == started
        }) else {
            return ModelStep::Stale;
        };
        if !std::mem::take(&mut s.applying_model) {
            ModelStep::End(Ok(json!({"stopReason": "cancelled"})))
        } else if let Err(e) = result {
            s.choice_dirty = true;
            ModelStep::End(Err(e))
        } else {
            ModelStep::Send
        }
    }

    /// Starts a cancel: asks the agent to stop (or gives the model request back) and returns the turn it was for.
    pub fn begin_cancel(&mut self, sid: u64) -> Option<Option<Instant>> {
        let s = self.session_mut(sid)?;
        tracing::info!(sid, "cancel requested");
        if std::mem::take(&mut s.applying_model) {
            s.choice_dirty = true;
        } else if let (Some(c), Some(a)) = (&s.client, &s.acp_id) {
            c.cancel(a);
        }
        // The user's stop: the turn's end, whatever it says, earns no automatic continue (card #458).
        s.user_stopped = s.running;
        Some(s.turn_started)
    }

    /// Whether `started` is still the running turn (the agent did not end it after a cancel).
    pub fn turn_is_stuck(&self, sid: u64, started: Option<Instant>) -> bool {
        self.sessions
            .iter()
            .any(|s| s.id == sid && s.running && s.turn_started == started)
    }

    /// A late reply for a turn already closed locally.
    pub fn turn_already_closed(&self, sid: u64) -> bool {
        self.sessions
            .iter()
            .any(|s| s.id == sid && !s.running && s.turn_started.is_none())
    }

    pub fn is_idle_compacting(&self, sid: u64) -> bool {
        self.sessions
            .iter()
            .any(|s| s.id == sid && s.idle_compacting)
    }

    /// The session's state at the end of a turn. Returns the seconds the turn took, or `None` when the session is gone.
    pub fn end_turn_state(
        &mut self,
        sid: u64,
        result_ok_cancelled: bool,
        failed: bool,
        was_idle_compact: bool,
    ) -> Option<u64> {
        let s = self.session_mut(sid)?;
        s.running = false;
        s.applying_model = false;
        s.idle_compacting = false;
        // The agent answered, so a later death earns a fresh retry.
        s.connect_retried &= failed;
        let mut cancelled_steer = false;
        if s.agent == AgentKind::Claude && result_ok_cancelled {
            s.queued.retain(|m| !m.steering);
            cancelled_steer = true;
        }
        if !was_idle_compact {
            s.last_activity = std::time::SystemTime::now();
        }
        s.failed = !was_idle_compact && failed;
        let secs = s.turn_started.take().map_or(0, |t| t.elapsed().as_secs());
        // The card's active agent time: worker and reviewer turns only (failed ones too: the agent worked).
        if !was_idle_compact
            && matches!(s.role.as_str(), "worker" | "reviewer")
            && let Some(card) = s.card_id
        {
            crate::store::send("agent_secs", move |db| db.add_agent_secs(card, secs as i64));
        }
        if cancelled_steer {
            self.persist_pending();
        }
        Some(secs)
    }

    /// The end of an idle compaction: drops the dangling spinner and counts a failure for the backoff.
    pub fn settle_idle_compaction(&mut self, sid: u64, failure: Option<&str>) {
        let Some(s) = self.session_mut(sid) else {
            return;
        };
        // Drop any dangling in-progress idle compaction spinner if compact_boundary never came.
        s.t.items.retain(|it| {
            !matches!(
                it,
                Item::Compact {
                    done: false,
                    idle: true,
                    ..
                }
            )
        });
        if let Some(e) = failure {
            s.idle_compact_failures = s.idle_compact_failures.saturating_add(1);
            s.idle_compact_failed_at = Some(std::time::SystemTime::now());
            tracing::warn!(sid, error = %e, failures = s.idle_compact_failures, "idle compaction failed; one retry after the backoff");
        } else {
            s.idle_compact_failures = 0;
            s.idle_compact_failed_at = None;
        }
    }

    /// A failed prompt shows as an error item.
    pub fn push_turn_error(&mut self, sid: u64, msg: &str) {
        tracing::error!(sid, error = %msg, "prompt failed");
        if let Some(s) = self.session_mut(sid) {
            s.t.items.push(Item::Error {
                text: msg.to_string(),
            });
        }
    }

    /// Records a turn that ended well: the text of a plan-limit error if the agent reported one as an item, the stop
    /// reason and the cwd to refresh git for.
    pub fn record_turn_end(
        &mut self,
        sid: u64,
        resp: &Value,
        secs: u64,
    ) -> Option<(Option<String>, String, PathBuf)> {
        let s = self.session_mut(sid)?;
        // Claude reports "You've hit your 5-hour limit" as an error update on a turn that still ends Ok.
        let limit_text = match s.t.items.last() {
            Some(Item::Error { text }) if moe_core::sleep::is_plan_limit(text) => {
                Some(text.clone())
            }
            _ => None,
        };
        s.sleep_cut = false;
        let stop = s.t.end_turn(resp, secs);
        Some((limit_text, stop, s.cwd.clone()))
    }

    /// Tells the plugins the turn ended and decides what the orchestrator does next (card #318 rules).
    pub fn after_turn(&mut self, sid: u64, stop: &str, asleep: bool) -> AfterTurn {
        let Some(s) = self.session(sid) else {
            return AfterTurn::Gone;
        };
        if s.level == Level::Off {
            let ev = moe_plugins::wit::Event::TurnEnd(moe_plugins::wit::TurnEnd {
                session: wit_session(s),
                decision: moe_plugins::wit::Decision::Off,
                detail: None,
            });
            self.plugins.emit(ev);
            return AfterTurn::Done;
        }
        let decision = orchestrator::decide(&s.t, stop, s.level, s.rounds);
        // A message the user queued takes the next turn instead of an automatic continue.
        let auto = auto_continue_allowed(
            matches!(decision, Decision::Continue(_)),
            s.level.max_rounds() > s.rounds,
            !s.queue.is_empty() || !s.queued.is_empty(),
            asleep,
        );
        let prompt = match &decision {
            Decision::Continue(n) if auto => Some(n.prompt()),
            _ => None,
        };
        let (kind, detail) = wit_decision(&decision);
        let ev = moe_plugins::wit::Event::TurnEnd(moe_plugins::wit::TurnEnd {
            session: wit_session(s),
            decision: kind,
            detail,
        });
        self.plugins.emit(ev);
        let Some(s) = self.session_mut(sid) else {
            return AfterTurn::Gone;
        };
        // "Done" adds nothing the agent's own last message doesn't already say.
        let at_limit = matches!(
            decision,
            Decision::Stop {
                reason: orchestrator::StopWhy::RoundLimit
            }
        );
        if decision != Decision::Done {
            s.t.items.push(Item::Orchestrator {
                decision,
                sent: prompt.is_some(),
            });
        }
        if prompt.is_some() {
            s.rounds += 1;
        }
        AfterTurn::Round { at_limit, prompt }
    }
}

/// What to do after Agy's model request.
#[derive(Debug)]
pub enum ModelStep {
    /// The connection or the turn changed meanwhile: nothing.
    Stale,
    /// Send the prompt now.
    Send,
    /// End the turn with this result.
    End(Result<Value, AcpError>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;

    fn host() -> Host {
        let mut h = Host::new();
        let mut s = Session::new(1, AgentKind::Claude, "/tmp".into(), Level::Off);
        s.key = "s450".into();
        s.role = "worker".into();
        h.sessions.push(s);
        h
    }

    /// Card #493: attached files go out as one `resource_link` each (the path, never the content) and show in
    /// the transcript as chips. The paths do not exist: sending must not open or read them.
    #[test]
    fn files_become_resource_links_in_the_prompt_and_files_in_the_transcript_without_reading_them()
    {
        let mut h = host();
        let files = vec![
            moe_core::FileRef {
                path: "/nowhere/report.pdf".into(),
                name: "report.pdf".into(),
                size: 10,
                ..Default::default()
            },
            moe_core::FileRef {
                path: "/nowhere/src dir".into(),
                name: "src dir".into(),
                kind: moe_core::FileKind::Dir,
                ..Default::default()
            },
        ];
        let built = h
            .build_prompt(
                1,
                "read these".into(),
                vec![],
                files.clone(),
                None,
                "read these".into(),
            )
            .expect("built");
        let kinds: Vec<&str> = built
            .blocks
            .iter()
            .map(|b| b["type"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["text", "resource_link", "resource_link"]);
        assert_eq!(built.blocks[1]["uri"], "file:///nowhere/report.pdf");
        assert_eq!(built.blocks[2]["uri"], "file:///nowhere/src%20dir");
        assert!(
            built.encode.is_none(),
            "files are not images: nothing to encode"
        );
        assert!(
            matches!(h.sessions[0].t.items.last(), Some(moe_core::Item::User { files: f, .. }) if *f == files)
        );
        // Queued, a message keeps its files too.
        h.hold_message(1, "later".into(), vec![], files.clone(), None);
        assert_eq!(h.sessions[0].queued[0].files, files);
    }

    #[test]
    fn a_held_message_goes_last_and_a_migration_handoff_first() {
        let mut h = host();
        h.hold_message(1, "a".into(), vec![], vec![], None);
        h.hold_message(1, "handoff".into(), vec![], vec![], Some("migrate"));
        h.hold_message(1, "b".into(), vec![], vec![], None);
        let order: Vec<&str> = h.sessions[0]
            .queued
            .iter()
            .map(|m| m.text.as_str())
            .collect();
        assert_eq!(order, ["handoff", "a", "b"]);
        h.sessions[0].transcript_loaded = false;
        assert!(h.must_wait_for_load(1));
    }

    #[test]
    fn a_prompt_title_rounds_and_the_transcript_follow_the_message() {
        let mut h = host();
        h.sessions[0].rounds = 3;
        let built = h
            .build_prompt(
                1,
                "fix the bug\nplease".into(),
                vec![],
                vec![],
                None,
                "fix the bug\nplease".into(),
            )
            .expect("built");
        let s = &h.sessions[0];
        assert_eq!((s.title.as_str(), s.rounds), ("fix the bug", 0));
        assert_eq!(built.blocks[0]["text"], "fix the bug\nplease");
        assert!(
            built
                .checkpoint
                .as_ref()
                .is_some_and(|(_, r)| r.contains("s450")),
            "a user message gets a checkpoint"
        );
        assert!(built.encode.is_none() && !built.handoff);
        assert!(matches!(
            s.t.items.last(),
            Some(Item::User { system: None, .. })
        ));
        // A system message is marked, takes no checkpoint, and a handoff says so.
        let sys = h
            .build_prompt(
                1,
                "note".into(),
                vec![],
                vec![],
                Some("migrate"),
                "note".into(),
            )
            .expect("built");
        assert!(sys.checkpoint.is_none() && sys.handoff);
        assert!(
            matches!(h.sessions[0].t.items.last(), Some(Item::User { system: Some(k), .. }) if k == "migrate")
        );
        assert!(
            h.build_prompt(9, "x".into(), vec![], vec![], None, "x".into())
                .is_none()
        );
    }

    #[test]
    fn a_fork_and_a_preamble_ride_on_the_first_message_only() {
        let mut h = host();
        h.sessions[0].fork_context = true;
        h.sessions[0].t.push_user("earlier".into(), vec![]);
        let first = h
            .build_prompt(1, "now".into(), vec![], vec![], None, "now".into())
            .unwrap();
        let text = first.blocks[0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("This conversation continues an earlier one")
                && text.ends_with("---\n\nnow"),
            "{text}"
        );
        assert!(!h.sessions[0].fork_context);
        h.sessions[0].preamble = Some("instructions".into());
        let second = h
            .build_prompt(1, "go".into(), vec![], vec![], None, "go".into())
            .unwrap();
        assert_eq!(second.blocks[0]["text"], "instructions\n\n---\n\ngo");
        assert!(h.sessions[0].preamble.is_none());
    }

    #[test]
    fn blocks_wait_for_the_transcript_and_for_an_image_ahead_of_them() {
        let mut h = host();
        let b = || vec![json!({"type": "text", "text": "p"})];
        h.sessions[0].transcript_loaded = false;
        assert_eq!(h.route_blocks(1, b(), false).err(), Some(Hold::Loading));
        assert_eq!(h.sessions[0].queue.len(), 1);
        h.sessions[0].transcript_loaded = true;
        assert!(matches!(h.route_blocks(1, b(), false), Ok(Some(_))));
        let slot = h.sessions[0].reserve_slot();
        assert!(
            matches!(h.route_blocks(1, b(), false), Ok(None)),
            "joins the image still encoding"
        );
        assert_eq!(
            h.sessions[0].fill_slot(slot, b(), false).len(),
            2,
            "both go out in order when it is ready"
        );
    }

    #[test]
    fn no_connection_buffers_the_prompt_and_says_whether_one_is_coming() {
        let mut h = host();
        let b = vec![json!({"type": "text", "text": "p"})];
        assert!(matches!(
            h.begin_delivery(1, b.clone(), false),
            Delivery::Buffered { connecting: false }
        ));
        h.sessions[0].connecting = true;
        assert!(matches!(
            h.begin_delivery(1, b, true),
            Delivery::Buffered { connecting: true }
        ));
        assert_eq!(h.sessions[0].queue.len(), 2);
        assert!(!h.sessions[0].running);
        assert!(matches!(h.begin_delivery(9, vec![], false), Delivery::Gone));
    }

    #[test]
    fn ending_a_turn_clears_the_running_state_and_a_cancel_drops_steers() {
        let mut h = host();
        let s = &mut h.sessions[0];
        s.running = true;
        s.turn_started = Some(Instant::now());
        s.connect_retried = true;
        let mut m = PendingMessage::new("steered".into(), vec![], None);
        m.steering = true;
        s.queued.push(m);
        s.queued
            .push(PendingMessage::new("kept".into(), vec![], None));
        let started = s.turn_started;
        assert!(h.turn_is_stuck(1, started));
        assert!(h.end_turn_state(1, true, false, false).is_some());
        let s = &h.sessions[0];
        assert!(!s.running && !s.failed && !s.connect_retried && s.turn_started.is_none());
        assert_eq!(
            s.queued.len(),
            1,
            "the steered message went with the cancelled turn"
        );
        assert!(h.turn_already_closed(1) && !h.turn_is_stuck(1, started));
        h.end_turn_state(1, false, true, false);
        assert!(h.sessions[0].failed);
    }

    #[test]
    fn idle_compaction_counts_failures_and_resets_on_success() {
        let mut h = host();
        h.sessions[0].t.items.push(Item::Compact {
            done: false,
            from: 0,
            to: None,
            idle: true,
        });
        h.settle_idle_compaction(1, Some("boom"));
        assert_eq!(h.sessions[0].t.items.len(), 0);
        assert_eq!(h.sessions[0].idle_compact_failures, 1);
        h.settle_idle_compaction(1, None);
        assert_eq!(
            (
                h.sessions[0].idle_compact_failures,
                h.sessions[0].idle_compact_failed_at
            ),
            (0, None)
        );
    }

    #[test]
    fn a_stale_model_request_does_nothing() {
        let mut h = host();
        let s = &mut h.sessions[0];
        s.running = true;
        s.turn_started = Some(Instant::now());
        s.applying_model = true;
        let (g, st) = (s.connection.generation(), s.turn_started);
        s.connection.advance();
        assert!(matches!(
            h.after_model_config(1, g, st, Ok(())),
            ModelStep::Stale
        ));
        let g = h.sessions[0].connection.generation();
        assert!(matches!(
            h.after_model_config(1, g, st, Err(AcpError::Exited)),
            ModelStep::End(Err(_))
        ));
        assert!(h.sessions[0].choice_dirty);
        h.sessions[0].applying_model = true;
        assert!(matches!(
            h.after_model_config(1, g, st, Ok(())),
            ModelStep::Send
        ));
    }

    #[test]
    fn an_idle_session_with_the_level_off_asks_nothing_after_a_turn() {
        let mut h = host();
        let stop = String::new();
        assert_eq!(h.after_turn(1, &stop, false), AfterTurn::Done);
        assert_eq!(h.after_turn(9, &stop, false), AfterTurn::Gone);
    }
}
