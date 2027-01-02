//! The Host's service of the in-process hub (card #502, ADR 0055): runs on the actor's thread after each message, where the shell's
//! `pump_in_process` used to run on the UI thread. It only queues replies and events in the hub; the shell polls them.

use std::sync::Mutex;

use moe_proto::{Command, ErrorCode, ProtoError, Reason, RequestId};

use crate::edit::{Edited, SessionEdit};
use crate::host::{Change, Host};
use crate::hub::{Hub, Seen, SeenSession};

/// The commands the actor hands to the shell: (client, command id, command).
pub type Shell = Mutex<Vec<(u64, RequestId, Command)>>;

impl Host {
    /// What the actor does for the in-process hub after each message (card #502; this was the shell's `pump_in_process`): answers the
    /// reads, parks a read until its archived transcript is in, hands the commands the shell owns to the shell, diffs the sessions for
    /// their followers and flushes the board's recorded changes. Runs on the actor's thread; returns at once when nothing is queued.
    /// Replies and events are only queued in the hub: the shell polls them, so no frame waits for this.
    pub fn serve_hub(&mut self, hub: &Hub, shell: &Shell) {
        if hub.idle() {
            return;
        }
        self.hub_sync();
        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let mut work = hub.take_deferred();
        work.extend(hub.take_commands().into_iter().map(|(cid, id, cmd)| (cid, id, cmd, 0)));
        let mut to_shell = false;
        for (cid, id, cmd, tries) in work {
            tracing::debug!(%id, kind = cmd.kind(), tries, "in-process command");
            // A read of a transcript that is not in memory (an archived session) starts its load and waits for it.
            if let Some(sid) = self.unloaded_target(&cmd) {
                let gone = tries > 0 && self.session(sid).is_some_and(|s| !s.transcript_loading && !s.transcript_loaded);
                if gone {
                    hub.reply(cid, id, Err(ProtoError::because(ErrorCode::NotFound, Reason::SessionNotFound, "the stored transcript was not found")), ts);
                } else {
                    if let Some(Edited::Key(Some(key))) = self.edit(sid, SessionEdit::BeginLoad) {
                        self.load_transcripts_bg::<()>("load transcript", vec![key], None::<fn()>);
                    }
                    hub.defer((cid, id, cmd, tries.saturating_add(1)));
                }
                continue;
            }
            if let Some(lock) = self.lock_of(&cmd) {
                hub.reply(cid, id, Err(ProtoError::new(ErrorCode::Conflict, lock.why())), ts);
            } else if crate::client_write::is_client_command(&cmd) {
                self.serve_client_command(hub, cid, id, cmd);
            } else if crate::client_board::is_board_command(&cmd) {
                self.serve_board_command(hub, cid, id, cmd);
            } else if crate::client_talk::is_talk_command(&cmd) {
                self.serve_talk_command(hub, cid, id, cmd);
            } else if crate::client_panels::is_panel_command(&cmd) {
                self.serve_panel_command(hub, cid, id, cmd);
            } else if crate::client_settings::is_settings_command(&cmd) {
                self.serve_settings_command(hub, cid, id, cmd);
            } else if crate::client_plugin_admin::is_plugin_command(&cmd) {
                self.serve_plugin_command(hub, cid, id, cmd);
            } else if crate::client_group::is_group_command(&cmd) {
                self.serve_group_command(hub, cid, id, cmd);
            } else if crate::moving::is_move_command(&cmd) {
                self.serve_move_command(hub, cid, id, cmd);
            } else if is_shell_command(&cmd) {
                shell.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((cid, id, cmd));
                to_shell = true;
            } else {
                let r = self.read_command(&cmd, None, hub.board_version());
                hub.reply(cid, id, r, ts);
            }
        }
        if hub.sessions_watched() {
            hub.diff_sessions(ts, |seen| diff_sessions(self, seen));
        }
        hub.flush(ts);
        let _ = to_shell;
        self.changes.notify(Change::Hub);
    }
}

