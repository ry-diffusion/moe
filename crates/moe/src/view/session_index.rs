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
pub(super) const NO_BRANCH: &str = "—";

/// A top-level, unarchived chat (not a worker, reviewer or side chat).
pub(super) fn is_top_chat(s: &dyn SessionRead) -> bool {
    s.parent().is_none() && !s.archived() && s.role() == "chat"
}

pub(super) struct SessionIndex<'a> {
    by_id: HashMap<u64, &'a dyn SessionRead>,
    /// Sessions each session started, side chats left out, in list order.
    children: HashMap<u64, Vec<&'a dyn SessionRead>>,
    /// Top chats in list order.
    top_chats: Vec<&'a dyn SessionRead>,
    /// Top chats by folder, then branch, in list order.
    by_group: HashMap<&'a Path, Vec<(&'a str, Vec<&'a dyn SessionRead>)>>,
}

impl<'a> SessionIndex<'a> {
    pub(super) fn build(all: impl Iterator<Item = &'a dyn SessionRead>) -> Self {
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

    pub(super) fn get(&self, id: u64) -> Option<&'a dyn SessionRead> {
        self.by_id.get(&id).copied()
    }

    /// The sessions `id` started, side chats left out.
    pub(super) fn children(&self, id: u64) -> &[&'a dyn SessionRead] {
        self.children.get(&id).map_or(&[], Vec::as_slice)
    }

    /// The unarchived agents of an orchestrator.
    pub(super) fn agents(&self, cid: u64) -> impl Iterator<Item = &'a dyn SessionRead> + '_ {
        self.children(cid).iter().copied().filter(|w| !w.archived())
    }

