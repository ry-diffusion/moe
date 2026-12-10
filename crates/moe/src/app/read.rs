//! The host half of the in-process client (ADR 0049, phase 1.3): the READ commands of the protocol,
//! answered from the same functions the sessions MCP uses (`list_sessions_data`, `session_data`,
//! `resolve_session`, `select_cards`), and the pump that moves commands and events between the
//! host and its [`crate::client`] clients.
//!
//! Nothing here runs per frame unless a view asked: `pump_in_process` returns at once when no
//! command or change is queued.

use std::path::Path;
use std::sync::Arc;

use moe_proto::{CardView, Command, ErrorCode, Lane, SessionStatus};
use serde_json::{Value, json};

use super::mcp::ListArgs;
use super::*;
use crate::client::{BoardMirror, Client, FIRST_PAGE, SeenSession, SessionMirror, Transport};
use crate::orchestra::{BoardQuery, Shown, select_cards, short};

/// The most transcript items one `GetTranscriptPage` returns.
const PAGE_MAX: usize = 200;
/// How much of a lean card's spec and note a snapshot keeps (the same cut `board_list` uses).
const LEAN_CUT: usize = 300;

/// The switch for the host path of the sessions (ADR 0049, phase 1.6): `MOE_HOST_SESSIONS=1` or the setting
/// `host_sessions` = `1`. Off by default: the views read `Session::t` as before.
pub(crate) fn host_sessions_enabled() -> bool {
    std::env::var_os("MOE_HOST_SESSIONS").is_some_and(|v| v == "1") || crate::store::setting("host_sessions").as_deref() == Some("1")
}

/// A card as the protocol shows it. `shown` is the `board_list` rule: a stub keeps id, title and lane.
pub(crate) fn card_view_of(c: &moe_db::Card, shown: &Shown) -> CardView {
    let cut = |s: &str| if *shown == Shown::Full { s.to_string() } else { short(s, LEAN_CUT) };
    let stub = *shown == Shown::Stub;
    CardView {
        id: c.id,
        title: c.title.clone(),
        lane: Lane::from_code(&c.lane).unwrap_or(Lane::Inbox),
        urgent: c.urgent,
        spec: if stub { String::new() } else { cut(&c.spec) },
        note: if stub { String::new() } else { c.note.as_deref().map_or_default(cut) },
        worker: c.session_key.clone(),
        branch: c.branch.clone(),
        attempts: u32::try_from(c.attempts).unwrap_or(0),
        tokens: u64::try_from(c.spent_tokens).unwrap_or(0),
        depends_on: vec![],
        consequences: None,
        project: c.project.clone(),
        created_at: c.created_at,
        external_id: c.external_id.clone(),
    }
}

fn status_code(s: SessionStatus) -> Option<&'static str> {
    match s {
        SessionStatus::Running => Some("running"),
        SessionStatus::Idle => Some("idle"),
        SessionStatus::Connecting => Some("connecting"),
        SessionStatus::Closed => Some("closed"),
        SessionStatus::Unknown => None,
    }
}

type Failure = (ErrorCode, String);

fn not_found(e: String) -> Failure {
    (ErrorCode::NotFound, e)
}

