//! The host half of the in-process client (ADR 0049, phase 1.3): the READ commands of the protocol,
//! answered from the same functions the sessions MCP uses (`list_sessions_data`, `session_data`,
//! `resolve_session`, `select_cards`), and the pump that moves commands and events between the
//! host and its [`crate::client`] clients.
//!
//! Nothing here runs per frame unless a view asked: the hub is served on the host's thread; nothing waits when no
//! command or change is queued.

use std::path::Path;
use std::sync::Arc;

use moe_proto::client::ItemWindow;
use moe_proto::{CardView, Command, ProtoError, Reply, RequestId};

use super::*;
use crate::client::{BoardMirror, Client, FIRST_PAGE, SessionMirror};
/// The screens' reads of the shell (card #657): the same borrows the inherent methods hand out, through the trait the `Ui` screens take.
impl moe_ui::shell::ShellReads for Moe {
    fn render_guard(&self) -> Option<Box<dyn std::any::Any>> {
        Some(Box::new(moe_host::actor::render_scope()))
    }

    fn tasks_chip(&self) -> Option<moe_ui::tasks_chip::TasksChip> {
        self.tasks_chip_now()
    }

    fn heavy_place(&self, id: i64) -> Option<usize> {
        moe_host::orchestra::heavy::snapshot().places.get(&id).copied()
    }

    fn files_local(&self) -> bool {
        !matches!(self.session_client.as_ref().map(|(t, _)| t), Some(crate::client::Transport::WebSocket(_)))
    }

    fn ask_focus(&self) -> &gpui::FocusHandle {
        &self.ask_focus
    }

    fn ask_other(&self) -> &gpui::Entity<gpui::component::input::InputState> {
        &self.ask_other
    }

    fn create_flow(&self) -> Option<&moe_ui::create::CreateFlow> {
        self.create.as_ref()
    }

    fn create_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState> {
        &self.create_input
    }

    fn board_details(&self) -> bool {
        self.board_details
    }

    fn tab(&self) -> moe_ui::tab::MainTab {
        Moe::tab(self)
    }

    fn tabs_enabled(&self) -> bool {
        super::tabs_enabled()
    }

    fn door_bot_names(&self) -> Vec<String> {
        self.door_bots().iter().map(|b| b.name.clone()).collect()
    }

    fn sidebar_open(&self) -> bool {
        self.sidebar_open
    }

    fn sidebar_anim(&self) -> u64 {
        self.sidebar_anim
    }

    fn code_projects(&self) -> Vec<std::path::PathBuf> {
        Moe::code_projects(self)
    }

    fn hidden_from_code(&self, id: u64) -> bool {
        Moe::hidden_from_code(self, id)
    }

    fn code_running_count(&self) -> usize {
        Moe::code_running_count(self)
    }

    fn coordinator(&self, project: &std::path::Path) -> Option<u64> {
        Moe::coordinator(self, project)
    }

    fn worktrees_of(&self, project: &std::path::Path) -> Vec<(std::path::PathBuf, String)> {
        Moe::worktrees_of(self, project).into_iter().map(|w| (w.path, w.branch)).collect()
    }

    fn sidebar_layout(&self) -> moe_core::sidebar_layout::SidebarLayout {
        self.snap.sidebar_layout.clone()
    }

    fn is_collapsed(&self, project: &std::path::Path) -> bool {
        self.collapsed.contains(project)
    }

    fn worktrees_shown(&self, project: &std::path::Path) -> bool {
        self.show_worktrees.contains(project)
    }

    fn agents_open(&self, coordinator: u64) -> bool {
        self.panels.agents_open.contains(&coordinator)
    }

    fn selected_sessions(&self) -> &std::collections::HashSet<u64> {
        &self.selected_sessions
    }

    fn show_archived(&self) -> bool {
        self.show_archived
    }

    fn archived_pages(&self) -> usize {
        self.archived_pages
    }

    fn archived_load_guard(&self) -> f32 {
        self.archived_load_guard
    }

    fn projects_scroll(&self) -> &gpui::ScrollHandle {
        &self.projects_scroll
    }

    fn sidebar_search(&self) -> &gpui::Entity<gpui::component::input::InputState> {
        &self.sidebar_search
    }

    fn archived_search(&self) -> &gpui::Entity<gpui::component::input::InputState> {
        &self.archived_search
    }

    fn sb_search(&self) -> &moe_ui::search::SbSearch {
        &self.sb_search
    }

    fn arch_search(&self) -> &moe_ui::search::SbSearch {
        &self.arch_search
    }

    fn board_open(&self) -> bool {
        self.board.is_some()
    }

    fn sleeping_until(&self, sid: u64) -> Option<i64> {
        Moe::sleeping_until(self, sid)
    }

    fn sleep_clock(&self, until: i64) -> String {
        Moe::sleep_clock(until)
    }

