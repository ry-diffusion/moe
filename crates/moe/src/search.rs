//! Conversation search helpers (card #68):
//! - Sidebar filter by title, branch, and transcript content
//! - In-chat `⌘F` match indexing across virtualized `transcript_rows`
//! - Global search across all loaded/archived sessions with context snippets

use std::sync::Arc;

#[cfg(test)]
use moe_core::Item;

use moe_host::session::Session;

/// One matching session returned by global/sidebar search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionHit {
    pub sid: u64,
    pub title: String,
    pub snippet: Option<String>,
    pub archived: bool,
    pub match_count: usize,
}

pub use moe_host::search::{contains_ci, item_matches, item_text, snippet};

/// Returns the indices into `rows` (from `transcript_rows`) that contain `query` (case-insensitive).
pub fn matching_rows(items: moe_proto::client::ItemWindow<'_>, rows: &[(usize, usize)], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    rows.iter()
        .enumerate()
        .filter_map(|(row_idx, &(start, end))| {
            let hit = items.range(start..end).any(|it| item_matches(it, &q));
            hit.then_some(row_idx)
        })
        .collect()
}

/// Searches all sessions (active + archived) by title, branch, folder, and message content.
/// Reference implementation straight over `Session`s; the app searches `SnapSession`s instead.
#[cfg(test)]
pub fn search_sessions(sessions: &[Session], query: &str, limit: usize) -> Vec<SessionHit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let mut hits = vec![];
    for s in sessions {
        if moe_core::is_side(&s.role) {
            continue;
        }
        let title = s.display_title().to_string();
        let title_hit = contains_ci(&title, &q) || s.branch_name.as_deref().is_some_and(|b| contains_ci(b, &q)) || contains_ci(&s.folder(), &q);
        let mut match_count = 0usize;
        let mut first_snip: Option<String> = None;
        for it in &s.t.items {
            if item_matches(it, &q) {
                match_count += 1;
                if first_snip.is_none()
                    && let Some(txt) = item_text(it)
                {
                    first_snip = snippet(&txt, &q, 32);
                }
            }
        }
        if title_hit || match_count > 0 {
            hits.push(SessionHit {
                sid: s.id,
                title,
                snippet: first_snip,
                archived: s.archived,
                match_count,
            });
            if hits.len() >= limit {
                break;
            }
        }
    }
    hits
}

/// Owned, thread-safe copy of what search needs from one session (#284). The item texts sit behind an
/// `Arc`, so reusing a snapshot is free and a background search never touches `Session`.
#[derive(Clone, Debug)]
pub struct SnapSession {
    pub sid: u64,
    pub title: String,
    pub branch: Option<String>,
    pub folder: String,
    pub archived: bool,
    pub side: bool,
    pub texts: Arc<Vec<String>>,
    /// Cheap change detector: (item count, text length of the last item).
    fp: (usize, usize),
}

fn fingerprint(s: &Session) -> (usize, usize) {
    (s.t.items.len(), s.t.items.last().and_then(item_text).map_or(0, |t| t.len()))
}

/// Brings `snaps` up to date with `sessions`. Only sessions whose fingerprint changed re-copy their
/// item texts, so repeated searches while typing are cheap on the UI thread. Pass an empty vec to
/// start from scratch; drop the vec when the search closes to release the memory.
pub fn refresh_snapshots<'a>(snaps: &mut Vec<SnapSession>, sessions: impl IntoIterator<Item = &'a Session>) {
    let old: std::collections::HashMap<u64, SnapSession> = snaps.drain(..).map(|x| (x.sid, x)).collect();
    let mut old = old;
    for s in sessions {
        let fp = fingerprint(s);
        let texts = match old.remove(&s.id) {
            Some(prev) if prev.fp == fp => prev.texts,
            _ => Arc::new(s.t.items.iter().filter_map(item_text).collect()),
        };
        snaps.push(SnapSession {
            sid: s.id,
            title: s.display_title().to_string(),
            branch: s.branch_name.clone(),
            folder: s.folder(),
            archived: s.archived,
            side: moe_core::is_side(&s.role),
            texts,
            fp,
        });
    }
}

