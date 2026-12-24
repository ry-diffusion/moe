use std::collections::HashSet;
use std::path::PathBuf;

use gpui::{ClipboardItem, Context, Window};
use moe_ui::nav::Screen;
use moe_acp::AgentKind;
use moe_core::Item;

use moe_host::session::{Session, git_branch};
use moe_host::sessions::RewindRefusal;
use super::*;


/// Fills the composer and leaves the caret after the text (multi-line `set_value` puts it at 0).
pub fn fill_composer(st: &mut TextareaState, text: String, window: &mut Window, cx: &mut Context<TextareaState>) {
    let end = text.len();
    st.set_value(text, window, cx);
    st.set_selected_range(end..end, cx);
    st.focus(window, cx);
}


/// Takes deleted ids out of the multi-selection and its shift-click anchor ("N selected").
pub fn drop_selection(selected: &mut HashSet<u64>, anchor: &mut Option<u64>, gone: &HashSet<u64>) {
    selected.retain(|id| !gone.contains(id));
    if anchor.is_some_and(|id| gone.contains(&id)) {
        *anchor = None;
    }
}

impl Moe {
    /// What the main area shows now.
    pub fn current_screen(&self) -> Screen {
        if self.create.is_some() {
            return Screen::Create;
        }
        match (&self.board, self.current()) {
            (Some(p), _) => Screen::Board(p.clone()),
            (None, Some(s)) => Screen::Session(s.key().to_string()),
            (None, None) => Screen::NewChat,
        }
    }

    /// A history entry still worth going to: a session that exists, any board, the new chat.
    pub(in crate::app) fn screen_is_live(&self, screen: &Screen) -> bool {
        match screen {
            Screen::Session(key) => self.sessions().by_key(key).is_some(),
            Screen::Board(_) | Screen::NewChat | Screen::Create => true,
        }
    }

    pub fn can_go(&self, back: bool) -> bool {
        self.nav.can_go(back, |e| self.screen_is_live(e))
    }

    /// ⌘[ / ⌘] and the toolbar ‹ ›: moves along the history without adding to it.
    pub fn go(&mut self, back: bool, cx: &mut Context<Self>) {
        let live: HashSet<String> = self.sessions().all().map(|s| s.key().to_string()).collect();
        let Some(screen) = self.nav.go(back, |e| !matches!(e, Screen::Session(k) if !live.contains(k))) else { return };
        self.show_screen(&screen, cx);
        // After the screen changed: the saved view is the one now on screen.
        self.save_nav();
    }

    /// The one way to change the screen (card #450): records it in the history, then shows it. Sidebar clicks,
    /// search hits, card links, notifications, the board and "new chat" all come here.
    pub fn navigate(&mut self, to: Screen, cx: &mut Context<Self>) {
        let at = self.current_screen();
        self.nav.record(&at, to.clone());
        self.show_screen(&to, cx);
        // After the screen changed: the saved view is the one now on screen.
        self.save_nav();
    }

    /// Writes the history to the settings (it is small: at most 100 lines).
    pub(crate) fn save_nav(&mut self) {
        // The screen decides the tab (a chat of the Chat tab, a project's session or board of Code).
        self.sync_tab();
        moe_host::store::set_setting("nav history", NAV_KEY, &self.nav.encode());
        // The screen changes where the history is written: one more small write, so the next launch opens here (card #625).
        self.save_last_view();
    }

    /// Shows a screen without touching the history.
    fn show_screen(&mut self, screen: &Screen, cx: &mut Context<Self>) {
        match screen {
            Screen::Session(key) => {
                if let Some(id) = self.sessions().by_key(key).map(moe_proto::SessionRead::id) {
                    self.show(id, cx);
                }
            }
            Screen::Board(project) => self.show_board(project.clone(), cx),
            Screen::Create => self.show_create(cx),
            Screen::NewChat => {
                self.create = None;
                self.door_set_current(None);
                self.board = None;
                cx.notify();
            }
        }
    }

    pub fn save(&self, sid: u64) {
        let _g = crate::slow::guard("save");
        self.door_save(sid);
    }

