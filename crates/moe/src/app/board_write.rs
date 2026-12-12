//! The host half of the BOARD write commands of the protocol (ADR 0049, phase 1.5): `MoveCard`, `DecideCard`,
//! `AcknowledgeConsequences`.
//!
//! One handler for two doors, like the session writes in `write.rs`. The sessions MCP (`board_move`, `board_decide`,
//! `spawn_worker`'s `acknowledged`) and the commands end in the same functions: [`Moe::move_step`] and
//! [`Moe::move_card`] (orchestra/cards.rs), [`Moe::decide_card`], [`moe_host::orchestra::acknowledge_consequences`].
//! What differs is who asks:
//! - a session `caller` is held to the MCP role gate and, if it is a worker or reviewer, to its own card and its lease
//!   epoch;
//! - no caller is the user's own UI: no gate, no lease, and the move is cache first, then a queued write.
//!
//! The lease epoch is never on the wire (a remote client has no lease). It is a host-side argument of
//! [`Moe::board_command`], which the MCP bridge and the tests use. A move that carries one is the awaited,
//! atomic check-and-set on moe-io that decides who owns the card (the #314 rule), never a `send`.

use gpui::Context;
use moe_proto::{CardNote, Command, ErrorCode, Lane, Moved, ProtoError, Reply};

use super::*;
use moe_host::orchestra::cards::{MoveArgs, moved_message, tool_allowed};

type Failure = ProtoError;

/// A refusal from the shared board functions, as a protocol error.
fn board_failure(e: String) -> Failure {
    let code = if e.starts_with("a ") && e.contains(" cannot call ") || e.contains("moves its card only") || e.contains("moves a card only") || e.starts_with("you work on card") || e.contains("already integrated") {
        ErrorCode::Forbidden
    } else if e == "no such card" || e.contains("has no consequences report") {
        ErrorCode::NotFound
    } else if e.contains("stale lease epoch") || e.starts_with("pass the card's lease epoch") {
        ErrorCode::Conflict
    } else {
        ErrorCode::BadRequest
    };
    ProtoError::new(code, e)
}