/// Same results as `search_sessions`, over snapshots (safe to run off the UI thread).
pub fn search_snapshots(snaps: &[SnapSession], query: &str, limit: usize) -> Vec<SessionHit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let mut hits = vec![];
    for s in snaps {
        if s.side {
            continue;
        }
        let title_hit = contains_ci(&s.title, &q) || s.branch.as_deref().is_some_and(|b| contains_ci(b, &q)) || contains_ci(&s.folder, &q);
        let mut match_count = 0usize;
        let mut first_snip = None;
        for txt in s.texts.iter() {
            if contains_ci(txt, &q) {
                match_count += 1;
                if first_snip.is_none() {
                    first_snip = snippet(txt, &q, 32);
                }
            }
        }
        if title_hit || match_count > 0 {
            hits.push(SessionHit { sid: s.sid, title: s.title.clone(), snippet: first_snip, archived: s.archived, match_count });
            if hits.len() >= limit {
                break;
            }
        }
    }
    hits
}

/// Sidebar search cache (#284). `hits` belong to `query`; `generation` tags the latest keystroke so
/// results of superseded queries are discarded. Hits only refresh when the query changes (a session
/// that changes while the same query stays put shows up on the next keystroke).
#[derive(Default)]
pub struct SbSearch {
    pub query: String,
    pub hits: Arc<Vec<SessionHit>>,
    pub generation: u64,
    pub snaps: Vec<SnapSession>,
}

impl SbSearch {
    /// A new query was typed: returns the generation to tag its search with. An empty query closes the
    /// search: drops hits and the snapshot, and returns `None`.
    pub fn begin(&mut self, query: &str) -> Option<u64> {
        self.generation += 1;
        if query.is_empty() {
            self.query.clear();
            self.hits = Arc::default();
            self.snaps = Vec::new();
            return None;
        }
        Some(self.generation)
    }

    /// Stores finished hits unless a newer keystroke superseded them. Returns whether they were applied.
    pub fn apply(&mut self, generation: u64, query: String, hits: Vec<SessionHit>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.query = query;
        self.hits = Arc::new(hits);
        true
    }

