use std::collections::HashSet;
use std::path::PathBuf;

use gpui::{ClipboardItem, Context, Window};
use moe_ui::nav::Screen;
use moe_acp::AgentKind;
use moe_plugins::wit;
use moe_core::Item;

use crate::session::{Session, git_branch};
use super::*;

pub(super) fn fork_preamble(s: &Session) -> String {
    format!("This conversation continues an earlier one (forked). Here is that conversation for context:

{}", transcript_markdown(s))
}

/// User and agent messages as Markdown (tools summarized by title).
pub fn transcript_markdown(s: &Session) -> String {
    let mut out = format!("# {}

", s.display_title());
    for it in &s.t.items {
        match it {
            Item::User { text, .. } => out.push_str(&format!("**You:** {text}

")),
            Item::Agent { text, .. } => out.push_str(&format!("{text}

")),
            Item::Tool(t) => out.push_str(&format!("- {}
", t.title)),
            _ => {}
        }
    }
    out
}

/// Fills the composer and leaves the caret after the text (multi-line `set_value` puts it at 0).
pub fn fill_composer(st: &mut TextareaState, text: String, window: &mut Window, cx: &mut Context<TextareaState>) {
    let end = text.len();
    st.set_value(text, window, cx);
    st.set_selected_range(end..end, cx);
    st.focus(window, cx);
}

pub use crate::session::stop_agent;

/// What a bulk archive sets: archived, unless every session in the set already is (then it unarchives).
pub fn archive_target(archived: impl Iterator<Item = bool>) -> bool {
    !archived.fold(None, |all: Option<bool>, a| Some(all.unwrap_or(true) && a)).unwrap_or(false)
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
        match (&self.board, self.host.current.and_then(|id| self.host.session(id))) {
            (Some(p), _) => Screen::Board(p.clone()),
            (None, Some(s)) => Screen::Session(s.key.clone()),
            (None, None) => Screen::NewChat,
        }
    }

    /// A history entry still worth going to: a session that exists, any board, the new chat.
    fn screen_is_live(&self, screen: &Screen) -> bool {
        match screen {
            Screen::Session(key) => self.host.sessions.iter().any(|s| &s.key == key),
            Screen::Board(_) | Screen::NewChat => true,
        }
    }

    pub fn can_go(&self, back: bool) -> bool {
        self.nav.can_go(back, |e| self.screen_is_live(e))
    }

    /// ⌘[ / ⌘] and the toolbar ‹ ›: moves along the history without adding to it.
    pub fn go(&mut self, back: bool, cx: &mut Context<Self>) {
        let live: HashSet<String> = self.host.sessions.iter().map(|s| s.key.clone()).collect();
        let Some(screen) = self.nav.go(back, |e| !matches!(e, Screen::Session(k) if !live.contains(k))) else { return };
        self.save_nav();
        self.show_screen(&screen, cx);
    }

    /// The one way to change the screen (card #450): records it in the history, then shows it. Sidebar clicks,
    /// search hits, card links, notifications, the board and "new chat" all come here.
    pub fn navigate(&mut self, to: Screen, cx: &mut Context<Self>) {
        let at = self.current_screen();
        self.nav.record(&at, to.clone());
        self.save_nav();
        self.show_screen(&to, cx);
    }

    /// Writes the history to the settings (it is small: at most 100 lines).
    pub(crate) fn save_nav(&self) {
        crate::store::set_setting("nav history", NAV_KEY, &self.nav.encode());
    }

    /// Shows a screen without touching the history.
    fn show_screen(&mut self, screen: &Screen, cx: &mut Context<Self>) {
        match screen {
            Screen::Session(key) => {
                if let Some(id) = self.host.sessions.iter().find(|s| &s.key == key).map(|s| s.id) {
                    self.show(id, cx);
                }
            }
            Screen::Board(project) => self.show_board(project.clone(), cx),
            Screen::NewChat => {
                self.host.current = None;
                self.board = None;
                cx.notify();
            }
        }
    }

    /// Every changed session to the database on quit or restart: rows in one transaction, loaded
    /// transcripts after them (card #333). Returns what was queued. Called once per quit by
    /// `save_sessions`: a restart tool or autopilot must not save first (card #335), or a session
    /// that changed in between is saved twice.
    pub fn save_all(&self) -> crate::store::QuitStats {
        let parents: Vec<Option<String>> = self.host.sessions.iter().map(|s| s.parent.and_then(|p| self.host.sessions.iter().find(|x| x.id == p)).map(|p| p.key.clone())).collect();
        let list: Vec<(&crate::session::Session, Option<&str>)> = self.host.sessions.iter().zip(&parents).map(|(s, p)| (s, p.as_deref())).collect();
        crate::store::save_dirty(&list)
    }

    pub fn save(&self, sid: u64) {
        let _g = crate::slow::guard("save");
        if let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) {
            let parent = s.parent.and_then(|p| self.host.sessions.iter().find(|x| x.id == p)).map(|p| p.key.clone());
            crate::store::save(s, parent.as_deref());
        }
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
        if let Some(s) = self.session_mut(id)
            && !v.is_empty()
        {
            tracing::info!(id, title = %v, "session renamed");
            s.title = v;
            s.t.title = None;
            s.title_locked = true;
        }
        self.save(id);
        cx.notify();
    }

    /// A new session in the same place with the conversation so far as its context.
    pub fn fork(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.cur() else { return };
        let (agent, cwd, items, title) = (s.agent, s.cwd.clone(), s.t.items.clone(), s.display_title().to_string());
        let id = self.create_session(agent, cwd, None, cx);
        if let Some(n) = self.session_mut(id) {
            n.title = format!("{title} (fork)");
            n.t.items = items;
            n.fork_context = true;
        }
        self.select(id, cx);
    }

    /// A new session with the conversation up to (and including) message `idx`.
    pub fn fork_at(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) else { return };
        let (agent, cwd, title) = (s.agent, s.cwd.clone(), s.display_title().to_string());
        let items: Vec<Item> = s.t.items[..=idx.min(s.t.items.len().saturating_sub(1))].to_vec();
        let id = self.create_session(agent, cwd, None, cx);
        if let Some(n) = self.session_mut(id) {
            n.title = format!("{title} (fork)");
            n.t.items = items;
            n.fork_context = true;
        }
        tracing::info!(from = sid, idx, to = id, "forked at message");
        self.select(id, cx);
    }

    /// Sends user message `idx` again as a new turn.
    pub fn retry(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        let Some(Item::User { text, images, .. }) = self.host.sessions.iter().find(|s| s.id == sid).and_then(|s| s.t.items.get(idx)).cloned() else { return };
        if self.host.sessions.iter().any(|s| s.id == sid && s.running) {
            return;
        }
        self.send_user(sid, text, images, cx);
    }

    /// Puts user message `idx` back in the composer to edit and resend.
    pub fn edit_message(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Item::User { text, images, .. }) = self.host.sessions.iter().find(|s| s.id == sid).and_then(|s| s.t.items.get(idx)).cloned() else { return };
        self.restore_attachments(images, true);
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

        let Some((cwd, key, excerpt)) = self.host.sessions.iter().find(|s| s.id == sid).and_then(|s| {
            let Item::User { text, .. } = s.t.items.get(idx)? else { return None };
            let line = text.lines().next().unwrap_or_default().chars().take(90).collect::<String>();
            Some((s.cwd.clone(), s.key.clone(), line))
        }) else {
            return;
        };
        let ckpt = crate::checkpoint::ref_name(&key, idx);
        let has_ckpt = crate::checkpoint::exists(&cwd, &ckpt);
        let title = self.i18n.t("rewind-title");
        let body = if has_ckpt { self.i18n.t("rewind-body-files") } else { self.i18n.t("rewind-body-chat") };
        let lbl_both = self.i18n.t("rewind-both");
        let lbl_chat = self.i18n.t("rewind-chat-only");
        let lbl_cancel = self.i18n.t("rewind-cancel");
        let moe = cx.entity();

        window.open_dialog(cx, move |d, _, _| {
            let (m1, m2) = (moe.clone(), moe.clone());
            let (b_txt, exc, l_both, l_chat, l_cancel) = (body.clone(), excerpt.clone(), lbl_both.clone(), lbl_chat.clone(), lbl_cancel.clone());
            d.title(title.clone()).w(gpui::px(440.)).child(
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
                    ),
            )
        });
    }

    /// Rewinds session `sid` to user message `idx`, optionally restoring worktree files from its
    /// hidden checkpoint ref after saving a pre-rewind safety backup (ADR 0020).
    pub fn perform_rewind(&mut self, sid: u64, idx: usize, restore_files: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((cwd, key, text, images, was_running)) = self.host.sessions.iter().find(|s| s.id == sid).and_then(|s| {
            let Item::User { text, images, .. } = s.t.items.get(idx)? else { return None };
            Some((s.cwd.clone(), s.key.clone(), text.clone(), images.clone(), s.running))
        }) else {
            return;
        };
        if was_running {
            self.cancel_turn(sid, cx);
        }
        if restore_files {
            let target_ref = crate::checkpoint::ref_name(&key, idx);
            let backup_ref = crate::checkpoint::backup_ref_name(&key, moe_db::now() as u64);
            match crate::checkpoint::restore(&cwd, &target_ref, &backup_ref) {
                Ok(rep) => tracing::info!(sid, idx, backup = %rep.backup_ref, removed = rep.removed_files, "worktree rewound to checkpoint"),
                Err(e) => tracing::warn!(sid, idx, error = %e, "file checkpoint restore failed; rewinding conversation only"),
            }
            self.panels.changes = None;
            self.panels.change_open = None;
        }
        if let Some(s) = self.session_mut(sid) {
            s.halt_agent();
            s.t.resume = None;
            s.t.items.truncate(idx);
            s.fork_context = !s.t.items.is_empty();
        }
        self.list_key = None;
        self.save(sid);
        self.restore_attachments(images, true);
        self.composer.update(cx, |st, cx| {
            fill_composer(st, text, window, cx);
        });
        cx.notify();
    }

    /// The conversation as Markdown on the clipboard.
    pub fn share(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.cur() else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(transcript_markdown(s)));
    }

    /// Stops a session's agent and its process tree without archiving it: the next message
    /// resumes it. The Task Manager's "Stop session".
    pub fn stop_session_agent(&mut self, sid: u64, cx: &mut Context<Self>) {
        tracing::info!(sid, "session stopped from the Task Manager");
        if let Some(s) = self.session_mut(sid) {
            s.halt_agent();
        }
        self.save(sid);
        cx.notify();
    }

    /// The current session: archive it, or unarchive it when it already is.
    pub fn archive(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.host.current else { return };
        self.archive_via_client(vec![id], cx);
    }

    pub fn delete_current(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.host.current else { return };
        self.delete_sessions(vec![id], cx);
    }

    pub fn cur(&self) -> Option<&Session> {
        self.host.current.and_then(|id| self.host.sessions.iter().find(|s| s.id == id))
    }

    pub fn session_mut(&mut self, id: u64) -> Option<&mut Session> {
        self.host.sessions.iter_mut().find(|s| s.id == id)
    }

    pub fn toggle_open(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        if !self.open.remove(&(sid, idx)) {
            self.open.insert((sid, idx));
        }
        // The chat list caches row heights: an expanded row drawn at its old height overlaps the next ones.
        if self.host.current == Some(sid) {
            self.list.remeasure();
        }
        cx.notify();
    }

    /// Sidebar click with multi-select: Cmd/Ctrl+Click toggles, Shift+Click selects a range, plain click opens.
    pub fn click_session(&mut self, id: u64, modifiers: gpui::Modifiers, visible: &[u64], cx: &mut Context<Self>) {
        if modifiers.platform || modifiers.control {
            if self.selected_sessions.is_empty()
                && let Some(cur) = self.host.current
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
            let anchor = self.last_selected_session.or(self.host.current).unwrap_or(id);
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
        let target = archive_target(self.host.sessions.iter().filter(|s| ids.contains(&s.id)).map(|s| s.archived));
        for id in &ids {
            if let Some(s) = self.session_mut(*id) {
                s.archived = target;
                moe_host::orchestra::leases::note_manual_archive(&s.key, target);
                // An archived session needs no running agent; unarchiving resumes it on demand.
                if target {
                    s.halt_agent();
                }
            }
            self.save(*id);
            // After the save: it refills the cache entry that an archived session no longer needs.
            if let Some(s) = self.session_mut(*id).filter(|s| s.archived) {
                crate::store::release_memory(&s.key);
            }
            if self.host.current == Some(*id) {
                self.host.current = None;
            }
        }
        self.selected_sessions.clear();
        self.release_orphaned_leases(cx);
        cx.notify();
    }

    /// Deletes sessions for good: agent stopped, rows and slices dropped through `store::delete`
    /// (which forgets the save bookkeeping, so nothing re-seeds or resurrects them), and every
    /// in-memory trace gone: selection, Back/Forward history, caches and pending queues (ADR 0038).
    pub fn delete_sessions(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {
        for id in &ids {
            if let Some(s) = self.host.sessions.iter_mut().find(|s| s.id == *id) {
                if let (Some(c), Some(a)) = (&s.client, &s.acp_id) {
                    c.cancel(a);
                }
                s.halt_agent();
                crate::store::delete(&s.key);
            }
            tracing::info!(id, "session deleted");
        }
        let drop_set: HashSet<u64> = ids.into_iter().collect();
        let dropped_keys: Vec<String> = self.host.sessions.iter().filter(|s| drop_set.contains(&s.id)).map(|s| s.key.clone()).collect();
        self.host.sessions.retain(|s| !drop_set.contains(&s.id));
        let gone_keys: HashSet<&str> = dropped_keys.iter().map(String::as_str).collect();
        self.nav.forget(|e| matches!(e, Screen::Session(k) if gone_keys.contains(k.as_str())));
        self.save_nav();
        self.forget_session_caches(&drop_set);
        self.host.coord_queue.retain(|id, _| !drop_set.contains(id));
        self.host.coord_later.retain(|id, _| !drop_set.contains(id));
        self.persist_pending();
        if self.host.current.is_some_and(|c| drop_set.contains(&c)) {
            self.host.current = None;
        }
        drop_selection(&mut self.selected_sessions, &mut self.last_selected_session, &drop_set);
        cx.notify();
    }

    // ---- user actions -------------------------------------------------------

    pub fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(Screen::NewChat, cx);
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn select(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(key) = self.host.session(id).map(|s| s.key.clone()) {
            self.navigate(Screen::Session(key), cx);
        }
    }

    /// Opens a session without touching the back/forward history.
    fn show(&mut self, id: u64, cx: &mut Context<Self>) {
        self.board = None;
        self.host.current = Some(id);
        self.ensure_loaded(id, cx);
        if let Some(cwd) = self.host.sessions.iter().find(|s| s.id == id).map(|s| s.cwd.clone()) {
            self.refresh_git(cwd, cx);
        }
        if let Some(s) = self.host.sessions.iter().find(|s| s.id == id) {
            self.host.plugins.emit(wit::Event::Focus(wit_session(s)));
        }
        self.jump_to_latest(cx);
    }

    /// Drag-reorder in the sidebar: puts `moved` right before `before`, and remembers it.
    pub fn move_session(&mut self, moved: u64, before: u64, cx: &mut Context<Self>) {
        if moved == before {
            return;
        }
        let Some(from) = self.host.sessions.iter().position(|s| s.id == moved) else { return };
        let s = self.host.sessions.remove(from);
        let to = self.host.sessions.iter().position(|s| s.id == before).unwrap_or(self.host.sessions.len());
        self.host.sessions.insert(to, s);
        tracing::info!(moved, before, "session reordered");
        crate::store::set_order(&self.host.sessions.iter().map(|s| s.key.clone()).collect::<Vec<_>>());
        cx.notify();
    }

    pub fn create_session(&mut self, agent: AgentKind, cwd: PathBuf, parent: Option<u64>, cx: &mut Context<Self>) -> u64 {
        let branch = git_branch(&cwd);
        let id = self.create_background_session(agent, cwd, parent, branch, cx);
        if parent.is_none() {
            let (model, effort) = (self.new_model.take(), self.new_effort.take());
            if let Some(s) = self.session_mut(id) {
                s.model = model;
                s.effort = effort;
            }
            if let Some(key) = self.host.session(id).map(|s| s.key.clone()) {
                let at = self.current_screen();
                self.nav.record(&at, Screen::Session(key));
                self.save_nav();
            }
            self.host.current = Some(id);
            self.board = None;
        }
        id
    }

    /// A session Moe starts on its own (worker, reviewer): it neither takes the screen nor the
    /// model the user is picking in the composer.
    /// `branch` is the branch the session works on, known by the caller (a card's branch): reading it
    /// here would run git on the main thread.
    pub fn create_background_session(&mut self, agent: AgentKind, cwd: PathBuf, parent: Option<u64>, branch: Option<String>, cx: &mut Context<Self>) -> u64 {
        let id = self.host.next_id;
        self.host.next_id += 1;
        // The user's worktrees are listed under their project, not as projects of their own
        // (add_project already skips workers' worktrees, which `worktrees` may not know yet).
        let in_worktree = self.worktrees.values().flatten().any(|w| w.path == cwd);
        if !in_worktree {
            self.add_project(cwd.clone(), cx);
        }
        let mut s = Session::new(id, agent, cwd, self.level);
        s.parent = parent;
        s.branch_name = branch;
        // Workers and reviewers too: an agent Moe starts works in the mode the user chose.
        s.perm_mode.clone_from(&self.new_perm_mode);
        tracing::info!(id, agent = agent.code(), cwd = %s.cwd.display(), ?parent, "session created");
        self.host.sessions.insert(0, s);
        cx.notify();
        id
    }

    /// /clear: empties the conversation and stops the agent. An orchestrator starts over
    /// with fresh instructions and the current board, sent with the next message.
    pub fn clear_session(&mut self, id: u64, cx: &mut Context<Self>) {
        let coordinator = self.host.sessions.iter().find(|s| s.id == id).is_some_and(|s| s.role == "coordinator");
        let instructions = coordinator.then(|| {
            let cwd = self.host.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.cwd.clone());
            crate::orchestra::coordinator_prompt(&cwd, &crate::orchestra::cards_json(&Self::board_cards(&cwd), &self.host.sessions))
        });
        let Some(s) = self.session_mut(id) else { return };
        s.halt_agent();
        s.idle_compacting = false;
        s.idle_compacted_at = None;
        s.queue.clear();
        s.queued.clear();
        s.last_seq = 0;
        s.t = moe_core::Transcript::default();
        if let Some(text) = instructions {
            s.t.items.push(Item::User { text: text.clone(), images: vec![], at: moe_db::now() as u64, system: Some("orchestrator".into()) });
            s.preamble = Some(text);
        }
        self.host.coord_queue.remove(&id);
        self.host.coord_later.remove(&id);
        self.persist_pending();
        self.open.retain(|(sid, _)| *sid != id);
        tracing::info!(id, coordinator, "session cleared");
        self.forget_session_caches(&HashSet::from([id]));
        self.save(id);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[u64]) -> HashSet<u64> {
        ids.iter().copied().collect()
    }

    /// Card #294: a shift-click range over archived and live rows archives all of them.
    #[test]
    fn a_mixed_selection_archives_everything_and_only_a_full_one_unarchives() {
        assert!(archive_target([true, false, true].into_iter()), "mixed: archive all, never un-archive the archived ones");
        assert!(archive_target([false, false].into_iter()));
        assert!(!archive_target([true, true].into_iter()), "every row archived: unarchive");
        assert!(archive_target([false].into_iter()));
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