    /// (folder, branch, is the main checkout) groups of a project's chats, main checkout first.
    pub(super) fn chat_groups(&self, proj: &Path, wts: &[moe_host::projects::Worktree]) -> Vec<(PathBuf, String, bool)> {
        let wt_paths: HashSet<&Path> = wts.iter().map(|w| w.path.as_path()).collect();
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

    pub(super) fn chats_in_group(&self, dir: &Path, branch: &str) -> &[&'a dyn SessionRead] {
        self.by_group.get(dir).and_then(|bs| bs.iter().find(|(b, _)| *b == branch)).map_or(&[], |(_, v)| v.as_slice())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use moe_acp::AgentKind;
    use moe_core::Level;
    use moe_host::session::Session;

    fn mk(v: &mut Vec<Session>, role: &str, cwd: &str, parent: Option<u64>, branch: Option<&str>, archived: bool) -> u64 {
        let id = v.len() as u64 + 1;
        let mut s = Session::new(id, AgentKind::Claude, PathBuf::from(cwd), Level::default());
        s.key = format!("k{id}");
        s.role = role.into();
        s.parent = parent;
        s.branch_name = branch.map(str::to_string);
        s.archived = archived;
        v.push(s);
        id
    }

    /// `n` sessions: orchestrators per project, workers and side chats under them, chats on a few branches with
    /// subagent children, and some archived.
    pub(crate) fn fixture(n: u64) -> Vec<Session> {
        let mut v: Vec<Session> = vec![];
        let projects = ["/p/a", "/p/b", "/p/c"];
        let coords: Vec<u64> = projects.iter().map(|p| mk(&mut v, "coordinator", p, None, None, false)).collect();
        let mut i = 0u64;
        while (v.len() as u64) < n {
            i += 1;
            let pi = (i % 3) as usize;
            match i % 5 {
                0 => {
                    mk(&mut v, "worker", projects[pi], Some(coords[pi]), None, i.is_multiple_of(7));
                }
                1 => {
                    mk(&mut v, "side", projects[pi], Some(coords[pi]), None, false);
                }
                _ => {
                    let cwd = if i.is_multiple_of(4) { format!("{}-wt", projects[pi]) } else { projects[pi].to_string() };
                    let branch = [None, Some("main"), Some("feat")][(i % 3) as usize];
                    let chat = mk(&mut v, "chat", &cwd, None, branch, i.is_multiple_of(11));
                    if i.is_multiple_of(6) {
                        mk(&mut v, "worker", &cwd, Some(chat), None, false);
                    }
                }
            }
        }
        v
    }

    fn ids<'a>(it: impl IntoIterator<Item = &'a dyn SessionRead>) -> Vec<u64> {
        it.into_iter().map(SessionRead::id).collect()
    }

    // The scans the sidebar did per row before the index; kept here as the reference the index must agree with.
    fn old_children(all: &[Session], id: u64) -> Vec<u64> {
        all.iter().filter(|c| c.parent() == Some(id) && !moe_core::is_side(c.role())).map(|s| s.id).collect()
    }
    fn old_agents(all: &[Session], cid: u64) -> Vec<u64> {
        all.iter().filter(|w| w.parent() == Some(cid) && !w.archived() && !moe_core::is_side(w.role())).map(|s| s.id).collect()
    }
    fn old_chat_groups(all: &[Session], proj: &Path, wts: &[moe_host::projects::Worktree]) -> Vec<(PathBuf, String, bool)> {
        let mut groups: Vec<(PathBuf, String, bool)> = vec![];
        for s in all.iter().filter(|s| is_top_chat(*s) && (s.cwd() == proj || wts.iter().any(|w| w.path == s.cwd()))) {
            let b = s.branch_name().map_or_else(|| NO_BRANCH.into(), str::to_string);
            if !groups.iter().any(|(d, gb, _)| d == s.cwd() && gb == &b) {
                groups.push((s.cwd().to_path_buf(), b, s.cwd() == proj));
            }
        }
        groups.sort_by_key(|g| !g.2);
        groups
    }
    fn old_chats_in_group(all: &[Session], dir: &Path, branch: &str) -> Vec<u64> {
        all.iter().filter(|s| is_top_chat(*s) && s.cwd() == dir && s.branch_name().unwrap_or(NO_BRANCH) == branch).map(|s| s.id).collect()
    }

    fn assert_same_as_old(all: &[Session]) {
        let ix = SessionIndex::build(all.iter().map(|s| s as &dyn SessionRead));
        for s in all {
            assert_eq!(ix.get(s.id).map(SessionRead::id), Some(s.id));
            assert_eq!(ids(ix.children(s.id).iter().copied()), old_children(all, s.id), "children of {}", s.id);
            assert_eq!(ids(ix.agents(s.id)), old_agents(all, s.id), "agents of {}", s.id);
        }
        assert!(ix.get(999_999).is_none());
        for proj in ["/p/a", "/p/b", "/p/c"] {
            let proj = Path::new(proj);
            let wts = [moe_host::projects::Worktree { path: PathBuf::from(format!("{}-wt", proj.display())), branch: "wt".into() }];
            for w in [&wts[..], &[]] {
                let groups = ix.chat_groups(proj, w);
                assert_eq!(groups, old_chat_groups(all, proj, w));
                for (dir, b, _) in &groups {
                    assert_eq!(ids(ix.chats_in_group(dir, b).iter().copied()), old_chats_in_group(all, dir, b));
                }
            }
        }
    }

    #[test]
    fn the_index_gives_what_the_scans_gave() {
        let all = fixture(700);
        assert!(all.iter().any(|s| s.archived) && all.iter().any(|s| s.role == "side") && all.iter().any(|s| s.parent.is_some_and(|p| all[p as usize - 1].role == "chat")));
        assert_same_as_old(&all);
    }

    #[test]
    fn a_changed_session_list_shows_in_the_next_index() {
        let mut all = fixture(200);
        let coord = all[0].id;
        let before = ids(SessionIndex::build(all.iter().map(|s| s as &dyn SessionRead)).agents(coord).collect::<Vec<_>>());
        // Archive an agent, reparent another, move a chat to another branch, add a session.
        let worker = *before.first().unwrap();
        all[worker as usize - 1].archived = true;
        let chat = all.iter().position(|s| s.role == "chat" && !s.archived).unwrap();
        all[chat].branch_name = Some("moved".into());
        all.push({
            let mut s = Session::new(9000, AgentKind::Claude, PathBuf::from("/p/a"), Level::default());
            s.key = "new".into();
            s.role = "worker".into();
            s.parent = Some(coord);
            s
        });
        let ix = SessionIndex::build(all.iter().map(|s| s as &dyn SessionRead));
        let after = ids(ix.agents(coord));
        assert!(!after.contains(&worker) && after.contains(&9000));
        assert!(ix.get(9000).is_some());
        assert!(ix.chats_in_group(&all[chat].cwd, "moved").iter().any(|s| s.id() == all[chat].id));
        assert_same_as_old(&all);
    }
}