impl Moe {
    /// Serves one board write command. `caller` is the session on whose behalf it runs (`None`: the user's own UI);
    /// `epoch` is the lease epoch a host-side caller holds (see the module doc). The reply is a typed future (ADR 0058): nothing here
    /// waits for the Host or for moe-io, the UI thread starts the work and the task answers when it is done.
    pub fn board_command(&mut self, cmd: &Command, caller: Option<u64>, epoch: Option<i64>, cx: &mut Context<Self>) -> gpui::Task<Result<Reply, Failure>> {
        match cmd {
            Command::MoveCard { card, lane, note, depends_on, project: _ } => {
                let (card, lane, note, depends_on) = (*card, lane.code(), note.clone(), depends_on.clone());
                let role = caller.is_some().then(|| self.caller_role(caller));
                // The user's move: the Host's cache changes first and the write is queued behind it (one message, `move_card_task`).
                let plain = caller.is_none() && epoch.is_none() && depends_on.is_none();
                cx.spawn(async move |this, cx| {
                    let gone = || ProtoError::new(ErrorCode::Internal, "moe is closing");
                    if let Some(role) = role {
                        // The gate decides on the lane the Host has now, asked as a message, never from the snapshot.
                        let from_lane = this.update(cx, |this, _| this.hcall_async("board_move_from", move |host| host.cached_card(card).map(|c| c.lane))).map_err(|_| gone())?;
                        let from_lane = from_lane.await.ok_or_else(gone)?;
                        tool_allowed(&role, "board_move", from_lane.as_deref(), Some(lane)).map_err(board_failure)?;
                    }
                    let message = if plain {
                        let moved = this.update(cx, |this, cx| this.move_card_task(card, lane, note.as_deref(), cx)).map_err(|_| gone())?;
                        moved_message(&moved.await.map_err(board_failure)?)
                    } else {
                        let done = this
                            .update(cx, |this, cx| {
                                let step = this.move_step(caller, caller.is_none(), MoveArgs { id: card, lane: lane.to_string(), epoch, note, deps: depends_on }).map_err(board_failure)?;
                                Ok::<_, Failure>(this.finish_step(step, cx))
                            })
                            .map_err(|_| gone())??;
                        done.await.map_err(board_failure)?
                    };
                    let now = this.update(cx, |this, _| this.hcall_async("board_move_now", move |host| host.cached_card(card).map(|c| c.lane))).map_err(|_| gone())?;
                    let now = now.await.ok_or_else(gone)?.unwrap_or_else(|| lane.to_string());
                    Ok(Moved { card, lane: Lane::from_code(&now).ok_or_else(|| ProtoError::new(ErrorCode::Internal, format!("card is in an unknown lane {now}")))?, message }.into())
                })
            }
            Command::DecideCard { card, text, project: _ } => gpui::Task::ready(Ok(CardNote { card: *card, message: Self::decide_card(*card, text) }.into())),
            Command::AcknowledgeConsequences { card, project: _ } => {
                let id = *card;
                let reply = self.hcall_async("board_acknowledge", move |host| {
                    let c = host.cached_card(id).ok_or_else(|| "no such card".to_string())?;
                    moe_host::orchestra::acknowledge_consequences(&c)
                });
                cx.spawn(async move |_this, _cx| {
                    let message = reply.await.ok_or_else(|| ProtoError::new(ErrorCode::Internal, "moe is closing"))?.map_err(board_failure)?;
                    Ok(CardNote { card: id, message }.into())
                })
            }
            other => gpui::Task::ready(Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a board write command", other.kind())))),
        }
    }

    /// Runs an MCP step to its end, off the UI thread: the reply of a board command is the step's answer, delivered by the task.
    fn finish_step(&mut self, step: McpStep, cx: &mut Context<Self>) -> gpui::Task<Result<String, String>> {
        cx.spawn(async move |this, cx| {
            let closing = || "moe is closing".to_string();
            match step {
                McpStep::Now(r) => r,
                McpStep::Actor(answer) => answer.await,
                McpStep::Background(work) => {
                    let finish = cx.background_executor().spawn(async move { work() }).await;
                    this.update(cx, |this, cx| finish(this, cx)).unwrap_or_else(|_| Err(closing()))
                }
                McpStep::Later(work) => {
                    let start = cx.background_executor().spawn(async move { work() }).await;
                    match this.update(cx, |this, cx| start(this, cx)).unwrap_or_else(|_| Err(closing())) {
                        Ok(rx) => rx.await.unwrap_or_else(|_| Err(closing())),
                        Err(e) => Err(e),
                    }
                }
            }
        })
    }

    /// The board view's drag-and-drop and lane menus (card #510): the move runs on the Host and the shell goes on; the board shows the
    /// new lane when the Host answers. Only a bad lane is refused here; a card the Host does not know is logged when it lands.
    pub fn move_card_via_client(&mut self, id: i64, lane: &str, cx: &mut Context<Self>) -> Result<(), String> {
        moe_proto::Lane::from_code(lane).ok_or("move refused (bad lane)")?;
        self.move_card_async(id, lane, None, cx);
        Ok(())
    }
}

/// The MCP tools and the commands are one handler; these tests hold them to the same answer and the same effect
/// (card #348), and keep the lease fence and the WIP count where they were.
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::TestAppContext;
    use moe_proto::{Command, ErrorCode, Lane};
    use serde_json::{Value, json};

    use super::*;
    use crate::app::characterization::{add_session, adopt_card, db_card, mcp_call, moe, new_card};

    const TTL: Duration = Duration::from_secs(600);

    fn run(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, cmd: Command, caller: Option<u64>, epoch: Option<i64>) -> Result<Value, ProtoError> {
        let task = m.update(vcx, |m, cx| m.board_command(&cmd, caller, epoch, cx));
        crate::app::characterization::finish(m, vcx, task).map(|r| crate::client::payload_json(&r))
    }