    fn card_popover(&self, id: i64) -> Option<std::rc::Rc<dyn Fn(&mut gpui::App) -> gpui::AnyView>> {
        use gpui::AppContext as _;
        let pop = self.card_popover_for(id)?;
        Some(std::rc::Rc::new(move |cx| cx.new(|_| pop.clone()).into()))
    }

    fn project_icon_file(&self, project: &std::path::Path) -> Option<std::path::PathBuf> {
        Moe::project_icon_file(self, project)
    }

    fn rewind_info(&self, sid: u64, idx: usize) -> Option<moe_ui::dialogs::RewindInfo> {
        Moe::rewind_info(self, sid, idx)
    }

    fn card_badge_state(&self, card_id: i64) -> Option<(String, bool, bool, bool)> {
        Moe::card_badge_state(self, card_id)
    }

    fn persona_name(&self, card_id: i64) -> Option<String> {
        Moe::persona_name(self, card_id)
    }

    fn now_zoned(&self) -> jiff::ZonedDateTime {
        jiff::ZonedDateTime::now()
    }

    fn board_head(&self, project: &std::path::Path, cards: &[moe_proto::CardView]) -> moe_ui::board_view::BoardHead {
        self.board_head_of(project, cards)
    }

    fn board_picker_entries(&self, project: &std::path::Path, which: moe_ui::board_view::Picker) -> Vec<moe_ui::board::MenuEntry> {
        self.board_picker_entries_of(project, which)
    }

    fn worker_footer_of(&self, card: &moe_proto::CardView) -> Option<moe_ui::board_view::WorkerFooter> {
        self.worker_footer(card)
    }

    fn watcher_rows_of(&self, project: &std::path::Path) -> Vec<moe_ui::board_view::WatcherRowView> {
        self.watcher_rows_view(project)
    }

    fn autopilot_model(&self, project: &std::path::Path) -> moe_ui::autopilot_dialog::AutopilotModel {
        self.autopilot_model_of(project)
    }

    fn design_changed_of(&self, id: i64) -> Option<(String, i64)> {
        self.design_changed.get(&id).cloned()
    }

    fn watcher_input(&self) -> &gpui::Entity<gpui::component::input::InputState> {
        &self.watcher_input
    }

    fn board_lanes_scroll(&self) -> &gpui::ScrollHandle {
        &self.board_lanes_scroll
    }

    // ---- The inspector (card #702). ----

    fn inspector_open(&self) -> bool {
        self.inspector_open
    }

    fn inspector_anim(&self) -> u64 {
        self.inspector_anim
    }

    fn digest(&self, s: &dyn moe_proto::SessionRead) -> std::rc::Rc<moe_proto::SessionDigest> {
        Moe::digest(self, s)
    }

    fn inspector_panels(&self) -> Vec<moe_ui::inspector::PluginPanel> {
        use moe_ui::inspector::{PanelItem, PluginPanel};
        self.with_plugin_shared(|sh| {
            sh.panels
                .iter()
                .map(|((plugin, _), p)| PluginPanel {
                    plugin: plugin.clone(),
                    title: p.title.clone(),
                    action: p.action.clone(),
                    items: p.items.iter().map(|it| PanelItem { text: it.text.clone(), color: crate::panels::plugin_color(it.color), action: it.action.clone() }).collect(),
                })
                .collect()
        })
    }

    fn plugin_mcp_names(&self) -> Vec<String> {
        self.plugin_mcp_servers().iter().filter_map(|m| m["name"].as_str()).map(str::to_string).collect()
    }

    fn git_changes_of(&self, dir: &Path) -> Option<(u64, u64, usize)> {
        self.git_changes.get(dir).copied()
    }

    fn home_dir(&self) -> String {
        moe_db::home_dir().display().to_string()
    }

    fn idle_compact_row(&self, s: &dyn moe_proto::SessionRead) -> Option<(String, String, bool)> {
        Moe::idle_compact_text(self, s)
    }

    fn limit_rows(&self) -> Option<Vec<moe_ui::context_ring::LimitRow>> {
        Moe::limit_rows_of_current(self)
    }

    fn turn_secs(&self, s: &dyn moe_proto::SessionRead) -> u64 {
        s.turn_started().map_or(0, |t| t.elapsed().as_secs())
    }

    // ---- The design pane (card #704). ----

    fn design_root(&self, sid: u64) -> std::path::PathBuf {
        self.project_of(sid).unwrap_or_else(|| self.cwd.clone())
    }

    fn design_thumb_h(&self) -> Option<f32> {
        self.design_thumb_h
    }

    fn ui(&self) -> &moe_ui::ui::Ui {
        &self.ui
    }

    fn i18n(&self) -> &moe_i18n::I18n {
        &self.i18n
    }

    fn list(&self) -> &gpui::ListState {
        &self.list
    }

    fn chat_find_input(&self) -> &gpui::Entity<gpui::component::input::InputState> {
        &self.chat_find
    }