impl Host {
    /// The hub turn of a Host with no shell (the daemon, card #488): [`Self::serve_hub`], then the commands it handed to the shell are
    /// answered here, then the sessions are diffed again so what a command changed reaches the followers in the same turn. The in-process
    /// client of the desktop and a WebSocket connection of the daemon are both clients of the same hub, so both get these answers.
    pub fn serve_hub_headless(&mut self, hub: &Hub, shell: &Shell) {
        self.discover_icons();
        self.serve_hub(hub, shell);
        let queued = std::mem::take(&mut *shell.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        if queued.is_empty() {
            return;
        }
        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        for (cid, id, cmd) in queued {
            tracing::debug!(%id, kind = cmd.kind(), "daemon command");
            if !self.headless && matches!(cmd, Command::NewSession { .. }) {
                self.serve_new_session(hub, cid, id, cmd);
                continue;
            }
            let r = self.headless_command(hub, &cmd);
            if let Err(e) = &r {
                tracing::info!(%id, kind = cmd.kind(), code = ?e.code, message = %e.message, "daemon command refused");
            }
            hub.reply(cid, id, r, ts);
        }
        self.serve_hub(hub, shell);
    }

    /// The commands the daemon serves without a window (card #634, see `headless_write`): the session writes and the board writes, through the
    /// functions the desktop uses. `NewSession` is for a person's app only, so the daemon answers it `not_available`: never a panic, never silence.
    fn headless_command(&mut self, hub: &Hub, cmd: &Command) -> Result<moe_proto::Reply, ProtoError> {
        self.headless_write(hub, cmd).unwrap_or_else(|| Err(ProtoError::new(ErrorCode::NotAvailable, format!("{}: {}", cmd.kind(), crate::read::NOT_AVAILABLE))))
    }
}

/// The commands that spawn GPUI work or settle on the shell's tasks: the actor passes them on.
pub fn is_shell_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::NewSession { .. }
            | Command::Send { .. }
            | Command::Steer { .. }
            | Command::Cancel { .. }
            | Command::Stop { .. }
            | Command::AnswerPermission { .. }
            | Command::Archive { .. }
            | Command::UploadBlob { .. }
            | Command::UploadFile { .. }
            | Command::MoveCard { .. }
            | Command::DecideCard { .. }
            | Command::AcknowledgeConsequences { .. }
            | Command::AnswerDraft { .. }
            | Command::EditParts { .. }
            | Command::SetAutopilot { .. }
            | Command::SetGate { .. }
            | Command::SetFsd { .. }
            | Command::SetCouncilPick { .. }
            | Command::SetMemberSkill { .. }
            | Command::SetMemberAsk { .. }
            | Command::CouncilOverturn { .. }
    )
}


fn status_of(code: &str) -> moe_proto::SessionStatus {
    match code {
        "connecting" => moe_proto::SessionStatus::Connecting,
        "running" => moe_proto::SessionStatus::Running,
        "idle" => moe_proto::SessionStatus::Idle,
        _ => moe_proto::SessionStatus::Closed,
    }
}

/// The events for what changed in the sessions since the followers were last told (see [`SeenSession`]):
/// a new or changed session is `SessionUpserted`, a new status `StatusChanged`, each new transcript item
/// `ItemAppended`, a changed last item `ItemUpdated`. A session seen for the first time gets only its
/// `SessionUpserted`: the transcript comes by `GetSession`/`GetTranscriptPage`.
/// How many of the last items the followers' view is compared on (card #645).
pub(crate) const TAIL: usize = 4;

fn tail_of(items: &moe_core::Items) -> Vec<moe_proto::Item> {
    items.iter().skip(items.len().saturating_sub(TAIL)).cloned().collect()
}

fn posts_of(info: &moe_proto::SessionInfo, items: &moe_core::Items) -> Vec<(usize, moe_proto::Item)> {
    if info.place.as_ref().is_none_or(|p| p.hub.is_none()) {
        return Vec::new();
    }
    items.iter().enumerate().filter(|(_, i)| matches!(i, moe_proto::Item::BotReply { post: Some(_), .. })).map(|(i, it)| (i, it.clone())).collect()
}

/// Whether this is a plan that can still be answered: one with no answer, or a "not now".
fn waits(item: &moe_proto::Item) -> bool {
    matches!(item, moe_proto::Item::Artifact { plan: Some(p), .. } if p.answer.as_ref().is_none_or(|a| !a.go))
}

/// The plans that wait, wherever they are: one may be answered on the page of its issue long after it was shown (MOE-1589).
fn plans_of(items: &moe_core::Items) -> Vec<(usize, moe_proto::Item)> {
    items.iter().enumerate().filter(|(_, i)| waits(i)).map(|(i, it)| (i, it.clone())).collect()
}

