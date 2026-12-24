//! The set of sessions, the host's half (card #450): creating, archiving, deleting, reordering, renaming, forking and
//! rewinding act on `Host::sessions`. The shell keeps what only the screen knows: the selection, the history, the
//! composer, the caches of rows, and the dialogs.

use std::collections::HashSet;
use std::path::PathBuf;

use moe_acp::AgentKind;
use moe_core::{Item, Level};

use crate::host::Host;
use crate::session::Session;

/// The conversation of a forked session, as the context its first message carries.
pub fn fork_preamble(s: &Session) -> String {
    format!("This conversation continues an earlier one (forked). Here is that conversation for context:\n\n{}", transcript_context(s))
}

/// Most of the conversation an agent gets as one message (~100k tokens): a rewind or fork of a long session must fit
/// the model's window and leave room to compact (card #566).
pub const CONTEXT_CHARS: usize = 400_000;

/// [`transcript_markdown`] cut to its last [`CONTEXT_CHARS`], for a fork, a rewind or a side chat to send to the agent.
pub fn transcript_context(s: &Session) -> String {
    let md = transcript_markdown(s);
    let skip = md.chars().count().saturating_sub(CONTEXT_CHARS);
    if skip == 0 {
        return md;
    }
    let tail: String = md.chars().skip(skip).collect();
    tracing::info!(sid = s.id, cut_chars = skip, "fork context cut to its most recent part");
    format!("# {}\n\n(Earlier messages were cut; this is the most recent part.)\n\n…{tail}", s.display_title())
}

/// User and agent messages as Markdown (tools summarized by title).
pub fn transcript_markdown(s: &Session) -> String {
    format!("# {}\n\n{}", s.display_title(), items_markdown(s.t.items.iter()))
}

/// The messages of `items` as Markdown: yours, the agent's, the bots' (named, card #616) and the tools by title.
pub fn items_markdown<'a>(items: impl Iterator<Item = &'a Item>) -> String {
    let mut out = String::new();
    for it in items {
        match it {
            Item::User { text, .. } => out.push_str(&format!("**You:** {text}\n\n")),
            Item::Agent { text, .. } => out.push_str(&format!("{text}\n\n")),
            Item::BotReply { name, text, .. } => out.push_str(&format!("**@{name}:** {text}\n\n")),
            Item::Tool(t) => out.push_str(&format!("- {}\n", t.title)),
            _ => {}
        }
    }
    out
}

/// What a bulk archive sets: archived, unless every session in the set already is (then it unarchives).
pub fn archive_target(archived: impl Iterator<Item = bool>) -> bool {
    !archived.fold(None, |all: Option<bool>, a| Some(all.unwrap_or(true) && a)).unwrap_or(false)
}

/// The seed of a fork out of a session as the shell reads it from the snapshot (card #536): no wait for the actor.
pub fn fork_seed_of(s: &Session, upto: Option<usize>) -> ForkSeed {
    let items = match upto {
        Some(idx) => s.t.items.range(0..idx.min(s.t.items.len().saturating_sub(1)) + 1).cloned().collect(),
        None => s.t.items.to_vec(),
    };
    ForkSeed { agent: s.agent, cwd: s.cwd.clone(), title: s.display_title().to_string(), items }
}

/// What a fork starts from: where, with which agent and the conversation so far.
pub struct ForkSeed {
    pub agent: AgentKind,
    pub cwd: PathBuf,
    pub title: String,
    pub items: Vec<Item>,
}

/// What deleting sessions removed, for the shell to forget in its own state.
#[derive(Debug)]
pub struct Deleted {
    pub ids: HashSet<u64>,
    pub keys: Vec<String>,
    /// The session on screen was one of them.
    pub was_current: bool,
}

impl Host {
    /// Writes one session (with its parent's key) to the store.
    pub fn save(&self, sid: u64) {
        if let Some(s) = self.session(sid) {
            let parent = s.parent.and_then(|p| self.session(p)).map(|p| p.key.clone());
            crate::store::save(s, parent.as_deref());
        }
    }

