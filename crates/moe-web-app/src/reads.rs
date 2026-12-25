//! The read side of the shell, over the protocol's mirrors (ADR 0099).

#![allow(unused_variables, clippy::needless_pass_by_value, clippy::unused_self, clippy::too_many_lines, clippy::default_trait_access)]

use std::path::{Path, PathBuf};

use gpui::{AnyView, App};
use moe_proto::client::ItemWindow;
use moe_proto::{SessionRead, SessionsRead};
use moe_ui::shell::{OutgoingTab, ShellReads};

use crate::WebShell;

impl ShellReads for WebShell {
    fn ui(&self) -> &moe_ui::ui::Ui { &self.ui }
    fn i18n(&self) -> &moe_i18n::I18n { &self.i18n }
    fn list(&self) -> &gpui::ListState { &self.list }
    fn chat_find_input(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn current_id(&self) -> Option<u64> { self.current }
    fn chat_rows(&self, s: &dyn SessionRead) -> std::rc::Rc<Vec<(usize, usize)>> { WebShell::chat_rows(self, s) }
    fn items_rev(&self, s: &dyn SessionRead) -> (bool, u64) { WebShell::items_rev(self, s) }
    fn project_name(&self, project: &Path) -> String { project.file_name().map_or_else(|| project.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()) }
    fn project_icon_file(&self, project: &Path) -> Option<PathBuf> { None }
    fn rewind_info(&self, sid: u64, idx: usize) -> Option<moe_ui::dialogs::RewindInfo> { None }
    fn cwd_name(&self) -> String { String::new() }
    fn sessions(&self) -> &dyn SessionsRead { &self.roster }
    fn items_of<'a>(&'a self, s: &'a dyn SessionRead) -> ItemWindow<'a> { WebShell::items_of(self, s) }
    fn lane_count(&self, project: &Path, lane: &str) -> usize { let key = project.to_string_lossy(); self.board.cards().iter().filter(|c| c.project == key && c.lane.code() == lane).count() }
    fn is_open(&self, sid: u64, idx: usize) -> bool { self.open.contains(&(sid, idx)) }
    fn card_title(&self, id: i64) -> Option<String> { self.board.cards().iter().find(|c| c.id == id).map(|c| c.title.clone()) }
    fn card_code(&self, id: i64) -> String { self.board.cards().iter().find(|c| c.id == id).map_or_else(|| moe_core::code::write(None, id), moe_proto::CardView::code) }
    fn thinking_expanded(&self) -> bool { false }
    fn view_mode(&self) -> moe_ui::ui::TranscriptView { moe_ui::ui::TranscriptView::Normal }
    fn decision_text(&self, i: &moe_i18n::I18n, d: &moe_core::Decision) -> String { String::new() }
    fn ago(&self, t: std::time::SystemTime) -> String { String::new() }
    fn is_group_chat(&self, sid: u64) -> bool { false }
    fn reply_to(&self) -> Option<&moe_ui::group_chat::ReplyTo> { None }
    fn user_first_name(&self) -> String { String::new() }
    fn clock(&self, at: u64) -> String { String::new() }
    fn project_icon(&self, project: &Path, p: &moe_ui::theme::Pal, size: f32) -> gpui::AnyElement { moe_ui::sidebar_list::project_icon_sized(project, None, p, size) }
    fn project_of(&self, id: &str) -> Option<PathBuf> { None }
    fn participant_id(&self, project: &Path) -> String { String::new() }
    fn fujoshi_id(&self) -> &'static str { "fujoshi" }
    fn fujoshi_name(&self) -> &'static str { "Fujoshi" }
    fn ask_focus(&self) -> &gpui::FocusHandle { &self.focus }
    fn ask_other(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn layout_of(&self, sid: u64) -> Option<&moe_ui::tiles::Layout> { None }
    fn tasks_of(&self, sid: u64) -> (Vec<moe_ui::tasks::TaskKid>, Vec<moe_core::BgTask>) { (vec![], vec![]) }
    fn changes_view(&self, sid: u64) -> moe_ui::changes::ChangesView { Default::default() }
    fn commit_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState> { &self.textarea }
    fn comment_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState> { &self.textarea }
    fn side_of(&self, sid: u64) -> Option<u64> { None }
    fn side_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState> { &self.textarea }
    fn now_ms(&self) -> u64 { self.now_ms.get() }
    fn term_view(&self, sid: u64) -> Option<moe_ui::terminal::TermView> { None }
    fn term_focus(&self) -> &gpui::FocusHandle { &self.focus }
    fn term_bounds(&self) -> std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>> { Default::default() }
    fn web_url(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn browser_picking(&self) -> bool { false }
    fn web_bounds(&self) -> std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>> { Default::default() }
    fn plugin_views(&self) -> Vec<moe_ui::plugin::PluginViewEntry> { vec![] }
    fn popup_focus(&self) -> &gpui::FocusHandle { &self.focus }
    fn pane_choices(&self, sid: u64) -> Vec<moe_ui::tiles::Pane> { vec![] }
    fn plugins_busy(&self) -> bool { false }
    fn plugin_is_busy(&self, plugin: &str) -> bool { false }
    fn res_data(&self) -> &moe_ui::taskmgr::ResData { &self.res }
    fn create_flow(&self) -> Option<&moe_ui::create::CreateFlow> { None }
    fn create_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState> { &self.textarea }
    fn board_details(&self) -> bool { false }
    fn tab(&self) -> moe_ui::tab::MainTab { self.tab }
    fn tabs_enabled(&self) -> bool { false }
    fn door_bot_names(&self) -> Vec<String> { vec![] }
    fn sidebar_open(&self) -> bool { true }
    fn sidebar_anim(&self) -> u64 { 0 }
    fn code_projects(&self) -> Vec<PathBuf> { self.roster.projects() }
    fn hidden_from_code(&self, id: u64) -> bool { false }
    fn code_running_count(&self) -> usize { 0 }
    fn coordinator(&self, project: &Path) -> Option<u64> { None }
    fn worktrees_of(&self, project: &Path) -> Vec<(PathBuf, String)> { vec![] }
    fn is_collapsed(&self, project: &Path) -> bool { false }
    fn sidebar_layout(&self) -> moe_core::sidebar_layout::SidebarLayout { moe_core::sidebar_layout::SidebarLayout::default() }
    fn worktrees_shown(&self, project: &Path) -> bool { false }
    fn agents_open(&self, coordinator: u64) -> bool { false }
    fn selected_sessions(&self) -> &std::collections::HashSet<u64> { &self.selected }
    fn show_archived(&self) -> bool { false }
    fn archived_pages(&self) -> usize { 0 }
    fn archived_load_guard(&self) -> f32 { 0. }
    fn projects_scroll(&self) -> &gpui::ScrollHandle { &self.scroll }
    fn sidebar_search(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn archived_search(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn sb_search(&self) -> &moe_ui::search::SbSearch { &self.search }
    fn arch_search(&self) -> &moe_ui::search::SbSearch { &self.search }
    fn board_open(&self) -> bool { self.board_project.is_some() }
    fn sleeping_until(&self, sid: u64) -> Option<i64> { None }
    fn sleep_clock(&self, until: i64) -> String { String::new() }
    fn card_popover(&self, id: i64) -> Option<std::rc::Rc<dyn Fn(&mut App) -> AnyView>> { None }
    fn card_badge_state(&self, card_id: i64) -> Option<(String, bool, bool, bool)> { None }
    fn persona_name(&self, card_id: i64) -> Option<String> { None }
    fn now_zoned(&self) -> jiff::ZonedDateTime { jiff::ZonedDateTime::new(jiff::Timestamp::from_millisecond(i64::try_from(self.now_ms.get()).unwrap_or(0)).unwrap_or_default(), jiff::tz::TimeZone::UTC) }
    fn board_head(&self, project: &Path, cards: &[moe_proto::CardView]) -> moe_ui::board_view::BoardHead { WebShell::board_head(self, project, cards) }
    fn board_picker_entries(&self, project: &Path, which: moe_ui::board_view::Picker) -> Vec<moe_ui::board::MenuEntry> { vec![] }
    fn worker_footer_of(&self, card: &moe_proto::CardView) -> Option<moe_ui::board_view::WorkerFooter> { None }
    fn watcher_rows_of(&self, project: &Path) -> Vec<moe_ui::board_view::WatcherRowView> { vec![] }
    fn autopilot_model(&self, project: &Path) -> moe_ui::autopilot_dialog::AutopilotModel { moe_ui::autopilot_dialog::AutopilotModel { auto_on: false, gate_on: false, fsd_on: false, seats: vec![], decisions: vec![] } }
    fn design_changed_of(&self, id: i64) -> Option<(String, i64)> { None }
    fn watcher_input(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn board_lanes_scroll(&self) -> &gpui::ScrollHandle { &self.scroll }
    fn inspector_open(&self) -> bool { false }
    fn inspector_anim(&self) -> u64 { 0 }
    fn digest(&self, s: &dyn SessionRead) -> std::rc::Rc<moe_proto::SessionDigest> { std::rc::Rc::new(moe_proto::SessionDigest { total: 0, agent_tools: vec![], review_files: vec![], connectors: vec![], artifacts: vec![] }) }
    fn inspector_panels(&self) -> Vec<moe_ui::inspector::PluginPanel> { vec![] }
    fn plugin_mcp_names(&self) -> Vec<String> { vec![] }
    fn git_changes_of(&self, dir: &Path) -> Option<(u64, u64, usize)> { None }
    fn home_dir(&self) -> String { String::new() }
    fn idle_compact_row(&self, s: &dyn SessionRead) -> Option<(String, String, bool)> { None }
    fn limit_rows(&self) -> Option<Vec<moe_ui::context_ring::LimitRow>> { None }
    fn turn_secs(&self, s: &dyn SessionRead) -> u64 { 0 }
    fn design_root(&self, sid: u64) -> PathBuf { PathBuf::new() }
    fn design_thumb_h(&self) -> Option<f32> { None }
    fn setting_flag(&self, key: &moe_ui::settings::SettingKey) -> bool { false }
    fn setting_text(&self, key: &moe_ui::settings::SettingKey) -> String { String::new() }
    fn setting_options(&self, key: &moe_ui::settings::SettingKey) -> Vec<(String, String)> { vec![] }
    fn settings_about(&self) -> String { String::new() }
    fn settings_worker_model_shown(&self) -> bool { false }
    fn settings_projects(&self) -> Vec<PathBuf> { vec![] }
    fn settings_notice_projects(&self) -> Vec<PathBuf> { vec![] }
    fn settings_plugins(&self) -> Vec<moe_ui::settings::PluginCard> { vec![] }
    fn settings_cli(&self) -> moe_ui::settings::CliProbe { Default::default() }
    fn settings_signature_limited(&self) -> bool { false }
    fn settings_bots(&self) -> moe_ui::settings::BotsModel { Default::default() }
    fn settings_rule_files(&self) -> Vec<moe_ui::settings::RuleOption> { vec![] }
    fn settings_rule_read(&self, path: &Path) -> std::io::Result<Option<String>> { Ok(None) }
    fn settings_perm_rules(&self) -> Vec<moe_core::permrules::PermRule> { vec![] }
    fn settings_perm_scopes(&self) -> Vec<String> { vec![] }
    fn settings_native(&self) -> bool { false }
    fn settings_stamp(&self) -> u64 { 0 }
    fn toasts(&self) -> &moe_ui::toast::Toasts { &self.toasts }
    fn progress_pop(&self) -> (bool, bool) { (false, false) }
    fn agent_band_shown(&self) -> Option<(std::sync::Arc<serde_json::Value>, bool)> { None }
    fn plugin_bands(&self) -> Vec<moe_ui::bands::PluginBand> { vec![] }
    fn plugins_loading(&self) -> moe_ui::bands::PluginsLoading { None }
    fn title_bar_model(&self, p: &moe_ui::theme::Pal) -> moe_ui::chrome::TitleBarModel {
        moe_ui::chrome::TitleBarModel {
            has_session: false, board: None, sidebar_open: true, inspector_open: false, project: "moe".into(), title: "moe".into(), renaming: false, card_pop: None,
            orch_switch: None, awake_mode: moe_core::keep_awake::KeepAwakeMode::default(), awake_hold: None, view_mode: moe_ui::ui::TranscriptView::Normal,
            back: false, fwd: false, side_on: false, current: None, plugin_buttons: vec![], pending_busy: false, slow_io: None,
            // The host and what this device may do there (card #749); the link is up once the daemon said the scope.
            host_pill: self.host.clone().map(|host| moe_ui::chrome::HostPill { host, up: self.scope != crate::Scope::Unknown, control: self.scope.writes() }),
        }
    }
    fn rename_input(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn slow_io_pop(&self) -> (bool, bool) { (false, false) }
    fn booting(&self) -> bool { false }
    /// The files of presented items are on the host, and a browser never reads the host's files: cards show their note, and a picture is a blob.
    fn files_local(&self) -> bool { false }
    /// Open and download of a presented file go through `GetBlob` with the session and the path (card #727, ADR 0102).
    fn files_by_blob(&self) -> bool { true }
    fn frame_focus(&self) -> &gpui::FocusHandle { &self.focus }
    fn board_project(&self) -> Option<PathBuf> { self.board_project.clone() }
    fn creating(&self) -> bool { false }
    fn members_open(&self) -> bool { false }
    fn outgoing_tab(&self) -> Option<OutgoingTab> { None }
    fn loading_plugin(&self) -> Option<String> { None }
}