fn diff_sessions(host: &Host, seen: &mut Seen) -> Vec<moe_proto::Event> {
    use moe_proto::Event;
    let mut out = Vec::new();
    let Seen { by_key: seen, revs } = seen;
    revs.resize(host.sessions.len(), 0);
    for (s, rev) in host.sessions.iter().zip(revs) {
        // Most are archived, and what is told of one of those is only its own.
        if s.archived && *rev == s.rev() {
            continue;
        }
        *rev = s.rev();
        // The idle path compares by reference: nothing is cloned or allocated for a session that did not change.
        if let Some(old) = seen.get(&s.key)
            && old.quick.0 == s.t.items.rev()
            && old.quick.1 == s.parent
            && old.quick.2 == s.cwd
            && old.quick.3 == s.transcript_loaded
            && old.info.title == s.display_title()
            && old.info.turns == s.t.usage.turns
            && old.info.tokens == s.t.usage.tokens
            && status_of(s.status()) == old.info.status
            && !host.place_moved(s, old.info.place.as_ref())
        {
            continue;
        }
        let quick = (s.t.items.rev(), s.parent, s.cwd.clone(), s.transcript_loaded);
        let info = host.session_info(s, Some(crate::mcp_rules::LAST_MESSAGE_CUT));
        let s: &dyn moe_proto::SessionRead = &**s;
        let (items, key) = (&s.transcript().items, info.session_id.clone());
        let Some(old) = seen.get_mut(&key) else {
            out.push(Event::SessionUpserted { session: info.clone() });
            let posts = posts_of(&info, items);
            seen.insert(key, SeenSession { info, loaded: s.transcript_loaded(), items: items.len(), tail: tail_of(items), open_permissions: Vec::new(), posts, plans: plans_of(items), quick });
            continue;
        };
        // A transcript that just came in from the store is not an append: followers read it by page.
        if s.transcript_loaded() && !old.loaded {
            old.loaded = true;
            old.items = items.len();
            old.tail = tail_of(items);
            old.open_permissions.clear();
            old.plans = plans_of(items);
        }
        // Card #721: the transcript is shorter than the followers were told (`/clear`, a rewind, a compaction that dropped rows), so what they
        // hold is not a prefix of it any more. Said once, for this session only: they drop their window and fetch the newest page, which is
        // what a loaded transcript does too (never a flood of `ItemAppended`). A client from before this event ignores it as `Unknown`.
        // Known limit: a shrink is seen by length. A clear followed, inside ONE diff step, by enough new items to reach the old length is not
        // seen (the app clears and sends in separate Host turns, each diffed; only a direct write to `t.items` could do both in one).
        if s.transcript_loaded() && items.len() < old.items {
            tracing::info!(session = %key, was = old.items, now = items.len(), "transcript shrank: followers reset");
            out.push(Event::TranscriptReset { session_id: key.clone(), total: items.len() });
            old.items = items.len();
            old.tail = tail_of(items);
            old.open_permissions.clear();
            old.plans = plans_of(items);
        }
        if old.info.status != info.status {
            out.push(Event::StatusChanged { session_id: key.clone(), status: info.status });
        }
        if old.info != info {
            out.push(Event::SessionUpserted { session: info.clone() });
        }
        // The items that were last when the followers were last told may have changed in place: the answer's last chunks land in
        // the item before the turn's end, sometimes in the same step that appends more (card #645). Each changed one is sent again.
        let mut resent = Vec::new();
        let from = old.items - old.tail.len();
        for (i, seen_item) in (from..).zip(&old.tail) {
            if let Some(now) = items.get(i)
                && now != seen_item
            {
                out.push(Event::ItemUpdated { session_id: key.clone(), index: i, item: now.clone() });
                resent.push(i);
            }
        }
        for (index, item) in items.iter().enumerate().skip(old.items) {
            out.push(Event::ItemAppended { session_id: key.clone(), index, item: item.clone() });
            // A request still waiting for an answer (the auto-answer rules have already had their say).
            if let moe_proto::Item::Permission(p) = item
                && p.answer.is_none()
            {
                out.push(Event::PermissionRequested { session_id: key.clone(), index, permission: p.clone() });
                old.open_permissions.push(index);
            }
        }
        let posts = posts_of(&info, items);
        for (index, item) in &posts {
            if *index < old.items && !resent.contains(index) && old.posts.iter().any(|(i, was)| i == index && was != item) {
                out.push(Event::ItemUpdated { session_id: key.clone(), index: *index, item: item.clone() });
                resent.push(*index);
            }
        }
        old.posts = posts;
        old.plans.retain_mut(|(index, was)| {
            let Some(item) = items.get(*index) else { return false };
            if item != was {
                if !resent.contains(index) {
                    out.push(Event::ItemUpdated { session_id: key.clone(), index: *index, item: item.clone() });
                    resent.push(*index);
                }
                *was = item.clone();
            }
            waits(was)
        });
        old.plans.extend(items.iter().enumerate().skip(old.items).filter(|(_, i)| waits(i)).map(|(i, it)| (i, it.clone())));
        // An answered request that is no longer the last item still changed: say so once.
        let last = items.len().wrapping_sub(1);
        let answered: Vec<usize> = old.open_permissions.iter().copied().filter(|i| !matches!(items.get(*i), Some(moe_proto::Item::Permission(p)) if p.answer.is_none())).collect();
        for index in answered {
            old.open_permissions.retain(|i| *i != index);
            if index != last && !resent.contains(&index) && let Some(item) = items.get(index) {
                out.push(Event::ItemUpdated { session_id: key.clone(), index, item: item.clone() });
            }
        }
        if items.len() != old.items || !resent.is_empty() || old.tail.last() != items.last() {
            old.tail = tail_of(items);
        }
        old.items = items.len();
        old.info = info;
        old.quick = quick;
    }
    if seen.len() != host.sessions.len() {
        let live: std::collections::HashSet<&str> = host.sessions.iter().map(|s| s.key.as_str()).collect();
        seen.retain(|k, _| live.contains(k.as_str()));
    }
    out
}


