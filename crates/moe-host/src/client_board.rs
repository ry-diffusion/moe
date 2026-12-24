//! The board commands of stage 5 of the Rune app (card #1125): what a client could not ask the Host before.
//!
//! One path for the window's process and the daemon, as [`client_write`](crate::client_write) is for stage 2: `serve_hub` hands these to
//! [`Host::serve_board_command`], never to the shell. Each ends in the function the agents' tools and the current app end in (`apply_edit`,
//! `watcher_add_for_board`, `link_frame_to_card`, ...), so nothing here is a second rule; what is new is the answer: done, or a typed refusal
//! with a [`Reason`]. Git, the disk, the database and the design tool are read off the actor. Who may send which command is the daemon's
//! `policy` (ADR 0064).

use moe_acp::AgentKind;
use moe_db::{Card, CardEdit};
use moe_proto::{CardLog, CardLogEntry, CardNote, Command, DesignFrame, DesignFrames, DesignRef, ErrorCode, ProtoError, Reason, Reply, RequestId, WatcherView, Watchers};

use crate::actor::HostHandle;
use crate::client_write::{Answer, refuse};
use crate::host::Host;
use crate::hub::Hub;
use crate::orchestra::bundle::{BundleEdit, apply_edit};
use crate::orchestra::cards::CardMoved;
use crate::orchestra::{Shown, project_key};
use crate::store;
use crate::watchers::{Target, Trigger};

/// The commands this module answers.
pub(crate) fn is_board_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::GetCardLog { .. }
            | Command::EditCard { .. }
            | Command::CreateBundle { .. }
            | Command::EditBundle { .. }
            | Command::ListDesignFrames { .. }
            | Command::LinkDesign { .. }
            | Command::MarkDesignSeen { .. }
            | Command::ListWatchers { .. }
            | Command::WatchPr { .. }
            | Command::PauseWatcher { .. }
            | Command::RemoveWatcher { .. }
    )
}

fn closing() -> ProtoError {
    ProtoError::new(ErrorCode::Internal, "the host is not answering")
}

fn no_card() -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::CardNotFound, "no such card")
}

fn nothing(what: &str) -> ProtoError {
    refuse(ErrorCode::BadRequest, Reason::NothingToChange, format!("the command names no {what}"))
}

impl Host {
    /// Answers `cmd` when its work is done: the parts that wait run on the runtime, the answer comes back through the mailbox, so what the
    /// command changed is published with it.
    pub(crate) fn serve_board_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let ts = || u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let Some(me) = self.mailbox.clone() else { return hub.reply(cid, id, Err(closing()), ts()) };
        let hub = hub.clone();
        self.runtime
            .spawn(async move {
                let r = board_command(&me, &cmd).await;
                if let Err(e) = &r {
                    tracing::info!(%id, kind = cmd.kind(), code = ?e.code, reason = ?e.reason, message = %e.message, "board command refused");
                }
                me.post_named("board_command", move |_| hub.reply(cid, id, r, ts()));
            })
            .detach();
    }

    fn card(&self, id: i64) -> Result<Card, ProtoError> {
        self.cached_card(id).ok_or_else(no_card)
    }

    /// A card that changed without a move: the cache now, the clients, then the board as after any change.
    fn card_edited(&mut self, card: Card) {
        self.put_card_in_cache(&card);
        let view = self.card_view(&card, &Shown::Lean);
        self.park_card_moved(CardMoved { card, view });
        self.board_dirty();
        self.autopilot_soon();
    }
}

/// Runs `f` on the Host's actor.
async fn on<R: Send + 'static>(h: &HostHandle, f: impl FnOnce(&mut Host) -> Result<R, ProtoError> + Send + 'static) -> Result<R, ProtoError> {
    h.call_async("board_command", f).await.unwrap_or_else(|| Err(closing()))
}