impl Moe {
    /// Serves one read command. `caller` is the session on whose behalf it runs (`None` for the user's own UI).
    pub fn read_command(&self, cmd: &Command, caller: Option<u64>) -> Result<Value, Failure> {
        match cmd {
            Command::ListProjects => Ok(json!({"projects": self.host.projects})),
            Command::ListSessions { all, status, project, session_id } => {
                let status = match status {
                    Some(s) => Some(status_code(*s).ok_or((ErrorCode::BadRequest, "unknown status".to_string()))?),
                    None => None,
                };
                let a = ListArgs { all: *all, status, project: project.as_deref(), session_id: session_id.as_deref() };
                let (note, sessions) = self.list_sessions_data(caller, &a).map_err(not_found)?;
                Ok(json!({"note": note, "sessions": sessions}))
            }
            Command::GetSession { session_id, since_item } => {
                let id = self.resolve_session(session_id, caller).map_err(not_found)?;
                let session = self.session_data(id).map_err(not_found)?;
                // Items only when asked: a transcript can be huge.
                let items: Vec<Value> = match (since_item, self.host.sessions.iter().find(|s| s.id == id)) {
                    (Some(since), Some(s)) => s.t.items.iter().enumerate().skip(*since).map(|(index, item)| json!({"index": index, "item": item})).collect(),
                    _ => Vec::new(),
                };
                let loaded = self.host.sessions.iter().find(|s| s.id == id).is_none_or(|s| s.transcript_loaded);
                Ok(json!({"session": session, "items": items, "loaded": loaded}))
            }
            Command::GetTranscriptPage { session_id, before, limit } => {
                let id = self.resolve_session(session_id, caller).map_err(not_found)?;
                let s = self.host.sessions.iter().find(|s| s.id == id).ok_or_else(|| not_found("no such session".into()))?;
                let total = s.t.items.len();
                let end = before.unwrap_or(total).min(total);
                let start = end.saturating_sub((*limit).min(PAGE_MAX));
                let items: Vec<Value> = s.t.items[start..end].iter().enumerate().map(|(i, item)| json!({"index": start + i, "item": item})).collect();
                Ok(json!({"items": items, "total": total, "has_more": start > 0, "loaded": s.transcript_loaded}))
            }
            Command::BoardSnapshot { project, card, lanes, all } => {
                let q = BoardQuery { all: all.unwrap_or(false), card: *card, lanes: (!lanes.is_empty()).then(|| lanes.iter().map(|l| l.code().to_string()).collect()) };
                Ok(json!({"version": self.hub.board_version(), "cards": self.card_views(project.as_deref(), &q)}))
            }
            Command::GetCard { card, project } => {
                let q = BoardQuery { card: Some(*card), ..BoardQuery::default() };
                let mut v = self.card_views(project.as_deref(), &q);
                let mut found = v.pop().ok_or_else(|| not_found(format!("no card #{card}")))?;
                found.depends_on = crate::store::read("card deps", |db| db.card_deps(found.id)).unwrap_or_default();
                Ok(serde_json::to_value(found).unwrap_or(Value::Null))
            }
            other => Err((ErrorCode::UnknownCommand, format!("{} is not served in-process yet", other.kind()))),
        }
    }

    /// The cards `board_list` would pick (`select_cards`) in the cache, as protocol cards; `project` filters.
    fn card_views(&self, project: Option<&str>, q: &BoardQuery) -> Vec<CardView> {
        let cards: Vec<moe_db::Card> = match project {
            Some(p) => self.project_cards(Path::new(p)),
            None => self.host.cards_sorted.iter().cloned().collect(),
        };
        select_cards(&cards, q, moe_db::now()).into_iter().map(|(c, shown)| card_view_of(c, &shown)).collect()
    }

    /// The session a transcript read (`GetSession` with items, `GetTranscriptPage`) is for when its transcript is not
    /// in memory yet. `GetSession` without `since_item` carries no items, so it never waits.
    fn unloaded_target(&self, cmd: &Command) -> Option<u64> {
        let key = match cmd {
            Command::GetTranscriptPage { session_id, .. } => session_id,
            Command::GetSession { session_id, since_item: Some(_) } => session_id,
            _ => return None,
        };
        let id = self.resolve_session(key, None).ok()?;
        self.host.sessions.iter().find(|s| s.id == id && !s.transcript_loaded).map(|s| s.id)
    }