#[cfg(test)]
mod cost_tests {
    use super::*;
    use moe_core::Item;
    use crate::session::Session;
    use moe_acp::AgentKind;
    use moe_core::Level;

    fn host_with(n: usize) -> Host {
        let mut h = Host::new();
        h.sessions = (0..n)
            .map(|i| {
                let mut s = Session::new(i as u64 + 1, AgentKind::Claude, std::path::PathBuf::from("/tmp"), Level::default());
                s.key = format!("k{i}");
                s
            })
            .collect();
        h
    }

    /// Folds events the way a follower's mirror does: an append at the end pushes, an update replaces.
    fn fold(view: &mut Vec<Item>, evs: Vec<moe_proto::Event>) {
        for e in evs {
            match e {
                moe_proto::Event::ItemAppended { index, item, .. } if index == view.len() => view.push(item),
                moe_proto::Event::ItemUpdated { index, item, .. } => view[index] = item,
                _ => {}
            }
        }
    }

    fn chunk(h: &mut Host, text: &str) {
        h.sessions[0].t.apply(&serde_json::json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}));
    }

    #[test]
    fn an_archived_session_is_looked_at_again_only_when_it_changed() {
        let mut h = host_with(3);
        h.sessions.iter_mut().for_each(|s| s.archived = true);
        let mut seen = Seen::default();
        assert_eq!(diff_sessions(&h, &mut seen).len(), 3);
        // What was told of it is made wrong: only a look would find it.
        seen.by_key.get_mut("k0").unwrap().info.title = "other".into();
        assert!(diff_sessions(&h, &mut seen).is_empty());
        h.sessions[1].title = "new".into();
        assert!(matches!(&diff_sessions(&h, &mut seen)[..], [moe_proto::Event::SessionUpserted { session }] if session.session_id == "k1" && session.title == "new"));
        // Another place in the list is another look.
        h.sessions.swap(0, 2);
        assert!(matches!(&diff_sessions(&h, &mut seen)[..], [moe_proto::Event::SessionUpserted { session }] if session.session_id == "k0"));
    }

    /// MOE-1589: a plan answered on the page of its issue changes far from the end of a conversation, and its followers still hear of it.
    #[test]
    fn a_plan_answered_long_after_it_was_shown_reaches_followers() {
        let mut h = host_with(1);
        let plan = |answer| Item::Artifact { id: "a1".into(), version: 1, plan: Some(moe_core::artifact::Plan { cards: vec![], answer, issue: Some(1) }) };
        let answer = |go| Some(moe_core::artifact::PlanAnswer { go, at: 1, said: None, picks: vec![] });
        // One that was there before anybody looked, and one shown after.
        h.sessions[0].t.items.push(plan(None));
        let mut seen = Seen::default();
        diff_sessions(&h, &mut seen);
        let mut view = h.sessions[0].t.items.to_vec();
        h.sessions[0].t.items.push(plan(None));
        fold(&mut view, diff_sessions(&h, &mut seen));
        for n in 0..=TAIL {
            h.sessions[0].t.items.push(Item::Error { text: n.to_string() });
        }
        fold(&mut view, diff_sessions(&h, &mut seen));
        for go in [false, true] {
            for at in [0, 1] {
                *h.sessions[0].t.items.get_mut(at).unwrap() = plan(answer(go));
            }
            fold(&mut view, diff_sessions(&h, &mut seen));
            assert_eq!(view, h.sessions[0].t.items.to_vec(), "go: {go}");
        }
    }

    /// Card #645: the answer's first chunk was seen; its later chunks and the turn's end land in one step. The followers got the new
    /// item but never the growth of the one before it, so the answer stayed cut ("Os gerúndios (#619").
    #[test]
    fn an_answer_that_grows_in_the_step_that_appends_the_turn_end_reaches_followers_whole() {
        let mut h = host_with(1);
        let (mut seen, mut view) = (Seen::default(), Vec::new());
        diff_sessions(&h, &mut seen);
        let tool = serde_json::json!({"update": {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "x", "status": "completed"}});
        h.sessions[0].t.apply(&tool);
        chunk(&mut h, "Os gerúndios (#619");
        fold(&mut view, diff_sessions(&h, &mut seen));
        chunk(&mut h, ") já estão no ");
        chunk(&mut h, "develop.");
        h.sessions[0].t.end_turn(&serde_json::json!({"stopReason": "end_turn"}), 1);
        fold(&mut view, diff_sessions(&h, &mut seen));
        assert_eq!(view, h.sessions[0].t.items.to_vec());
        assert!(matches!(&view[1], Item::Agent { text, .. } if text == "Os gerúndios (#619) já estão no develop."));
    }

    /// Card #645: a steer lands between two chunks of the final text, in the step after the first chunk was seen. Both halves reach the
    /// follower, the first one whole.
    #[test]
    fn a_steer_between_two_chunks_of_the_answer_reaches_followers_whole() {
        let mut h = host_with(1);
        let (mut seen, mut view) = (Seen::default(), Vec::new());
        diff_sessions(&h, &mut seen);
        chunk(&mut h, "Coloquei o visual de");
        fold(&mut view, diff_sessions(&h, &mut seen));
        chunk(&mut h, " chat no card.");
        h.sessions[0].t.items.push(Item::User { text: "e agora?".into(), images: vec![], files: vec![], at: 0, system: None });
        chunk(&mut h, " Cores e espaçamento: os do Moe.");
        fold(&mut view, diff_sessions(&h, &mut seen));
        assert_eq!(view, h.sessions[0].t.items.to_vec());
        assert!(matches!(&view[0], Item::Agent { text, .. } if text == "Coloquei o visual de chat no card."));
    }

    /// Card #645: the turn ended and the followers saw the end; the answer's last chunk arrives after it and goes into the answer, the
    /// item before the turn's end. Nothing was appended and the last item did not change, so the followers never heard of it.
    #[test]
    fn a_chunk_after_the_turn_end_reaches_followers() {
        let mut h = host_with(1);
        let (mut seen, mut view) = (Seen::default(), Vec::new());
        diff_sessions(&h, &mut seen);
        chunk(&mut h, "I had already recorded my decision on #646 after its");
        h.sessions[0].t.end_turn(&serde_json::json!({"stopReason": "end_turn"}), 1);
        fold(&mut view, diff_sessions(&h, &mut seen));
        chunk(&mut h, " last move.");
        fold(&mut view, diff_sessions(&h, &mut seen));
        assert_eq!(view, h.sessions[0].t.items.to_vec());
        assert!(matches!(&view[0], Item::Agent { text, .. } if text.ends_with("after its last move.")));
    }

    /// The same after a reattach: a follower that already saw the cut answer keeps following the same session (the host side of a reattach is the same fold).
    #[test]
    fn a_follower_that_saw_the_cut_answer_catches_up_after_a_reattach() {
        let mut h = host_with(1);
        let (mut seen, mut view) = (Seen::default(), Vec::new());
        diff_sessions(&h, &mut seen);
        chunk(&mut h, "A min");
        fold(&mut view, diff_sessions(&h, &mut seen));
        chunk(&mut h, "ha mudança quebrou o integrate.");
        h.sessions[0].t.end_turn(&serde_json::json!({"stopReason": "end_turn"}), 1);
        fold(&mut view, diff_sessions(&h, &mut seen));
        assert_eq!(view, h.sessions[0].t.items.to_vec());
    }

    fn user(h: &mut Host, text: &str) {
        h.sessions[0].t.items.push(Item::User { text: text.into(), images: vec![], files: vec![], at: 0, system: None });
    }

    /// Card #721: `/clear` empties the transcript and plants the brief. The followers are told once, for this session, that the transcript
    /// was replaced; the message sent after it is an append at the new index. Nothing is said about a session that did not change.
    #[test]
    fn a_clear_resets_the_followers_of_that_session_only() {
        let mut h = host_with(2);
        let mut seen = Seen::default();
        for i in 0..5 {
            user(&mut h, &format!("old {i}"));
        }
        for s in &mut h.sessions {
            s.transcript_loaded = true;
        }
        diff_sessions(&h, &mut seen);
        h.edit(1, crate::edit::SessionEdit::Clear { instructions: Some("brief".into()) });
        let evs = diff_sessions(&h, &mut seen);
        let resets: Vec<_> = evs.iter().filter(|e| matches!(e, moe_proto::Event::TranscriptReset { .. })).collect();
        assert_eq!(resets, [&moe_proto::Event::TranscriptReset { session_id: "k0".into(), total: 1 }], "{evs:?}");
        assert!(!evs.iter().any(|e| matches!(e, moe_proto::Event::ItemAppended { .. })), "no flood of appends: followers fetch the page");
        user(&mut h, "new");
        let evs = diff_sessions(&h, &mut seen);
        // With its first message the session has a time for a list to say (MOE-1179).
        assert!(
            matches!(evs.as_slice(), [moe_proto::Event::SessionUpserted { session }, moe_proto::Event::ItemAppended { index: 1, .. }]
                if session.place.as_ref().is_some_and(|p| p.last_activity.is_some())),
            "{evs:?}"
        );
        let evs = diff_sessions(&h, &mut seen);
        assert!(evs.is_empty(), "{evs:?}");
    }

    /// Card #721: the rewind (ADR 0020) truncates the transcript; the compaction's idle marker is dropped with `retain`. Both shrink it.
    #[test]
    fn a_rewind_and_a_dropped_row_reset_the_followers() {
        let mut h = host_with(1);
        let mut seen = Seen::default();
        for i in 0..6 {
            user(&mut h, &format!("m{i}"));
        }
        h.sessions[0].transcript_loaded = true;
        diff_sessions(&h, &mut seen);
        h.sessions[0].t.items.truncate(2);
        let evs = diff_sessions(&h, &mut seen);
        assert!(evs.contains(&moe_proto::Event::TranscriptReset { session_id: "k0".into(), total: 2 }), "{evs:?}");
        h.sessions[0].t.items.push(Item::Compact { done: false, from: 0, to: None, idle: true, summary: None, leaving: None });
        diff_sessions(&h, &mut seen);
        h.sessions[0].t.items.retain(|it| !matches!(it, Item::Compact { .. }));
        let evs = diff_sessions(&h, &mut seen);
        assert!(evs.contains(&moe_proto::Event::TranscriptReset { session_id: "k0".into(), total: 2 }), "{evs:?}");
    }

    /// Card #630: a step over sessions that did not change builds no info and allocates nothing per session; the cost used to be quadratic
    /// (a scan of every session for each one seen), 2.3 s for 16000 sessions against 15 ms now.
    #[test]
    fn idle_sessions_cost_next_to_nothing_per_step() {
        let h = host_with(16_000);
        let mut seen = Seen::default();
        assert_eq!(diff_sessions(&h, &mut seen).len(), 16_000, "first sight: one SessionUpserted each");
        let t = std::time::Instant::now();
        for _ in 0..5 {
            let evs = diff_sessions(&h, &mut seen);
            assert!(evs.is_empty(), "{evs:?}");
        }
        let per_step = t.elapsed() / 5;
        assert!(per_step < std::time::Duration::from_millis(250), "an idle step over 16000 sessions took {per_step:?}");
    }
}
