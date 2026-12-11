//! Conversation search helpers (card #68):
//! - Sidebar filter by title, branch, and transcript content
//! - In-chat `⌘F` match indexing across virtualized `transcript_rows`
//! - Global search across all loaded/archived sessions with context snippets

use std::sync::Arc;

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

/// Extracts searchable plain text from a transcript item.
pub fn item_text(it: &Item) -> Option<String> {
    match it {
        Item::User { text, system: None, .. } | Item::Agent { text, .. } | Item::Thought { text } | Item::Error { text } => {
            (!text.is_empty()).then(|| text.clone())
        }
        Item::Tool(t) => {
            let mut parts = vec![t.title.as_str()];
            if let Some(cmd) = t.command.as_deref() {
                parts.push(cmd);
            }
            if !t.output.is_empty() {
                parts.push(t.output.as_str());
            }
            let joined = parts.join("\n");
            (!joined.is_empty()).then_some(joined)
        }
        _ => None,
    }
}

/// Case-insensitive substring test without allocating. `needle_lower` must already be lowercase
/// (`str::to_lowercase`). ASCII needles scan bytes in place; others fall back to lowercasing the
/// haystack. (Only exotic folds differ from the fallback: U+212A KELVIN SIGN and U+0130 are not
/// matched by ASCII `k`/`i` on the fast path.)
pub fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    if !needle_lower.is_ascii() {
        return hay.to_lowercase().contains(needle_lower);
    }
    let n = needle_lower.as_bytes();
    let Some((&first, rest)) = n.split_first() else {
        return true;
    };
    let h = hay.as_bytes();
    if h.len() < n.len() {
        return false;
    }
    let last_start = h.len() - n.len();
    let mut i = 0;
    while i <= last_start {
        if h[i].to_ascii_lowercase() == first && h[i + 1..i + n.len()].iter().zip(rest).all(|(a, b)| a.to_ascii_lowercase() == *b) {
            return true;
        }
        i += 1;
    }
    false
}

/// True when any searchable text of `it` contains `q_lower`, without cloning item text.
pub fn item_matches(it: &Item, q_lower: &str) -> bool {
    match it {
        Item::User { text, system: None, .. } | Item::Agent { text, .. } | Item::Thought { text } | Item::Error { text } => contains_ci(text, q_lower),
        Item::Tool(t) => {
            if q_lower.contains('\n') {
                // The query may span the joined parts; take the allocating path.
                return item_text(it).is_some_and(|txt| contains_ci(&txt, q_lower));
            }
            contains_ci(&t.title, q_lower) || t.command.as_deref().is_some_and(|c| contains_ci(c, q_lower)) || contains_ci(&t.output, q_lower)
        }
        _ => false,
    }
}

/// Returns the indices into `rows` (from `transcript_rows`) that contain `query` (case-insensitive).
pub fn matching_rows(items: &moe_core::Items, rows: &[(usize, usize)], query: &str) -> Vec<usize> {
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

/// Extracts a compact single-line snippet around the first case-insensitive match of `query`.
pub fn snippet(text: &str, query: &str, radius: usize) -> Option<String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let lower = text.to_lowercase();
    let byte_pos = lower.find(&q)?;
    let char_pos = lower[..byte_pos].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let start = char_pos.saturating_sub(radius);
    let end = (char_pos + q.chars().count() + radius).min(chars.len());
    let slice: String = chars[start..end]
        .iter()
        .map(|&c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    let trimmed = slice.trim();
    let prefix = if start > 0 { "…" } else { "" };
    let suffix = if end < chars.len() { "…" } else { "" };
    Some(format!("{prefix}{trimmed}{suffix}"))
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
        if s.role == "side" {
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
            side: s.role == "side",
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
        assert_eq!(matching_rows(&items.clone().into(), &rows, "sqlite"), vec![1]);
        assert_eq!(matching_rows(&items.clone().into(), &rows, ""), Vec::<usize>::new());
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
}