    /// Moves queued work between the host and its in-process clients: answers the commands, then
    /// delivers the recorded changes as one batch. Returns at once when there is none.
    pub fn pump_in_process(&mut self, cx: &mut Context<Self>) {
        if self.hub.idle() {
            return;
        }
        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let mut work = self.hub.take_deferred();
        work.extend(self.hub.take_commands().into_iter().map(|(cid, id, cmd)| (cid, id, cmd, 0)));
        for (cid, id, cmd, tries) in work {
            tracing::debug!(%id, kind = cmd.kind(), tries, "in-process command");
            // A read of a transcript that is not in memory (an archived session) starts its load and waits for it.
            if let Some(sid) = self.unloaded_target(&cmd) {
                let gone = tries > 0 && self.host.sessions.iter().any(|s| s.id == sid && !s.transcript_loading && !s.transcript_loaded);
                if gone {
                    self.hub.reply(cid, id, Err((ErrorCode::NotFound, "the stored transcript was not found".into())), ts);
                } else {
                    self.ensure_loaded(sid, cx);
                    self.hub.defer((cid, id, cmd, tries.saturating_add(1)));
                }
                continue;
            }
            let r = match cmd {
                Command::NewSession { .. } | Command::Send { .. } | Command::Steer { .. } | Command::Cancel { .. } | Command::Stop { .. } | Command::AnswerPermission { .. } | Command::Archive { .. } | Command::UploadBlob { .. } => self.write_command(&cmd, None, cx),
                Command::MoveCard { .. } | Command::DecideCard { .. } | Command::AcknowledgeConsequences { .. } => self.board_command(&cmd, None, None, cx),
                Command::SetAutopilot { .. } | Command::SetGate { .. } | Command::SetFsd { .. } | Command::SetCouncilPick { .. } => self.settings_command(&cmd, cx),
                // Answered by the awaited task, after the flip landed (see `council_overturn`).
                Command::CouncilOverturn { decision } => {
                    self.council_overturn(cid, id, decision, cx);
                    continue;
                }
                _ => self.read_command(&cmd, None),
            };
            self.hub.reply(cid, id, r, ts);
        }
        if self.hub.sessions_watched() {
            self.hub.diff_sessions(ts, |seen| self.diff_sessions(seen));
        }
        self.hub.flush(ts);
    }

    /// The events for what changed in the sessions since the followers were last told (see [`SeenSession`]):
    /// a new or changed session is `SessionUpserted`, a new status `StatusChanged`, each new transcript item
    /// `ItemAppended`, a changed last item `ItemUpdated`. A session seen for the first time gets only its
    /// `SessionUpserted`: the transcript comes by `GetSession`/`GetTranscriptPage`.
    fn diff_sessions(&self, seen: &mut std::collections::HashMap<String, SeenSession>) -> Vec<moe_proto::Event> {
        use moe_proto::Event;
        let mut out = Vec::new();
        for s in &self.host.sessions {
            let info = self.session_info(s, Some(mcp::LAST_MESSAGE_CUT));
            let (items, key) = (&s.t.items, info.session_id.clone());
            let Some(old) = seen.get_mut(&key) else {
                out.push(Event::SessionUpserted { session: info.clone() });
                seen.insert(key, SeenSession { info, loaded: s.transcript_loaded, items: items.len(), last_item: items.last().cloned(), open_permissions: Vec::new() });
                continue;
            };
            // A transcript that just came in from the store is not an append: followers read it by page.
            if s.transcript_loaded && !old.loaded {
                old.loaded = true;
                old.items = items.len();
                old.last_item = items.last().cloned();
                old.open_permissions.clear();
            }
            if old.info.status != info.status {
                out.push(Event::StatusChanged { session_id: key.clone(), status: info.status });
            }
            if old.info != info {
                out.push(Event::SessionUpserted { session: info.clone() });
            }
            if items.len() > old.items {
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
            } else if let (Some(last), true) = (items.last(), items.len() == old.items)
                && old.last_item.as_ref() != Some(last)
            {
                out.push(Event::ItemUpdated { session_id: key.clone(), index: items.len() - 1, item: last.clone() });
            }
            // An answered request that is no longer the last item still changed: say so once.
            let last = items.len().wrapping_sub(1);
            let answered: Vec<usize> = old.open_permissions.iter().copied().filter(|i| !matches!(items.get(*i), Some(moe_proto::Item::Permission(p)) if p.answer.is_none())).collect();
            for index in answered {
                old.open_permissions.retain(|i| *i != index);
                if index != last && let Some(item) = items.get(index) {
                    out.push(Event::ItemUpdated { session_id: key.clone(), index, item: item.clone() });
                }
            }
            if items.len() != old.items || old.last_item.as_ref() != items.last() {
                old.last_item = items.last().cloned();
            }
            old.items = items.len();
            old.info = info;
        }
        seen.retain(|k, _| self.host.sessions.iter().any(|s| &s.key == k));
        out
    }