    fn mv(card: i64, lane: Lane, note: Option<&str>) -> Command {
        Command::MoveCard { card, lane, note: note.map(str::to_string), depends_on: None, project: None }
    }

    /// A card leased to a worker session that works on it. Returns (card, worker session id, epoch).
    fn leased(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, project: &str, key: &str) -> (i64, u64, i64) {
        let id = new_card(project, key);
        let epoch = moe_host::store::with("test: lease", |db| db.lease(id, key, None, None, TTL)).unwrap();
        adopt_card(m, vcx, id);
        let w = add_session(m, vcx, key, "worker", project);
        m.update(vcx, |m, _| m.session_mut(w).unwrap().card_id = Some(id));
        (id, w, epoch)
    }

    /// FIRST, before any UI is wired to the commands: the lease fence holds through the command path.
    /// A worker that lost its card (the card went back to the inbox, so its epoch is stale) is refused with `Conflict`
    /// and the card is left exactly as it was; the missing epoch and somebody else's card are refused too.
    #[gpui::test]
    fn a_stale_epoch_is_still_refused_through_the_command_path(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let (id, w, epoch) = leased(&m, vcx, "/nonexistent/348-stale", "stale-w");
        // The user takes the card back: the lease ends and the epoch moves on.
        let task = m.update(vcx, |m, cx| m.move_card_task(id, "inbox", Some("take it back"), cx));
        crate::app::characterization::finish(&m, vcx, task).unwrap();
        let before = db_card(id);
        assert_eq!((before.lane.as_str(), before.session_key.clone(), before.lease_epoch), ("inbox", None, epoch + 1));

        let moe_proto::ProtoError { code, message: msg } = run(&m, vcx, mv(id, Lane::Building, None), Some(w), Some(epoch)).unwrap_err();
        assert_eq!((code, msg.as_str()), (ErrorCode::Conflict, "move refused (stale lease epoch or bad lane)"));
        assert_eq!(db_card(id), before, "a refused move changes nothing");
        // Through the MCP tool: the same refusal, the same words.
        let e = mcp_call(&m, vcx, "board_move", json!({"card": id, "lane": "building", "epoch": epoch}), "stale-w").unwrap_err();
        assert_eq!(e, msg);
        // A stale epoch also stops a depends_on rewrite (the lease is checked first).
        let other = new_card("/nonexistent/348-stale", "dep");
        let with_deps = Command::MoveCard { card: id, lane: Lane::Building, note: None, depends_on: Some(vec![other]), project: None };
        let moe_proto::ProtoError { code, message: msg } = run(&m, vcx, with_deps, Some(w), Some(epoch)).unwrap_err();
        assert_eq!(code, ErrorCode::Conflict);
        assert!(msg.contains("stale lease epoch"), "{msg}");
        assert_eq!(moe_host::store::with("test: deps", |db| db.card_deps(id)).unwrap().len(), 0);
        // A worker with no epoch, and a worker on another card.
        let moe_proto::ProtoError { code, message: _ } = run(&m, vcx, mv(id, Lane::NeedsYou, None), Some(w), None).unwrap_err();
        assert_eq!(code, ErrorCode::Conflict);
        let (stranger, _, _) = leased(&m, vcx, "/nonexistent/348-stale", "stale-x");
        let moe_proto::ProtoError { code, message: _ } = run(&m, vcx, mv(stranger, Lane::NeedsYou, None), Some(w), Some(1)).unwrap_err();
        assert_eq!(code, ErrorCode::Forbidden);
        // The right epoch (a live lease) goes.
        let (live, lw, le) = leased(&m, vcx, "/nonexistent/348-stale", "stale-live");
        let r = run(&m, vcx, mv(live, Lane::NeedsYou, Some("question")), Some(lw), Some(le)).unwrap();
        assert_eq!(r["lane"], "needs_you");
        assert_eq!(db_card(live).lane, "needs_you");
    }

    fn state(id: i64) -> (String, Option<String>, i64, Option<String>) {
        let c = db_card(id);
        (c.lane, c.session_key, c.lease_epoch, c.note)
    }