    /// Every changed session to the database on quit or restart (card #333, #335): called once per quit.
    pub fn save_all(&self) -> crate::store::QuitStats {
        let parents: Vec<Option<String>> = self.sessions.iter().map(|s| s.parent.and_then(|p| self.session(p)).map(|p| p.key.clone())).collect();
        let list: Vec<(&Session, Option<&str>)> = self.sessions.iter().zip(&parents).map(|(s, p)| (s, p.as_deref())).collect();
        crate::store::save_dirty(&list)
    }

    /// A new session at the top of the list, in `mode` (the one the user chose: workers and reviewers too).
    pub fn insert_session(&mut self, agent: AgentKind, cwd: PathBuf, parent: Option<u64>, branch: Option<String>, level: Level, mode: &str) -> u64 {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.insert_session_with(id, agent, cwd, parent, branch, level, mode)
    }

    /// [`Self::insert_session`] with an id the shell reserved on the handle (card #538), so it knew the id before the actor ran.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_session_with(&mut self, id: u64, agent: AgentKind, cwd: PathBuf, parent: Option<u64>, branch: Option<String>, level: Level, mode: &str) -> u64 {
        self.adopt_session(fresh_session(id, agent, cwd, parent, branch, level, mode))
    }

    /// Puts a session the shell built (`fresh_session`, card #552) at the top of the list: the shell showed its read copy already, with the same key.
    pub fn adopt_session(&mut self, s: Session) -> u64 {
        let id = s.id;
        tracing::info!(id, agent = s.agent.code(), cwd = %s.cwd.display(), parent = ?s.parent, "session created");
        self.sessions.insert(0, s);
        id
    }

    /// Archives every session in `ids`, or unarchives them all when each one already is archived. One target for the
    /// whole set. An archived session needs no running agent; unarchiving resumes it on demand.
    /// False when none of the ids is a session: the shell shows the archive at once and takes it back on a refusal (card #536).
    pub fn archive_sessions(&mut self, ids: &[u64]) -> bool {
        let target = archive_target(self.sessions.iter().filter(|s| ids.contains(&s.id)).map(|s| s.archived));
        let any = self.sessions.iter().any(|s| ids.contains(&s.id));
        for id in ids {
            if let Some(s) = self.session_mut(*id) {
                s.archived = target;
                crate::orchestra::leases::note_manual_archive(&s.key, target);
                if target {
                    s.halt_agent();
                }
            }
            self.save(*id);
            // After the save: it refills the cache entry that an archived session no longer needs.
            if let Some(s) = self.session(*id).filter(|s| s.archived) {
                crate::store::release_memory(&s.key);
            }
            if self.current == Some(*id) {
                self.current = None;
            }
        }
        any
    }

    /// Deletes sessions for good: agent stopped, rows and slices dropped through `store::delete` (which forgets the save
    /// bookkeeping, so nothing re-seeds or resurrects them) and the queues (ADR 0038) forgotten.
    pub fn delete_sessions(&mut self, ids: Vec<u64>) -> Deleted {
        for id in &ids {
            if let Some(s) = self.session_mut(*id) {
                if let (Some(c), Some(a)) = (&s.client, &s.acp_id) {
                    c.cancel(a);
                }
                s.halt_agent();
                crate::store::delete(&s.key);
                // Deleted, not archived: the transcript is gone, so are its uploads (card #731).
                crate::uploads::remove_session(&crate::settings::data_dir(), &s.key);
            }
            tracing::info!(id, "session deleted");
        }
        let gone: HashSet<u64> = ids.into_iter().collect();
        let keys = self.sessions.iter().filter(|s| gone.contains(&s.id)).map(|s| s.key.clone()).collect();
        self.sessions.retain(|s| !gone.contains(&s.id));
        self.coord_queue.retain(|id, _| !gone.contains(id));
        self.coord_later.retain(|id, _| !gone.contains(id));
        self.persist_pending();
        let was_current = self.current.is_some_and(|c| gone.contains(&c));
        if was_current {
            self.current = None;
        }
        Deleted { ids: gone, keys, was_current }
    }

    /// Drag-reorder in the sidebar: puts `moved` right before `before`, and remembers it. False when nothing moved.
    pub fn move_session(&mut self, moved: u64, before: u64) -> bool {
        if moved == before {
            return false;
        }
        let Some(from) = self.sessions.iter().position(|s| s.id == moved) else { return false };
        let s = self.sessions.remove(from);
        let to = self.sessions.iter().position(|s| s.id == before).unwrap_or(self.sessions.len());
        self.sessions.insert(to, s);
        tracing::info!(moved, before, "session reordered");
        crate::store::set_order(&self.sessions.iter().map(|s| s.key.clone()).collect::<Vec<_>>());
        true
    }

    /// The user named the session: the title is locked against the agent's own. False when nothing was renamed (no such session, or an
    /// empty title): the shell shows the rename at once and takes it back on a refusal (card #536).
    pub fn rename_session(&mut self, id: u64, title: &str) -> bool {
        let applied = if let Some(s) = self.session_mut(id)
            && !title.is_empty()
        {
            tracing::info!(id, title, "session renamed");
            s.title = title.to_string();
            s.t.title = None;
            s.title_locked = true;
            true
        } else {
            false
        };
        self.save(id);
        applied
    }

    /// The conversation of `sid` up to and including message `upto` (all of it when `None`), to start a fork from.
    pub fn fork_seed(&self, sid: u64, upto: Option<usize>) -> Option<ForkSeed> {
        self.session(sid).map(|s| fork_seed_of(s, upto))
    }

    /// A new session in the same place with the whole conversation of `sid` as its context. `branch` is the folder's now, read off the actor.
    pub fn fork_session(&mut self, sid: u64, branch: Option<String>) -> Option<u64> {
        let seed = self.fork_seed(sid, None)?;
        let id = self.create_background_session(seed.agent, seed.cwd.clone(), None, branch);
        self.plant_fork(id, seed);
        self.save(id);
        Some(id)
    }

    /// Puts the seed's conversation in the new session; its first message carries it as context.
    pub fn plant_fork(&mut self, id: u64, seed: ForkSeed) {
        if let Some(n) = self.session_mut(id) {
            n.title = format!("{} (fork)", seed.title);
            n.t.items = seed.items.into();
            n.fork_context = true;
        }
    }

    /// Rewinds the conversation to user message `idx` (ADR 0020): the agent stops, its resume token goes, the later
    /// items go. Returns the message's text and images for the composer.
    pub fn rewind_session(&mut self, sid: u64, idx: usize) -> Option<(String, Vec<moe_core::Img>, Vec<moe_core::FileRef>)> {
        let s = self.session_mut(sid)?;
        let Item::User { text, images, files, .. } = s.t.items.get(idx)?.clone() else { return None };
        s.halt_agent();
        s.t.resume = None;
        s.t.items.truncate(idx);
        s.fork_context = !s.t.items.is_empty();
        self.save(sid);
        Some((text, images, files))
    }

    /// Stops a session's agent without archiving it: the next message resumes it.
    pub fn halt_session(&mut self, sid: u64) {
        if let Some(s) = self.session_mut(sid) {
            s.halt_agent();
        }
        self.save(sid);
    }
}