    /// The board view's cards of `project`, read through the in-process client and kept current by
    /// its events (ADR 0049, phase 1.3). The mirror is built on first use.
    pub fn board_cards_via_client(&mut self, project: &Path, cx: &mut Context<Self>) -> Arc<Vec<CardView>> {
        let mut bc = self.board_client.take().unwrap_or_else(|| {
            let mut t = self.hub.connect();
            let Transport::InProcess(ip) = &mut t;
            ip.follow_board();
            (t, BoardMirror::default())
        });
        // The first pull (and a resync) fetches a snapshot; the rest is events. Two rounds at most.
        for _ in 0..2 {
            if bc.1.needs_fetch() {
                let id = bc.0.send(Command::BoardSnapshot { project: None, card: None, lanes: vec![], all: Some(true) });
                bc.1.fetch_sent(id);
            }
            self.pump_in_process(cx);
            for env in bc.0.poll() {
                bc.1.apply(env);
            }
            if bc.1.loaded() {
                break;
            }
        }
        let cards = bc.1.project(&crate::orchestra::project_key(project));
        self.board_client = Some(bc);
        cards
    }

    /// Runs the session mirror up to date: the host pumps, the follower's events and page answers fold in, and the
    /// pages the mirror still wants are asked for (a few rounds at most, so a quiet call costs a check).
    /// Only with [`host_sessions_enabled`]; the views keep reading `Session::t` until they move (#350).
    pub fn sync_session_mirror(&mut self, cx: &mut Context<Self>) {
        let mut sc = self.session_client.take().unwrap_or_else(|| {
            let mut t = self.hub.connect();
            let Transport::InProcess(ip) = &mut t;
            ip.follow_sessions();
            (t, SessionMirror::default())
        });
        for _ in 0..3 {
            for (key, cmd) in sc.1.wanted(FIRST_PAGE) {
                let id = sc.0.send(cmd);
                sc.1.sent(&key, id);
            }
            self.pump_in_process(cx);
            let got = sc.0.poll();
            if got.is_empty() {
                break;
            }
            for env in got {
                sc.1.apply(env);
            }
        }
        self.session_client = Some(sc);
    }

    #[allow(dead_code)] // the views read it when they move to the client (#350); the tests do now
    /// The mirror of the sessions, current as of now. `None` while the switch is off.
    pub fn session_mirror(&mut self, cx: &mut Context<Self>) -> Option<&SessionMirror> {
        if !host_sessions_enabled() {
            return None;
        }
        self.sync_session_mirror(cx);
        self.session_client.as_ref().map(|c| &c.1)
    }

    /// Records a card change for the clients following the board; free when none does.
    pub(crate) fn publish_card(&self, c: &moe_db::Card) {
        if self.hub.board_watched() {
            self.hub.card_changed(card_view_of(c, &Shown::Lean));
        }
    }
}

