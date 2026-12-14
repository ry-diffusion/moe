//! Conversation search helpers (card #68):
//! - Sidebar filter by title, branch, and transcript content
//! - In-chat `⌘F` match indexing across virtualized `transcript_rows`
//! - Global search across all loaded/archived sessions with context snippets

use std::sync::Arc;

#[cfg(test)]
use moe_core::Item;

/// One matching session returned by global/sidebar search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionHit {
    pub sid: u64,
    pub title: String,
    pub snippet: Option<String>,
    pub archived: bool,
    pub match_count: usize,
}

pub use moe_host::search::item_matches;
#[cfg(test)]
use moe_host::search::{contains_ci, item_text, snippet};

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

/// Sidebar search cache (#284). `hits` belong to `query`; `generation` tags the latest keystroke so
/// results of superseded queries are discarded. Hits only refresh when the query changes (a session
/// that changes while the same query stays put shows up on the next keystroke).
#[derive(Default)]
pub struct SbSearch {
    pub query: String,
    pub hits: Arc<Vec<SessionHit>>,
    pub generation: u64,
}

impl SbSearch {
    /// A new query was typed: returns the generation to tag its search with. An empty query closes the
    /// search: drops hits and the snapshot, and returns `None`.
    pub fn begin(&mut self, query: &str) -> Option<u64> {
        self.generation += 1;
        if query.is_empty() {
            self.query.clear();
            self.hits = Arc::default();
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
    use moe_host::session::Session;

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
        assert!(c.begin("").is_none());
        assert!(c.hits.is_empty() && c.query.is_empty());
        // A result from before the close is dropped too.
        assert!(!c.apply(g2, "ab".into(), vec![hit(2)]));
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
        // Bot helpers (roles `bot` and `bot-board`) stay out of the search like side chats (card #616).
        let mut bot = mk(6, "oauth bot", "/tmp/bot");
        bot.role = "bot".into();
        let mut bot_board = mk(7, "needle bot-board", "/tmp/bot-board");
        bot_board.role = "bot-board".into();
        let sessions = vec![a, old, arch, side, by_folder, bot, bot_board];
        let sids = |q: &str, limit: usize, archived: bool| -> Vec<u64> {
            let got = moe_host::search::search_sessions(&sessions, q, limit, archived);
            got.hits.into_iter().map(|h| sessions.iter().find(|s| s.key == h.session_id).unwrap().id).collect()
        };
        // What the sidebar search gave before the host took it over (ADR 0084 removed the old path; these are its answers).
        for (q, want) in [("oauth", vec![1, 3, 5]), ("NEEDLE", vec![2, 5]), ("needle", vec![2, 5]), ("  Needle ", vec![2, 5]), ("auth", vec![1, 3, 5]), ("zzz", vec![]), ("", vec![]), ("archived", vec![3]), ("folder", vec![5])] {
            assert_eq!(sids(q, 40, false), want, "query {q:?}");
            assert_eq!(sids(q, usize::MAX, false), want, "query {q:?} without a limit");
            assert_eq!(sids(q, 1, false), want.iter().copied().take(1).collect::<Vec<_>>(), "query {q:?} limit 1");
        }
        assert_eq!(sids("oauth", 40, true), vec![3], "archived only");
        let needle = moe_host::search::search_sessions(&sessions, "needle", 40, false);
        assert_eq!(needle.hits.iter().find(|h| h.session_id == sessions[1].key).map(|h| h.match_count), Some(2), "the old item counts");
    }
}