/// A new session as the Host will hold it (card #552): the shell builds it to show at once (`Opt::Insert`) and hands the same one
/// (same key) to the actor, so what is shown and what is published are the one session.
#[allow(clippy::too_many_arguments)]
pub fn fresh_session(id: u64, agent: AgentKind, cwd: PathBuf, parent: Option<u64>, branch: Option<String>, level: Level, mode: &str) -> Session {
    let mut s = Session::new(id, agent, cwd, level);
    s.parent = parent;
    s.branch_name = branch;
    s.perm_mode = mode.to_string();
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Card #616: a bot's answer is part of the conversation a later bot (or a fork) is given, under its own name.
    #[test]
    fn a_bot_reply_is_in_the_markdown_under_its_name() {
        let items = [
            Item::User { text: "hi".into(), images: vec![], files: vec![], at: 0, system: None },
            Item::BotReply { bot: "fujoshi".into(), name: "Fujoshi".into(), avatar: None, text: "oi!".into(), at: 0, tools: 0 },
            Item::Agent { text: "ok".into(), images: vec![] },
        ];
        assert_eq!(items_markdown(items.iter()), "**You:** hi\n\n**@Fujoshi:** oi!\n\nok\n\n");
    }

    /// Holds the store lock and, on drop, waits for the writes the test queued (so the quit tests never see them).
    struct Serial(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
    impl Drop for Serial {
        fn drop(&mut self) {
            crate::store::flush();
        }
    }

    fn serial() -> Serial {
        Serial(crate::store::STORE_TESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn host() -> Host {
        let mut h = Host::new();
        for (i, k) in ["a", "b", "c"].iter().enumerate() {
            let mut s = Session::new(i as u64 + 1, AgentKind::Claude, "/tmp/h450".into(), Level::Off);
            s.key = format!("sess450-{k}");
            h.sessions.push(s);
        }
        h.next_id.store(4, std::sync::atomic::Ordering::Relaxed);
        h
    }

    /// Card #294: a shift-click range over archived and live rows archives all of them.
    #[test]
    fn a_mixed_selection_archives_everything_and_only_a_full_one_unarchives() {
        assert!(archive_target([true, false, true].into_iter()));
        assert!(archive_target([false, false].into_iter()));
        assert!(!archive_target([true, true].into_iter()));
        assert!(archive_target([false].into_iter()));
    }

    #[test]
    fn a_new_session_goes_on_top_with_the_chosen_mode() {
        let mut h = host();
        let id = h.insert_session(AgentKind::Codex, "/tmp/x".into(), Some(2), Some("br".into()), Level::Off, "acceptEdits");
        assert_eq!((id, h.next_id.load(std::sync::atomic::Ordering::Relaxed)), (4, 5));
        let s = &h.sessions[0];
        assert_eq!((s.id, s.parent, s.branch_name.as_deref(), s.perm_mode.as_str()), (4, Some(2), Some("br"), "acceptEdits"));
    }

    #[test]
    fn deleting_forgets_the_session_its_queues_and_the_screen() {
        let _one = serial();
        let mut h = host();
        h.current = Some(2);
        h.coord_queue.insert(2, vec!["n".into()]);
        h.coord_queue.insert(3, vec!["m".into()]);
        let d = h.delete_sessions(vec![2, 9]);
        assert!(d.was_current && h.current.is_none());
        assert_eq!(d.keys, ["sess450-b"]);
        assert_eq!(h.sessions.iter().map(|s| s.id).collect::<Vec<_>>(), [1, 3]);
        assert!(!h.coord_queue.contains_key(&2) && h.coord_queue.contains_key(&3));
    }

    #[test]
    fn reordering_puts_a_session_before_another() {
        let _one = serial();
        let mut h = host();
        assert!(h.move_session(3, 1));
        assert_eq!(h.sessions.iter().map(|s| s.id).collect::<Vec<_>>(), [3, 1, 2]);
        assert!(!h.move_session(2, 2));
        assert!(!h.move_session(9, 1));
    }

    #[test]
    fn the_markdown_of_a_transcript_lists_what_was_said() {
        let mut h = host();
        h.sessions[0].t.push_user("hello".into(), vec![]);
        let md = transcript_markdown(&h.sessions[0]);
        assert!(md.contains("**You:** hello"));
        assert!(fork_preamble(&h.sessions[0]).contains("forked"));
    }

    /// Card #566: a rewind of a huge session sends only its most recent part, so the request fits and can be compacted.
    #[test]
    fn a_huge_conversation_is_cut_to_its_most_recent_part() {
        let mut h = host();
        for i in 0..300 {
            h.sessions[0].t.push_user(format!("msg{i} {}", "x".repeat(2_000)), vec![]);
        }
        h.sessions[0].t.push_user("the last one".into(), vec![]);
        let pre = fork_preamble(&h.sessions[0]);
        assert!(pre.chars().count() < CONTEXT_CHARS + 500);
        assert!(pre.contains("the last one") && !pre.contains("msg0 ") && pre.contains("were cut"));
        // The clipboard copy stays whole.
        assert!(transcript_markdown(&h.sessions[0]).contains("msg0 "));
    }
}