    fn current_id(&self) -> Option<u64> {
        Moe::current_id(self)
    }

    fn chat_rows(&self, s: &dyn moe_proto::SessionRead) -> std::rc::Rc<Vec<(usize, usize)>> {
        Moe::chat_rows(self, s)
    }

    fn items_rev(&self, s: &dyn moe_proto::SessionRead) -> (bool, u64) {
        Moe::items_rev(self, s)
    }

    fn project_name(&self, project: &std::path::Path) -> String {
        Moe::project_name(self, project)
    }

    fn cwd_name(&self) -> String {
        self.cwd.file_name().map_or_default(|n| n.to_string_lossy().into_owned())
    }

    fn sessions(&self) -> &dyn moe_proto::SessionsRead {
        Moe::sessions(self)
    }

    fn items_of<'a>(&'a self, s: &'a dyn moe_proto::SessionRead) -> ItemWindow<'a> {
        Moe::items_of(self, s)
    }

    fn lane_count(&self, project: &std::path::Path, lane: &str) -> usize {
        self.door_lane_count(project, lane)
    }

    fn is_open(&self, sid: u64, idx: usize) -> bool {
        self.open.contains(&(sid, idx))
    }

    fn card_title(&self, id: i64) -> Option<String> {
        self.door_card(id).map(|c| c.title)
    }

    fn card_code(&self, id: i64) -> String {
        self.door_card_code(id)
    }

    fn thinking_expanded(&self) -> bool {
        self.thinking_expanded
    }

    fn view_mode(&self) -> moe_ui::ui::TranscriptView {
        self.view_mode
    }

    fn decision_text(&self, i: &moe_i18n::I18n, d: &moe_core::Decision) -> String {
        moe_host::plugin_glue::decision_text(i, d)
    }

    fn ago(&self, t: std::time::SystemTime) -> String {
        moe_host::session::ago(t)
    }

    fn is_group_chat(&self, sid: u64) -> bool {
        Moe::is_group_chat(self, sid)
    }

    fn layout_of(&self, sid: u64) -> Option<&moe_ui::tiles::Layout> {
        Moe::layout_of(self, sid)
    }

    fn tasks_of(&self, sid: u64) -> (Vec<moe_ui::tasks::TaskKid>, Vec<moe_core::BgTask>) {
        let (kids, tasks) = self.door_tasks_panel(sid);
        (kids.into_iter().map(|(id, title, status, busy)| moe_ui::tasks::TaskKid { id, title, status, busy }).collect(), tasks)
    }

    fn web_url(&self) -> &gpui::Entity<gpui::component::input::InputState> {
        &self.panels.web_url
    }

    fn browser_picking(&self) -> bool {
        self.panels.web_picking
    }

    fn web_bounds(&self) -> std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>> {
        self.panels.web_bounds.clone()
    }

    fn res_data(&self) -> &moe_ui::taskmgr::ResData {
        &self.panels.res.data
    }

    fn plugin_views(&self) -> Vec<moe_ui::plugin::PluginViewEntry> {
        self.plugin_views_snapshot()
    }

    fn popup_focus(&self) -> &gpui::FocusHandle {
        &self.panels.popup_focus
    }

    fn pane_choices(&self, sid: u64) -> Vec<moe_ui::tiles::Pane> {
        let mut panes = moe_ui::tiles::Pane::MENU.to_vec();
        if self.sessions().get(sid).is_some_and(|s| !s.transcript().artifacts.is_empty()) {
            panes.push(moe_ui::tiles::Pane::Artifact);
        }
        panes
    }

    fn plugins_busy(&self) -> bool {
        !self.busy_plugins().is_empty()
    }

    fn plugin_is_busy(&self, plugin: &str) -> bool {
        Moe::plugin_is_busy(self, plugin)
    }

    fn term_view(&self, sid: u64) -> Option<moe_ui::terminal::TermView> {
        Moe::local_term_view(self, sid)
    }

    fn term_focus(&self) -> &gpui::FocusHandle {
        &self.panels.term_focus
    }

    fn term_bounds(&self) -> std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>> {
        self.panels.term_bounds.clone()
    }

    fn changes_view(&self, sid: u64) -> moe_ui::changes::ChangesView {
        Moe::changes_view(self, sid)
    }

    fn commit_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState> {
        &self.panels.commit_input
    }

    fn comment_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState> {
        &self.panels.comment_input
    }

    fn side_of(&self, sid: u64) -> Option<u64> {
        self.panels.side.get(&sid).copied()
    }

    fn side_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState> {
        &self.panels.side_input
    }

    fn now_ms(&self) -> u64 {
        moe_core::now_ms()
    }

    fn reply_to(&self) -> Option<&moe_ui::group_chat::ReplyTo> {
        self.reply_to.as_ref()
    }

    fn user_first_name(&self) -> String {
        Moe::user_first_name(self)
    }

