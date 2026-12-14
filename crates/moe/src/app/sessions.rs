use std::collections::HashSet;
use std::path::PathBuf;

use gpui::{ClipboardItem, Context, Window};
use moe_ui::nav::Screen;
use moe_acp::AgentKind;
use moe_core::Item;

use moe_host::session::{Session, git_branch};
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
    fn screen_is_live(&self, screen: &Screen) -> bool {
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
    pub(crate) fn save_nav(&self) {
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

    /// Sends user message `idx` again as a new turn.
    pub fn retry(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        let Some(Item::User { text, images, files, .. }) = self.sessions().get(sid).and_then(|s| s.transcript().items.get(idx)).cloned() else { return };
        if self.sessions().get(sid).is_some_and(moe_proto::SessionRead::running) {
            return;
        }
        self.send_user_files(sid, text, images, files, cx);
    }

    /// Puts user message `idx` back in the composer to edit and resend.
    pub fn edit_message(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Item::User { text, images, files, .. }) = self.sessions().get(sid).and_then(|s| s.transcript().items.get(idx)).cloned() else { return };
        self.restore_attachments(images, true);
        self.files = files;
        self.composer.update(cx, |st, cx| {
            fill_composer(st, text, window, cx);
        });
        cx.notify();
    }

    /// Opens a confirmation dialog to rewind the conversation (and optionally files) to user message `idx` (ADR 0020).
    pub fn open_rewind_dialog(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::prelude::*;
        use gpui::component::WindowExt as _;
        use gpui::component::button::{Button, ButtonVariants as _};
        use gpui::component::{Sizable as _, h_flex, v_flex};

        let Some((cwd, key, excerpt)) = self.sessions().get(sid).and_then(|s| {
            let Item::User { text, .. } = s.transcript().items.get(idx)? else { return None };
            let line = text.lines().next().unwrap_or_default().chars().take(90).collect::<String>();
            Some((s.cwd().to_path_buf(), s.key().to_string(), line))
        }) else {
            return;
        };
        let ckpt = moe_host::checkpoint::ref_name(&key, idx);
        let has_ckpt = moe_host::checkpoint::exists(&cwd, &ckpt);
        let title = self.i18n.t("rewind-title");
        let body = if has_ckpt { self.i18n.t("rewind-body-files") } else { self.i18n.t("rewind-body-chat") };
        let lbl_both = self.i18n.t("rewind-both");
        let lbl_chat = self.i18n.t("rewind-chat-only");
        let lbl_cancel = self.i18n.t("rewind-cancel");
        let moe = cx.entity();

        crate::view::open_dialog_with(window, cx, move |d, _, cx| {
            let (m1, m2) = (moe.clone(), moe.clone());
            let (b_txt, exc, l_both, l_chat, l_cancel) = (body.clone(), excerpt.clone(), lbl_both.clone(), lbl_chat.clone(), lbl_cancel.clone());
            d.title(title.clone()).w(gpui::px(440.)).child(crate::view::dialog_body(
                v_flex()
                    .gap(gpui::px(12.))
                    .child(gpui::div().text_size(gpui::px(13.)).child(b_txt))
                    .child(
                        gpui::div()
                            .px(gpui::px(10.))
                            .py(gpui::px(6.))
                            .rounded(gpui::px(6.))
                            .text_size(gpui::px(12.))
                            .child(format!("“{exc}”")),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(gpui::px(8.))
                            .child(
                                Button::new("rewind-cancel")
                                    .ghost()
                                    .small()
                                    .label(l_cancel)
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                Button::new("rewind-chat")
                                    .small()
                                    .label(l_chat)
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        m1.update(cx, |this, cx| this.perform_rewind(sid, idx, false, window, cx));
                                    }),
                            )
                            .when(has_ckpt, |row| {
                                row.child(
                                    Button::new("rewind-both")
                                        .primary()
                                        .small()
                                        .label(l_both)
                                        .on_click(move |_, window, cx| {
                                            window.close_dialog(cx);
                                            m2.update(cx, |this, cx| this.perform_rewind(sid, idx, true, window, cx));
                                        }),
                                )
                            }),
                    ), cx))
        });
    }

    /// Rewinds session `sid` to user message `idx`, optionally restoring worktree files from its
    /// hidden checkpoint ref after saving a pre-rewind safety backup (ADR 0020).
    pub fn perform_rewind(&mut self, sid: u64, idx: usize, restore_files: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((cwd, key, text, images, files, was_running)) = self.sessions().get(sid).and_then(|s| {
            let Item::User { text, images, files, .. } = s.transcript().items.get(idx)? else { return None };
            Some((s.cwd().to_path_buf(), s.key().to_string(), text.clone(), images.clone(), files.clone(), s.running()))
        }) else {
            return;
        };
        if was_running {
            self.cancel_turn(sid, cx);
        }
        if restore_files {
            let target_ref = moe_host::checkpoint::ref_name(&key, idx);
            let backup_ref = moe_host::checkpoint::backup_ref_name(&key, moe_db::now() as u64);
            match moe_host::checkpoint::restore(&cwd, &target_ref, &backup_ref) {
                Ok(rep) => tracing::info!(sid, idx, backup = %rep.backup_ref, removed = rep.removed_files, "worktree rewound to checkpoint"),
                Err(e) => tracing::warn!(sid, idx, error = %e, "file checkpoint restore failed; rewinding conversation only"),
            }
            self.panels.changes = None;
            self.panels.change_open = None;
        }
        self.door_rewind_session(sid, idx);
        self.list_key = None;
        self.restore_attachments(images, true);
        self.files = files;
        self.composer.update(cx, |st, cx| {
            fill_composer(st, text, window, cx);
        });
        cx.notify();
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

    /// Collapses or expands the queued messages of a session (a write the composer asks for).
    pub fn toggle_queue_collapsed(&mut self, sid: u64, cx: &mut Context<Self>) {
        self.post_edit(sid, SessionEdit::ToggleQueueCollapsed);
        cx.notify();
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
        self.toggled.retain(|_, t| now.duration_since(*t) < moe_ui::motion::ENTER_WINDOW);
        self.toggled.insert((sid, idx), now);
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

    /// /clear: empties the conversation and stops the agent. An orchestrator starts over
    /// with fresh instructions and the current board, sent with the next message.
    pub fn clear_session(&mut self, id: u64, cx: &mut Context<Self>) {
        let coordinator = self.sessions().get(id).is_some_and(|s| s.role() == "coordinator");
        if !coordinator {
            self.clear_with(id, None, false, cx);
            return;
        }
        // The board is read on moe-io and the prompt is built on the Host; the session is cleared when both are here.
        let cwd = self.sessions().get(id).map_or_default(|s| s.cwd().to_path_buf());
        cx.spawn(async move |this, cx| {
            let p = cwd.clone();
            let cards = moe_host::store::call("coordinator cards", move |db| db.cards(Some(&moe_host::orchestra::project_key(&p)))).await.unwrap_or_default();
            let Ok(prompt) = this.update(cx, |this, _| this.door_coordinator_prompt(cwd, cards)) else { return };
            let Some(prompt) = prompt.await else { return };
            let _ = this.update(cx, |this, cx| this.clear_with(id, Some(prompt), true, cx));
        })
        .detach();
    }

    fn clear_with(&mut self, id: u64, instructions: Option<String>, coordinator: bool, cx: &mut Context<Self>) {
        let cleared = self.door_edit_async(id, SessionEdit::Clear { instructions });
        cx.spawn(async move |this, cx| {
            // None: the Host has no such session. What follows posts to the Host, after the clear in the mailbox's order.
            if cleared.await.is_none() {
                return;
            }
            this.update(cx, |this, cx| {
                this.door_forget_coord_notices(id);
                this.persist_pending();
                this.open.retain(|(sid, _)| *sid != id);
                tracing::info!(id, coordinator, "session cleared");
                this.forget_session_caches(&HashSet::from([id]));
                this.save(id);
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
