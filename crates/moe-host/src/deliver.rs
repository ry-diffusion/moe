//! Delivery whole on the Host actor (card #512, ADR 0052, ADR 0055): a message to an agent is prepared, its images are encoded, its prompt is
//! built and handed to the agent here, with no shell. The autopilot's brief, a coordinator's notice and a migration's handoff all go out
//! this way, so a Host with no window can talk to its agents (the daemon, #487). The shell posts one message (`send_prompt`,
//! `send_system`, `send_blocks`) and the Host ends the turn itself (`crate::turn`, card #534).
//!
//! What waits runs off the actor and comes back as a message: the checkpoint capture and the base64 of the images (`smol::unblock`), the
//! model request of Agy and the prompt itself (the runtime). Each continuation re-checks the generation (ADR 0031/0033) when it lands.

use std::time::Duration;

use moe_acp::AcpError;
use moe_core::Img;
use serde_json::{Value, json};

use crate::connect::is_current_connection;
use crate::edit::{Edited, SessionEdit};
use crate::host::{Change, Host};
use crate::send::{BuiltPrompt, Delivery, Hold, ModelStep, Outgoing};

/// A cancelled turn the agent did not end within this is closed locally, so the session never stays "running" for good.
pub const CANCEL_GRACE: Duration = Duration::from_secs(5);

/// Appends every attached design reference's structured `prompt_block` to the user text.
pub fn prompt_text_with_designs(text: &str, images: &[Img]) -> String {
    images
        .iter()
        .filter_map(|i| i.design.as_deref())
        .fold(text.to_string(), |t, d| {
            if t.is_empty() {
                d.prompt_block()
            } else {
                format!("{t}\n\n{}", d.prompt_block())
            }
        })
}

impl Host {
    /// A message from the user (or another session): held while the transcript loads or the agent sleeps, otherwise unarchived, built and
    /// delivered. `system` is the kind of a message Moe writes (`note`, `migrate`, the briefs); it shows as a compact row.
    pub fn send_prompt(
        &mut self,
        sid: u64,
        text: String,
        images: Vec<Img>,
        files: Vec<moe_core::FileRef>,
        system: Option<String>,
    ) {
        if self.must_wait_for_load(sid) {
            self.hold_message(sid, text, images, files, system.as_deref());
            self.persist_pending();
            self.begin_load(sid);
            return;
        }
        self.auto_unarchive(sid);
        if self
            .session(sid)
            .is_some_and(|s| self.sleep_until_of(s).is_some())
        {
            self.hold_message(sid, text, images, files, system.as_deref());
            self.persist_pending();
            return;
        }
        let designs_text = prompt_text_with_designs(&text, &images);
        let Some(built) =
            self.build_prompt(sid, text, images, files, system.as_deref(), designs_text)
        else {
            return;
        };
        self.prompt_built(sid, built);
    }

    /// A message Moe writes to an agent (instructions, briefs, `[moe]` notes): sent like a user message, shown as a row of kind `kind`.
    pub fn send_system(&mut self, sid: u64, text: String, kind: &str) {
        self.send_prompt(sid, text, vec![], vec![], Some(kind.to_string()));
    }

    /// Starts the transcript load of `sid` when it is not loaded.
    pub fn begin_load(&mut self, sid: u64) {
        if let Some(Edited::Key(Some(key))) = self.edit(sid, SessionEdit::BeginLoad) {
            self.load_transcripts_bg::<()>("load transcript", vec![key], None::<fn()>);
        }
    }

    /// The prompt is built and written in the transcript: the checkpoint is captured off the actor, the images are encoded off it, then it goes on.
    fn prompt_built(&mut self, sid: u64, built: BuiltPrompt) {
        let BuiltPrompt {
            mut blocks,
            handoff,
            encode,
            checkpoint,
        } = built;
        if let Some((dir, ref_name)) = checkpoint {
            self.runtime
                .spawn(async move {
                    smol::unblock(move || {
                        if let Err(e) = crate::checkpoint::capture(&dir, &ref_name) {
                            tracing::debug!(ref_name, error = %e, "checkpoint skipped");
                        }
                    })
                    .await;
                })
                .detach();
        }
        let Some((images, slot)) = encode else {
            self.send_blocks_next(sid, blocks, handoff);
            return;
        };
        let Some(me) = self.mailbox.clone() else {
            return;
        };
        // Base64 of big images is slow. The slot keeps the send order.
        self.runtime
            .spawn(async move {
                let encoded =
                    smol::unblock(move || images.iter().map(Img::to_block).collect::<Vec<_>>())
                        .await;
                blocks.extend(encoded);
                me.post_named("slot_ready", move |h| {
                    h.slot_ready(sid, slot, blocks, handoff)
                });
            })
            .detach();
    }