    fn clock(&self, at: u64) -> String {
        let Ok(secs) = i64::try_from(at) else { return String::new() };
        if secs == 0 {
            return String::new();
        }
        jiff::Timestamp::from_second(secs).map_or_default(|t| {
            let z = t.to_zoned_datetime(jiff::tz::TimeZone::system());
            format!("{:02}:{:02}", z.hour(), z.minute())
        })
    }

    fn project_icon(&self, project: &std::path::Path, p: &moe_ui::theme::Pal, size: f32) -> gpui::AnyElement {
        moe_ui::sidebar_list::project_icon_sized(project, self.project_icon_file(project).as_ref(), p, size)
    }

    fn project_of(&self, id: &str) -> Option<std::path::PathBuf> {
        moe_host::participants::project_of(id)
    }

    fn participant_id(&self, project: &std::path::Path) -> String {
        moe_host::participants::participant_id(project)
    }

    fn fujoshi_id(&self) -> &'static str {
        moe_host::bots::FUJOSHI
    }

    fn fujoshi_name(&self) -> &'static str {
        moe_host::participants::FUJOSHI_NAME
    }

    // ---- The settings (card #698). One block, delegating to app/settings_shell.rs. ----
    fn setting_flag(&self, key: &moe_ui::settings::SettingKey) -> bool {
        self.ss_flag(key)
    }

    fn setting_text(&self, key: &moe_ui::settings::SettingKey) -> String {
        self.ss_text(key)
    }

    fn setting_options(&self, key: &moe_ui::settings::SettingKey) -> Vec<(String, String)> {
        self.ss_options(key)
    }

    fn settings_about(&self) -> String {
        format!("Moe {} · {}", moe_core::version::full(), env!("MOE_GIT"))
    }

    fn settings_worker_model_shown(&self) -> bool {
        self.ss_roles_worker_agent().is_some()
    }

    fn settings_projects(&self) -> Vec<std::path::PathBuf> {
        self.mirror.projects.to_vec()
    }

    fn settings_notice_projects(&self) -> Vec<std::path::PathBuf> {
        super::settings_shell::notice_projects(&self.mirror.projects)
    }

    fn settings_plugins(&self) -> Vec<moe_ui::settings::PluginCard> {
        self.ss_plugins()
    }

    fn settings_cli(&self) -> moe_ui::settings::CliProbe {
        self.ss_cli()
    }

    fn settings_signature_limited(&self) -> bool {
        moe_acp::AgentKind::ALL.into_iter().any(|a| !moe_host::attribution::engine_honours(a))
    }

    fn settings_bots(&self) -> moe_ui::settings::BotsModel {
        self.ss_bots()
    }

    fn settings_rule_files(&self) -> Vec<moe_ui::settings::RuleOption> {
        self.ss_rule_files()
    }

    fn settings_rule_read(&self, path: &Path) -> std::io::Result<Option<String>> {
        crate::settings_rules::read(path)
    }

    fn settings_perm_rules(&self) -> Vec<moe_core::permrules::PermRule> {
        self.mirror.perm_rules.to_vec()
    }

    fn settings_perm_scopes(&self) -> Vec<String> {
        self.ss_perm_scopes()
    }

    fn settings_native(&self) -> bool {
        self.settings_shell.native
    }

    fn settings_stamp(&self) -> u64 {
        self.ss_stamp()
    }

    // ---- The bands, chrome and popovers (card #708). ----
    fn toasts(&self) -> &moe_ui::toast::Toasts {
        &self.toasts
    }

    fn progress_pop(&self) -> (bool, bool) {
        self.pop_state(crate::app::exits::Pop::Progress)
    }

    fn agent_band_shown(&self) -> Option<(std::sync::Arc<serde_json::Value>, bool)> {
        self.exits.agent.shown().map(|(a, l)| (a.1.clone(), l))
    }

    fn plugin_bands(&self) -> Vec<moe_ui::bands::PluginBand> {
        self.with_plugin_shared(|sh| {
            sh.bands
                .iter()
                .map(|((plugin, id), b)| moe_ui::bands::PluginBand {
                    plugin: plugin.clone(),
                    id: id.clone(),
                    chips: b.chips.iter().map(|c| (c.label.clone(), c.on, c.action.clone())).collect(),
                    buttons: b.buttons.iter().map(|x| (x.label.clone(), x.action.clone())).collect(),
                    metrics: b.metrics.iter().map(|m| (m.label.clone(), m.value.clone(), m.sub.clone())).collect(),
                    notice: b.notice.as_ref().map(|n| (n.text.clone(), n.buttons.iter().map(|x| (x.label.clone(), x.action.clone())).collect())),
                })
                .collect()
        })
    }

    fn title_bar_model(&self, p: &crate::theme::Pal) -> moe_ui::chrome::TitleBarModel {
        self.title_bar_data(p)
    }

    fn rename_input(&self) -> &gpui::Entity<gpui::component::input::InputState> {
        &self.rename_input
    }

    fn slow_io_pop(&self) -> (bool, bool) {
        self.pop_state(crate::app::exits::Pop::SlowIo)
    }

    fn plugins_loading(&self) -> moe_ui::bands::PluginsLoading {
        self.with_plugin_shared(|sh| (!sh.ready).then(|| sh.loading.clone()))
    }

    // ---- The frame (card #691). ----
    fn board_project(&self) -> Option<std::path::PathBuf> {
        self.board.clone()
    }

    fn creating(&self) -> bool {
        self.create.is_some()
    }

    fn members_open(&self) -> bool {
        self.members_open
    }

    fn booting(&self) -> bool {
        self.booting
    }

    fn outgoing_tab(&self) -> Option<moe_ui::shell::OutgoingTab> {
        self.exits.tab.leaving.shown().map(|(was, _)| match was {
            crate::app::exits::Tab::Board(project) => moe_ui::shell::OutgoingTab::Board(project.clone()),
            crate::app::exits::Tab::Chat => moe_ui::shell::OutgoingTab::Chat,
        })
    }

    fn frame_focus(&self) -> &gpui::FocusHandle {
        &self.focus
    }

    fn loading_plugin(&self) -> Option<String> {
        self.door_plugins_loading()
    }
}

