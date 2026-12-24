
use gpui::{Context, Window};

use moe_host::session::PendingMessage;
use moe_host::queue::{ChangeDone, QueuePlan};
use super::*;

impl Moe {
    /// Writes the queued messages and coordinator notices when they changed (ADR 0038); the host owns the rule.
    pub fn persist_pending(&mut self) {
        self.door_persist_pending();
    }

    /// Puts back what a previous run left pending, as the Host does at startup. Tests simulate a restart with it.
    #[cfg(test)]
    pub(super) fn restore_pending(&mut self) {
        self.with_host(move |h| {
            h.restore_pending();
        });
    }

    /// Sends what `restore_pending` brought back to the sessions that are idle.
    pub(super) fn deliver_restored(&mut self, cx: &mut Context<Self>) {
        self.door_flush_restored_coordinators();
        let ids: Vec<u64> = self.sessions().all().filter(|s| s.has_unsent()).map(moe_proto::SessionRead::id).collect();
        for sid in ids {
            self.send_queued(sid, cx);
        }
        self.persist_pending();
    }

    /// Sends the session's oldest local message once the agent is idle: one message to the Host, which decides which (see `Host::next_queued`),
    /// hands it over and saves (card #534).
    pub fn send_queued(&mut self, sid: u64, _cx: &mut Context<Self>) {
        self.door_send_queued(sid);
    }

    /// The Host steers the message and flushes the queue once the agent settled it (card #560); the shell only repaints.
    pub(super) fn steer(&mut self, sid: u64, mid: u64, now: bool, cx: &mut Context<Self>) {
        self.hpost("steer", move |host| host.steer(sid, mid, now));
        cx.notify();
    }

    pub fn queue_action(&mut self, sid: u64, mid: u64, action: moe_host::queue::QueueAction, window: &mut Window, cx: &mut Context<Self>) {
        let plan = self.door_edit_async(sid, SessionEdit::PlanQueueAction { mid, action });
        cx.spawn_in(window, async move |this, cx| {
            let Some(Edited::Plan(plan)) = plan.await else { return };
            this.update_in(cx, |this, window, cx| this.queue_planned(sid, mid, action, plan, window, cx)).ok();
        })
        .detach();
    }

    /// The Host planned what the queue action means: run it (the plan is the decision, this is the window and the agent).
    fn queue_planned(&mut self, sid: u64, mid: u64, action: moe_host::queue::QueueAction, plan: QueuePlan, window: &mut Window, cx: &mut Context<Self>) {
        match plan {
            QueuePlan::Nothing => return,
            QueuePlan::ChangeSteer { client, acp, generation, now } => {
                let rx = client.change_steer(&acp, mid, now);
                cx.spawn_in(window, async move |this, cx| {
                    let r = moe_acp::flat(rx.await);
                    let Ok(done) = this.update(cx, |this, _| this.door_edit_async(sid, SessionEdit::ChangeReply { generation, mid, action, reply: r })) else { return };
                    let Some(Edited::ChangeDone(done)) = done.await else { return };
                    this.update_in(cx, |this, window, cx| {
                        match done {
                            ChangeDone::Stale => return,
                            ChangeDone::Resent => this.send_queued(sid, cx),
                            ChangeDone::Applied { restore, flush } => {
                                if let Some(message) = restore {
                                    this.restore_message(message, window, cx);
                                }
                                if flush {
                                    this.send_queued(sid, cx);
                                }
                            }
                            ChangeDone::Failed { take_back } => {
                                window.push_notification(this.i18n.t(if take_back { "queue-take-back-failed" } else { "queue-change-failed" }), cx);
                            }
                        }
                        cx.notify();
                    }).ok();
                }).detach();
            }
            QueuePlan::Steer => self.steer(sid, mid, true, cx),
            QueuePlan::CancelTurn => self.cancel_turn(sid, cx),
            QueuePlan::Flush => self.send_queued(sid, cx),
            QueuePlan::Removed(restore) => {
                if let Some(message) = restore {
                    self.restore_message(message, window, cx);
                }
            }
        }
        self.persist_pending();
        cx.notify();
    }

    fn restore_message(&mut self, message: PendingMessage, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.composer.read(cx).value().to_string();
        let text = [message.text, draft].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        self.restore_attachments(message.images, false);
        self.files.extend(message.files);
        self.composer.update(cx, |s, cx| {
            crate::app::fill_composer(s, text, window, cx);
        });
    }

    pub fn jump_to_latest(&mut self, cx: &mut Context<Self>) {
        self.ui.follow = true;
        self.list.set_follow_mode(gpui::FollowMode::Tail);
        cx.notify();
    }
}