    /// An image prompt finished encoding: sends it, and any later prompts that were waiting behind it.
    fn slot_ready(&mut self, sid: u64, slot: u64, blocks: Vec<Value>, first: bool) {
        let Some(Edited::Slot(ready)) = self.edit(
            sid,
            SessionEdit::FillSlot {
                slot,
                blocks,
                first,
            },
        ) else {
            return;
        };
        for (blocks, first) in ready {
            self.deliver_blocks(sid, blocks, first);
        }
    }

    /// Blocks the Host itself wrote (a `/compact`, the orchestrator's round prompt).
    pub fn send_blocks(&mut self, sid: u64, blocks: Vec<Value>) {
        self.send_blocks_next(sid, blocks, false);
    }

    pub fn send_blocks_next(&mut self, sid: u64, blocks: Vec<Value>, first: bool) {
        match self.edit(sid, SessionEdit::RouteBlocks { blocks, first }) {
            Some(Edited::Route(Err(Hold::Loading))) => {
                self.persist_pending();
                self.begin_load(sid);
            }
            Some(Edited::Route(Ok(Some(blocks)))) => self.deliver_blocks(sid, blocks, first),
            _ => {}
        }
    }

    fn deliver_blocks(&mut self, sid: u64, blocks: Vec<Value>, first: bool) {
        match self.edit(sid, SessionEdit::BeginDelivery { blocks, first }) {
            Some(Edited::Delivery(Delivery::Buffered { connecting })) => {
                self.persist_pending();
                if !connecting {
                    self.connect(sid);
                }
            }
            Some(Edited::Delivery(Delivery::Send(out))) => self.deliver_out(sid, *out),
            _ => {}
        }
    }

    /// The session is running: the request goes out on its connection. The answer comes back as a message and ends the turn.
    fn deliver_out(&mut self, sid: u64, out: Outgoing) {
        let Outgoing {
            client,
            acp,
            blocks,
            meta,
            configure_model,
            generation,
            started,
        } = out;
        let Some(me) = self.mailbox.clone() else {
            return;
        };
        self.runtime
            .spawn(async move {
                // Agy takes its model by a separate request first; the actor decides whether the prompt may still go.
                if let Some(model) = configure_model {
                    let result = client.set_model_config(&acp, &model).await;
                    let (tx, rx) = futures::channel::oneshot::channel();
                    me.post_named("model_config_reply", move |h| {
                        let _ = tx.send(h.after_model_config(sid, generation, started, result));
                    });
                    match rx.await {
                        Ok(ModelStep::Send) => {}
                        Ok(ModelStep::End(r)) => {
                            me.post_named("turn_ended", move |h| h.turn_ended(sid, r));
                            return;
                        }
                        Ok(ModelStep::Stale) | Err(_) => return,
                    }
                }
                tracing::info!(sid, "prompt sent");
                let r = moe_acp::flat(client.prompt(&acp, blocks, meta).await);
                me.post_named("turn_result", move |h| {
                    if is_current_connection(&h.sessions, sid, generation) {
                        h.turn_ended(sid, r);
                    }
                });
            })
            .detach();
        self.worker_resumed_moves(sid);
    }

    /// A turn ended (the agent answered, failed, or was closed locally): everything that follows it runs here, on the actor (card #534).
    pub fn turn_ended(&mut self, sid: u64, result: Result<Value, AcpError>) {
        self.turn_done(sid, result);
        self.changes.notify(Change::Sessions);
    }

    /// Cancels `sid`'s turn (the stop button, `stop_session`, a model switched mid-turn). If the agent has not ended it within
    /// [`CANCEL_GRACE`] (dead or idle holder, a reply lost across a restart), the turn is closed locally.
    pub fn cancel_turn(&mut self, sid: u64) {
        let Some(Edited::Cancel(Some(started))) = self.edit(sid, SessionEdit::BeginCancel) else {
            return;
        };
        let Some(me) = self.mailbox.clone() else {
            return;
        };
        self.runtime
            .after(CANCEL_GRACE, move || {
                me.post_named("turn_stuck", move |h| {
                    if h.turn_is_stuck(sid, started) {
                        tracing::warn!(
                            sid,
                            "agent did not end the cancelled turn; closing it locally"
                        );
                        h.turn_ended(sid, Ok(json!({"stopReason": "cancelled"})));
                    }
                });
            })
            .detach();
    }
}