#[cfg(test)]
use moe_host::orchestra::Shown;

type Failure = ProtoError;

impl Moe {
    /// Serves one read command as a task. `caller` is the session on whose behalf it runs (`None` for the user's own UI). The Host answers
    /// in the mailbox's order; the UI thread never waits for it (card #545).
    pub fn read_command(&self, cmd: &Command, caller: Option<u64>, cx: &mut Context<Self>) -> gpui::Task<Result<Reply, Failure>> {
        let answer = self.door_read_command(cmd.clone(), caller);
        cx.spawn(async move |_, _| answer.await)
    }

    /// The commands the actor handed to the shell (writes, board and settings commands spawn GPUI work, so they run here), answered on
    /// the hub. Called when the actor reports `Change::Hub`; never from a render.
    pub(super) fn run_hub_commands(&mut self, cx: &mut Context<Self>) {
        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let queued = std::mem::take(&mut *self.hub_shell.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for (cid, id, cmd) in queued {
            tracing::debug!(%id, kind = cmd.kind(), "in-process command for the shell");
            if let Some(r) = self.shell_command(cid, id, &cmd, cx) {
                self.hub.reply(cid, id, r, ts);
            }
        }
        self.hub.flush(ts);
    }

    /// Runs a command the shell owns: the answer, or `None` when it answers later by itself (`CouncilOverturn`).
    pub(crate) fn shell_command(&mut self, cid: u64, id: RequestId, cmd: &Command, cx: &mut Context<Self>) -> Option<Result<Reply, Failure>> {
        Some(match cmd {
            // Answered at once: the new session is inserted optimistically (card #552).
            Command::NewSession { .. } => self.new_session_command(cmd, None, cx),
            // Answered by the task, in the order the commands were issued, when the Host has decided and the shell has applied it (card #545).
            Command::Send { .. } | Command::Steer { .. } | Command::Cancel { .. } | Command::Stop { .. } | Command::Archive { .. } | Command::UploadBlob { .. } | Command::UploadFile { .. } => {
                let answer = self.write_command(cmd, None, cx);
                cx.spawn(async move |this, cx| {
                    let r = answer.await;
                    let _ = this.update(cx, |this, _| {
                        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
                        this.hub.reply(cid, id, r, ts);
                        this.hub.flush(ts);
                    });
                })
                .detach();
                return None;
            }
            // Answered by the task, when the Host has decided and applied it (card #537).
            Command::AnswerPermission { .. } => {
                let answer = self.answer_permission_command(cmd, None, cx);
                cx.spawn(async move |this, cx| {
                    let r = answer.await;
                    let _ = this.update(cx, |this, _| {
                        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
                        this.hub.reply(cid, id, r, ts);
                        this.hub.flush(ts);
                    });
                })
                .detach();
                return None;
            }
            // Answered by the task, when the Host has decided (the command is a future, ADR 0058).
            Command::MoveCard { .. } | Command::DecideCard { .. } | Command::AcknowledgeConsequences { .. } => {
                let answer = self.board_command(cmd, None, None, cx);
                cx.spawn(async move |this, cx| {
                    let r = answer.await;
                    let _ = this.update(cx, |this, _| {
                        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
                        this.hub.reply(cid, id, r, ts);
                        this.hub.flush(ts);
                    });
                })
                .detach();
                return None;
            }
            Command::SetAutopilot { .. } | Command::SetGate { .. } | Command::SetFsd { .. } | Command::SetCouncilPick { .. } => self.settings_command(cmd, cx),
            // Answered by the awaited task, after the flip landed (see `council_overturn`).
            Command::CouncilOverturn { decision } => {
                self.council_overturn(cid, id, *decision, cx);
                return None;
            }
            // A read: the Host answers in the mailbox's order and the task replies on the hub (card #545).
            _ => {
                let answer = self.read_command(cmd, None, cx);
                cx.spawn(async move |this, cx| {
                    let r = answer.await;
                    let _ = this.update(cx, |this, _| {
                        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
                        this.hub.reply(cid, id, r, ts);
                        this.hub.flush(ts);
                    });
                })
                .detach();
                return None;
            }
        })
    }

    /// The board view's cards of `project`, read through the in-process client and kept current by
    /// its events (ADR 0049, phase 1.3). The mirror is built on first use.
    pub fn board_cards_via_client(&mut self, project: &Path, _cx: &mut Context<Self>) -> Arc<Vec<CardView>> {
        let mut bc = self.board_client.take().unwrap_or_else(|| {
            let mut t = self.hub.connect();
            t.follow_board();
            (t, BoardMirror::default())
        });
        // The first pull (and a resync) asks for a snapshot; the answer and the events after it arrive from the actor and are folded
        // in on the next call, after `Change::Hub` repainted. Nothing here waits for the host (a render calls this).
        if bc.1.needs_fetch() {
            let id = bc.0.send(Command::BoardSnapshot { project: None, card: None, lanes: vec![], all: Some(true) });
            bc.1.fetch_sent(id);
        }
        for env in bc.0.poll() {
            bc.1.apply(env);
        }
        let cards = bc.1.project(&moe_host::orchestra::project_key(project));
        self.board_client = Some(bc);
        cards
    }

    /// Runs the session mirror up to date: the host pumps, the follower's events and page answers fold in, and the
    /// pages the mirror still wants are asked for (a few rounds at most, so a quiet call costs a check).
    /// Runs only once something built the client (the switch is on); the views read it through `items_of`.
    pub fn sync_session_mirror(&mut self, _cx: &mut Context<Self>) {
        let mut sc = self.session_client.take().unwrap_or_else(|| {
            let mut t = self.hub.connect();
            t.follow_sessions();
            (t, SessionMirror::default())
        });
        for key in self.want_items.borrow_mut().drain() {
            sc.1.want(&key);
        }
        for (key, cmd) in sc.1.wanted(FIRST_PAGE) {
            let id = sc.0.send(cmd);
            sc.1.sent(&key, id);
        }
        for env in sc.0.poll() {
            sc.1.apply(env);
        }
        self.session_client = Some(sc);
    }

    /// The items of a session as a view reads them: the mirror's window when the mirror holds the session
    /// (the newest page, plus whatever came after or was asked for), else the session's own transcript. Absolute indices either way.
    pub fn items_of<'a>(&'a self, s: &'a dyn moe_proto::SessionRead) -> ItemWindow<'a> {
        match self.session_client.as_ref().and_then(|c| c.1.session(s.key())) {
            Some(m) if m.is_fetched() => m.window(),
            // Not fetched yet: the view reads the session's own items this frame and the mirror is told to fetch its page.
            Some(_) => {
                self.want_items.borrow_mut().insert(s.key().to_string());
                ItemWindow::whole(&s.transcript().items)
            }
            None => ItemWindow::whole(&s.transcript().items),
        }
    }

    /// Asks the host for the page before the mirror's window of this session (once: nothing is sent while one is in flight). True when
    /// the window has older items, whether or not this call sent the request.
    pub fn ask_older(&mut self, sid: u64) -> bool {
        let Some(key) = self.sessions().get(sid).map(|s| s.key().to_string()) else { return false };
        let Some(sc) = self.session_client.as_mut() else { return false };
        let older = sc.1.session(&key).is_some_and(|m| m.is_fetched() && m.has_older());
        if older && let Some(cmd) = sc.1.older(&key, moe_proto::client::OLDER_PAGE) {
            let id = sc.0.send(cmd);
            sc.1.sent(&key, id);
        }
        older
    }

    /// What changes when [`Self::items_of`] changes: `(from the mirror, revision)`, for caches of what a view derives from the items.
    pub fn items_rev(&self, s: &dyn moe_proto::SessionRead) -> (bool, u64) {
        if let Some(m) = self.session_client.as_ref().and_then(|c| c.1.session(s.key())).filter(|m| m.is_fetched()) {
            return (true, m.rev());
        }
        if self.session_client.as_ref().is_some_and(|c| c.1.session(s.key()).is_some()) {
            self.want_items.borrow_mut().insert(s.key().to_string());
        }
        (false, s.transcript().items.rev())
    }

    /// Records a card change for the clients following the board; free when none does.
    #[cfg(test)]
    pub(crate) fn publish_card(&self, c: &moe_db::Card) {
        if self.hub.board_watched() {
            self.door_publish_card(c, Shown::Lean);
        }
    }
}

/// The in-process client and the sessions MCP answer from the same functions; these tests hold them to it
/// (card #345): same session, same data, whichever door it comes through.
#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use moe_proto::{Command, Lane};
    use serde_json::{Value, json};

