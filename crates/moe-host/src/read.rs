//! The READ commands of the protocol, answered from the host's own state (ADR 0049, phase 1.3): the same functions the
//! sessions MCP uses. Moved from the shell's `app/read.rs` (card #453, ADR 0053); the pump that moves commands and
//! events between the host and its in-process clients stays in the shell.

use std::path::Path;

use moe_proto::{BoardSnapshotReply, CardView, Command, ErrorCode, IndexedItem, Lane, ProjectsReply, ProtoError, Reply, SessionReply, SessionStatus, SessionsReply, TranscriptPage};

use crate::host::Host;
use crate::mcp_rules::ListArgs;
use crate::orchestra::{BoardQuery, Shown, select_cards, short};

/// The most transcript items one `GetTranscriptPage` returns.
const PAGE_MAX: usize = 200;
/// How much of a lean card's spec and note a snapshot keeps (the same cut `board_list` uses).
const LEAN_CUT: usize = 300;

/// The switch for the host path of the sessions (ADR 0049, phase 1.6): on by default since card #612 (the parity tests pass); `MOE_HOST_SESSIONS=0`
/// or the setting `host_sessions` = `0` turns it off, and the views read `Session::t` as before. The old path leaves with #614.
///
/// The shell's own tests (feature `test-support`) default to off: a follower makes the Host diff every session after every message, and the
/// 370 headless tests share one process and one database, so running them all with a follower is quadratic. The tests that exercise the host
/// path build the follower themselves (`sync_mirror`) or set `MOE_HOST_SESSIONS=1`.
pub fn host_sessions_enabled() -> bool {
    host_sessions_from(std::env::var_os("MOE_HOST_SESSIONS").as_deref(), || crate::store::setting("host_sessions"), !cfg!(feature = "test-support"))
}

/// The rule of [`host_sessions_enabled`]: the environment wins, then the setting, then `default`.
fn host_sessions_from(env: Option<&std::ffi::OsStr>, setting: impl FnOnce() -> Option<String>, default: bool) -> bool {
    match env {
        Some(v) => v != "0",
        None => match setting().as_deref() {
            Some("0") => false,
            Some("1") => true,
            _ => default,
        },
    }
}

/// A card as the protocol shows it. `shown` is the `board_list` rule: a stub keeps id, title and lane.
pub fn card_view_of(c: &moe_db::Card, shown: &Shown) -> CardView {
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
        blockers: vec![],
        frames: vec![],
        design_checked: false,
        sent_back: false,
        persona: None,
    }
}

/// What a command the Host knows but nobody serves yet answers (the dispatch is still in the desktop shell, cards #540/#541).
pub const NOT_AVAILABLE: &str = "not available in the daemon yet";