async fn board_command(h: &HostHandle, cmd: &Command) -> Answer {
    match cmd.clone() {
        Command::GetCardLog { card } => {
            on(h, move |h| h.card(card)).await?;
            let events = store::read_async("card log", move |db| db.events(card)).await.ok_or_else(closing)?;
            Ok(CardLog { card, entries: events.into_iter().map(|e| CardLogEntry { at: e.at, kind: e.kind, text: e.text }).collect() }.into())
        }
        Command::EditCard { card, title, spec, urgent, depends_on, model, agent } => edit_card(h, card, CardEdit { title, spec, urgent, depends_on, model, agent }).await,
        Command::CreateBundle { project, title, spec, cards } => {
            let title = title.trim().to_string();
            if title.is_empty() {
                return Err(refuse(ErrorCode::BadRequest, Reason::EmptyName, "the title is empty"));
            }
            if cards.is_empty() {
                return Err(nothing("card"));
            }
            let key = on(h, move |h| h.listed(&project).map(|p| project_key(&p))).await?;
            change_bundle(h, key, cards.clone(), None, BundleEdit::Create { title, spec, cards }).await
        }
        Command::EditBundle { bundle, add, remove, note } => {
            if add.is_empty() && remove.is_empty() {
                return Err(nothing("card"));
            }
            let key = on(h, move |h| h.card(bundle).map(|c| c.project)).await?;
            change_bundle(h, key, [add.clone(), remove.clone()].concat(), Some(bundle), BundleEdit::Change { pack: bundle, add, remove, note }).await
        }
        Command::ListDesignFrames { project } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let frames = smol::unblock(move || crate::design_link::open_doc_frames(&dir)).await.map_err(|e| refuse(ErrorCode::NotAvailable, Reason::DesignUnavailable, e))?;
            Ok(DesignFrames { frames: frames.into_iter().map(|f| DesignFrame { doc: f.doc, page: f.page, frame: f.frame, name: f.name }).collect() }.into())
        }
        Command::LinkDesign { card, design } => {
            if design.is_empty() || design.iter().any(|d| d.doc.trim().is_empty()) {
                return Err(nothing("frame"));
            }
            on(h, move |h| h.card(card)).await?;
            smol::unblock(move || design.iter().try_for_each(|DesignRef { doc, frame }| crate::design_link::link_frame_to_card(card, doc, *frame).map(|_| ()))).await.map_err(not_saved)?;
            h.post(Host::board_dirty);
            Ok(Reply::Ack)
        }
        Command::MarkDesignSeen { card } => {
            on(h, move |h| h.card(card)).await?;
            if smol::unblock(move || crate::design_link::mark_design_seen(card)).await.map_err(not_saved)? == 0 {
                return Err(refuse(ErrorCode::NotFound, Reason::NoDesign, "the card has no linked frames"));
            }
            h.post(Host::board_dirty);
            Ok(Reply::Ack)
        }
        Command::ListWatchers { project } => {
            on(h, move |h| {
                let key = project_key(&h.listed(&project)?);
                let row = |w: crate::check_watches::WatcherRow| WatcherView { id: w.id, target: w.target, triggers: w.triggers.into_iter().map(str::to_string).collect(), state: w.state.into(), owner: w.owner.into(), last_event: w.last_event };
                Ok(Watchers { watchers: h.watchers_view(&key).into_iter().map(row).collect() }.into())
            })
            .await
        }
        Command::WatchPr { project, url, triggers } => {
            let triggers: Vec<Trigger> = triggers.iter().map(|t| Trigger::from_code(t).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::TriggerUnknown, format!("no trigger {t:?}")))).collect::<Result<_, _>>()?;
            Target::parse(&url).map_err(|e| refuse(ErrorCode::BadRequest, Reason::PullRequestInvalid, e))?;
            // The address is good, so what is left to refuse is how many there are.
            on(h, move |h| {
                let key = project_key(&h.listed(&project)?);
                h.watcher_add_for_board(&key, &url, &triggers).map(|_| Reply::Ack).map_err(|e| refuse(ErrorCode::Conflict, Reason::TooMany, e))
            })
            .await
        }
        Command::PauseWatcher { id, paused } => on(h, move |h| h.watcher_set_paused(&id, paused).map(|()| Reply::Ack).map_err(no_watcher)).await,
        Command::RemoveWatcher { id } => on(h, move |h| h.watcher_remove(&id).map(|()| Reply::Ack).map_err(no_watcher)).await,
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a board command", other.kind()))),
    }
}

fn no_watcher(e: String) -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::WatcherNotFound, e)
}

fn not_saved(e: String) -> ProtoError {
    refuse(ErrorCode::Internal, Reason::SystemFailed, e)
}

/// `EditCard`. The request a worker reads does not change under it: the title and the spec wait until no one has the card.
async fn edit_card(h: &HostHandle, id: i64, mut edit: CardEdit) -> Answer {
    if edit == CardEdit::default() {
        return Err(nothing("field"));
    }
    for text in [&mut edit.title, &mut edit.model, &mut edit.agent].into_iter().flatten() {
        *text = text.trim().to_string();
    }
    if edit.title.as_ref().is_some_and(String::is_empty) {
        return Err(refuse(ErrorCode::BadRequest, Reason::EmptyName, "the title is empty"));
    }
    if let Some(bad) = edit.agent.as_deref().filter(|a| !a.is_empty() && AgentKind::from_code(a).is_none()) {
        return Err(refuse(ErrorCode::BadRequest, Reason::EngineUnknown, format!("agent {bad:?} is not an engine: claude, codex or agy")));
    }
    let text = edit.title.is_some() || edit.spec.is_some();
    on(h, move |h| {
        let c = h.card(id)?;
        let waits = c.session_key.is_none() && matches!(c.lane.as_str(), "inbox" | "needs_you" | "paused");
        if c.lane == "done" || (text && !waits) {
            return Err(refuse(ErrorCode::Conflict, Reason::CardWrongLane, format!("card {} is in {}: its title and spec change only while it waits with no worker, and nothing changes in done", c.code(), c.lane)));
        }
        Ok(())
    })
    .await?;
    let saved = store::call("edit card", move |db| {
        Ok(db.edit_card(id, &edit).map_err(|e| {
            let deps = matches!(e, moe_db::DbError::BadDep { .. } | moe_db::DbError::NoCard(_) | moe_db::DbError::Bundle(_));
            if deps { refuse(ErrorCode::BadRequest, Reason::DependencyInvalid, e.to_string()) } else { not_saved(e.to_string()) }
        }))
    });
    let card = saved.await.ok_or_else(closing)??;
    let code = card.code();
    h.post(move |h| h.card_edited(card));
    Ok(CardNote { card: id, message: format!("card {code} changed") }.into())
}

/// One edit of the bundles, by the function the agents' tool and the current board call. `named` are the cards it names; answers with the bundle.
async fn change_bundle(h: &HostHandle, project: String, named: Vec<i64>, bundle: Option<i64>, edit: BundleEdit) -> Answer {
    let first = named[0];
    on(h, move |h| named.iter().try_for_each(|id| h.card(*id).map(|_| ()))).await?;
    let done = store::call("change bundles", move |db| {
        Ok(match apply_edit(db, &project, &edit) {
            Err(e) => Err(refuse(ErrorCode::Conflict, Reason::BundleRefused, e)),
            // A new bundle is the one its first member is in now.
            Ok(message) => Ok(CardNote { card: bundle.or(db.card(first)?.pack_id).unwrap_or_default(), message }),
        })
    });
    let note = done.await.ok_or_else(closing)??;
    h.post(Host::board_dirty);
    Ok(note.into())
}
