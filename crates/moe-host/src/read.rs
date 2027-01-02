//! The READ commands of the protocol, answered from the host's own state (ADR 0049, phase 1.3): the same functions the
//! sessions MCP uses. Moved from the shell's `app/read.rs` (card #453, ADR 0053); the pump that moves commands and
//! events between the host and its in-process clients stays in the shell.

use std::path::Path;

use moe_proto::{BoardSnapshotReply, CardView, Command, ErrorCode, IndexedItem, Lane, Markdown, NoticesReply, ProjectsReply, ProtoError, Reason, Reply, SessionReply, SessionStatus, SessionsReply, TranscriptPage};

use crate::host::Host;
use crate::mcp_rules::ListArgs;
use crate::orchestra::{BoardQuery, Shown, select_cards, short};

/// The most transcript items one `GetTranscriptPage` returns.
const PAGE_MAX: usize = 200;
/// How much of a lean card's spec and note a snapshot keeps (the same cut `board_list` uses).
const LEAN_CUT: usize = 300;

/// A card as the protocol shows it. `shown` is the `board_list` rule: a stub keeps id, title and lane.
pub fn card_view_of(c: &moe_db::Card, shown: &Shown) -> CardView {
    let cut = |s: &str| if *shown == Shown::Full { s.to_string() } else { short(s, LEAN_CUT) };
    let stub = *shown == Shown::Stub;
    CardView {
        id: c.id,
        code: c.code(),
        title: c.title.clone(),
        lane: Lane::from_code(&c.lane).unwrap_or(Lane::Inbox),
        urgent: c.urgent,
        spec: if stub { String::new() } else { cut(&c.spec) },
        note: if stub { String::new() } else { c.note.as_deref().map_or_default(cut) },
        worker: c.session_key.clone(),
        orchestrator: c.orchestrator_holds(),
        branch: c.branch.clone(),
        attempts: u32::try_from(c.attempts).unwrap_or(0),
        tokens: u64::try_from(c.spent_tokens).unwrap_or(0),
        depends_on: vec![],
        consequences: None,
        accepted: false,
        draft: c.draft,
        answer: c.answer.as_deref().and_then(|a| serde_json::from_str(a).ok()),
        part_of: c.part_of,
        part_pos: c.part_pos,
        project: c.project.clone(),
        created_at: c.created_at,
        external_id: c.external_id.clone(),
        blockers: vec![],
        frames: vec![],
        design_checked: false,
        sent_back: false,
        persona: None,
        pack_id: c.pack_id,
        bundle: c.bundle,
        model: c.model.clone(),
        agent: c.agent.clone(),
        queue_place: None,
        issue: c.issue,
        person: c.person.clone(),
        public_spec: c.public_spec,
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
        // Only where the yes is asked for: of the others nobody needs to know, and it is a read.
        v.accepted = matches!(c.lane.as_str(), "inbox" | "needs_you") && crate::orchestra::is_accepted(c);
        if c.lane == "inbox" && crate::orchestra::queue::queue_enabled(std::path::Path::new(&c.project)) {
            v.queue_place = self.queue_place_of(std::path::Path::new(&c.project), c.id).and_then(|n| u32::try_from(n).ok());
        }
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
            Command::ListProjects => Ok(ProjectsReply { projects: self.projects.iter().map(|p| p.display().to_string()).collect(), layout: (!self.sidebar_layout.is_default()).then(|| self.sidebar_layout.clone()), names: self.project_names.clone(), codes: self.project_codes(), person: person(), icons: self.project_logos(), account: account(), repositories: self.repositories(), chosen: self.chosen() }.into()),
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
                let extras = page_extras(s, &items);
                Ok(TranscriptPage { items, total, has_more: start > 0, loaded: s.transcript_loaded, ..extras }.into())
            }
            Command::GetSessionDigest { session_id } => {
                let id = self.resolve_session(session_id, caller).map_err(not_found)?;
                let s = self.sessions.iter().find(|s| s.id == id).ok_or_else(|| not_found("no such session".into()))?;
                Ok(crate::search::digest_of(s).into())
            }
            Command::ExportSession { session_id } => {
                let id = self.resolve_session(session_id, caller).map_err(|e| ProtoError::because(ErrorCode::NotFound, Reason::SessionNotFound, e))?;
                let s = self.session(id).ok_or_else(|| not_found("no such session".into()))?;
                Ok(Markdown { markdown: crate::sessions::transcript_markdown(s) }.into())
            }
            Command::ListNotices => Ok(NoticesReply { notices: self.notices.clone() }.into()),
            Command::SearchSessions { query, archived_only, limit } => Ok(crate::search::search_sessions(&self.sessions, query, *limit, *archived_only).into()),
            Command::BoardSnapshot { project, card, lanes, all } => {
                let q = BoardQuery { all: all.unwrap_or(false), card: *card, lanes: (!lanes.is_empty()).then(|| lanes.iter().map(|l| l.code().to_string()).collect()) };
                Ok(BoardSnapshotReply { version: board_version, cards: self.card_views(project.as_deref(), &q) }.into())
            }
            Command::GetCard { card, project } => {
                let q = BoardQuery { card: Some(*card), ..BoardQuery::default() };
                let mut v = self.card_views(project.as_deref(), &q);
                let mut found = v.pop().ok_or_else(|| not_found(format!("no card {card_code}", card_code = crate::store::code_of(card))))?;
                found.depends_on = crate::store::read("card deps", |db| db.card_deps(found.id)).unwrap_or_default();
                Ok(found.into())
            }
            Command::GetBlob { sha256, session_id: None, path: None } => self.get_blob(sha256).map(Into::into),
            Command::GetBlob { sha256, session_id: Some(session_id), path: Some(path) } if sha256.is_empty() => self.get_file_blob(session_id, path, caller).map(Into::into),
            Command::GetBlob { .. } => Err(ProtoError::new(ErrorCode::BadRequest, "GetBlob takes a sha256, or a session_id and a path with no sha256")),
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
            Command::GetSessionDigest { session_id } | Command::ExportSession { session_id } | Command::ForkSession { session_id } => session_id,
            // Card #1150: what names an item, or reads or replaces the whole conversation.
            Command::GetComposer { session_id }
            | Command::SendSideChat { session_id, .. }
            | Command::FindInSession { session_id, .. }
            | Command::ForkSessionAt { session_id, .. }
            | Command::RewindSession { session_id, .. }
            | Command::RetryMessage { session_id, .. }
            | Command::EditMessage { session_id, .. }
            | Command::OpenArtifact { session_id, .. }
            | Command::SendSuggestion { session_id, .. }
            | Command::AnswerPlan { session_id, .. }
            | Command::ClearSession { session_id }
            // Whether the agent ran already is in the conversation.
            | Command::SetSessionModel { session_id, .. }
            | Command::MigrateSession { session_id, .. }
            // Card MOE-1610.
            | Command::AskMove { session_id }
            | Command::LeaveMove { session_id, .. } => session_id,
            _ => return None,
        };
        let id = self.resolve_session(key, None).ok()?;
        self.sessions.iter().find(|s| s.id == id && !s.transcript_loaded).map(|s| s.id)
    }
}