impl moe_ui::shell::ShellActions for Moe {
    fn task_cancel(&mut self, id: &str, cx: &mut Context<Self>) {
        self.task_cancel_now(id, cx);
    }

    fn task_open_terminal(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.task_open_terminal_now(id, window, cx);
    }

    fn reveal_item(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        // The list shows the open session only; its rows are the ranges of `chat_rows`.
        let Some(row) = self.cur().filter(|s| s.id == sid).and_then(|s| self.chat_rows(s).iter().position(|&(a, b)| (a..b).contains(&idx))) else { return };
        self.ui.follow = false;
        self.list.scroll_to_reveal_item(row);
        cx.notify();
    }

    fn ui_mut(&mut self) -> &mut moe_ui::ui::Ui {
        &mut self.ui
    }

    fn browser_prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        Moe::local_browser_prepare(self, window, cx)
    }

    fn browser_nav(&mut self, to: moe_ui::browser::BrowserNav) {
        Moe::local_browser_nav(self, to);
    }

    fn browser_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::toggle_web_pick(self, window, cx);
    }

    fn browser_place(&mut self, bounds: gpui::Bounds<gpui::Pixels>) {
        Moe::local_browser_place(self, bounds);
    }

    fn res_start(&mut self, cx: &mut Context<Self>) {
        Moe::local_res_start(self, cx);
    }

    fn res_measure(&mut self, cx: &mut Context<Self>) {
        Moe::local_res_measure(self, cx);
    }

    fn res_measure_builds(&mut self, cx: &mut Context<Self>) {
        Moe::local_res_measure_builds(self, cx);
    }

    fn res_kill(&mut self, owner: &str, procs: Vec<(u32, String)>, cx: &mut Context<Self>) {
        Moe::local_res_kill(self, owner, procs, cx);
    }

    fn res_stop_session(&mut self, sid: u64, cx: &mut Context<Self>) {
        Moe::stop_session_agent(self, sid, cx);
    }

    fn res_remove_worktree(&mut self, wt: moe_ui::taskmgr::ResWt, window: &mut Window, cx: &mut Context<Self>) {
        Moe::local_res_remove_worktree(self, wt, window, cx);
    }

    fn layout_mut(&mut self, sid: u64) -> &mut moe_ui::tiles::Layout {
        Moe::layout_mut(self, sid)
    }

    fn save_layout(&mut self, sid: u64, force: bool) {
        Moe::save_layout(self, sid, force);
    }

    fn toggle_pane(&mut self, pane: moe_ui::tiles::Pane, window: &mut Window, cx: &mut Context<Self>) {
        Moe::toggle_pane(self, pane, window, cx);
    }

    fn place_pane(&mut self, sid: u64, pane: moe_ui::tiles::Pane, to: moe_ui::tiles::Placement, view: Option<(String, String)>, window: &mut Window, cx: &mut Context<Self>) {
        Moe::place_pane(self, sid, pane, to, view, window, cx);
    }

    fn show_plugin_view(&mut self, sid: u64, plugin: String, id: String, cx: &mut Context<Self>) {
        Moe::show_plugin_view(self, sid, plugin, id, cx);
    }

    fn toggle_plugin_view(&mut self, sid: u64, plugin: String, id: String, cx: &mut Context<Self>) {
        Moe::toggle_plugin_view(self, sid, plugin, id, cx);
    }

    fn hide_browser(&mut self) {
        Moe::hide_browser(self);
    }

    fn plugin_action(&mut self, plugin: &str, action: String) {
        Moe::plugin_action(self, plugin, action);
    }

    fn term_prepare(&mut self, sid: u64, rows: u16, cols: u16, cx: &mut Context<Self>) -> Result<(), String> {
        Moe::local_term_prepare(self, sid, rows, cols, cx)
    }

    fn term_select(&mut self, sid: u64, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        Moe::local_term_select(self, sid, id, window, cx);
    }

    fn term_key(&mut self, sid: u64, ev: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        Moe::local_term_key(self, sid, ev, cx);
    }

    fn set_tab(&mut self, to: moe_ui::tab::MainTab, cx: &mut Context<Self>) {
        Moe::set_tab(self, to, cx);
    }

    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::new_session(self, window, cx);
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        Moe::pick_folder(self, cx);
    }

    fn new_chat_with_bot(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {
        Moe::new_chat_with_bot(self, bot, window, cx);
    }

    fn toggle_archived(&mut self, cx: &mut Context<Self>) {
        Moe::toggle_archived(self, cx);
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::open_settings(self, window, cx);
    }

    fn click_session(&mut self, id: u64, modifiers: gpui::Modifiers, visible: &[u64], cx: &mut Context<Self>) {
        Moe::click_session(self, id, modifiers, visible, cx);
    }

    fn move_session(&mut self, moved: u64, before: u64, cx: &mut Context<Self>) {
        Moe::move_session(self, moved, before, cx);
    }

    fn select_project(&mut self, project: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        Moe::select_project(self, project, window, cx);
    }

    fn start_orchestrator(&mut self, project: std::path::PathBuf, cx: &mut Context<Self>) {
        Moe::start_orchestrator(self, project, cx);
    }

    fn toggle_project(&mut self, project: std::path::PathBuf, cx: &mut Context<Self>) {
        Moe::toggle_project(self, project, cx);
    }

    fn edit_layout(&mut self, op: moe_core::sidebar_layout::LayoutOp, cx: &mut Context<Self>) {
        self.door_edit_layout(op);
        self.save_settings();
        cx.notify();
    }

    fn new_in(&mut self, dir: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        Moe::new_in(self, dir, window, cx);
    }

    fn toggle_agents_open(&mut self, coordinator: u64, cx: &mut Context<Self>) {
        if !self.panels.agents_open.remove(&coordinator) {
            self.panels.agents_open.insert(coordinator);
        }
        cx.notify();
    }

    fn toggle_worktrees_shown(&mut self, project: std::path::PathBuf, cx: &mut Context<Self>) {
        if !self.show_worktrees.remove(&project) {
            self.show_worktrees.insert(project);
        }
        cx.notify();
    }

    fn archived_load_more(&mut self, max: f32, cx: &mut Context<Self>) {
        self.archived_load_guard = max;
        self.archived_pages += 1;
        cx.notify();
    }

    fn archive_via_client(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {
        Moe::archive_via_client(self, ids, cx);
    }

    fn delete_sessions(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {
        Moe::delete_sessions(self, ids, cx);
    }

    fn clear_session_selection(&mut self, cx: &mut Context<Self>) {
        Moe::clear_session_selection(self, cx);
    }

    fn open_search_hit(&mut self, sid: u64, query: String, window: &mut Window, cx: &mut Context<Self>) {
        Moe::open_search_hit(self, sid, query, window, cx);
    }

    fn session_menu(&self, sid: u64, bulk: Option<Vec<u64>>, cx: &Context<Self>) -> moe_ui::sidebar::MenuFn {
        match self.sessions().get(sid) {
            Some(s) => std::rc::Rc::new(Moe::session_menu(self, s, bulk, cx)),
            None => std::rc::Rc::new(|m, _, _| m),
        }
    }

    fn project_menu(&self, entity: gpui::Entity<Self>, project: &std::path::Path, has_coord: bool) -> moe_ui::sidebar::MenuFn {
        std::rc::Rc::new(Moe::project_menu(entity, project, has_coord))
    }

    fn changes_scope(&mut self, sid: u64) -> bool {
        Moe::changes_scope(self, sid)
    }

    fn changes_refresh(&mut self, sid: u64, open: Option<String>, cx: &mut Context<Self>) {
        Moe::changes_refresh(self, sid, open, cx);
    }

    fn run_git_action(&mut self, cwd: PathBuf, bin: &'static str, args: Vec<String>, ok_msg: String, clear_commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        Moe::run_git_action(self, cwd, bin, args, ok_msg, clear_commit, window, cx);
    }

    fn send_review(&mut self, sid: u64, text: String, cx: &mut Context<Self>) {
        Moe::send_review(self, sid, text, cx);
    }

    fn open_blast_radius(&mut self, cwd: PathBuf, files: Vec<(String, u64, u64)>, window: &mut Window, cx: &mut Context<Self>) {
        Moe::open_blast_radius(self, cwd, files, window, cx);
    }

    fn sync_open_session_mirror(&mut self, cx: &mut Context<Self>) {
        if self.session_client.is_some() {
            if let Some(key) = self.current_id().and_then(|id| self.sessions().get(id).map(|s| s.key().to_string())) {
                self.want_items.borrow_mut().insert(key); // the open conversation: its newest page is fetched now
            }
            self.sync_session_mirror(cx);
        }
    }

    fn ask_older(&mut self, sid: u64) -> bool {
        Moe::ask_older(self, sid)
    }

    fn recompute_chat_find(&mut self, jump_first: bool, cx: &mut Context<Self>) {
        Moe::recompute_chat_find(self, jump_first, cx);
    }

    fn apply_restore_scroll(&mut self, sid: u64, rows: &[(usize, usize)], items: usize) {
        Moe::apply_restore_scroll(self, sid, rows, items);
    }

    fn note_scroll(&mut self, key: &str, mark: moe_ui::last_view::ScrollMark, cx: &mut Context<Self>) {
        Moe::note_scroll(self, key, mark, cx);
    }

    fn queue_action(&mut self, sid: u64, mid: u64, op: moe_ui::shell::QueueOp, window: &mut Window, cx: &mut Context<Self>) {
        use moe_ui::shell::QueueOp;
        let action = match op {
            QueueOp::SendNow => moe_host::queue::QueueAction::SendNow,
            QueueOp::Edit => moe_host::queue::QueueAction::Edit,
            QueueOp::Remove => moe_host::queue::QueueAction::Remove,
        };
        Moe::queue_action(self, sid, mid, action, window, cx);
    }

    fn group_row(&self, sid: u64, idx: usize, p: &moe_ui::theme::Pal, cx: &mut Context<Self>) -> (gpui::AnyElement, bool) {
        self.ui.group_row(self, sid, idx, p, cx)
    }

    fn start_reply(&mut self, to: moe_ui::group_chat::ReplyTo, window: &mut Window, cx: &mut Context<Self>) {
        Moe::start_reply(self, to, window, cx);
    }

    fn cancel_reply(&mut self, cx: &mut Context<Self>) {
        self.reply_to = None;
        cx.notify();
    }

    fn open_participant_session(&mut self, sid: u64, project: &std::path::Path, cx: &mut Context<Self>) {
        Moe::open_participant_session(self, sid, project, cx);
    }

    fn fork_at(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        Moe::fork_at(self, sid, idx, cx);
    }

    fn retry(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        Moe::retry(self, sid, idx, cx);
    }

    fn edit_message(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        Moe::edit_message(self, sid, idx, window, cx);
    }

    fn perform_rewind(&mut self, sid: u64, idx: usize, restore_files: bool, window: &mut Window, cx: &mut Context<Self>) {
        Moe::perform_rewind(self, sid, idx, restore_files, window, cx);
    }

    fn rename_project(&mut self, project: &std::path::Path, name: &str, cx: &mut Context<Self>) {
        Moe::rename_project(self, project, name, cx);
    }

    fn pick_project_icon(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        Moe::pick_project_icon(self, project, cx);
    }

    fn set_project_icon(&mut self, project: &std::path::Path, icon: Option<PathBuf>, cx: &mut Context<Self>) {
        Moe::set_project_icon(self, project, icon, cx);
    }

    fn send_suggestion(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        Moe::send_suggestion(self, sid, idx, cx);
    }

    fn step_chat_find(&mut self, forward: bool, cx: &mut Context<Self>) {
        Moe::step_chat_find(self, forward, cx);
    }

    fn close_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::close_chat_find(self, window, cx);
    }

    fn jump_to_latest(&mut self, cx: &mut Context<Self>) {
        Moe::jump_to_latest(self, cx);
    }

    fn open_board(&mut self, project: std::path::PathBuf, cx: &mut Context<Self>) {
        Moe::open_board(self, project, cx);
    }

    fn open_create(&mut self, cx: &mut Context<Self>) {
        Moe::open_create(self, cx);
    }

    fn fill_composer(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
    }

    fn open_card_ref(&mut self, id: i64, cx: &mut Context<Self>) {
        Moe::open_card_ref(self, id, cx);
    }

    fn toggle_open(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        Moe::toggle_open(self, sid, idx, cx);
    }

    fn select_session(&mut self, id: u64, cx: &mut Context<Self>) {
        self.select(id, cx);
    }

    fn show_artifact(&mut self, sid: u64, id: String, version: Option<u32>, cx: &mut Context<Self>) {
        Moe::show_artifact(self, sid, id, version, cx);
    }

    fn design_open_ref(&mut self, meta: &moe_core::DesignMeta, window: &mut Window, cx: &mut Context<Self>) {
        Moe::design_open_ref(self, meta, window, cx);
    }

    fn card_tooltip(&self, id: i64) -> Option<Box<dyn FnOnce(&mut gpui::App) -> gpui::AnyView>> {
        self.card_tooltip_for(id)
    }

    // ---- The permission and question cards (card #682, A-5): each a line to what the old card called. ----
    fn ask_answer(&mut self, sid: u64, idx: usize, option: usize, cx: &mut Context<Self>) {
        self.answer_permission(sid, idx, option, cx);
    }

    fn ask_answer_rule(&mut self, sid: u64, idx: usize, verdict: moe_core::permrules::Verdict, cx: &mut Context<Self>) {
        self.answer_with_rule(sid, idx, verdict, cx);
    }

    fn ask_pick(&mut self, sid: u64, idx: usize, o: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_answer(sid, idx, o, window, cx);
    }

    fn ask_step(&mut self, sid: u64, idx: usize, step: moe_ui::ask::AskStep, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        use moe_host::edit::AskEdit;
        use moe_ui::ask::AskStep;
        let edit = match step {
            AskStep::Next => AskEdit::Next,
            AskStep::Skip => AskEdit::Skip,
            AskStep::Go(n) => AskEdit::Go(n),
            AskStep::Cursor { down } => AskEdit::Cursor { down },
        };
        if focus {
            self.ask_focused(sid, idx, window, cx, edit);
        } else {
            self.ask(sid, idx, window, cx, edit);
        }
    }

    fn ask_overrule(&mut self, sid: u64, text: String, cx: &mut Context<Self>) {
        self.send_user(sid, text, vec![], cx);
    }

    // ---- The composer (card #680, C-1): one block, each a line to what the old composer called. ----
    fn composer_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }

    fn composer_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop(window, cx);
    }

    fn composer_pick_images(&mut self, cx: &mut Context<Self>) {
        self.pick_images(cx);
    }

    fn composer_pick_folder(&mut self, cx: &mut Context<Self>) {
        self.pick_folder(cx);
    }

    fn composer_attach_paths(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        self.attach_paths(paths, cx);
    }

    fn composer_paste(&mut self, cx: &mut Context<Self>) -> bool {
        self.paste_image(cx)
    }

    fn composer_remove_image(&mut self, n: usize, cx: &mut Context<Self>) {
        if n < self.attachments.len() {
            self.attachments.remove(n);
        }
        cx.notify();
    }

    fn composer_remove_file(&mut self, n: usize, cx: &mut Context<Self>) {
        if n < self.files.len() {
            self.files.remove(n);
        }
        cx.notify();
    }

    fn composer_key(&mut self, key: moe_ui::composer::ComposerKey, window: &mut Window, cx: &mut Context<Self>) {
        use moe_ui::composer::ComposerKey as K;
        match key {
            K::Up => self.slash_key(cx, |t, cx| t.slash_move(-1, cx)),
            K::Down => self.slash_key(cx, |t, cx| t.slash_move(1, cx)),
            K::Escape => self.slash_key(cx, |t, cx| {
                t.ui.slash_open = false;
                cx.notify();
            }),
            K::Enter => {
                let sel = self.ui.slash_sel;
                self.slash_key(cx, |t, cx| t.slash_pick(sel, window, cx));
            }
            K::Tab => {
                let sel = self.ui.slash_sel;
                self.slash_key(cx, |t, cx| t.slash_pick(sel, window, cx));
                self.suggest_accept(window, cx); // no-op unless empty with no popup
            }
            K::Right => self.suggest_accept(window, cx),
        }
    }

    fn composer_slash_pick(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.slash_pick(n, window, cx);
    }

    fn composer_slash_close(&mut self, cx: &mut Context<Self>) {
        self.ui.slash_open = false;
        cx.notify();
    }

    fn composer_wake(&mut self, sid: u64, cx: &mut Context<Self>) {
        self.wake_now(sid, cx);
    }

    fn composer_set_agent(&mut self, code: &str, cx: &mut Context<Self>) {
        if let Some(a) = moe_acp::AgentKind::from_code(code) {
            self.set_agent(a, cx);
        }
    }

    fn composer_migrate(&mut self, sid: u64, code: &str, cx: &mut Context<Self>) {
        if let Some(a) = moe_acp::AgentKind::from_code(code) {
            self.migrate_session(sid, a, None, cx);
        }
    }

    fn composer_set_choice(&mut self, model: Option<String>, effort: Option<String>, cx: &mut Context<Self>) {
        self.set_choice(model, effort, cx);
    }

    fn composer_set_mode(&mut self, mode: String, cx: &mut Context<Self>) {
        self.set_perm_mode(mode, cx);
    }

    fn composer_ring_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.pop_set(crate::app::exits::Pop::Ctx, open, cx);
    }

    fn composer_pick_machine(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_machine(id, window, cx);
    }

    fn composer_pick_task_machine(&mut self, machine: Option<String>, cx: &mut Context<Self>) {
        moe_host::orchestra::set_environment(&self.composer_project(), machine.as_deref());
        cx.notify();
    }

    fn composer_add_machine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!("composer: add machine; opening Settings → Connections");
        self.open_settings_page(moe_ui::settings::PAGE_CONNECTIONS, window, cx);
    }

    fn create_example(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        Moe::create_example(self, key, window, cx);
    }

    fn create_see_plan(&mut self, cx: &mut Context<Self>) {
        Moe::create_see_plan(self, cx);
    }

    fn create_edit_idea(&mut self, cx: &mut Context<Self>) {
        Moe::create_edit_idea(self, cx);
    }

    fn create_change_parent(&mut self, cx: &mut Context<Self>) {
        Moe::create_change_parent(self, cx);
    }

    fn create_confirm(&mut self, cx: &mut Context<Self>) {
        Moe::create_confirm(self, cx);
    }

    fn new_project(&mut self, cx: &mut Context<Self>) {
        Moe::new_project(self, cx);
    }

    fn setup_act(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>) {
        Moe::setup_act(self, id, cx);
    }

    fn setup_stop(&mut self, cx: &mut Context<Self>) {
        Moe::setup_stop(self, cx);
    }

    fn setup_copy(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>) {
        Moe::setup_copy(self, id, cx);
    }

    fn setup_confirm(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>) {
        Moe::setup_confirm(self, id, cx);
    }

    fn create_open_board(&mut self, cx: &mut Context<Self>) {
        Moe::create_open_board(self, cx);
    }

    fn board_open_orchestrator(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        match self.coordinator(&project) {
            Some(id) => self.select(id, cx),
            None => {
                self.start_orchestrator(project, cx);
            }
        }
    }

    fn board_act(&mut self, project: &std::path::Path, act: moe_ui::board::BoardAct, cx: &mut Context<Self>) {
        self.run_board_act(project, act, cx);
    }

    fn board_move_card(&mut self, id: i64, lane: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.move_card_via_client(id, lane, cx)
    }

    fn host_request(&mut self, cmd: moe_proto::Command, cx: &mut Context<Self>) -> gpui::Task<Result<moe_proto::Reply, moe_proto::ProtoError>> {
        let host = self.host.clone();
        cx.spawn(async move |_, _| moe_host::client_board::board_command(&host, &cmd).await)
    }

    fn open_autopilot_dialog(&mut self, project: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let (entity, title) = (cx.entity(), self.i18n.t("autopilot-settings-title"));
        moe_ui::autopilot_dialog::open(window, cx, entity, project, title);
    }

    fn watcher_toggle_panel(&mut self, cx: &mut Context<Self>) {
        self.toggle_watcher_panel(cx);
    }

    fn watcher_pause(&mut self, id: String, paused: bool, cx: &mut Context<Self>) {
        self.pause_watcher(id, paused, cx);
    }

    fn watcher_remove(&mut self, id: String, cx: &mut Context<Self>) {
        self.remove_watcher(id, cx);
    }

    fn watcher_add(&mut self, project: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        self.add_watcher(project, window, cx);
    }

    fn design_pick_open(&mut self, card: i64, cx: &mut Context<Self>) {
        self.pick_design_frame(card, cx);
    }

    fn design_link(&mut self, card: i64, doc: String, frame: i64, cx: &mut Context<Self>) {
        self.link_designs(card, vec![moe_host::design_link::DesignRef { doc, frame }], cx);
    }

    fn design_compare(&mut self, doc: String, frame: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_design(doc, frame, window, cx);
    }

    fn design_seen(&mut self, card: i64, cx: &mut Context<Self>) {
        Moe::design_seen(self, card, cx);
    }

    // ---- The inspector (card #702). ----

    fn present_probe(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>) {
        if moe_ui::shell::ShellReads::files_local(self) {
            self.present_probe_local(sid, paths, cx);
        } else {
            // A remote client has no approved way to read the host's files: nothing is read, the cards say so.
            for p in paths {
                self.ui.presented.insert(p, moe_ui::present::Presented::File);
            }
        }
    }

    fn present_open(&mut self, sid: u64, path: String, cx: &mut Context<Self>) {
        if moe_ui::shell::ShellReads::files_local(self) {
            self.present_open_local(sid, path, cx);
        }
    }

    fn present_download(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>) {
        if moe_ui::shell::ShellReads::files_local(self) {
            self.present_download_local(sid, paths, cx);
        }
    }

    fn commit_changes(&mut self, cx: &mut Context<Self>) {
        Moe::commit_changes(self, cx);
    }

    // ---- The design pane (card #704): each a line to the shell's `FigCraft` half (panels/figcraft.rs). ----

    fn design_refresh(&mut self, root: std::path::PathBuf, want: Option<String>, epoch: u64, cx: &mut Context<Self>) {
        self.fig_refresh(root, want, epoch, cx);
    }

    fn design_drop_source(&mut self) {
        self.panels.design_source = None;
    }

    fn design_render(&mut self, key: moe_ui::design::Key, node: i64, scale: f32, epoch: u64, cx: &mut Context<Self>) {
        self.fig_render(key, node, scale, epoch, cx);
    }

    fn design_layers(&mut self, key: moe_ui::design::LayerKey, epoch: u64, cx: &mut Context<Self>) {
        self.fig_layers(key, epoch, cx);
    }

    fn design_pick(&mut self, doc: String, layer: i64, epoch: u64, cx: &mut Context<Self>) {
        self.fig_pick(doc, layer, epoch, cx);
    }

    fn design_comment(&mut self, op: moe_core::design::CommentOp, doc: String, epoch: u64, cx: &mut Context<Self>) {
        self.fig_comment(op, doc, epoch, cx);
    }

    fn design_preview(&mut self, doc: String, epoch: u64, cx: &mut Context<Self>) {
        self.fig_preview(doc, epoch, cx);
    }

    fn design_set_thumb_h(&mut self, h: f32, cx: &mut Context<Self>) {
        self.fig_set_thumb_h(h, cx);
    }

    fn design_to_composer(&mut self, line: String, window: &mut Window, cx: &mut Context<Self>) {
        self.fig_to_composer(line, window, cx);
    }

    fn set_setting(&mut self, cmd: moe_proto::Command, cx: &mut Context<Self>) {
        self.set_setting_via_client(cmd, cx);
    }

    fn council_overturn_decision(&mut self, id: i64, cx: &mut Context<Self>) {
        self.overturn_via_client(id, cx);
    }

    fn toggle_board_details(&mut self, cx: &mut Context<Self>) {
        self.board_details = !self.board_details;
        cx.notify();
    }

    fn toggle_paused_lane(&mut self, cx: &mut Context<Self>) {
        self.ui.paused_folded = !self.ui.paused_folded;
        self.save_settings();
        cx.notify();
    }

    // ---- The settings (card #698). One block, delegating to app/settings_shell.rs. ----
    fn set_setting_flag(&mut self, key: &moe_ui::settings::SettingKey, on: bool, cx: &mut Context<Self>) {
        self.ss_set_flag(key, on, cx);
    }

    fn set_setting_text(&mut self, key: &moe_ui::settings::SettingKey, value: String, cx: &mut Context<Self>) {
        self.ss_set_text(key, value, cx);
    }

    fn set_setting_text_in(&mut self, key: &moe_ui::settings::SettingKey, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.ss_set_text_in(key, value, window, cx);
    }

    fn settings_plugin_enabled(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        self.set_plugin_enabled(name, on, cx);
    }

    fn settings_open_plugins_dir(&mut self, cx: &mut Context<Self>) {
        self.ss_open_plugins_dir(cx);
    }

    fn settings_probe(&mut self, cx: &mut Context<Self>) {
        self.ss_probe(cx);
    }

    fn settings_seen(&mut self, cx: &mut Context<Self>) {
        self.ss_seen(cx);
    }

    fn settings_add_profile(&mut self, engine: &str, cx: &mut Context<Self>) {
        if let Some(a) = moe_acp::AgentKind::from_code(engine) {
            self.add_agent_profile(a, cx);
        }
    }

    fn settings_sign_in(&mut self, profile: &str) {
        self.ss_sign_in(profile);
    }

    fn settings_remove_profile(&mut self, profile: &str, cx: &mut Context<Self>) {
        self.remove_agent_profile(profile, cx);
    }

    fn settings_bot_add(&mut self, name: String, cx: &mut Context<Self>) {
        self.ss_bot_add(name, cx);
    }

    fn settings_bot_delete(&mut self, n: usize, cx: &mut Context<Self>) {
        self.ss_bot_delete(n, cx);
    }

    fn settings_rule_save(&mut self, path: &std::path::Path, text: &str, opened: Option<&str>, force: bool) -> std::io::Result<moe_ui::settings::Saved> {
        Moe::ss_rule_save(path, text, opened, force)
    }

    fn settings_set_perm_rules(&mut self, rules: Vec<moe_core::permrules::PermRule>, cx: &mut Context<Self>) {
        self.set_perm_rules(rules, cx);
    }

    fn settings_native_item(&mut self, row: moe_ui::settings::NativeRow, window: &mut Window, cx: &mut Context<Self>) -> gpui::component::setting::SettingItem {
        self.ss_native_item(row, window, cx)
    }

    // ---- The bands, chrome and popovers (card #708). ----
    fn dismiss_progress(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>) {
        self.toasts.dismiss(plugin, id);
        cx.notify();
    }

    fn progress_pop_set(&mut self, open: bool, cx: &mut Context<Self>) {
        self.pop_set(crate::app::exits::Pop::Progress, open, cx);
    }

    fn agent_ui_press(&self, plugin: &str, handle: u64) {
        Moe::agent_ui_press(self, plugin, handle);
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        Moe::toggle_sidebar(self, cx);
    }

    fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        Moe::toggle_inspector(self, cx);
    }

    fn toggle_side_area(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::toggle_side_area(self, window, cx);
    }

    fn go(&mut self, back: bool, cx: &mut Context<Self>) {
        Moe::go(self, back, cx);
    }

    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::start_rename(self, window, cx);
    }

    fn fork(&mut self, cx: &mut Context<Self>) {
        Moe::fork(self, cx);
    }

    fn share(&mut self, cx: &mut Context<Self>) {
        Moe::share(self, cx);
    }

    fn archive(&mut self, cx: &mut Context<Self>) {
        Moe::archive(self, cx);
    }

    fn delete_current(&mut self, cx: &mut Context<Self>) {
        Moe::delete_current(self, cx);
    }

    fn open_in(&self, app: Option<&str>, cx: &gpui::App) {
        Moe::open_in(self, app, cx);
    }

    fn set_keep_awake_mode(&mut self, mode: moe_core::keep_awake::KeepAwakeMode, cx: &mut Context<Self>) {
        Moe::set_keep_awake_mode(self, mode, cx);
    }

    fn set_view_mode(&mut self, mode: moe_ui::ui::TranscriptView, cx: &mut Context<Self>) {
        self.view_mode = mode;
        cx.notify();
    }

    fn slow_io_pop_set(&mut self, open: bool, cx: &mut Context<Self>) {
        self.pop_set(crate::app::exits::Pop::SlowIo, open, cx);
    }

    // ---- The frame (card #691). ----
    fn begin_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_card_codes();
        self.sync_exits(cx);
        self.sync_placeholder(window, cx);
        // A new question card takes the keyboard, unless the user is mid-message (Claude yields to a draft too).
        if self.ask_autofocus.is_some() && self.ask_autofocus == self.current_id() {
            self.ask_autofocus = None;
            if self.composer.read(cx).value().trim().is_empty() {
                window.focus(&self.ask_focus, cx);
            }
        }
        for im in self.attachments.iter().cloned().chain(self.ui.design_refs.list.iter().filter_map(|r| r.img.clone())).collect::<Vec<_>>() {
            self.texture(&im);
        }
    }

    fn board_cards(&mut self, project: &std::path::Path, cx: &mut Context<Self>) -> std::sync::Arc<Vec<moe_proto::CardView>> {
        self.board_cards_via_client(project, cx)
    }

    fn composer_props(&self, p: &crate::theme::Pal, gutter: gpui::Pixels, cx: &mut Context<Self>) -> moe_ui::composer::ComposerProps {
        Moe::composer_props(self, p, gutter, cx)
    }

    fn add_design_ref(&mut self, d: &moe_ui::design_ref::DesignDrag, cx: &mut Context<Self>) {
        Moe::add_design_ref(self, d, cx);
    }

    fn dismiss_toast(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>) {
        Moe::dismiss_toast(self, plugin, id, cx);
    }

    fn app_toast_action(&mut self, id: &str, action: &str, cx: &mut Context<Self>) {
        Moe::app_toast_action(self, id, action, cx);
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::stop(self, window, cx);
    }

    fn toggle_lang(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::toggle_lang(self, window, cx);
    }

    fn copy_last(&mut self, cx: &mut Context<Self>) {
        Moe::copy_last(self, cx);
    }

    fn open_current_board(&mut self, cx: &mut Context<Self>) {
        let project = self.current().map_or_else(|| self.cwd.clone(), |s| s.card_id().and_then(|c| moe_host::store::read("card", |db| db.card(c))).map_or_else(|| s.cwd().to_path_buf(), |c| std::path::PathBuf::from(c.project)));
        self.open_board(project, cx);
    }

    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |s, cx| s.focus(window, cx));
    }

    fn open_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Moe::open_chat_find(self, window, cx);
    }
}

