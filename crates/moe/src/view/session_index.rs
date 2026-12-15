//! The sessions the sidebar draws, indexed once per frame (card #481): the index itself is `moe_ui::session_index`; the tests that
//! build real `Session`s stay here.

#[cfg(test)]
pub(crate) use moe_ui::session_index::{NO_BRANCH, SessionIndex};
#[cfg(test)]
use std::path::{Path, PathBuf};
#[cfg(test)]
use moe_proto::SessionRead;
#[cfg(test)]
use moe_ui::session_index::is_top_chat;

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
                let groups = ix.chat_groups(proj, &w.iter().map(|w| w.path.as_path()).collect::<Vec<_>>());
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