    #[gpui::test]
    fn move_gives_the_same_answer_and_effect_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        // A worker with its epoch: needs_you, then the role gate on a lane it may not use.
        let (a, _, ea) = leased(&m, vcx, "/nonexistent/348-mv", "mv-a");
        let (b, wb, eb) = leased(&m, vcx, "/nonexistent/348-mv", "mv-b");
        let mcp = mcp_call(&m, vcx, "board_move", json!({"card": a, "lane": "needs_you", "epoch": ea, "note": "q"}), "mv-a").unwrap();
        let ours = run(&m, vcx, mv(b, Lane::NeedsYou, Some("q")), Some(wb), Some(eb)).unwrap();
        assert_eq!(mcp.replace(&a.to_string(), "<id>"), ours["message"].as_str().unwrap().replace(&b.to_string(), "<id>"));
        assert_eq!((state(a).0, state(a).3), (state(b).0, state(b).3));
        assert_eq!(state(a).2 - ea, state(b).2 - eb);
        let e = mcp_call(&m, vcx, "board_move", json!({"card": a, "lane": "ready", "epoch": ea}), "mv-a").unwrap_err();
        let moe_proto::ProtoError { code, message: msg } = run(&m, vcx, mv(b, Lane::Ready, None), Some(wb), Some(eb)).unwrap_err();
        assert_eq!((code, msg.replace(&b.to_string(), "<id>")), (ErrorCode::Forbidden, e.replace(&a.to_string(), "<id>")));

        // The orchestrator: no epoch, and a send-back to the inbox ends the lease on both.
        let boss = add_session(&m, vcx, "mv-boss", "coordinator", "/nonexistent/348-mv");
        let mcp = mcp_call(&m, vcx, "board_move", json!({"card": a, "lane": "inbox", "note": "back"}), "mv-boss").unwrap();
        let ours = run(&m, vcx, mv(b, Lane::Inbox, Some("back")), Some(boss), None).unwrap();
        assert_eq!(mcp.replace(&a.to_string(), "<id>"), ours["message"].as_str().unwrap().replace(&b.to_string(), "<id>"));
        assert_eq!((state(a).0, state(a).1, state(a).3), (state(b).0, state(b).1, state(b).3));
        assert_eq!(state(a).2 - ea, state(b).2 - eb);