#[cfg(test)]
mod pending_tests {
    use super::*;
    use moe_acp::AgentKind;
    use moe_host::host::apply_pending;
    use moe_host::pending::*;

    #[test]
    fn restore_keeps_queue_order_and_folds_the_digest_into_the_notices() {
        let mut s = moe_host::session::Session::new(7, AgentKind::Claude, std::path::PathBuf::from("/tmp"), moe_core::Level::default());
        s.key = "abc".into();
        let mut sessions = vec![s];
        let mut snap = Snapshot::default();
        let msgs = [("one", None), ("two", Some("note")), ("three", None)].map(|(t, sys)| store_message(&moe_host::session::PendingMessage::new(t.into(), vec![], sys)));
        snap.queued.insert("abc".into(), msgs.to_vec());
        snap.coord_queue.insert("abc".into(), vec!["first".into()]);
        snap.coord_later.insert("abc".into(), vec![StoredRoutine { key: "1".into(), line: "#1 → done".into() }]);
        let mut cq = HashMap::new();
        apply_pending(&Snapshot::from_json(&snap.to_json()), &mut sessions, &mut cq);
        let q: Vec<_> = sessions[0].queued.iter().map(|m| (m.text.as_str(), m.system.as_deref())).collect();
        assert_eq!(q, [("one", None), ("two", Some("note")), ("three", None)]);
        let notes = &cq[&7];
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0], "first");
        assert!(notes[1].contains("#1"));
    }
}
