//! Conversation search state (card #68, moved from the shell in card #613): the sidebar filter's cache and the in-chat `⌘F` matcher.

use std::sync::Arc;

pub use moe_core::search::item_matches;

/// One matching session returned by global/sidebar search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionHit {
    pub sid: u64,
    pub title: String,
    pub snippet: Option<String>,
    pub archived: bool,
    pub match_count: usize,
}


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