        // The user's own move (no caller): cache first, the database after the writer drains; the same as the MCP's.
        let (c, _, _) = leased(&m, vcx, "/nonexistent/348-mv", "mv-c");
        let r = run(&m, vcx, mv(c, Lane::Inbox, Some("ui")), None, None).unwrap();
        assert_eq!(r["lane"], "inbox");
        assert_eq!(m.update(vcx, |m, _| m.with_host(move |h| h.cached_card(c)).unwrap().lane), "inbox", "the cache changed at once");
        assert_eq!((state(c).0, state(c).1, state(c).3), ("inbox".to_string(), None, Some("ui".to_string())));
        assert_eq!(run(&m, vcx, mv(9_999_999, Lane::Inbox, None), None, None).unwrap_err().code, ErrorCode::NotFound);
    }

    #[gpui::test]
    fn decide_gives_the_same_answer_and_effect_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let _boss = add_session(&m, vcx, "dc-boss", "coordinator", "/nonexistent/348-dc");
        let (a, b) = (new_card("/nonexistent/348-dc", "a"), new_card("/nonexistent/348-dc", "b"));
        let mcp = mcp_call(&m, vcx, "board_decide", json!({"card": a, "text": "go left"}), "dc-boss").unwrap();
        let ours = run(&m, vcx, Command::DecideCard { card: b, text: "go left".into(), project: None }, None, None).unwrap();
        assert_eq!(mcp.replace(&a.to_string(), "<id>"), ours["message"].as_str().unwrap().replace(&b.to_string(), "<id>"));
        moe_host::store::flush();
        let log = |id| moe_host::store::with("test: events", |db| db.events(id)).unwrap().into_iter().filter(|e| e.kind == "decision").map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(log(a), ["go left"]);
        assert_eq!(log(a), log(b));
    }

    /// `AcknowledgeConsequences` writes the very mark `spawn_worker acknowledged=true` writes (both end in `record_ack`),
    /// only for a report that gates, once.
    #[gpui::test]
    fn acknowledge_writes_the_mark_spawn_worker_writes(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let report = |score: u8| {
            let mut r = moe_core::consequences::Report::default();
            r.axes[0].score = score;
            serde_json::to_string(&r).unwrap()
        };
        let mut mk = |title: &str, score: u8| {
            let id = new_card("/nonexistent/348-ack", title);
            let c = db_card(id);
            let rev = moe_core::consequences::spec_rev(&c.title, &c.spec);
            let json = report(score);
            moe_host::store::with("test: report", |db| db.set_consequences(id, "spec", &rev, &json)).unwrap();
            adopt_card(&m, vcx, id);
            id
        };
        let marks = |id| {
            moe_host::store::flush();
            moe_host::store::with("test: events", |db| db.events(id)).unwrap().into_iter().filter(|e| e.kind == "decision" && e.text.starts_with("consequences acknowledged")).map(|e| e.text).collect::<Vec<_>>()
        };
        let (via_gate, via_command, calm, nothing) = (mk("ack-gate", 4), mk("ack-gate", 4), mk("ack-calm", 1), new_card("/nonexistent/348-ack", "no report"));
        let card = m.update(vcx, |m, _| m.with_host(move |h| h.cached_card(via_gate)).unwrap());
        let gate = m.update(vcx, |m, _| m.consequences_gate(&card, true));
        futures::executor::block_on(gate).unwrap();
        let r = run(&m, vcx, Command::AcknowledgeConsequences { card: via_command, project: None }, None, None).unwrap();
        assert_eq!(r["message"], format!("consequences acknowledged on card #{via_command}"));
        // Same title and spec: the same mark, written once each.
        assert_eq!(marks(via_gate).len(), 1);
        assert_eq!(marks(via_gate), marks(via_command));
        // Again: no second mark. A calm report needs none. No report yet: NotFound.
        run(&m, vcx, Command::AcknowledgeConsequences { card: via_command, project: None }, None, None).unwrap();
        assert_eq!(marks(via_command).len(), 1);
        let r = run(&m, vcx, Command::AcknowledgeConsequences { card: calm, project: None }, None, None).unwrap();
        assert!(r["message"].as_str().unwrap().contains("needs no acknowledgement"));
        assert_eq!(marks(calm).len(), 0);
        assert_eq!(run(&m, vcx, Command::AcknowledgeConsequences { card: nothing, project: None }, None, None).unwrap_err().code, ErrorCode::NotFound);
    }

    /// Card #540: a board command answers by its future. Starting it (move, decide, acknowledge) waits for no mailbox, and the reply
    /// is the same typed one, once the Host has answered.
    #[gpui::test]
    fn a_board_command_answers_by_its_future_without_the_ui_waiting(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let project = "/nonexistent/540-async";
        let (a, b) = (new_card(project, "a"), new_card(project, "b"));
        adopt_card(&m, vcx, a);
        adopt_card(&m, vcx, b);
        let waits = moe_host::actor::blocking_calls();
        let (mv_task, decide_task, ack_task) = m.update(vcx, |m, cx| {
            (m.board_command(&mv(a, Lane::Building, None), None, None, cx), m.board_command(&Command::DecideCard { card: b, text: "go".into(), project: None }, None, None, cx), m.board_command(&Command::AcknowledgeConsequences { card: 9_999_999, project: None }, None, None, cx))
        });
        assert_eq!(moe_host::actor::blocking_calls(), waits, "starting the commands did not wait for the mailbox");
        let moved = crate::client::payload_json(&crate::app::characterization::finish(&m, vcx, mv_task).unwrap());
        assert_eq!((moved["card"].as_i64(), moved["lane"].as_str()), (Some(a), Some("building")));
        let decided = crate::client::payload_json(&crate::app::characterization::finish(&m, vcx, decide_task).unwrap());
        assert_eq!(decided["card"].as_i64(), Some(b));
        assert_eq!(crate::app::characterization::finish(&m, vcx, ack_task).unwrap_err().code, ErrorCode::NotFound);
    }

    /// WIP is what it was (#343): the leased cards in building and `needs_you`. Moves through the command change the
    /// count exactly as the database rule says, and `in_wip` agrees.
    #[gpui::test]
    fn wip_counting_is_unchanged_through_the_command_path(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let project = "/nonexistent/348-wip";
        // A user move writes the cache first and the database when the writer drains: drain before every read.
        let wip = || {
            moe_host::store::flush();
            moe_host::store::with("test: wip", |db| db.wip(project)).unwrap()
        };
        let ids: Vec<(i64, u64, i64)> = (0..4).map(|i| leased(&m, vcx, project, &format!("wip-{i}"))).collect();
        let boss = add_session(&m, vcx, "wip-boss", "coordinator", project);
        assert_eq!(wip(), 4, "four leased cards in building");
        run(&m, vcx, mv(ids[0].0, Lane::NeedsYou, Some("q")), Some(ids[0].1), Some(ids[0].2)).unwrap();
        assert_eq!(wip(), 4, "needs_you still holds the slot");
        run(&m, vcx, mv(ids[1].0, Lane::Ready, None), Some(boss), None).unwrap();
        assert_eq!(wip(), 3, "ready leaves the count");
        run(&m, vcx, mv(ids[2].0, Lane::Done, None), None, None).unwrap();
        assert_eq!(wip(), 2, "done leaves the count");
        run(&m, vcx, mv(ids[3].0, Lane::Inbox, Some("back")), None, None).unwrap();
        assert_eq!(wip(), 1, "inbox ends the lease");
        moe_host::store::flush();
        let cards = moe_host::store::with("test: cards", |db| db.cards(None)).unwrap();
        let counted = cards.iter().filter(|c| c.project == project && c.in_wip()).count() as i64;
        assert_eq!(counted, wip(), "in_wip and the database count agree");
        m.update(vcx, |m, _| assert_eq!(m.project_cards(std::path::Path::new(project)).iter().filter(|c| c.in_wip()).count(), 1));
    }

    /// What the board's drag-and-drop and lane menus call: cache first, then the write, and the board view's mirror
    /// hears it as an event (no refetch).
    #[gpui::test]
    fn a_ui_move_through_the_client_is_cache_first_and_reaches_the_board_mirror(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let project = "/nonexistent/348-ui";
        let id = new_card(project, "drag me");
        adopt_card(&m, vcx, id);
        let first = crate::app::characterization::board_cards(&m, vcx, project);
        assert!(first.iter().any(|c| c.id == id && c.lane == Lane::Inbox));
        m.update(vcx, |m, cx| m.move_card_via_client(id, "building", cx)).unwrap();
        crate::app::characterization::settle(&m, vcx);
        assert_eq!(m.update(vcx, |m, _| m.with_host(move |h| h.cached_card(id)).unwrap().lane), "building", "the cache changed once the Host answered");
        let cards = crate::app::characterization::board_cards(&m, vcx, project);
        assert_eq!(cards.iter().find(|c| c.id == id).unwrap().lane, Lane::Building, "the mirror heard CardChanged");
        assert_eq!(db_card(id).lane, "building");
        assert!(m.update(vcx, |m, cx| m.move_card_via_client(id, "sideways", cx)).is_err(), "a bad lane is refused");
        // A card the Host does not know is refused on the Host: it is logged, and nothing changes.
        m.update(vcx, |m, cx| m.move_card_via_client(9_999_999, "inbox", cx)).unwrap();
        crate::app::characterization::settle(&m, vcx);
        assert!(m.update(vcx, |m, _| m.with_host(move |h| h.cached_card(9_999_999))).is_none());
    }
}
