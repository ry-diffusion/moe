use gpui::Context;
use moe_db::Card;

use crate::app::{McpStep, Moe};
use moe_host::store;
use moe_host::orchestra::UNTRUSTED;
use moe_host::orchestra::cards::{MoveArgs, move_precheck, move_write, moved_message};



impl Moe {
    /// Moves a card from the UI (no lease epoch): the Host changes the cards cache, queues the write on moe-io and plans what follows, in one
    /// message; the shell reacts (gates, notes, plugins) when the answer lands. The card (as it is after the move) comes by the task, which
    /// the UI never waits for; a caller that does not care detaches it. A move that carries a lease epoch is a fenced check-and-set: it goes
    /// through `move_step`, never through here.
    pub(crate) fn move_card_task(&mut self, id: i64, lane: &str, note: Option<&str>, cx: &mut Context<Self>) -> gpui::Task<Result<Card, String>> {
        let (lane_w, note_w) = (lane.to_string(), note.map(str::to_string));
        let reply = self.hcall_async("move_card", move |host| host.move_card_planned(id, &lane_w, note_w.as_deref()));
        cx.spawn(async move |this, cx| {
            let moved = reply.await.ok_or_else(|| "moe is closing".to_string())??;
            this.update(cx, |this, cx| {
                this.door_take_snapshot();
                this.after_card_moved(moved, cx)
            })
            .map_err(|_| "moe is closing".to_string())
        })
    }

    /// A move the Host made and ran (its cache, the queued write and everything that follows, in one message): the board view goes to the
    /// mirrors and the window repaints.
    pub(crate) fn after_card_moved(&mut self, moved: moe_host::orchestra::cards::CardMoved, cx: &mut Context<Self>) -> Card {
        let moe_host::orchestra::cards::CardMoved { card, view } = moved;
        self.hub.card_changed(view);
        cx.notify();
        self.board_changed(cx);
        card
    }

    /// The cards cache and the board hub, in place (a test puts a card there; the Host does it itself when it spawns a worker, card #533).
    #[cfg(test)]
    pub(crate) fn put_card_in_cache(&mut self, card: &Card) {
        self.publish_card(card);
        self.door_put_card_in_cache(card);
    }

    /// The async door of a user's move (card #510): the Host moves and plans in one message, the shell runs what follows when the
    /// answer lands. Nothing here waits: a busy actor delays the confirmation, never the click.
    pub(crate) fn move_card_async(&mut self, id: i64, lane: &str, note: Option<&str>, cx: &mut Context<Self>) {
        // Optimistic: the board shows the new lane now; the Host's answer confirms it (its event replaces the guess) or the guess is undone.
        let guess = moe_proto::Lane::from_code(lane).and_then(|new| {
            let bc = self.board_client.as_mut()?;
            bc.1.show_lane(id, new).map(|old| (new, old))
        });
        if guess.is_some() {
            cx.notify();
        }
        let moved = self.move_card_task(id, lane, note, cx);
        cx.spawn(async move |this, cx| {
            let Err(e) = moved.await else { return };
            tracing::warn!(card = id, error = %e, "card not moved");
            if let Some((new, old)) = guess {
                let _ = this.update(cx, |this, cx| {
                    if let Some(bc) = this.board_client.as_mut() {
                        bc.1.undo_lane(id, new, old);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Links design refs to a card off the UI thread (the design file is read), then refreshes the board.
    pub fn link_designs(&mut self, card: i64, refs: Vec<moe_host::design_link::DesignRef>, cx: &mut Context<Self>) {
        if refs.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .spawn(async move {
                    for r in refs {
                        if let Err(e) = moe_host::design_link::link_frame_to_card(card, &r.doc, r.frame) {
                            tracing::warn!(card, doc = %r.doc, frame = r.frame, error = %e, "design link failed");
                        }
                    }
                })
                .await;
            this.update(cx, super::super::app::Moe::board_changed).ok();
        })
        .detach();
    }

    /// The change is handled: re-links the card's frames at today's revision, which clears "design changed".
    pub fn design_seen(&mut self, card: i64, cx: &mut Context<Self>) {
        let frames = store::read("card frames", |db| db.card_frames(card)).unwrap_or_default();
        self.design_changed.remove(&card);
        self.link_designs(card, frames.into_iter().map(|f| moe_host::design_link::DesignRef { doc: f.doc, frame: f.frame }).collect(), cx);
    }

    /// The one handler of a board move that carries an identity: the sessions MCP's `board_move` and the protocol's
    /// `MoveCard` (see `app/board_write.rs`) both end here. `user` is the person at the UI (no lease, no role gate).
    /// The write is a fenced check-and-set, awaited on moe-io off the UI thread (never `send`), because its result
    /// decides who owns the card; a UI move without an epoch takes [`Self::move_card`] instead (cache first, then send).
    pub(crate) fn move_step(&mut self, from: Option<u64>, user: bool, args: MoveArgs) -> Result<McpStep, String> {
        let caller_role = if user { "user".to_string() } else { self.caller_role(from) };
        let caller_card = from.and_then(|f| self.door_session_card(f));
        move_precheck(&caller_role, caller_card, args.id, args.epoch)?;
        let (id, note) = (args.id, args.note.clone());
        Ok(McpStep::Later(Box::new(move || {
            let role = caller_role.clone();
            let moved = futures::executor::block_on(store::call("move card", {
                let args = args;
                move |db| move_write(db, &role, &args)
            }));
            Box::new(move |this, cx| {
                let (before, c) = moved.ok_or("could not update depends_on (check for missing card or cycle)")??;
                // The fenced write landed: the cache, the plan, its execution and the board view are one message to the Host, answered to this spawn.
                let landed = this.door_card_landed(&before, &c, note.as_deref(), &caller_role);
                let (tx, rx) = futures::channel::oneshot::channel();
                cx.spawn(async move |this, cx| {
                    let reply = match landed.await {
                        Some(moved) => this.update(cx, |this, cx| {
                            this.door_take_snapshot();
                            Ok(moved_message(&this.after_card_moved(moved, cx)))
                        }).unwrap_or_else(|_| Err("moe is closing".into())),
                        None => Err("moe is closing".into()),
                    };
                    let _ = tx.send(reply);
                })
                .detach();
                let _ = id;
                Ok(rx)
            })
        })))
    }

    /// `board_decide` and `DecideCard`: a decision on the card's log.
    pub(crate) fn decide_card(id: i64, text: &str) -> String {
        store::log_card("decision", id, "decision", text);
        format!("decision logged on card #{id}")
    }

    pub(crate) fn caller_role(&self, from: Option<u64>) -> String {
        from.and_then(|f| self.door_session_role(f)).unwrap_or_else(|| UNTRUSTED.to_string())
    }
}
