//! What the sidebar search and the inspector's digest read from the whole transcripts, computed on the host (card #612): a client that
//! holds only a page of a transcript asks for these instead of walking items it does not have.

use moe_core::Item;
use moe_proto::{ArtifactAt, IndexedTool, ReviewFile, SearchHit, SearchHits, SessionDigest};

use crate::session::Session;

pub use moe_core::search::{contains_ci, item_matches, item_text};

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


/// Sessions matching `query` by title, branch, folder and message content (the sidebar search), in the host's session order; `side`
/// sessions never match. Reads every item, so the answer is the same whatever page of the transcript a client holds.
pub fn search_sessions(sessions: &[impl std::ops::Deref<Target = Session>], query: &str, limit: usize, archived_only: bool) -> SearchHits {
    let q = query.trim().to_lowercase();
    let mut hits = vec![];
    if q.is_empty() {
        return SearchHits { hits };
    }
    for s in sessions.iter().filter(|s| !archived_only || s.archived) {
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
            hits.push(SearchHit { session_id: s.key.clone(), title, snippet: first_snip, archived: s.archived, match_count });
            if hits.len() >= limit {
                break;
            }
        }
    }
    SearchHits { hits }
}

/// The files the diffs of a transcript touched, with lines added and removed, in the order they first appear.
pub fn review_files(t: &moe_core::Transcript, cwd: &std::path::Path) -> Vec<(String, usize, usize)> {
    let prefix = format!("{}/", cwd.display());
    let mut files: Vec<(String, usize, usize)> = vec![];
    for d in t.tools().flat_map(|t| &t.diffs) {
        let (r, a) = d.stats();
        let path = d.path.replace(&prefix, "");
        match files.iter_mut().find(|f| f.0 == path) {
            Some(f) => {
                f.1 += a;
                f.2 += r;
            }
            None => files.push((path, a, r)),
        }
    }
    files
}

/// The last version of each artifact of a transcript, the newest first.
fn artifacts_of(t: &moe_core::Transcript) -> Vec<ArtifactAt> {
    let mut seen = std::collections::HashSet::new();
    let of = t.items.iter().enumerate().rev().filter_map(|(index, it)| match it {
        Item::Artifact { id, version, .. } if seen.insert(id) => t.artifact(id, Some(*version)).map(|a| ArtifactAt { index, title: a.title.clone(), kind: a.kind.clone() }),
        _ => None,
    });
    of.collect()
}

/// What the inspector derives from a whole transcript: its subagent calls and the files its diffs touched.
pub fn digest_of(s: &Session) -> SessionDigest {
    digest_of_transcript(&s.t, &s.cwd)
}

/// [`digest_of`] over a transcript and the folder it ran in.
pub fn digest_of_transcript(t: &moe_core::Transcript, cwd: &std::path::Path) -> SessionDigest {
    let agent_tools = t
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, it)| match it {
            Item::Tool(t) if t.title.starts_with("Agent: ") => Some(IndexedTool { index, tool: t.clone() }),
            _ => None,
        })
        .collect();
    let review_files = review_files(t, cwd).into_iter().map(|(path, added, removed)| ReviewFile { path, added, removed }).collect();
    SessionDigest { total: t.items.len(), agent_tools, review_files, connectors: t.mcp.clone(), artifacts: artifacts_of(t) }
}