    use super::*;
    use crate::app::characterization::{add_session, adopt_card, mcp_call, moe, moe_without_follower, new_card};

    fn ask(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, cmd: Command, caller: Option<u64>) -> Value {
        let task = m.update(vcx, |m, cx| m.read_command(&cmd, caller, cx));
        crate::client::payload_json(&crate::app::characterization::finish(m, vcx, task).expect("read command"))
    }

    fn give_history(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64, parent: u64) {
        m.update(vcx, |m, _| {
            let mut s = m.session_mut(id).unwrap();
            s.parent = Some(parent);
            s.title = "Kid".into();
            s.t.apply(&json!({"update": {"sessionUpdate": "plan", "entries": [{"content": "a", "status": "completed"}, {"content": "b", "status": "in_progress"}]}}));
            s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "z".repeat(450)}}}));
            s.t.end_turn(&json!({"stopReason": "end_turn", "usage": {"totalTokens": 7}}), 2);
        });
    }

    /// A session as an agent reads it: without where a list puts it, which only an interface is told (card #1101).
    fn as_an_agent(session: &Value) -> Value {
        let mut s = session.clone();
        assert!(s.as_object_mut().unwrap().remove("place").is_some(), "an interface is told the place");
        s
    }

    #[gpui::test]
    fn get_session_is_the_same_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let boss = add_session(&m, vcx, "par-boss", "coordinator", "/tmp/par");
        let kid = add_session(&m, vcx, "par-kid", "worker", "/tmp/par");
        give_history(&m, vcx, kid, boss);
        let mcp: Value = serde_json::from_str(&mcp_call(&m, vcx, "get_session", json!({"session_id": "par-kid"}), "par-boss").unwrap()).unwrap();
        let ours = ask(&m, vcx, Command::GetSession { session_id: "par-kid".into(), since_item: None }, Some(boss));
        assert_eq!(as_an_agent(&ours["session"]), mcp);
        assert_eq!(mcp["last_message"].as_str().map(str::len), Some(450), "whole, never cut");
        // The item pages are the same transcript, newest page first.
        let page = ask(&m, vcx, Command::GetTranscriptPage { session_id: "par-kid".into(), before: None, limit: 1 }, Some(boss));
        let total = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == kid).unwrap().t.items.len()));
        assert_eq!(page["total"], total);
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["index"], total - 1);
        let since = ask(&m, vcx, Command::GetSession { session_id: "par-kid".into(), since_item: Some(0) }, Some(boss));
        assert_eq!(since["items"].as_array().unwrap().len(), total);
    }

    #[gpui::test]
    fn list_sessions_is_the_same_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let boss = add_session(&m, vcx, "pl-boss", "coordinator", "/tmp/pl");
        let kid = add_session(&m, vcx, "pl-kid", "worker", "/tmp/pl");
        let _stranger = add_session(&m, vcx, "pl-other", "chat", "/tmp/pl");
        give_history(&m, vcx, kid, boss);
        m.update(vcx, |m, _| m.session_mut(boss).unwrap().running = true);
        for (args, cmd) in [
            (json!({}), Command::ListSessions { all: None, status: None, project: None, session_id: None }),
            (json!({"all": true}), Command::ListSessions { all: Some(true), status: None, project: None, session_id: None }),
            (json!({"status": "closed", "project": "pl"}), Command::ListSessions { all: None, status: Some(moe_proto::SessionStatus::Closed), project: Some("pl".into()), session_id: None }),
            (json!({"session_id": "pl-kid"}), Command::ListSessions { all: None, status: None, project: None, session_id: Some("pl-kid".into()) }),
        ] {
            let out = mcp_call(&m, vcx, "list_sessions", args.clone(), "pl-boss").unwrap();
            let (note, body) = match out.split_once('\n') {
                Some((n, b)) if !n.starts_with('[') => (Some(n.to_string()), b),
                _ => (None, out.as_str()),
            };
            let mcp_list: Value = serde_json::from_str(body).unwrap();
            let ours = ask(&m, vcx, cmd, Some(boss));
            let ours_list: Vec<Value> = ours["sessions"].as_array().unwrap().iter().map(as_an_agent).collect();
            assert_eq!(Value::from(ours_list), mcp_list, "{args}");
            assert_eq!(ours["note"].as_str().map(str::to_string), note, "{args}");
        }
    }

    #[gpui::test]
    fn the_board_snapshot_matches_board_list(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let _boss = add_session(&m, vcx, "pb-boss", "coordinator", "/tmp/pb");
        let a = new_card("/tmp/pb", "First");
        let b = new_card("/tmp/pb", "Second");
        let other = new_card("/tmp/pb-elsewhere", "Not here");
        for id in [a, b, other] {
            adopt_card(&m, vcx, id);
        }
        let mcp: Value = serde_json::from_str(&mcp_call(&m, vcx, "board_list", json!({"project": "/tmp/pb", "all": true}), "pb-boss").unwrap()).unwrap();
        let ours = ask(&m, vcx, Command::BoardSnapshot { project: Some("/tmp/pb".into()), card: None, lanes: vec![], all: Some(true) }, None);
        let ours: Vec<CardView> = serde_json::from_value(ours["cards"].clone()).unwrap();
        let theirs = mcp["cards"].as_array().unwrap();
        assert_eq!(ours.len(), theirs.len());
        assert!(ours.len() >= 2 && ours.iter().all(|c| c.project == "/tmp/pb"));
        for (o, t) in ours.iter().zip(theirs) {
            assert_eq!(Some(o.id), t["card"].as_i64());
            assert_eq!(o.title, t["title"].as_str().unwrap());
            assert_eq!(o.lane.code(), t["lane"].as_str().unwrap());
            assert_eq!(o.urgent, t["urgent"].as_bool().unwrap());
            assert_eq!(o.spec, t["spec"].as_str().unwrap());
            assert_eq!(o.branch.as_deref(), t["branch"].as_str());
            assert_eq!(o.note, t["note"].as_str().unwrap_or_default());
            assert_eq!(o.worker.as_deref(), t["worker"]["session_id"].as_str());
        }
        let one = ask(&m, vcx, Command::GetCard { card: a, project: None }, None);
        assert_eq!(one["id"], a);
        assert_eq!(one["lane"], "inbox");
    }

    /// The migrated board view: it reads the mirror, which events keep current, and records nothing
    /// until something reads it.
    #[gpui::test]
    fn the_board_mirror_follows_card_changes(cx: &mut TestAppContext) {
        let (m, vcx) = moe_without_follower(cx);
        let id = new_card("/tmp/pm", "Mirror me");
        let card = adopt_card(&m, vcx, id);
        // Nobody follows the board yet: an edit records nothing.
        m.update(vcx, |m, _| {
            m.put_card_in_cache(&card);
            assert!(m.hub.idle(), "no subscriber, no change record");
        });
        let first = crate::app::characterization::board_cards(&m, vcx, "/tmp/pm");
        assert!(first.iter().any(|c| c.id == id && c.lane == Lane::Inbox));
        // A move in the cache reaches the next read as an event, not as a refetch.
        let moved = card.moved("building", Some("go"), moe_db::now()).unwrap();
        m.update(vcx, |m, _| m.put_card_in_cache(&moved));
        // The change was recorded for the follower and the host flushed it as an event; the next read folds it in.
        crate::app::characterization::settle(&m, vcx);
        let cards = m.update(vcx, |m, cx| m.board_cards_via_client(Path::new("/tmp/pm"), cx));
        let c = cards.iter().find(|c| c.id == id).unwrap();
        assert_eq!((c.lane, c.note.as_str()), (Lane::Building, "go"));
        // Quiet frames cost a check: nothing queued, the same Arc comes back.
        let again = m.update(vcx, |m, cx| {
            assert!(m.hub.idle());
            m.board_cards_via_client(Path::new("/tmp/pm"), cx)
        });
        assert!(Arc::ptr_eq(&cards, &again));
    }

    /// Session followers get one batch per pull: a new session, then its status, items and last-item edits.
    #[gpui::test]
    fn session_followers_get_the_changes_as_events(cx: &mut TestAppContext) {
        let (m, vcx) = moe_without_follower(cx);
        let id = add_session(&m, vcx, "ev-s", "chat", "/tmp/ev");
        let mut client = m.update(vcx, |m, _| {
            let mut t = m.hub.connect();
            t.follow_sessions();
            t
        });
        let mut pull = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| {
            crate::app::characterization::settle(m, vcx);
            client.poll().into_iter().map(|e| e.event).collect::<Vec<_>>()
        };
        let first = pull(&m, vcx);
        assert!(first.iter().any(|e| matches!(e, moe_proto::Event::SessionUpserted { session } if session.session_id == "ev-s")));
        assert!(pull(&m, vcx).is_empty(), "nothing changed, nothing sent");
        m.update(vcx, |m, _| {
            let mut s = m.session_mut(id).unwrap();
            s.running = true;
            s.t.items.push(moe_core::Item::Chapter { title: "one".into() });
            s.t.items.push(moe_core::Item::Chapter { title: "two".into() });
        });
        let kinds: Vec<_> = pull(&m, vcx).iter().map(moe_proto::Event::kind).collect();
        assert_eq!(kinds, ["status_changed", "session_upserted", "item_appended", "item_appended"]);
        m.update(vcx, |m, _| {
            if let Some(moe_core::Item::Chapter { title }) = m.session_mut(id).unwrap().t.items.last_mut() {
                title.push('!');
            }
        });
        let got = pull(&m, vcx);
        assert!(matches!(got.as_slice(), [moe_proto::Event::ItemUpdated { index: 1, .. }]), "{got:?}");
    }
}
