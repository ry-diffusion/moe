//! The sessions the screens read, built from the protocol's [`SessionMirror`] (ADR 0099). The mirror knows keys and
//! [`SessionInfo`]; the screens want [`SessionRead`] with a numeric id, so each session gets one here, stable for the page's life.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use moe_core::Transcript;
use moe_proto::client::SessionMirror;
use moe_proto::{IdleCompactState, ModelOpt, QueuedRead, SessionInfo, SessionRead, SessionStatus, SessionsRead};

/// One session as the screens read it. The transcript lives in the mirror's window (`ShellReads::items_of`), so `transcript()` is empty.
pub struct Mirrored {
    id: u64,
    info: SessionInfo,
    cwd: PathBuf,
    parent: Option<u64>,
    fetched: bool,
    empty: Transcript,
}

impl Mirrored {
    fn agent(&self) -> (&'static str, &'static str) {
        match self.info.agent.as_str() {
            "codex" => ("codex", "Codex"),
            "agy" => ("agy", "Antigravity"),
            _ => ("claude", "Claude"),
        }
    }
}

impl SessionRead for Mirrored {
    fn id(&self) -> u64 { self.id }
    fn key(&self) -> &str { &self.info.session_id }
    fn cwd(&self) -> &Path { &self.cwd }
    fn folder(&self) -> String { self.cwd.file_name().map_or_default(|n| n.to_string_lossy().into_owned()) }
    fn role(&self) -> &str { if self.parent.is_some() { "worker" } else { "chat" } }
    fn archived(&self) -> bool { false }
    fn card_id(&self) -> Option<i64> { None }
    fn parent(&self) -> Option<u64> { self.parent }
    fn display_title(&self) -> &str { &self.info.title }
    fn title(&self) -> &str { &self.info.title }
    fn running(&self) -> bool { self.info.status == SessionStatus::Running }
    fn connecting(&self) -> bool { self.info.status == SessionStatus::Connecting }
    fn turn_active(&self) -> bool { self.running() || self.connecting() }
    fn working(&self) -> bool { self.running() }
    fn handling_chats(&self) -> &[u64] { &[] }
    fn has_activity(&self) -> bool { self.info.turns > 0 || self.info.last_message.is_some() }
    fn failed(&self) -> bool { false }
    fn sleep_cut(&self) -> bool { false }
    fn transcript_loaded(&self) -> bool { self.fetched }
    fn transcript_loading(&self) -> bool { !self.fetched }
    fn can_send(&self) -> bool { false }
    fn transcript(&self) -> &Transcript { &self.empty }
    fn agent_code(&self) -> &'static str { self.agent().0 }
    fn agent_name(&self) -> &'static str { self.agent().1 }
    fn last_activity(&self) -> SystemTime { SystemTime::UNIX_EPOCH }
    fn turn_started(&self) -> Option<Instant> { None }
    fn queue_collapsed(&self) -> bool { false }
    fn branch_name(&self) -> Option<&str> { None }
    fn worktree(&self) -> Option<&Path> { None }
    fn profile_id(&self) -> Option<&str> { None }
    fn model(&self) -> Option<&str> { None }
    fn effort(&self) -> Option<&str> { None }
    fn perm_mode(&self) -> &'static str { "default" }
    fn models(&self) -> &[ModelOpt] { &[] }
    fn engine_locked(&self) -> bool { true }
    fn idle_compact_state(&self, _enabled: bool, _near_limit: bool, _now: SystemTime) -> IdleCompactState { IdleCompactState::Inactive }
    fn queued(&self) -> Box<dyn Iterator<Item = QueuedRead<'_>> + '_> { Box::new(std::iter::empty()) }
    fn has_unsent(&self) -> bool { false }
}

/// Every session the daemon told this client about, newest listing first as the mirror keeps them (sorted by key so the list does not jump).
#[derive(Default)]
pub struct Roster {
    ids: HashMap<String, u64>,
    next: u64,
    list: Vec<Mirrored>,
}

impl Roster {
    /// Rebuilds the list from the mirror. Numeric ids are handed out once per key.
    pub fn sync(&mut self, mirror: &SessionMirror) {
        let mut keys: Vec<&str> = mirror.keys().collect();
        keys.sort_unstable();
        let mut list = Vec::with_capacity(keys.len());
        for key in keys {
            let Some(m) = mirror.session(key) else { continue };
            let id = self.id_of(key);
            let parent = m.info.parent.as_deref().map(|p| self.id_of(p));
            list.push(Mirrored { id, cwd: PathBuf::from(&m.info.cwd), info: m.info.clone(), parent, fetched: m.is_fetched(), empty: Transcript::default() });
        }
        self.list = list;
    }

    fn id_of(&mut self, key: &str) -> u64 {
        if let Some(id) = self.ids.get(key) {
            return *id;
        }
        self.next += 1;
        self.ids.insert(key.to_string(), self.next);
        self.next
    }

    /// The working folders of the sessions, once each, in the order of the first one that has it (what the Code tab lists).
    pub fn projects(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for s in &self.list {
            if !s.cwd.as_os_str().is_empty() && !out.contains(&s.cwd) {
                out.push(s.cwd.clone());
            }
        }
        out
    }
}

impl SessionsRead for Roster {
    fn get(&self, id: u64) -> Option<&dyn SessionRead> { self.list.iter().find(|s| s.id == id).map(|s| s as &dyn SessionRead) }
    fn by_key(&self, key: &str) -> Option<&dyn SessionRead> { self.list.iter().find(|s| s.info.session_id == key).map(|s| s as &dyn SessionRead) }
    fn all(&self) -> Box<dyn Iterator<Item = &dyn SessionRead> + '_> { Box::new(self.list.iter().map(|s| s as &dyn SessionRead)) }
}