    pub fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.cur() else { return };
        let (id, title) = (s.id, s.display_title().to_string());
        self.renaming = Some(id);
        self.rename_input.update(cx, |st, cx| {
            st.set_value(title, window, cx);
            st.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn finish_rename(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.renaming.take() else { return };
        let v = self.rename_input.read(cx).value().trim().to_string();
        self.door_rename_session(id, &v, cx);
        cx.notify();
    }

    /// A new session in the same place with the conversation so far as its context.
    pub fn fork(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.current_id() else { return };
        self.fork_session(id, None, cx);
    }

    /// A new session with the conversation up to (and including) message `idx`.
    pub fn fork_at(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        self.fork_session(sid, Some(idx), cx);
    }

    fn fork_session(&mut self, sid: u64, upto: Option<usize>, cx: &mut Context<Self>) {
        let Some(seed) = self.door_fork_seed(sid, upto) else { return };
        let id = self.create_session(seed.agent, seed.cwd.clone(), None, cx);
        self.door_plant_fork(id, seed);
        if let Some(idx) = upto {
            tracing::info!(from = sid, idx, to = id, "forked at message");
        }
        self.select(id, cx);
    }

    /// Sends user message `idx` again as a new turn (the Host refuses while one runs).
    pub fn retry(&mut self, sid: u64, idx: usize, _cx: &mut Context<Self>) {
        self.hpost("retry_message", move |host| {
            if let Err(why) = host.retry_message(sid, idx) {
                tracing::info!(sid, idx, ?why, "message not sent again");
            }
        });
    }

    /// Puts user message `idx` back in the composer to edit and resend.
    pub fn edit_message(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.sessions().get(sid).and_then(|s| moe_host::sessions::user_message(s.transcript(), idx)) else { return };
        self.compose_again(message, window, cx);
    }

    /// The composer holds `message` and nothing else.
    fn compose_again(&mut self, (text, images, files): moe_host::sessions::UserMessage, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_attachments(images, true);
        self.files = files;
        self.composer.update(cx, |st, cx| {
            fill_composer(st, text, window, cx);
        });
        cx.notify();
    }

    /// What the rewind dialog says of your message `idx`: its first line, and whether its files have a checkpoint (ADR 0020).
    pub(crate) fn rewind_info(&self, sid: u64, idx: usize) -> Option<moe_ui::dialogs::RewindInfo> {
        let s = self.sessions().get(sid)?;
        let Item::User { text, .. } = s.transcript().items.get(idx)? else { return None };
        let excerpt = text.lines().next().unwrap_or_default().chars().take(90).collect::<String>();
        let ckpt = moe_host::checkpoint::ref_name(s.key(), idx);
        Some(moe_ui::dialogs::RewindInfo { excerpt, has_checkpoint: moe_host::checkpoint::exists(s.cwd(), &ckpt) })
    }

    /// Rewinds session `sid` to user message `idx`, optionally with the files of its hidden checkpoint ref after a safety backup (ADR 0020).
    /// The Host does it, off this thread; when the files do not all go back, the conversation stays and the user is told.
    pub fn perform_rewind(&mut self, sid: u64, idx: usize, restore_files: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = futures::channel::oneshot::channel();
        self.hpost("rewind", move |host| {
            host.rewind(sid, idx, restore_files, move |_, r| {
                tx.send(r).ok();
            });
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(r) = rx.await else { return };
            this.update_in(cx, |this, window, cx| {
                if restore_files {
                    this.panels.changes = None;
                    this.ui.changes.open = None;
                }
                match r {
                    Ok(message) => {
                        this.ui.list_key = None;
                        this.rewound.push((sid, message));
                        this.take_rewound(window, cx);
                        cx.notify();
                    }
                    Err(why) => {
                        let detail = match why {
                            RewindRefusal::NotAMessage => return,
                            RewindRefusal::NoCheckpoint => this.i18n.t("rewind-body-chat"),
                            RewindRefusal::Files(e) => e,
                        };
                        this.notify_simple("rewind", this.i18n.t("rewind-files-failed"), Some(detail), moe_core::notice::Color::Red, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts what a rewind gave back to the open session in the composer, before what was typed since. The answer can come long after the
    /// click: another session's message waits here, and the frame asks again when its session opens.
    pub(crate) fn take_rewound(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.current_id();
        for (_, message) in self.rewound.extract_if(.., |(sid, _)| Some(*sid) == current).collect::<Vec<_>>() {
            self.restore_message(message, window, cx);
        }
    }

    /// The conversation as Markdown on the clipboard.
    pub fn share(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.cur() else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(moe_host::sessions::transcript_markdown(s)));
    }

    /// Stops a session's agent and its process tree without archiving it: the next message
    /// resumes it. The Task Manager's "Stop session".
    pub fn stop_session_agent(&mut self, sid: u64, cx: &mut Context<Self>) {
        tracing::info!(sid, "session stopped from the Task Manager");
        self.door_halt_session(sid);
        cx.notify();
    }

    /// The current session: archive it, or unarchive it when it already is.
    pub fn archive(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.current_id() else { return };
        self.archive_via_client(vec![id], cx);
    }

    pub fn delete_current(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.current_id() else { return };
        self.delete_sessions(vec![id], cx);
    }

    pub fn cur(&self) -> Option<&Session> {
        self.door_cur()
    }

    /// The sessions the screens read (card #460): the one door the views go through, so what is behind it can become the
    /// `SessionMirror` (card #462) without a view changing. Borrows, never copies.
    pub fn sessions(&self) -> &dyn moe_proto::SessionsRead {
        self.door_sessions()
    }

    /// The stable keys of every loaded session (the tray's quit uses them to find orphaned holders).
    pub fn session_keys(&self) -> Vec<String> {
        self.sessions().all().map(|s| s.key().to_string()).collect()
    }

    /// Stops every loaded session's agent (quit from the tray or menu).
    pub fn stop_all_agents(&self) {
        self.door_stop_all_agents();
    }

    /// Clears the selection (a screen without a session, like the board, opens).
    pub fn deselect(&mut self) {
        self.door_set_current(None);
    }

    /// The stable key of session `sid`, empty when it is not loaded.
    pub fn session_key_of(&self, sid: u64) -> String {
        self.sessions().get(sid).map_or_default(|s| s.key().to_string())
    }

    /// What a side chat forks from: the main session's agent, folder, title and a markdown of its conversation.
    pub fn side_fork_source(&self, main: u64) -> Option<(moe_acp::AgentKind, std::path::PathBuf, String, String)> {
        self.door_side_fork_source(main)
    }

    /// The id of the session on screen (the selection), as the views read it.
    pub fn current_id(&self) -> Option<u64> {
        self.door_current_id()
    }

    /// The session on screen, through the same door as [`Self::sessions`].
    pub fn current(&self) -> Option<&dyn moe_proto::SessionRead> {
        self.current_id().and_then(|id| self.sessions().get(id))
    }

    /// The agent a session runs, from the code the read model carries.
    pub fn agent_of(s: &dyn moe_proto::SessionRead) -> moe_acp::AgentKind {
        moe_acp::AgentKind::from_code(s.agent_code()).unwrap_or(moe_acp::AgentKind::Claude)
    }

    /// Changes session `sid` by naming the change; the host applies it (card #462). The shell holds no `&mut Session` and never waits: a
    /// change whose answer nobody reads is posted here, one with an answer is awaited in a spawn (`door_edit_async`, card #554).
    pub fn post_edit(&self, sid: u64, edit: SessionEdit) {
        self.door_edit_post(sid, edit);
    }

    pub fn toggle_open(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        if !self.open.remove(&(sid, idx)) {
            self.open.insert((sid, idx));
        }
        let now = std::time::Instant::now();
        self.ui.toggled.retain(|_, t| now.duration_since(*t) < moe_ui::motion::ENTER_WINDOW);
        self.ui.toggled.insert((sid, idx), now);
        // The chat list caches row heights: an expanded row drawn at its old height overlaps the next ones.
        if self.current_id() == Some(sid) {
            self.list.remeasure();
        }
        cx.notify();
    }

    /// Sidebar click with multi-select: Cmd/Ctrl+Click toggles, Shift+Click selects a range, plain click opens.
    pub fn click_session(&mut self, id: u64, modifiers: gpui::Modifiers, visible: &[u64], cx: &mut Context<Self>) {
        if modifiers.platform || modifiers.control {
            if self.selected_sessions.is_empty()
                && let Some(cur) = self.current_id()
                && cur != id
                && visible.contains(&cur)
            {
                self.selected_sessions.insert(cur);
            }
            if !self.selected_sessions.remove(&id) {
                self.selected_sessions.insert(id);
                self.last_selected_session = Some(id);
            }
            cx.notify();
            return;
        }
        if modifiers.shift {
            let anchor = self.last_selected_session.or(self.current_id()).unwrap_or(id);
            if let (Some(a), Some(b)) = (visible.iter().position(|&x| x == anchor), visible.iter().position(|&x| x == id)) {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                for &sid in &visible[lo..=hi] {
                    self.selected_sessions.insert(sid);
                }
            } else {
                self.selected_sessions.insert(id);
            }
            self.last_selected_session = Some(id);
            cx.notify();
            return;
        }
        self.selected_sessions.clear();
        self.last_selected_session = Some(id);
        self.select(id, cx);
    }

    pub fn clear_session_selection(&mut self, cx: &mut Context<Self>) {
        if !self.selected_sessions.is_empty() {
            self.selected_sessions.clear();
            cx.notify();
        }
    }

    /// Archives every session in `ids`, or unarchives them all when each one already is archived.
    /// One target for the whole set: a mixed selection (a shift-click range over archived rows)
    /// never un-archives the rows that were already archived.
    pub fn archive_sessions(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {
        self.door_archive_sessions(&ids, cx);
        // Posted after the archive, so the Host runs it after: a card an archived worker left in needs_you stops holding a WIP slot.
        self.release_orphaned_leases(cx);
        self.selected_sessions.clear();
        cx.notify();
    }

    /// Deletes sessions for good: agent stopped, rows and slices dropped through `store::delete`
    /// (which forgets the save bookkeeping, so nothing re-seeds or resurrects them), and every
    /// in-memory trace gone: selection, Back/Forward history, caches and pending queues (ADR 0038).
    /// The rows leave the sidebar at once; the traces go when the Host has deleted (card #536).
    pub fn delete_sessions(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {
        self.door_delete_sessions(ids, cx, |this, deleted, _cx| this.forget_deleted(deleted));
    }

    /// The window's own traces of sessions the Host deleted: navigation, caches and selection.
    pub(super) fn forget_deleted(&mut self, deleted: moe_host::sessions::Deleted) {
        let moe_host::sessions::Deleted { ids: drop_set, keys, .. } = deleted;
        let gone_keys: HashSet<&str> = keys.iter().map(String::as_str).collect();
        self.nav.forget(|e| matches!(e, Screen::Session(k) if gone_keys.contains(k.as_str())));
        self.save_nav();
        self.forget_session_caches(&drop_set);
        drop_selection(&mut self.selected_sessions, &mut self.last_selected_session, &drop_set);
    }

    // ---- user actions -------------------------------------------------------

    pub fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(Screen::NewChat, cx);
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn select(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(key) = self.sessions().get(id).map(|s| s.key().to_string()) {
            self.navigate(Screen::Session(key), cx);
        }
    }

    /// Opens a session without touching the back/forward history.
    pub(super) fn show(&mut self, id: u64, cx: &mut Context<Self>) {
        self.board = None;
        self.create = None;
        self.door_set_current(Some(id));
        self.ensure_loaded(id, cx);
        if let Some(cwd) = self.sessions().get(id).map(|s| s.cwd().to_path_buf()) {
            self.refresh_git(cwd, cx);
        }
        self.door_emit_focus(id);
        self.jump_to_latest(cx);
    }

    /// Drag-reorder in the sidebar: puts `moved` right before `before`, and remembers it.
    pub fn move_session(&mut self, moved: u64, before: u64, cx: &mut Context<Self>) {
        self.door_move_session(moved, before);
        cx.notify();
    }

    pub fn create_session(&mut self, agent: AgentKind, cwd: PathBuf, parent: Option<u64>, cx: &mut Context<Self>) -> u64 {
        let branch = git_branch(&cwd);
        let id = self.create_background_session(agent, cwd, parent, branch, cx);
        if parent.is_none() {
            let (model, effort) = (self.new_model.take(), self.new_effort.take());
            self.post_edit(id, SessionEdit::SetChoice { model, effort });
            if let Some(key) = self.sessions().get(id).map(|s| s.key().to_string()) {
                let at = self.current_screen();
                self.nav.record(&at, Screen::Session(key));
            }
            self.door_set_current(Some(id));
            self.board = None;
            self.save_nav();
        }
        id
    }

    /// A session the Host made for `start_session` (card #561): a request from no session (the user's own) shows and selects it, as
    /// [`Self::create_session`] does for the window's own; one from an agent leaves the view where it is.
    pub fn show_started_session(&mut self, id: u64, from: Option<u64>, cx: &mut Context<Self>) {
        if from.is_none() {
            let (model, effort) = (self.new_model.take(), self.new_effort.take());
            self.post_edit(id, SessionEdit::SetChoice { model, effort });
            if let Some(key) = self.sessions().get(id).map(|s| s.key().to_string()) {
                let at = self.current_screen();
                self.nav.record(&at, Screen::Session(key));
            }
            self.door_set_current(Some(id));
            self.board = None;
            self.save_nav();
        }
        cx.notify();
    }

    /// A session the window starts and needs an id for at once (`create_session`: the user's chat, the orchestrator). The ones Moe starts on its own are
    /// the Host's, with no window: the worker's (`Host::spawn_worker`, card #533) and the reviewer's (`Host::spawn_reviewer`, card #534).
    /// `branch` is the branch the session works on, known by the caller (a card's branch): reading it
    /// here would run git on the main thread.
    pub fn create_background_session(&mut self, agent: AgentKind, cwd: PathBuf, parent: Option<u64>, branch: Option<String>, cx: &mut Context<Self>) -> u64 {
        // The user's worktrees are listed under their project, not as projects of their own
        // (add_project already skips workers' worktrees, which `worktrees` may not know yet).
        let in_worktree = self.door_in_worktree(&cwd);
        if !in_worktree {
            self.add_project(cwd.clone(), cx);
        }
        // Workers and reviewers too: an agent Moe starts works in the mode the user chose.
        let (level, mode) = (self.level, self.new_perm_mode.clone());
        let id = self.door_insert_session(agent, cwd, parent, branch, level, &mode, cx);
        cx.notify();
        id
    }

    /// /clear, on the Host (`Host::clear_session`): the conversation, the agent and an orchestrator's fresh start. The window forgets its caches.
    pub fn clear_session(&mut self, id: u64, cx: &mut Context<Self>) {
        let cleared = self.hcall_async("clear_session", move |host| host.clear_session(id));
        cx.spawn(async move |this, cx| {
            if cleared.await != Some(true) {
                return;
            }
            this.update(cx, |this, cx| {
                this.open.retain(|(sid, _)| *sid != id);
                this.forget_session_caches(&HashSet::from([id]));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[u64]) -> HashSet<u64> {
        ids.iter().copied().collect()
    }

    #[test]
    fn deleting_takes_the_session_out_of_the_selection_and_the_anchor() {
        let mut sel = set(&[1, 2, 3]);
        let mut anchor = Some(2);
        drop_selection(&mut sel, &mut anchor, &set(&[2, 9]));
        assert_eq!(sel, set(&[1, 3]), "N selected no longer counts the deleted one");
        assert_eq!(anchor, None);
        let mut keep = Some(1);
        drop_selection(&mut sel, &mut keep, &set(&[3]));
        assert_eq!((sel, keep), (set(&[1]), Some(1)));
    }
}