impl Host {
    /// A card as the board mirror shows it: the `card_view_of` fields plus what the host keeps beside the card (open
    /// blockers, linked frames, the design check, the sent-back flag, the persona) and the consequences report the
    /// board badge reads (card #478). Built when a card changes, never per frame.
    pub fn card_view(&self, c: &moe_db::Card, shown: &Shown) -> CardView {
        let mut v = card_view_of(c, shown);
        if *shown == Shown::Stub {
            return v;
        }
        if let Some(m) = self.card_meta.get(&c.id) {
            v.blockers = m.blockers.iter().map(|(id, title)| moe_proto::Blocker { id: *id, title: title.clone() }).collect();
            v.frames = m.frames.iter().map(|f| moe_proto::FrameRef { doc: f.doc.clone(), frame: f.frame, name: f.name.clone(), page: f.page.clone(), revision: f.revision }).collect();
            v.design_checked = m.design_checked;
            v.sent_back = m.sent_back;
        }
        v.persona = self.personas_by_card.get(&c.id).map(|p| moe_proto::PersonaRef { name: p.name.clone(), character: p.character.clone(), lessons: u32::try_from(p.lessons).unwrap_or(u32::MAX) });
        v.consequences = crate::orchestra::shown_report(c).map(|(_, r)| r);
        v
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

type Failure = ProtoError;

fn not_found(e: String) -> Failure {
    ProtoError::new(ErrorCode::NotFound, e)
}

impl Host {
    /// Serves one read command. `caller` is the session on whose behalf it runs (`None` for the user's own UI).
    pub fn read_command(&self, cmd: &Command, caller: Option<u64>, board_version: u64) -> Result<Reply, Failure> {
        match cmd {
            Command::Ping => Ok(Reply::Pong),
            Command::ListProjects => Ok(ProjectsReply { projects: self.projects.iter().map(|p| p.display().to_string()).collect() }.into()),
            Command::ListSessions { all, status, project, session_id } => {
                let status = match status {
                    Some(s) => Some(status_code(*s).ok_or_else(|| ProtoError::new(ErrorCode::BadRequest, "unknown status"))?),
                    None => None,
                };
                let a = ListArgs { all: *all, status, project: project.as_deref(), session_id: session_id.as_deref() };
                let (note, sessions) = self.list_sessions_data(caller, &a).map_err(not_found)?;
                Ok(SessionsReply { note, sessions }.into())
            }
            Command::GetSession { session_id, since_item } => {
                let id = self.resolve_session(session_id, caller).map_err(not_found)?;
                let session = self.session_data(id).map_err(not_found)?;
                // Items only when asked: a transcript can be huge.
                let items: Vec<IndexedItem> = match (since_item, self.sessions.iter().find(|s| s.id == id)) {
                    (Some(since), Some(s)) => s.t.items.iter().enumerate().skip(*since).map(|(index, item)| IndexedItem { index, item: item.clone() }).collect(),
                    _ => Vec::new(),
                };
                let loaded = self.sessions.iter().find(|s| s.id == id).is_none_or(|s| s.transcript_loaded);
                Ok(SessionReply { session, items, loaded }.into())
            }
            Command::GetTranscriptPage { session_id, before, limit } => {
                let id = self.resolve_session(session_id, caller).map_err(not_found)?;
                let s = self.sessions.iter().find(|s| s.id == id).ok_or_else(|| not_found("no such session".into()))?;
                let total = s.t.items.len();
                let end = before.unwrap_or(total).min(total);
                let start = end.saturating_sub((*limit).min(PAGE_MAX));
                let items: Vec<IndexedItem> = s.t.items.range(start..end).enumerate().map(|(i, item)| IndexedItem { index: start + i, item: item.clone() }).collect();
                Ok(TranscriptPage { items, total, has_more: start > 0, loaded: s.transcript_loaded }.into())
            }
            Command::GetSessionDigest { session_id } => {
                let id = self.resolve_session(session_id, caller).map_err(not_found)?;
                let s = self.sessions.iter().find(|s| s.id == id).ok_or_else(|| not_found("no such session".into()))?;
                Ok(crate::search::digest_of(s).into())
            }
            Command::SearchSessions { query, archived_only, limit } => Ok(crate::search::search_sessions(&self.sessions, query, *limit, *archived_only).into()),
            Command::BoardSnapshot { project, card, lanes, all } => {
                let q = BoardQuery { all: all.unwrap_or(false), card: *card, lanes: (!lanes.is_empty()).then(|| lanes.iter().map(|l| l.code().to_string()).collect()) };
                Ok(BoardSnapshotReply { version: board_version, cards: self.card_views(project.as_deref(), &q) }.into())
            }
            Command::GetCard { card, project } => {
                let q = BoardQuery { card: Some(*card), ..BoardQuery::default() };
                let mut v = self.card_views(project.as_deref(), &q);
                let mut found = v.pop().ok_or_else(|| not_found(format!("no card #{card}")))?;
                found.depends_on = crate::store::read("card deps", |db| db.card_deps(found.id)).unwrap_or_default();
                Ok(found.into())
            }
            other => Err(ProtoError::new(ErrorCode::NotAvailable, format!("{}: {NOT_AVAILABLE}", other.kind()))),
        }
    }

    /// The cards `board_list` would pick (`select_cards`) in the cache, as protocol cards; `project` filters.
    fn card_views(&self, project: Option<&str>, q: &BoardQuery) -> Vec<CardView> {
        let cards: Vec<moe_db::Card> = match project {
            Some(p) => self.project_cards(Path::new(p)),
            None => self.cards_sorted.iter().cloned().collect(),
        };
        select_cards(&cards, q, moe_db::now()).into_iter().map(|(c, shown)| self.card_view(c, &shown)).collect()
    }

    /// The session a transcript read (`GetSession` with items, `GetTranscriptPage`) is for when its transcript is not
    /// in memory yet. `GetSession` without `since_item` carries no items, so it never waits.
    pub fn unloaded_target(&self, cmd: &Command) -> Option<u64> {
        let key = match cmd {
            Command::GetTranscriptPage { session_id, .. } => session_id,
            Command::GetSession { session_id, since_item: Some(_) } => session_id,
            Command::GetSessionDigest { session_id } => session_id,
            _ => return None,
        };
        let id = self.resolve_session(key, None).ok()?;
        self.sessions.iter().find(|s| s.id == id && !s.transcript_loaded).map(|s| s.id)
    }
}

#[cfg(test)]
mod switch_tests {
    use std::ffi::OsStr;

    use super::host_sessions_from;

    #[test]
    fn the_host_path_is_on_unless_turned_off() {
        let none = || None;
        assert!(host_sessions_from(None, none, true), "on by default");
        assert!(!host_sessions_from(Some(OsStr::new("0")), none, true), "the environment turns it off");
        assert!(host_sessions_from(Some(OsStr::new("1")), none, false), "and on");
        assert!(!host_sessions_from(None, || Some("0".into()), true), "so does the setting");
        assert!(host_sessions_from(None, || Some("1".into()), false));
        assert!(host_sessions_from(Some(OsStr::new("1")), || Some("0".into()), true), "the environment wins over the setting");
    }
}