/// Whose account this computer is in, and the name of the photo that `GetBlob` answers for.
fn account() -> Option<moe_proto::AccountOf> {
    let whose = crate::central::Whose::now()?;
    let photo = whose.picture().map(|(sha, _)| sha);
    Some(moe_proto::AccountOf { name: whose.name, at: whose.at, photo })
}

/// The tests never ask the system who runs them.
fn person() -> Option<String> {
    (!cfg!(any(test, feature = "test-support"))).then(moe_core::person::of_this_computer).flatten()
}

/// What a page says of its items besides the items themselves (card MOE-1179).
fn page_extras(s: &crate::session::Session, items: &[IndexedItem]) -> TranscriptPage {
    let mut out = TranscriptPage::default();
    let mut mine = Vec::new();
    for IndexedItem { index, item } in items {
        match item {
            moe_core::Item::User { system: None, .. } => mine.push(*index),
            moe_core::Item::Artifact { id, version, .. } => {
                out.artifacts.extend(s.t.artifacts.iter().find(|a| a.id == *id && a.version == *version).cloned());
            }
            _ => {}
        }
        for img in item.pictures() {
            if let Some(size) = crate::store::picture_size(img) {
                out.image_sizes.insert(img.sha256().to_string(), size);
            }
        }
    }
    if !mine.is_empty() {
        let kept = crate::checkpoint::indexes(&s.cwd, &s.key);
        out.checkpoints = mine.into_iter().filter(|i| kept.contains(i)).collect();
    }
    out
}

#[cfg(test)]
mod bundle_rule_tests {
    use super::*;
    use moe_core::bundle::{Packed, join_refusal, members_of};

    /// Card #697: the board reads the membership through `CardView`, the database and the MCP through `moe_db::Card`; both answer the one
    /// rule of `moe_core::bundle`, state by state, with the same words.
    #[test]
    fn the_board_and_the_database_apply_the_same_join_rule() {
        let mut checked = 0;
        for lane in ["inbox", "building", "done"] {
            for held in [false, true] {
                for bundle in [false, true] {
                    for pack_id in [None, Some(5), Some(9)] {
                        for project in ["p", "q"] {
                            let c = moe_db::Card { id: 3, project: project.into(), lane: lane.into(), session_key: held.then(|| "k".to_string()), bundle, pack_id, ..Default::default() };
                            let v = card_view_of(&c, &Shown::Full);
                            assert_eq!((v.id(), v.lane(), v.held(), v.is_bundle(), v.pack_id(), v.project()), (c.id(), c.lane(), c.held(), c.is_bundle(), c.pack_id(), c.project()), "{c:?}");
                            assert_eq!(join_refusal(&v, "p", 9), join_refusal(&c, "p", 9), "{c:?}");
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(checked, 72);
    }

    #[test]
    fn the_members_of_a_bundle_are_the_same_cards_in_the_view_and_in_the_database_rows() {
        let rows: Vec<moe_db::Card> = [(1, true, None), (2, false, Some(1)), (3, false, Some(1)), (4, false, None), (5, false, Some(8))]
            .into_iter()
            .map(|(id, bundle, pack_id)| moe_db::Card { id, bundle, pack_id, ..Default::default() })
            .collect();
        let views: Vec<CardView> = rows.iter().map(|c| card_view_of(c, &Shown::Stub)).collect();
        let ids = |v: Vec<&dyn Packed>| v.into_iter().map(Packed::id).collect::<Vec<_>>();
        assert_eq!(ids(members_of(&views, 1).into_iter().map(|m| m as &dyn Packed).collect()), ids(members_of(&rows, 1).into_iter().map(|m| m as &dyn Packed).collect()));
        assert_eq!(members_of(&views, 1).len(), 2, "a stub keeps the membership too");
    }
}