/// The in-process client and the sessions MCP answer from the same functions; these tests hold them to it
/// (card #345): same session, same data, whichever door it comes through.
#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use moe_proto::{Command, Lane};
    use serde_json::{Value, json};

    use super::*;
    use crate::app::characterization::{add_session, adopt_card, mcp_call, moe, new_card};

    fn ask(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, cmd: Command, caller: Option<u64>) -> Value {
        m.update(vcx, |m, _| m.read_command(&cmd, caller)).expect("read command")
    }

    fn give_history(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64, parent: u64) {
        m.update(vcx, |m, _| {
            let s = m.session_mut(id).unwrap();
            s.parent = Some(parent);
            s.title = "Kid".into();
            s.t.apply(&json!({"update": {"sessionUpdate": "plan", "entries": [{"content": "a", "status": "completed"}, {"content": "b", "status": "in_progress"}]}}));
            s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "z".repeat(450)}}}));
            s.t.end_turn(&json!({"stopReason": "end_turn", "usage": {"totalTokens": 7}}), 2);
        });
    }

    #[gpui::test]
    fn get_session_is_the_same_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let boss = add_session(&m, vcx, "par-boss", "coordinator", "/tmp/par");
        let kid = add_session(&m, vcx, "par-kid", "worker", "/tmp/par");
        give_history(&m, vcx, kid, boss);
        let mcp: Value = serde_json::from_str(&mcp_call(&m, vcx, "get_session", json!({"session_id": "par-kid"}), "par-boss").unwrap()).unwrap();
        let ours = ask(&m, vcx, Command::GetSession { session_id: "par-kid".into(), since_item: None }, Some(boss));
        assert_eq!(ours["session"], mcp);
        assert_eq!(mcp["last_message"].as_str().map(str::len), Some(450), "whole, never cut");
        // The item pages are the same transcript, newest page first.
        let page = ask(&m, vcx, Command::GetTranscriptPage { session_id: "par-kid".into(), before: None, limit: 1 }, Some(boss));
        let total = m.update(vcx, |m, _| m.host.sessions.iter().find(|s| s.id == kid).unwrap().t.items.len());
        assert_eq!(page["total"], total);
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["index"], total - 1);
        let since = ask(&m, vcx, Command::GetSession { session_id: "par-kid".into(), since_item: Some(0) }, Some(boss));
        assert_eq!(since["items"].as_array().unwrap().len(), total);
    }

    #[gpui::test]
    fn list_sessions_is_the_same_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let boss = add_session(&m, vcx, "pl-boss", "coordinator", "/tmp/pl");
        let kid = add_session(&m, vcx, "pl-kid", "worker", "/tmp/pl");
        let _stranger = add_session(&m, vcx, "pl-other", "chat", "/tmp/pl");
        give_history(&m, vcx, kid, boss);
        m.update(vcx, |m, _| m.session_mut(boss).unwrap().running = true);
        for (args, cmd) in [
            (json!({}), Command::ListSessions { all: None, status: None, project: None, session_id: None }),
            (json!({"all": true}), Command::ListSessions { all: Some(true), status: None, project: None, session_id: None }),
            (json!({"status": "closed", "project": "pl"}), Command::ListSessions { all: None, status: Some(moe_proto::SessionStatus::Closed), project: Some("pl".into()), session_id: None }),
            (json!({"session_id": "pl-kid"}), Command::ListSessions { all: None, status: None, project: None, session_id: Some("pl-kid".into()) }),
        ] {
            let out = mcp_call(&m, vcx, "list_sessions", args.clone(), "pl-boss").unwrap();
            let (note, body) = match out.split_once('\n') {
                Some((n, b)) if !n.starts_with('[') => (Some(n.to_string()), b),
                _ => (None, out.as_str()),
            };
            let mcp_list: Value = serde_json::from_str(body).unwrap();
            let ours = ask(&m, vcx, cmd, Some(boss));
            assert_eq!(ours["sessions"], mcp_list, "{args}");
            assert_eq!(ours["note"].as_str().map(str::to_string), note, "{args}");
        }
    }

    #[gpui::test]
    fn the_board_snapshot_matches_board_list(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let _boss = add_session(&m, vcx, "pb-boss", "coordinator", "/tmp/pb");
        let a = new_card("/tmp/pb", "First");
        let b = new_card("/tmp/pb", "Second");
        let other = new_card("/tmp/pb-elsewhere", "Not here");
        for id in [a, b, other] {
            adopt_card(&m, vcx, id);
        }
        let mcp: Value = serde_json::from_str(&mcp_call(&m, vcx, "board_list", json!({"project": "/tmp/pb", "all": true}), "pb-boss").unwrap()).unwrap();
        let ours = ask(&m, vcx, Command::BoardSnapshot { project: Some("/tmp/pb".into()), card: None, lanes: vec![], all: Some(true) }, None);
        let ours: Vec<CardView> = serde_json::from_value(ours["cards"].clone()).unwrap();
        let theirs = mcp["cards"].as_array().unwrap();
        assert_eq!(ours.len(), theirs.len());
        assert!(ours.len() >= 2 && ours.iter().all(|c| c.project == "/tmp/pb"));
        for (o, t) in ours.iter().zip(theirs) {
            assert_eq!(Some(o.id), t["card"].as_i64());
            assert_eq!(o.title, t["title"].as_str().unwrap());
            assert_eq!(o.lane.code(), t["lane"].as_str().unwrap());
            assert_eq!(o.urgent, t["urgent"].as_bool().unwrap());
            assert_eq!(o.spec, t["spec"].as_str().unwrap());
            assert_eq!(o.branch.as_deref(), t["branch"].as_str());
            assert_eq!(o.note, t["note"].as_str().unwrap_or_default());
            assert_eq!(o.worker.as_deref(), t["worker"]["session_id"].as_str());
        }
        let one = ask(&m, vcx, Command::GetCard { card: a, project: None }, None);
        assert_eq!(one["id"], a);
        assert_eq!(one["lane"], "inbox");
    }

    /// The migrated board view: it reads the mirror, which events keep current, and records nothing
    /// until something reads it.
    #[gpui::test]
    fn the_board_mirror_follows_card_changes(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = new_card("/tmp/pm", "Mirror me");
        let card = adopt_card(&m, vcx, id);
        // Nobody follows the board yet: an edit records nothing.
        m.update(vcx, |m, _| {
            m.put_card_in_cache(&card);
            assert!(m.hub.idle(), "no subscriber, no change record");
        });
        let first = m.update(vcx, |m, cx| m.board_cards_via_client(Path::new("/tmp/pm"), cx));
        assert!(first.iter().any(|c| c.id == id && c.lane == Lane::Inbox));
        // A move in the cache reaches the next read as an event, not as a refetch.
        let moved = card.moved("building", Some("go"), moe_db::now()).unwrap();
        let (cards, queued) = m.update(vcx, |m, cx| {
            m.put_card_in_cache(&moved);
            let queued = !m.hub.idle();
            (m.board_cards_via_client(Path::new("/tmp/pm"), cx), queued)
        });
        assert!(queued, "the change was recorded for the follower");
        let c = cards.iter().find(|c| c.id == id).unwrap();
        assert_eq!((c.lane, c.note.as_str()), (Lane::Building, "go"));
        // Quiet frames cost a check: nothing queued, the same Arc comes back.
        let again = m.update(vcx, |m, cx| {
            assert!(m.hub.idle());
            m.board_cards_via_client(Path::new("/tmp/pm"), cx)
        });
        assert!(Arc::ptr_eq(&cards, &again));
    }

    /// Session followers get one batch per pull: a new session, then its status, items and last-item edits.
    #[gpui::test]
    fn session_followers_get_the_changes_as_events(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "ev-s", "chat", "/tmp/ev");
        let mut client = m.update(vcx, |m, _| {
            let mut t = m.hub.connect();
            let crate::client::Transport::InProcess(ip) = &mut t;
            ip.follow_sessions();
            t
        });
        let mut pull = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| {
            m.update(vcx, Moe::pump_in_process);
            client.poll().into_iter().map(|e| e.event).collect::<Vec<_>>()
        };
        let first = pull(&m, vcx);
        assert!(first.iter().any(|e| matches!(e, moe_proto::Event::SessionUpserted { session } if session.session_id == "ev-s")));
        assert!(pull(&m, vcx).is_empty(), "nothing changed, nothing sent");
        m.update(vcx, |m, _| {
            let s = m.session_mut(id).unwrap();
            s.running = true;
            s.t.items.push(moe_core::Item::Chapter { title: "one".into() });
            s.t.items.push(moe_core::Item::Chapter { title: "two".into() });
        });
        let kinds: Vec<_> = pull(&m, vcx).iter().map(moe_proto::Event::kind).collect();
        assert_eq!(kinds, ["status_changed", "session_upserted", "item_appended", "item_appended"]);
        m.update(vcx, |m, _| {
            if let Some(moe_core::Item::Chapter { title }) = m.session_mut(id).unwrap().t.items.last_mut() {
                title.push('!');
            }
        });
        let got = pull(&m, vcx);
        assert!(matches!(got.as_slice(), [moe_proto::Event::ItemUpdated { index: 1, .. }]), "{got:?}");
    }
}