    /// What render shows for `query`: the cached hits plus whether they are still pending. While pending,
    /// the previous hits stay on screen (no flicker); this never searches.
    pub fn view(&self, query: &str) -> (Arc<Vec<SessionHit>>, bool) {
        (self.hits.clone(), self.query != query)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use moe_acp::AgentKind;
    use moe_core::Level;

    use super::*;

    /// The pre-#284 matcher, kept as the reference.
    fn old_contains(text: &str, q: &str) -> bool {
        text.to_lowercase().contains(&q.trim().to_lowercase())
    }

    #[test]
    fn contains_ci_equals_reference_for_ascii_and_accents() {
        let hays = ["Hello World", "Atualização da CONEXÃO", "ÁRVORE árvore", "tool: cargo BUILD --release", "", "日本語 text Mixed", "é"];
        let needles = ["hello", "WORLD", "o w", "conexão", "CONEXÃO", "árvore", "ÁRVORE", "arvore", "build", "x", "é", "É", "text mixed", "日本"];
        for h in hays {
            for n in needles {
                let nl = n.to_lowercase();
                assert_eq!(contains_ci(h, &nl), old_contains(h, n), "hay={h:?} needle={n:?}");
            }
        }
        assert!(!contains_ci("abc", "abcd"));
    }

    #[test]
    fn item_matches_equals_reference_on_items() {
        let items = vec![
            Item::User { text: "Olá MUNDO".into(), images: vec![], files: vec![], at: 0, system: None },
            Item::Agent { text: "Ação concluída".into(), images: vec![] },
            Item::Thought { text: "thinking".into() },
        ];
        for q in ["mundo", "AÇÃO", "acao", "think", "zzz"] {
            let ql = q.to_lowercase();
            for it in &items {
                let old = item_text(it).is_some_and(|t| old_contains(&t, q));
                assert_eq!(item_matches(it, &ql), old, "q={q:?}");
            }
        }
    }

    #[test]
    fn matching_rows_finds_case_insensitive_hits_and_snippets() {
        let items = vec![
            Item::User { text: "Hello World".into(), images: vec![], files: vec![], at: 0, system: None },
            Item::Agent { text: "Here is the SQLite query for FTS5 search".into(), images: vec![] },
            Item::User { text: "Thanks!".into(), images: vec![], files: vec![], at: 0, system: None },
        ];
        let rows = vec![(0, 1), (1, 2), (2, 3)];
        assert_eq!(matching_rows(moe_proto::client::ItemWindow::whole(&items.clone().into()), &rows, "sqlite"), vec![1]);
        assert_eq!(matching_rows(moe_proto::client::ItemWindow::whole(&items.clone().into()), &rows, ""), Vec::<usize>::new());
        let sn = snippet("prefix text SQLite query suffix", "sqlite", 8).unwrap();
        assert!(sn.contains("SQLite"));
    }

    #[test]
    fn search_sessions_matches_title_and_transcript_content() {
        let mut s1 = Session::new(1, AgentKind::Claude, PathBuf::from("/tmp/app"), Level::default());
        s1.title = "Fix auth bug".into();
        let mut s2 = Session::new(2, AgentKind::Codex, PathBuf::from("/tmp/app"), Level::default());
        s2.title = "Refactor parser".into();
        s2.t.items.push(Item::Agent { text: "Updated OAuth token refresh".into(), images: vec![] });
        s2.archived = true;

        let hits = search_sessions(&[s1, s2], "oauth", 20);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].sid, 2);
        assert!(hits[0].archived);
        assert!(hits[0].snippet.as_deref().unwrap().contains("OAuth"));
    }

    #[test]
    fn archived_scoped_snapshots_only_find_archived_sessions() {
        let mut live = Session::new(1, AgentKind::Claude, PathBuf::from("/tmp/app"), Level::default());
        live.title = "needle live".into();
        let mut old = Session::new(2, AgentKind::Claude, PathBuf::from("/tmp/app"), Level::default());
        old.title = "needle old".into();
        old.archived = true;
        let mut old2 = Session::new(3, AgentKind::Claude, PathBuf::from("/tmp/app"), Level::default());
        old2.t.items.push(Item::Agent { text: "has a NEEDLE inside".into(), images: vec![] });
        old2.archived = true;
        let sessions = [live, old, old2];
        let mut snaps = vec![];
        refresh_snapshots(&mut snaps, sessions.iter().filter(|s| s.archived));
        let hits = search_snapshots(&snaps, "needle", usize::MAX);
        assert_eq!(hits.iter().map(|h| h.sid).collect::<Vec<_>>(), vec![2, 3]);
        assert!(hits.iter().all(|h| h.archived));
    }

    fn hit(sid: u64) -> SessionHit {
        SessionHit { sid, title: String::new(), snippet: None, archived: false, match_count: 1 }
    }

    #[test]
    fn view_never_searches_and_keeps_previous_hits_while_pending() {
        let mut c = SbSearch::default();
        let g = c.begin("oau").unwrap();
        assert!(c.apply(g, "oau".into(), vec![hit(1)]));
        // Unchanged query: cached, not pending.
        let (h, pending) = c.view("oau");
        assert!(!pending && h.len() == 1);
        // Query typed further: previous hits stay, flagged pending.
        let g2 = c.begin("oauth").unwrap();
        let (h, pending) = c.view("oauth");
        assert!(pending && h.len() == 1);
        assert!(c.apply(g2, "oauth".into(), vec![hit(2), hit(3)]));
        assert_eq!(c.view("oauth").0.len(), 2);
    }

    #[test]
    fn superseded_generations_are_discarded_and_closing_frees_state() {
        let mut c = SbSearch::default();
        let g1 = c.begin("a").unwrap();
        let g2 = c.begin("ab").unwrap();
        assert!(!c.apply(g1, "a".into(), vec![hit(1)]));
        assert!(c.view("a").1 && c.hits.is_empty());
        assert!(c.apply(g2, "ab".into(), vec![hit(2)]));
        c.snaps.push(SnapSession { sid: 1, title: String::new(), branch: None, folder: String::new(), archived: false, side: false, texts: Arc::default(), fp: (0, 0) });
        assert!(c.begin("").is_none());
        assert!(c.hits.is_empty() && c.snaps.is_empty() && c.query.is_empty());
        // A result from before the close is dropped too.
        assert!(!c.apply(g2, "ab".into(), vec![hit(2)]));
    }

    #[test]
    fn snapshot_search_equals_reference_and_refreshes_changed_sessions() {
        let mut s1 = Session::new(1, AgentKind::Claude, PathBuf::from("/tmp/app"), Level::default());
        s1.title = "Atualização".into();
        s1.t.items.push(Item::Agent { text: "Conexão com OAuth token".into(), images: vec![] });
        let mut s2 = Session::new(2, AgentKind::Codex, PathBuf::from("/tmp/other"), Level::default());
        s2.t.items.push(Item::User { text: "nada".into(), images: vec![], files: vec![], at: 0, system: None });
        let mut sessions = vec![s1, s2];
        let mut snaps = vec![];
        refresh_snapshots(&mut snaps, &sessions);
        for q in ["oauth", "CONEXÃO", "atualizacao", "atualização", "app", "zzz"] {
            assert_eq!(search_snapshots(&snaps, q, 40), search_sessions(&sessions, q, 40), "q={q}");
        }
        let kept = Arc::as_ptr(&snaps[0].texts);
        sessions[1].t.items.push(Item::Agent { text: "novo oauth".into(), images: vec![] });
        refresh_snapshots(&mut snaps, &sessions);
        assert_eq!(Arc::as_ptr(&snaps[0].texts), kept, "unchanged session reuses its snapshot");
        assert_eq!(search_snapshots(&snaps, "oauth", 40).len(), 2);
    }

    /// Card #612: the host's `SearchSessions` gives what the sidebar search gave before, for a fixed corpus: hits by title, branch, folder and
    /// text, a match only in an old item (far outside the newest page), an archived session, a side chat, the limit, and an empty query.
    #[test]
    fn the_host_search_gives_the_same_hits_as_the_sidebar_search_did() {
        let mk = |id: u64, title: &str, cwd: &str| {
            let mut s = Session::new(id, AgentKind::Claude, PathBuf::from(cwd), Level::default());
            s.title = title.into();
            s
        };
        let mut a = mk(1, "Fix auth bug", "/tmp/app");
        a.t.items.push(Item::Agent { text: "Updated OAuth token refresh".into(), images: vec![] });
        let mut old = mk(2, "Long one", "/tmp/long");
        old.t.items.push(Item::Agent { text: "the NEEDLE is here, far back".into(), images: vec![] });
        for i in 0..400 {
            old.t.items.push(Item::User { text: format!("filler {i}"), images: vec![], files: vec![], at: 0, system: None });
        }
        old.t.items.push(Item::Agent { text: "another needle at the end".into(), images: vec![] });
        let mut arch = mk(3, "Archived one", "/tmp/arch");
        arch.archived = true;
        arch.t.items.push(Item::Agent { text: "oauth again, archived".into(), images: vec![] });
        let mut side = mk(4, "oauth side", "/tmp/side");
        side.role = "side".into();
        let mut by_folder = mk(5, "Nothing", "/tmp/oauth-folder");
        by_folder.branch_name = Some("feat/needle".into());
        by_folder.t.items.push(Item::Tool(moe_core::Tool { id: "t".into(), title: "Run".into(), kind: "execute".into(), status: moe_core::ToolStatus::Done, command: Some("grep NeEdLe".into()), output: "out".into(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] }));
        let sessions = vec![a, old, arch, side, by_folder];
        let mut snaps = vec![];
        refresh_snapshots(&mut snaps, &sessions);
        for q in ["oauth", "NEEDLE", "needle", "  Needle ", "auth", "zzz", "", "archived", "folder"] {
            for limit in [40, 1, usize::MAX] {
                let want = search_sessions(&sessions, q, limit);
                assert_eq!(want, search_snapshots(&snaps, q, limit), "the two old paths agree for {q:?}");
                let got = moe_host::search::search_sessions(&sessions, q, limit, false);
                let got: Vec<SessionHit> = got.hits.into_iter().map(|h| SessionHit { sid: sessions.iter().find(|s| s.key == h.session_id).unwrap().id, title: h.title, snippet: h.snippet, archived: h.archived, match_count: h.match_count }).collect();
                assert_eq!(got, want, "query {q:?} limit {limit}");
            }
        }
        let needle = moe_host::search::search_sessions(&sessions, "needle", 40, false);
        assert_eq!(needle.hits.iter().find(|h| h.session_id == sessions[1].key).map(|h| h.match_count), Some(2), "the old item counts");
        let archived = moe_host::search::search_sessions(&sessions, "oauth", 40, true);
        assert!(archived.hits.iter().all(|h| h.archived) && archived.hits.len() == 1);
    }
}
