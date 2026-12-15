//! The sessions the sidebar draws, indexed once per frame (card #481).
//!
//! Every lookup the sidebar made per row (a session by id, the children of a chat, the chats of a branch) used to scan
//! every session, so a frame cost rows × sessions. One pass here builds what those lookups need; a row then costs a
//! hash lookup. The index borrows the sessions for the frame and is dropped with it: nothing outlives a render, so
//! nothing can go stale.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use moe_proto::SessionRead;

/// Branch label of a session that has none (a plain folder chat).
pub const NO_BRANCH: &str = "—";

/// A top-level, unarchived chat (not a worker, reviewer or side chat).
pub fn is_top_chat(s: &dyn SessionRead) -> bool {
    s.parent().is_none() && !s.archived() && s.role() == "chat"
}

pub struct SessionIndex<'a> {
    by_id: HashMap<u64, &'a dyn SessionRead>,
    /// Sessions each session started, side chats left out, in list order.
    children: HashMap<u64, Vec<&'a dyn SessionRead>>,
    /// Top chats in list order.
    top_chats: Vec<&'a dyn SessionRead>,
    /// Top chats by folder, then branch, in list order.
    by_group: HashMap<&'a Path, Vec<(&'a str, Vec<&'a dyn SessionRead>)>>,
}

impl<'a> SessionIndex<'a> {
    pub fn build(all: impl Iterator<Item = &'a dyn SessionRead>) -> Self {
        let mut ix = Self { by_id: HashMap::new(), children: HashMap::new(), top_chats: vec![], by_group: HashMap::new() };
        for s in all {
            ix.by_id.insert(s.id(), s);
            if let Some(parent) = s.parent()
                && !moe_core::is_side(s.role())
            {
                ix.children.entry(parent).or_default().push(s);
            }
            if is_top_chat(s) {
                ix.top_chats.push(s);
                let branch = s.branch_name().unwrap_or(NO_BRANCH);
                let branches = ix.by_group.entry(s.cwd()).or_default();
                match branches.iter_mut().find(|(b, _)| *b == branch) {
                    Some((_, v)) => v.push(s),
                    None => branches.push((branch, vec![s])),
                }
            }
        }
        ix
    }

    pub fn get(&self, id: u64) -> Option<&'a dyn SessionRead> {
        self.by_id.get(&id).copied()
    }

    /// The sessions `id` started, side chats left out.
    pub fn children(&self, id: u64) -> &[&'a dyn SessionRead] {
        self.children.get(&id).map_or(&[], Vec::as_slice)
    }

    /// The unarchived agents of an orchestrator.
    pub fn agents(&self, cid: u64) -> impl Iterator<Item = &'a dyn SessionRead> + '_ {
        self.children(cid).iter().copied().filter(|w| !w.archived())
    }

    /// (folder, branch, is the main checkout) groups of a project's chats, main checkout first.
    pub fn chat_groups(&self, proj: &Path, wts: &[&Path]) -> Vec<(PathBuf, String, bool)> {
        let wt_paths: HashSet<&Path> = wts.iter().copied().collect();
        let mut groups: Vec<(PathBuf, String, bool)> = vec![];
        for s in self.top_chats.iter().filter(|s| s.cwd() == proj || wt_paths.contains(s.cwd())) {
            let b = s.branch_name().map_or_else(|| NO_BRANCH.into(), str::to_string);
            if !groups.iter().any(|(d, gb, _)| d == s.cwd() && gb == &b) {
                groups.push((s.cwd().to_path_buf(), b, s.cwd() == proj));
            }
        }
        groups.sort_by_key(|g| !g.2);
        groups
    }

    pub fn chats_in_group(&self, dir: &Path, branch: &str) -> &[&'a dyn SessionRead] {
        self.by_group.get(dir).and_then(|bs| bs.iter().find(|(b, _)| *b == branch)).map_or(&[], |(_, v)| v.as_slice())
    }
}
