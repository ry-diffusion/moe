//! Card #691: the frame draws the whole window from a fake shell, with no `moe` crate in sight. This is what a remote client does: it implements
//! [`ShellReads`] and [`ShellActions`] over what the daemon sent and hands its entity to [`Ui::frame`]. The fake holds nothing: an empty
//! window with the sidebar open, drawn in the light and the dark theme. A method the frame should not need panics, so a new dependency of the
//! frame on the shell shows up here.

#![allow(unused_variables, clippy::needless_pass_by_value, clippy::unused_self, clippy::too_many_lines, clippy::default_trait_access)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui::component::input::{InputState, TextareaState};
use gpui::{AppContext as _, AnyView, App, Context, Entity, FocusHandle, IntoElement, ListState, Render, ScrollHandle, TestAppContext, Window};
use moe_proto::client::ItemWindow;
use moe_proto::{SessionRead, SessionsRead};
use gpui::{ParentElement as _, Styled as _};
use moe_ui::Ui;
use moe_ui::shell::{OutgoingTab, QueueOp, ShellActions, ShellReads};

/// Card #771: the sessions the fake lists (none unless a test adds some).
#[derive(Default)]
struct FakeSessions(Vec<moe_host::session::Session>);

impl SessionsRead for FakeSessions {
    fn get(&self, id: u64) -> Option<&dyn SessionRead> {
        self.0.iter().find(|s| s.id == id).map(|s| s as &dyn SessionRead)
    }
    fn by_key(&self, _: &str) -> Option<&dyn SessionRead> {
        None
    }
    fn all(&self) -> Box<dyn Iterator<Item = &dyn SessionRead> + '_> {
        Box::new(self.0.iter().map(|s| s as &dyn SessionRead))
    }
}

#[allow(dead_code)]
struct NoSessions;

impl SessionsRead for NoSessions {
    fn get(&self, _: u64) -> Option<&dyn SessionRead> {
        None
    }
    fn by_key(&self, _: &str) -> Option<&dyn SessionRead> {
        None
    }
    fn all(&self) -> Box<dyn Iterator<Item = &dyn SessionRead> + '_> {
        Box::new(std::iter::empty())
    }
}

/// A client with nothing in it: no sessions, no board, no plugins.
struct Fake {
    ui: Ui,
    i18n: moe_i18n::I18n,
    list: ListState,
    input: Entity<InputState>,
    textarea: Entity<TextareaState>,
    focus: FocusHandle,
    selected: HashSet<u64>,
    scroll: ScrollHandle,
    search: moe_ui::search::SbSearch,
    toasts: moe_ui::toast::Toasts,
    res: moe_ui::taskmgr::ResData,
    /// Card #699: when set, the window draws this one item of this session instead of the frame, and the shell calls below are recorded.
    row: Option<(moe_host::session::Session, moe_core::Item)>,
    calls: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    /// Card #735: the Code tab's projects, their layout (edits apply to it, as the Host does) and the work folders no session uses.
    projects: Vec<PathBuf>,
    layout: moe_core::sidebar_layout::SidebarLayout,
    code_tab: bool,
    folders: Vec<(PathBuf, String)>,
    /// Card #771: the sessions, the lane of each card, and whether the sidebar is closed.
    sessions: FakeSessions,
    lanes: std::collections::HashMap<i64, String>,
    closed: bool,
}

impl Fake {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            ui: Ui::default(),
            i18n: moe_i18n::I18n::new(moe_i18n::Lang::En),
            list: ListState::new(0, gpui::ListAlignment::Bottom, gpui::px(100.)),
            input: cx.new(|cx| InputState::new(window, cx)),
            textarea: cx.new(|cx| TextareaState::new(window, cx)),
            focus: cx.focus_handle(),
            selected: HashSet::new(),
            scroll: ScrollHandle::new(),
            search: moe_ui::search::SbSearch::default(),
            toasts: moe_ui::toast::Toasts::default(),
            res: moe_ui::taskmgr::ResData::default(),
            row: None,
            calls: Default::default(),
            projects: vec![],
            layout: Default::default(),
            code_tab: false,
            folders: vec![],
            sessions: FakeSessions::default(),
            lanes: Default::default(),
            closed: false,
        }
    }
}

impl Render for Fake {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((s, item)) = &self.row {
            let p = moe_ui::theme::Pal::of(cx);
            let el = self.ui.item(&self.i18n, self, s, 0, item, &p, cx);
            return gpui::div().w(gpui::px(900.)).child(el).into_any_element();
        }
        Ui::frame(self, window, cx).into_any_element()
    }
}

impl ShellActions for Fake {
    fn ui_mut(&mut self) -> &mut moe_ui::ui::Ui { &mut self.ui }
    fn sync_open_session_mirror(&mut self, cx: &mut Context<Self>) {}
    fn ask_older(&mut self, sid: u64) -> bool { false }
    fn recompute_chat_find(&mut self, jump_first: bool, cx: &mut Context<Self>) {}
    fn apply_restore_scroll(&mut self, sid: u64, rows: &[(usize, usize)], items: usize) {}
    fn note_scroll(&mut self, key: &str, mark: moe_ui::last_view::ScrollMark, cx: &mut Context<Self>) {}
    fn queue_action(&mut self, sid: u64, mid: u64, op: QueueOp, window: &mut Window, cx: &mut Context<Self>) {}
    fn step_chat_find(&mut self, forward: bool, cx: &mut Context<Self>) {}
    fn close_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn jump_to_latest(&mut self, cx: &mut Context<Self>) {}
    fn open_card_ref(&mut self, id: i64, cx: &mut Context<Self>) {}
    fn open_board(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn open_create(&mut self, cx: &mut Context<Self>) {}
    fn fill_composer(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {}
    fn design_open_ref(&mut self, meta: &moe_core::DesignMeta, window: &mut Window, cx: &mut Context<Self>) {}
    fn toggle_open(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {}
    fn select_session(&mut self, id: u64, cx: &mut Context<Self>) {}
    fn show_artifact(&mut self, sid: u64, id: String, version: Option<u32>, cx: &mut Context<Self>) {}
    fn fork_at(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {}
    fn retry(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {}
    fn edit_message(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {}
    fn perform_rewind(&mut self, sid: u64, idx: usize, restore_files: bool, window: &mut Window, cx: &mut Context<Self>) {}
    fn rename_project(&mut self, project: &Path, name: &str, cx: &mut Context<Self>) {}
    fn pick_project_icon(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn set_project_icon(&mut self, project: &Path, icon: Option<PathBuf>, cx: &mut Context<Self>) {}
    fn send_suggestion(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {}
    fn group_row(&self, sid: u64, idx: usize, p: &moe_ui::theme::Pal, cx: &mut Context<Self>) -> (gpui::AnyElement, bool) { unimplemented!("fake shell: group_row") }
    fn start_reply(&mut self, to: moe_ui::group_chat::ReplyTo, window: &mut Window, cx: &mut Context<Self>) {}
    fn cancel_reply(&mut self, cx: &mut Context<Self>) {}
    fn open_participant_session(&mut self, sid: u64, project: &Path, cx: &mut Context<Self>) {}
    fn changes_scope(&mut self, sid: u64) -> bool { false }
    fn changes_refresh(&mut self, sid: u64, open: Option<String>, cx: &mut Context<Self>) {}
    fn run_git_action(&mut self, cwd: PathBuf, bin: &'static str, args: Vec<String>, ok_msg: String, clear_commit: bool, window: &mut Window, cx: &mut Context<Self>) {}
    fn send_review(&mut self, sid: u64, text: String, cx: &mut Context<Self>) {}
    fn open_blast_radius(&mut self, cwd: PathBuf, files: Vec<(String, u64, u64)>, window: &mut Window, cx: &mut Context<Self>) {}
    fn card_tooltip(&self, id: i64) -> Option<Box<dyn FnOnce(&mut App) -> AnyView>> { None }
    fn term_prepare(&mut self, sid: u64, rows: u16, cols: u16, cx: &mut Context<Self>) -> Result<(), String> { Err(String::new()) }
    fn term_select(&mut self, sid: u64, id: u32, window: &mut Window, cx: &mut Context<Self>) {}
    fn term_key(&mut self, sid: u64, ev: &gpui::KeyDownEvent, cx: &mut Context<Self>) {}
    fn browser_prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> { Err(String::new()) }
    fn browser_nav(&mut self, to: moe_ui::browser::BrowserNav) {}
    fn browser_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn browser_place(&mut self, bounds: gpui::Bounds<gpui::Pixels>) {}
    fn res_start(&mut self, cx: &mut Context<Self>) {}
    fn res_measure(&mut self, cx: &mut Context<Self>) {}
    fn res_kill(&mut self, owner: &str, procs: Vec<(u32, String)>, cx: &mut Context<Self>) {}
    fn res_stop_session(&mut self, sid: u64, cx: &mut Context<Self>) {}
    fn res_remove_worktree(&mut self, wt: moe_ui::taskmgr::ResWt, window: &mut Window, cx: &mut Context<Self>) {}
    fn layout_mut(&mut self, sid: u64) -> &mut moe_ui::tiles::Layout { unimplemented!("fake shell: layout_mut") }
    fn save_layout(&mut self, sid: u64, force: bool) {}
    fn toggle_pane(&mut self, pane: moe_ui::tiles::Pane, window: &mut Window, cx: &mut Context<Self>) {}
    fn place_pane(&mut self, sid: u64, pane: moe_ui::tiles::Pane, to: moe_ui::tiles::Placement, view: Option<(String, String)>, window: &mut Window, cx: &mut Context<Self>) {}
    fn show_plugin_view(&mut self, sid: u64, plugin: String, id: String, cx: &mut Context<Self>) {}
    fn toggle_plugin_view(&mut self, sid: u64, plugin: String, id: String, cx: &mut Context<Self>) {}
    fn hide_browser(&mut self) {}
    fn plugin_action(&mut self, plugin: &str, action: String) {}
    fn ask_answer(&mut self, sid: u64, idx: usize, option: usize, cx: &mut Context<Self>) {}
    fn ask_answer_rule(&mut self, sid: u64, idx: usize, verdict: moe_core::permrules::Verdict, cx: &mut Context<Self>) {}
    fn ask_pick(&mut self, sid: u64, idx: usize, o: usize, window: &mut Window, cx: &mut Context<Self>) {}
    fn ask_step(&mut self, sid: u64, idx: usize, step: moe_ui::ask::AskStep, focus: bool, window: &mut Window, cx: &mut Context<Self>) {}
    fn ask_overrule(&mut self, sid: u64, text: String, cx: &mut Context<Self>) {}
    fn composer_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn composer_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn composer_pick_images(&mut self, cx: &mut Context<Self>) {}
    fn composer_pick_folder(&mut self, cx: &mut Context<Self>) {}
    fn composer_attach_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {}
    fn composer_paste(&mut self, cx: &mut Context<Self>) -> bool { false }
    fn composer_remove_image(&mut self, n: usize, cx: &mut Context<Self>) {}
    fn composer_remove_file(&mut self, n: usize, cx: &mut Context<Self>) {}
    fn composer_key(&mut self, key: moe_ui::composer::ComposerKey, window: &mut Window, cx: &mut Context<Self>) {}
    fn composer_slash_pick(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {}
    fn composer_slash_close(&mut self, cx: &mut Context<Self>) {}
    fn composer_wake(&mut self, sid: u64, cx: &mut Context<Self>) {}
    fn composer_set_agent(&mut self, code: &str, cx: &mut Context<Self>) {}
    fn composer_migrate(&mut self, sid: u64, code: &str, cx: &mut Context<Self>) {}
    fn composer_set_choice(&mut self, model: Option<String>, effort: Option<String>, cx: &mut Context<Self>) {}
    fn composer_set_mode(&mut self, mode: String, cx: &mut Context<Self>) {}
    fn composer_ring_open(&mut self, open: bool, cx: &mut Context<Self>) {}
    fn composer_pick_machine(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {}
    fn composer_pick_task_machine(&mut self, machine: Option<String>, cx: &mut Context<Self>) {}
    fn composer_add_machine(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn create_example(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {}
    fn create_see_plan(&mut self, cx: &mut Context<Self>) {}
    fn create_edit_idea(&mut self, cx: &mut Context<Self>) {}
    fn create_change_parent(&mut self, cx: &mut Context<Self>) {}
    fn create_confirm(&mut self, cx: &mut Context<Self>) {}
    fn new_project(&mut self, cx: &mut Context<Self>) {}
    fn setup_act(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>) {}
    fn setup_stop(&mut self, cx: &mut Context<Self>) {}
    fn setup_copy(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>) {}
    fn setup_confirm(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>) {}
    fn create_open_board(&mut self, cx: &mut Context<Self>) {}
    fn set_tab(&mut self, to: moe_ui::tab::MainTab, cx: &mut Context<Self>) {}
    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn pick_folder(&mut self, cx: &mut Context<Self>) {}
    fn new_chat_with_bot(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {}
    fn toggle_archived(&mut self, cx: &mut Context<Self>) {}
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn click_session(&mut self, id: u64, modifiers: gpui::Modifiers, visible: &[u64], cx: &mut Context<Self>) {}
    fn move_session(&mut self, moved: u64, before: u64, cx: &mut Context<Self>) {}
    fn select_project(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>) {}
    fn start_orchestrator(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn toggle_project(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn edit_layout(&mut self, op: moe_core::sidebar_layout::LayoutOp, cx: &mut Context<Self>) {
        self.calls.borrow_mut().push(format!("layout {op:?}"));
        op.apply(&mut self.layout);
        cx.notify();
    }
    fn new_in(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {}
    fn toggle_agents_open(&mut self, coordinator: u64, cx: &mut Context<Self>) {}
    fn toggle_worktrees_shown(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn archived_load_more(&mut self, max: f32, cx: &mut Context<Self>) {}
    fn archive_via_client(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {}
    fn delete_sessions(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {}
    fn clear_session_selection(&mut self, cx: &mut Context<Self>) {}
    fn open_search_hit(&mut self, sid: u64, query: String, window: &mut Window, cx: &mut Context<Self>) {}
    fn session_menu(&self, sid: u64, bulk: Option<Vec<u64>>, cx: &Context<Self>) -> moe_ui::sidebar::MenuFn { std::rc::Rc::new(|m, _, _| m) }
    fn project_menu(&self, entity: gpui::Entity<Self>, project: &Path, has_coord: bool) -> moe_ui::sidebar::MenuFn { std::rc::Rc::new(|m, _, _| m) }
    fn toggle_board_details(&mut self, cx: &mut Context<Self>) {}
    fn toggle_paused_lane(&mut self, cx: &mut Context<Self>) {}
    fn board_open_orchestrator(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn board_act(&mut self, project: &Path, act: moe_ui::board::BoardAct, cx: &mut Context<Self>) {}
    fn board_move_card(&mut self, id: i64, lane: &str, cx: &mut Context<Self>) -> Result<(), String> { Ok(()) }
    fn host_request(&mut self, cmd: moe_proto::Command, cx: &mut Context<Self>) -> gpui::Task<Result<moe_proto::Reply, moe_proto::ProtoError>> { gpui::Task::ready(Err(moe_proto::ProtoError::new(moe_proto::ErrorCode::NotAvailable, "not here"))) }
    fn open_autopilot_dialog(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>) {}
    fn watcher_toggle_panel(&mut self, cx: &mut Context<Self>) {}
    fn watcher_pause(&mut self, id: String, paused: bool, cx: &mut Context<Self>) {}
    fn watcher_remove(&mut self, id: String, cx: &mut Context<Self>) {}
    fn watcher_add(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>) {}
    fn design_pick_open(&mut self, card: i64, cx: &mut Context<Self>) {}
    fn design_link(&mut self, card: i64, doc: String, frame: i64, cx: &mut Context<Self>) {}
    fn design_compare(&mut self, doc: String, frame: i64, window: &mut Window, cx: &mut Context<Self>) {}
    fn set_setting(&mut self, cmd: moe_proto::Command, cx: &mut Context<Self>) {}
    fn council_overturn_decision(&mut self, id: i64, cx: &mut Context<Self>) {}
    fn design_seen(&mut self, card: i64, cx: &mut Context<Self>) {}
    fn commit_changes(&mut self, cx: &mut Context<Self>) {}
    fn present_probe(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>) {}
    fn present_open(&mut self, sid: u64, path: String, cx: &mut Context<Self>) { self.calls.borrow_mut().push(format!("open {sid} {path}")); }
    fn present_download(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>) { self.calls.borrow_mut().push(format!("download {sid} {paths:?}")); }
    fn design_refresh(&mut self, root: PathBuf, want: Option<String>, epoch: u64, cx: &mut Context<Self>) {}
    fn design_drop_source(&mut self) {}
    fn design_render(&mut self, key: moe_ui::design::Key, node: i64, scale: f32, epoch: u64, cx: &mut Context<Self>) {}
    fn design_layers(&mut self, key: moe_ui::design::LayerKey, epoch: u64, cx: &mut Context<Self>) {}
    fn design_pick(&mut self, doc: String, layer: i64, epoch: u64, cx: &mut Context<Self>) {}
    fn design_comment(&mut self, op: moe_core::design::CommentOp, doc: String, epoch: u64, cx: &mut Context<Self>) {}
    fn design_preview(&mut self, doc: String, epoch: u64, cx: &mut Context<Self>) {}
    fn design_set_thumb_h(&mut self, h: f32, cx: &mut Context<Self>) {}
    fn design_to_composer(&mut self, line: String, window: &mut Window, cx: &mut Context<Self>) {}
    fn set_setting_flag(&mut self, key: &moe_ui::settings::SettingKey, on: bool, cx: &mut Context<Self>) {}
    fn set_setting_text(&mut self, key: &moe_ui::settings::SettingKey, value: String, cx: &mut Context<Self>) {}
    fn set_setting_text_in(&mut self, key: &moe_ui::settings::SettingKey, value: String, window: &mut Window, cx: &mut Context<Self>) {}
    fn settings_plugin_enabled(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {}
    fn settings_open_plugins_dir(&mut self, cx: &mut Context<Self>) {}
    fn settings_probe(&mut self, cx: &mut Context<Self>) {}
    fn settings_seen(&mut self, cx: &mut Context<Self>) {}
    fn settings_add_profile(&mut self, engine: &str, cx: &mut Context<Self>) {}
    fn settings_sign_in(&mut self, profile: &str) {}
    fn settings_remove_profile(&mut self, profile: &str, cx: &mut Context<Self>) {}
    fn settings_bot_add(&mut self, name: String, cx: &mut Context<Self>) {}
    fn settings_bot_delete(&mut self, n: usize, cx: &mut Context<Self>) {}
    fn settings_rule_save(&mut self, path: &Path, text: &str, opened: Option<&str>, force: bool) -> std::io::Result<moe_ui::settings::Saved> { unimplemented!("fake shell: settings_rule_save") }
    fn settings_set_perm_rules(&mut self, rules: Vec<moe_core::permrules::PermRule>, cx: &mut Context<Self>) {}
    fn settings_native_item(&mut self, row: moe_ui::settings::NativeRow, window: &mut Window, cx: &mut Context<Self>) -> gpui::component::setting::SettingItem { unimplemented!("fake shell: settings_native_item") }
    fn dismiss_progress(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>) {}
    fn progress_pop_set(&mut self, open: bool, cx: &mut Context<Self>) {}
    fn agent_ui_press(&self, plugin: &str, handle: u64) {}
    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {}
    fn toggle_inspector(&mut self, cx: &mut Context<Self>) {}
    fn toggle_side_area(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn go(&mut self, back: bool, cx: &mut Context<Self>) {}
    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn fork(&mut self, cx: &mut Context<Self>) {}
    fn share(&mut self, cx: &mut Context<Self>) {}
    fn archive(&mut self, cx: &mut Context<Self>) {}
    fn delete_current(&mut self, cx: &mut Context<Self>) {}
    fn open_in(&self, app: Option<&str>, cx: &App) {}
    fn set_keep_awake_mode(&mut self, mode: moe_core::keep_awake::KeepAwakeMode, cx: &mut Context<Self>) {}
    fn set_view_mode(&mut self, mode: moe_ui::ui::TranscriptView, cx: &mut Context<Self>) {}
    fn slow_io_pop_set(&mut self, open: bool, cx: &mut Context<Self>) {}
    fn board_cards(&mut self, project: &Path, cx: &mut Context<Self>) -> std::sync::Arc<Vec<moe_proto::CardView>> { std::sync::Arc::default() }
    fn add_design_ref(&mut self, d: &moe_ui::design_ref::DesignDrag, cx: &mut Context<Self>) {}
    fn dismiss_toast(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>) {}
    fn app_toast_action(&mut self, id: &str, action: &str, cx: &mut Context<Self>) {}
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn toggle_lang(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn copy_last(&mut self, cx: &mut Context<Self>) {}
    fn open_current_board(&mut self, cx: &mut Context<Self>) {}
    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn open_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {}

    fn begin_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn composer_props(&self, p: &moe_ui::theme::Pal, gutter: gpui::Pixels, cx: &mut Context<Self>) -> moe_ui::composer::ComposerProps {
        use moe_ui::composer::{AgentOpt, ModelPick};
        let agent = AgentOpt { code: "claude".into(), name: "Claude".into() };
        moe_ui::composer::ComposerProps {
            input: self.textarea.clone(), running: false, empty: true, multiline: false, wide: false, gutter, images: vec![], files: vec![], design_chips: vec![],
            file_uploads: vec![], attach_hint: None, read_only: false,
            slash: None, sleep: None, folder: "moe".into(), branch: None, can_pick_folder: true,
            machines: Some(moe_ui::composer::MachinePick {
                machines: vec![moe_ui::composer::Machine { id: "here".into(), name: self.i18n.t("this-computer"), os: None, state: moe_ui::composer::MachineState::Here, current: true }],
                tasks: vec![],
                can_add: false,
            }),
            model: ModelPick { agent: agent.clone(), agents: vec![agent], models: vec![], current: None, effort: None, locked: None },
            mode: "default".into(),
            ring: moe_ui::context_ring::ContextPopover {
                pct: 0., ctx_used: 0, ctx_size: 0, categories: vec![], idle_compact: None, limits: vec![], limits_title: String::new(), cost: None, tokens: 0, turns: 0,
                elapsed_secs: 0, title: String::new(), send_hint: String::new(), used_label: String::new(), tokens_label: String::new(), turns_label: String::new(),
            },
            ring_open: (false, false),
            dock: None,
        }
    }
}

impl ShellReads for Fake {
    fn ui(&self) -> &moe_ui::ui::Ui { &self.ui }
    fn i18n(&self) -> &moe_i18n::I18n { &self.i18n }
    fn list(&self) -> &gpui::ListState { &self.list }
    fn chat_find_input(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn current_id(&self) -> Option<u64> { None }
    fn chat_rows(&self, s: &dyn SessionRead) -> std::rc::Rc<Vec<(usize, usize)>> { std::rc::Rc::default() }
    fn items_rev(&self, s: &dyn SessionRead) -> (bool, u64) { (false, 0) }
    fn project_name(&self, project: &Path) -> String { project.file_name().map_or_default(|n| n.to_string_lossy().into_owned()) }
    fn project_icon_file(&self, project: &Path) -> Option<PathBuf> { None }
    fn rewind_info(&self, sid: u64, idx: usize) -> Option<moe_ui::dialogs::RewindInfo> { None }
    fn cwd_name(&self) -> String { String::new() }
    fn sessions(&self) -> &dyn SessionsRead { &self.sessions }
    fn items_of<'a>(&'a self, s: &'a dyn SessionRead) -> ItemWindow<'a> { unimplemented!("fake shell: items_of") }
    fn lane_count(&self, project: &Path, lane: &str) -> usize { 0 }
    fn is_open(&self, sid: u64, idx: usize) -> bool { false }
    fn card_title(&self, id: i64) -> Option<String> { None }
    fn card_code(&self, id: i64) -> String { format!("ZED-{id}") }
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
    fn now_ms(&self) -> u64 { 0 }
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
    fn tab(&self) -> moe_ui::tab::MainTab { if self.code_tab { moe_ui::tab::MainTab::Code } else { moe_ui::tab::MainTab::Chat } }
    fn tabs_enabled(&self) -> bool { false }
    fn door_bot_names(&self) -> Vec<String> { vec![] }
    fn sidebar_open(&self) -> bool { !self.closed }
    fn sidebar_anim(&self) -> u64 { 0 }
    fn code_projects(&self) -> Vec<PathBuf> { self.projects.clone() }
    fn hidden_from_code(&self, id: u64) -> bool { false }
    fn code_running_count(&self) -> usize { 0 }
    fn coordinator(&self, project: &Path) -> Option<u64> { None }
    fn worktrees_of(&self, project: &Path) -> Vec<(PathBuf, String)> { if project == Path::new("/work/proj-a") { self.folders.clone() } else { vec![] } }
    fn is_collapsed(&self, project: &Path) -> bool { false }
    fn sidebar_layout(&self) -> moe_core::sidebar_layout::SidebarLayout { self.layout.clone() }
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
    fn board_open(&self) -> bool { false }
    fn sleeping_until(&self, sid: u64) -> Option<i64> { None }
    fn sleep_clock(&self, until: i64) -> String { String::new() }
    fn card_popover(&self, id: i64) -> Option<std::rc::Rc<dyn Fn(&mut App) -> AnyView>> { None }
    fn card_badge_state(&self, card_id: i64) -> Option<(String, bool, bool, bool)> { self.lanes.get(&card_id).map(|l| (l.clone(), false, false, false)) }
    fn persona_name(&self, card_id: i64) -> Option<String> { None }
    fn now_zoned(&self) -> jiff::ZonedDateTime { jiff::ZonedDateTime::now() }
    fn board_head(&self, project: &Path, cards: &[moe_proto::CardView]) -> moe_ui::board_view::BoardHead { unimplemented!("fake shell: board_head") }
    fn board_picker_entries(&self, project: &Path, which: moe_ui::board_view::Picker) -> Vec<moe_ui::board::MenuEntry> { vec![] }
    fn worker_footer_of(&self, card: &moe_proto::CardView) -> Option<moe_ui::board_view::WorkerFooter> { None }
    fn watcher_rows_of(&self, project: &Path) -> Vec<moe_ui::board_view::WatcherRowView> { vec![] }
    fn autopilot_model(&self, project: &Path) -> moe_ui::autopilot_dialog::AutopilotModel { unimplemented!("fake shell: autopilot_model") }
    fn design_changed_of(&self, id: i64) -> Option<(String, i64)> { None }
    fn watcher_input(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn board_lanes_scroll(&self) -> &gpui::ScrollHandle { &self.scroll }
    fn inspector_open(&self) -> bool { false }
    fn inspector_anim(&self) -> u64 { 0 }
    fn digest(&self, s: &dyn SessionRead) -> std::rc::Rc<moe_proto::SessionDigest> { unimplemented!("fake shell: digest") }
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
    fn settings_rule_read(&self, path: &Path) -> std::io::Result<Option<String>> { unimplemented!("fake shell: settings_rule_read") }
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
            has_session: false, board: None, sidebar_open: !self.closed, inspector_open: false, project: "moe".into(), title: "moe".into(), renaming: false, card_pop: None,
            orch_switch: None, awake_mode: moe_core::keep_awake::KeepAwakeMode::default(), awake_hold: None, view_mode: moe_ui::ui::TranscriptView::Normal,
            back: false, fwd: false, side_on: false, current: None, plugin_buttons: vec![], pending_busy: false, host_pill: None, slow_io: None,
        }
    }
    fn rename_input(&self) -> &gpui::Entity<gpui::component::input::InputState> { &self.input }
    fn slow_io_pop(&self) -> (bool, bool) { (false, false) }
    fn booting(&self) -> bool { false }
    fn frame_focus(&self) -> &gpui::FocusHandle { &self.focus }
    fn board_project(&self) -> Option<PathBuf> { None }
    fn creating(&self) -> bool { false }
    fn members_open(&self) -> bool { false }
    fn outgoing_tab(&self) -> Option<OutgoingTab> { None }
    fn loading_plugin(&self) -> Option<String> { None }
}

fn theme(cx: &mut gpui::VisualTestContext, mode: &str) {
    cx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(mode), Some(w), cx));
    cx.run_until_parked();
    cx.update(gpui::Window::simulate_next_frame);
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

#[gpui::test]
fn the_frame_draws_the_window_from_a_fake_shell_in_light_and_dark(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::component::init(cx);
        moe_ui::motion::Motion::set_reduce(cx, true);
    });
    let (_fake, vcx) = cx.add_window_view(Fake::new);
    for mode in ["light", "dark"] {
        theme(vcx, mode);
        for sel in ["tb-wrap", "tb-row", "sb-top", "sb-footer", "composer-box"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{mode}: {sel} draws from the fake shell");
        }
    }
}

/// Card #699: a chat row with presented files, drawn by `Ui::item` over a recording shell. Open and Download reach `ShellActions` with the session
/// and the exact path (as `String`s, so nothing is a command line), and Download all with every path.
#[gpui::test]
fn open_and_download_reach_the_shell_with_the_exact_paths(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::component::init(cx);
        moe_ui::motion::Motion::set_reduce(cx, true);
    });
    let name = "a; rm -rf ~ $(id).3mf";
    let (a, b) = (format!("/work/out/{name}"), "/work/out/notes.pdf".to_string());
    let file = |path: &str, name: &str| moe_core::FileRef { path: path.into(), name: name.into(), size: 10, kind: moe_core::FileKind::File, unreachable: false };
    let item = moe_core::Item::Files { caption: String::new(), files: vec![file(&a, name), file(&b, "notes.pdf")] };
    let session = moe_host::session::Session::new(7, moe_acp::AgentKind::Claude, "/work".into(), moe_core::Level::Off);
    let (fake, vcx) = cx.add_window_view(Fake::new);
    fake.update(vcx, |f, _| {
        for p in [&a, &b] {
            f.ui.presented.insert(p.clone(), moe_ui::present::Presented::File);
        }
        f.row = Some((session, item));
    });
    vcx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(800.)));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    // Two cards share the selector names; the debug selector resolves to the last one drawn, the second file's.
    for sel in ["file-open", "file-download", "download-all"] {
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
        vcx.simulate_click(b.center(), gpui::Modifiers::default());
    }
    let calls = fake.read_with(vcx, |f, _| f.calls.borrow().clone());
    assert_eq!(calls, [format!("open 7 {b}"), format!("download 7 {:?}", vec![&b]), format!("download 7 {:?}", vec![&a, &b])]);
}

/// Card #735: a Code tab with two groups, one project in each and two loose, drawn from the fake shell.
fn grouped_fake(cx: &mut TestAppContext) -> (Entity<Fake>, &mut gpui::VisualTestContext) {
    use moe_core::sidebar_layout::{Slot, SidebarLayout};
    cx.update(|cx| {
        gpui::component::init(cx);
        moe_ui::motion::Motion::set_reduce(cx, true);
    });
    let (fake, vcx) = cx.add_window_view(Fake::new);
    fake.update(vcx, |f, _| {
        f.code_tab = true;
        f.projects = ["proj-a", "proj-b", "proj-c", "proj-d"].map(|n| PathBuf::from(format!("/work/{n}"))).to_vec();
        f.folders = vec![(PathBuf::from("/work/proj-a-wt1"), "feat-1".into()), (PathBuf::from("/work/proj-a-wt2"), "feat-2".into())];
        let mut l = SidebarLayout::default();
        l.create_group("Empresa");
        l.create_group("Pessoal");
        l.move_project("/work/proj-a", Slot::Group(0), None);
        l.move_project("/work/proj-b", Slot::Group(1), None);
        f.layout = l;
    });
    vcx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(800.)));
    redraw(vcx);
    (fake, vcx)
}

fn drawn_rows(vcx: &mut gpui::VisualTestContext) -> usize {
    ["proj-row-0", "proj-row-1", "proj-row-2", "proj-row-3"].into_iter().filter(|s| vcx.debug_bounds(s).is_some()).count()
}

/// The pointer goes there first, as a real one does: gpui hit-tests a press with where the pointer last was.
fn click(vcx: &mut gpui::VisualTestContext, at: gpui::Point<gpui::Pixels>) {
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::default());
    vcx.simulate_click(at, gpui::Modifiers::default());
}

fn redraw(vcx: &mut gpui::VisualTestContext) {
    for _ in 0..3 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(100));
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    vcx.run_until_parked();
}

/// Row height of reference, a 16-point icon, group headers, and no "Other work folders" row (only a hover count).
#[gpui::test]
fn the_sidebar_draws_group_headers_compact_rows_and_no_other_folders_row(cx: &mut TestAppContext) {
    let (fake, vcx) = grouped_fake(cx);
    for sel in ["grp-0", "grp-1", "grp-18446744073709551614", "proj-row-0", "proj-row-3"] {
        assert!(vcx.debug_bounds(sel).is_some(), "{sel} is drawn");
    }
    assert!(vcx.debug_bounds("grp-18446744073709551615").is_none(), "Pinned is hidden while empty");
    // Reference row height (card #709's measure), not the old taller row.
    let row = vcx.debug_bounds("proj-row-0").unwrap();
    let want = f32::from(moe_ui::theme::z(moe_ui::scale::ROW_LIST));
    assert!((f32::from(row.size.height) - want).abs() < 1., "row {:?} vs {want}", row.size.height);
    let icon = vcx.debug_bounds("proj-icon-0").unwrap();
    let want = f32::from(moe_ui::theme::z(moe_ui::sidebar_measures::PROJECT_ICON));
    assert!((f32::from(icon.size.width) - want).abs() < 1., "icon {:?} vs {want}", icon.size.width);
    // proj-a has two unused work folders: no row for them, and the count shows only while the row is hovered.
    assert!(vcx.debug_bounds("wt-hidden-0").is_none() && vcx.debug_bounds("proj-wt-0").is_none());
    vcx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
    redraw(vcx);
    assert!(vcx.debug_bounds("proj-wt-0").is_some(), "the count appears on hover");
    // And the layout was never changed by drawing.
    assert!(fake.read_with(vcx, |f, _| f.calls.borrow().is_empty()));
}

/// Fold a group by its header and open it again: the fold goes through the shell (the Host saves it) and the rows follow.
#[gpui::test]
fn a_group_folds_and_opens_from_its_header(cx: &mut TestAppContext) {
    let (fake, vcx) = grouped_fake(cx);
    assert!(vcx.debug_bounds("proj-row-0").is_some());
    let head = vcx.debug_bounds("grp-0").unwrap();
    click(vcx, head.center());
    redraw(vcx);
    assert!(fake.read_with(vcx, |f, _| f.layout.groups[0].folded), "the layout holds the fold");
    // Empresa folded: its project is gone, the next group's is the first row now.
    assert_eq!(drawn_rows(vcx), 3, "Empresa's project left");
    let saved = fake.read_with(vcx, |f, _| f.layout.clone());
    // A new window over the saved layout draws the same fold (what a remote client reads).
    assert!(saved.sections(&fake.read_with(vcx, |f, _| f.projects.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()))[0].folded);
    let head = vcx.debug_bounds("grp-0").unwrap();
    click(vcx, head.center());
    redraw(vcx);
    assert!(!fake.read_with(vcx, |f, _| f.layout.groups[0].folded));
    assert_eq!(drawn_rows(vcx), 4);
}

/// Dragging a project row onto another puts it before that one, across groups; the shell gets one `MoveProject`.
#[gpui::test]
fn dragging_a_project_onto_a_row_moves_it_across_groups(cx: &mut TestAppContext) {
    let (fake, vcx) = grouped_fake(cx);
    // Rows in order: proj-a (Empresa), proj-b (Pessoal), proj-c, proj-d (No group).
    let from = vcx.debug_bounds("proj-row-2").unwrap().center();
    let to = vcx.debug_bounds("proj-row-0").unwrap().center();
    vcx.simulate_mouse_move(from, None, gpui::Modifiers::default());
    vcx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::default());
    vcx.simulate_mouse_move(gpui::point(from.x + gpui::px(4.), from.y - gpui::px(20.)), Some(gpui::MouseButton::Left), gpui::Modifiers::default());
    vcx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), gpui::Modifiers::default());
    vcx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::default());
    redraw(vcx);
    let l = fake.read_with(vcx, |f, _| f.layout.clone());
    assert_eq!(l.groups[0].projects, ["/work/proj-c", "/work/proj-a"], "c landed before a, in Empresa: {l:?}");
    assert!(fake.read_with(vcx, |f, _| f.calls.borrow().iter().any(|c| c.contains("MoveProject"))));
}

// ── Card #771: the group column ─────────────────────────────────────────────────────────────────────────────────────────────

fn bounds_of(vcx: &mut gpui::VisualTestContext, sels: &[&'static str]) -> Vec<Option<gpui::Bounds<gpui::Pixels>>> {
    sels.iter().map(|s| vcx.debug_bounds(s)).collect()
}

fn set_column(fake: &Entity<Fake>, vcx: &mut gpui::VisualTestContext, on: bool) {
    fake.update(vcx, |f, cx| {
        f.ui.group_column = on;
        cx.notify();
    });
    redraw(vcx);
}

const COLUMN_SELS: [&str; 5] = ["group-column", "gcol-all", "gcol-pinned", "gcol-0", "gcol-1"];
const FRAME_SELS: [&str; 10] = ["tb-wrap", "tb-row", "tb-left", "tb-mid", "sb-top", "sb-footer", "grp-0", "grp-1", "proj-row-0", "proj-row-3"];

/// Off (the default) nothing of the column is drawn and every part of the window sits where it sat; turning it on and off again
/// (what the switch in Settings does, with no restart) gives the same window back, in the light and the dark theme.
#[gpui::test]
fn the_group_column_is_off_by_default_and_off_the_window_is_the_one_of_before(cx: &mut TestAppContext) {
    let (fake, vcx) = grouped_fake(cx);
    assert!(!fake.read_with(vcx, |f, _| f.ui.group_column), "off by default");
    for mode in ["light", "dark"] {
        theme(vcx, mode);
        redraw(vcx);
        for sel in COLUMN_SELS {
            assert!(vcx.debug_bounds(sel).is_none(), "{mode}: {sel} is not drawn while the option is off");
        }
        let before = bounds_of(vcx, &FRAME_SELS);
        assert!(before.iter().all(Option::is_some), "{mode}: {before:?}");
        set_column(&fake, vcx, true);
        assert!(vcx.debug_bounds("group-column").is_some(), "{mode}: on at once, with no restart");
        assert_ne!(bounds_of(vcx, &FRAME_SELS), before, "{mode}: the column takes room");
        set_column(&fake, vcx, false);
        assert_eq!(bounds_of(vcx, &FRAME_SELS), before, "{mode}: off again, every bound is the one of before");
        assert!(vcx.debug_bounds("group-column").is_none());
    }
    assert!(fake.read_with(vcx, |f, _| f.calls.borrow().is_empty()), "the option never edits the layout");
}

/// On, in both themes: the column is at the window's left edge with its measured width, the sidebar and the title bar's left
/// group move over by exactly that, and the icons are All, Pinned and the groups in the order of card #735, All lit.
#[gpui::test]
fn the_group_column_draws_left_of_the_sidebar_in_light_and_dark(cx: &mut TestAppContext) {
    let (fake, vcx) = grouped_fake(cx);
    let (top0, left0, mid0) = (vcx.debug_bounds("sb-top").unwrap(), vcx.debug_bounds("tb-left").unwrap(), vcx.debug_bounds("tb-mid").unwrap());
    set_column(&fake, vcx, true);
    let col_w = f32::from(moe_ui::theme::z(moe_ui::group_column::COL_W));
    let tile = f32::from(moe_ui::theme::z(moe_ui::group_column::TILE));
    for mode in ["light", "dark"] {
        theme(vcx, mode);
        redraw(vcx);
        let col = vcx.debug_bounds("group-column").unwrap_or_else(|| panic!("{mode}: the column is drawn"));
        assert!(f32::from(col.origin.x).abs() < 0.5 && (f32::from(col.size.width) - col_w).abs() < 0.5, "{mode}: {col:?}");
        let bar = f32::from(moe_ui::theme::z(moe_ui::chrome::BAR_H));
        assert!((f32::from(col.origin.y) - bar).abs() < 0.5, "{mode}: its border starts under the title bar, clear of the traffic lights: {col:?}");
        let window_h = vcx.update(|w, _| f32::from(w.viewport_size().height));
        assert!((f32::from(col.origin.y + col.size.height) - window_h).abs() < 0.5, "{mode}: and reaches the window's bottom: {col:?}");
        let top = vcx.debug_bounds("sb-top").unwrap();
        assert!((f32::from(top.origin.x - top0.origin.x) - col_w).abs() < 0.5, "{mode}: the sidebar starts after the column");
        assert_eq!(top.size, top0.size, "{mode}: and keeps its own width");
        let (left, mid) = (vcx.debug_bounds("tb-left").unwrap(), vcx.debug_bounds("tb-mid").unwrap());
        assert!((f32::from(left.size.width - left0.size.width) - col_w).abs() < 0.5, "{mode}: the title bar's left group covers the column too");
        assert!((f32::from(mid.origin.x - mid0.origin.x) - col_w).abs() < 0.5, "{mode}: the main area starts after both");
        // Top to bottom: All, Pinned, Empresa, Pessoal; each a square inside the column, under the title bar.
        let ys: Vec<f32> = ["gcol-all", "gcol-pinned", "gcol-0", "gcol-1"]
            .into_iter()
            .map(|sel| {
                let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{mode}: {sel} is drawn"));
                assert!((f32::from(b.size.width) - tile).abs() < 0.5 && (f32::from(b.size.height) - tile).abs() < 0.5, "{mode}: {sel} {b:?}");
                assert!(b.origin.x >= col.origin.x && b.origin.x + b.size.width <= col.origin.x + col.size.width, "{mode}: {sel} is inside the column");
                f32::from(b.origin.y)
            })
            .collect();
        assert!(ys.windows(2).all(|w| w[0] < w[1]), "{mode}: {ys:?}");
        assert!(ys[0] > f32::from(moe_ui::theme::z(moe_ui::chrome::BAR_H)), "{mode}: the icons start under the title bar");
        assert!(vcx.debug_bounds("gcol-2").is_none(), "{mode}: one icon per group, no more");
        let (lit, all) = (vcx.debug_bounds("gcol-active").expect("one icon is lit"), vcx.debug_bounds("gcol-all").unwrap());
        assert!(all.contains(&lit.origin), "{mode}: All is the one in use");
    }
}

/// A click on a group's icon lists only that group; a click on the lit icon lists everything again; Pinned with nothing pinned
/// says so; an empty group says it is empty; and a filter whose group is gone lists everything.
#[gpui::test]
fn a_click_on_a_group_icon_filters_the_sidebar_to_that_group(cx: &mut TestAppContext) {
    let (fake, vcx) = grouped_fake(cx);
    set_column(&fake, vcx, true);
    assert_eq!(drawn_rows(vcx), 4);
    let icon = |vcx: &mut gpui::VisualTestContext, sel: &'static str| vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).center();
    // Empresa: its header and its one project; Pessoal and No group are gone.
    let at = icon(vcx, "gcol-0");
    click(vcx, at);
    redraw(vcx);
    assert_eq!(fake.read_with(vcx, |f, _| f.ui.group_filter), moe_ui::group_column::GroupFilter::Group(0));
    assert_eq!(drawn_rows(vcx), 1, "only Empresa's project");
    assert!(vcx.debug_bounds("grp-0").is_some() && vcx.debug_bounds("grp-1").is_none() && vcx.debug_bounds("grp-18446744073709551614").is_none());
    let (lit, own) = (vcx.debug_bounds("gcol-active").unwrap(), vcx.debug_bounds("gcol-0").unwrap());
    assert!(own.contains(&lit.origin), "Empresa is lit");
    // Pessoal replaces it.
    let at = icon(vcx, "gcol-1");
    click(vcx, at);
    redraw(vcx);
    assert_eq!(drawn_rows(vcx), 1);
    assert!(vcx.debug_bounds("grp-1").is_some() && vcx.debug_bounds("grp-0").is_none());
    // The lit icon again: everything.
    let at = icon(vcx, "gcol-1");
    click(vcx, at);
    redraw(vcx);
    assert_eq!(fake.read_with(vcx, |f, _| f.ui.group_filter), moe_ui::group_column::GroupFilter::All);
    assert_eq!(drawn_rows(vcx), 4);
    // Pinned with nothing pinned: no row, and a line that says why.
    let at = icon(vcx, "gcol-pinned");
    click(vcx, at);
    redraw(vcx);
    assert_eq!(drawn_rows(vcx), 0);
    assert!(vcx.debug_bounds("gcol-no-pinned").is_some());
    // Pin a project: the Pinned filter lists it.
    fake.update(vcx, |f, cx| {
        f.layout.move_project("/work/proj-c", moe_core::sidebar_layout::Slot::Pinned, None);
        cx.notify();
    });
    redraw(vcx);
    assert_eq!(drawn_rows(vcx), 1);
    assert!(vcx.debug_bounds("gcol-no-pinned").is_none() && vcx.debug_bounds("grp-18446744073709551615").is_some());
    // An empty group is still a section, with its header.
    fake.update(vcx, |f, cx| {
        f.layout.create_group("Loja");
        f.ui.group_filter = moe_ui::group_column::GroupFilter::Group(2);
        cx.notify();
    });
    redraw(vcx);
    assert_eq!(drawn_rows(vcx), 0);
    assert!(vcx.debug_bounds("grp-2").is_some() && vcx.debug_bounds("gcol-2").is_some());
    // The groups go away under the filter (another client deleted them): everything is listed, nothing is lost.
    fake.update(vcx, |f, cx| {
        f.layout = moe_core::sidebar_layout::SidebarLayout::default();
        cx.notify();
    });
    redraw(vcx);
    assert_eq!(drawn_rows(vcx), 4);
    assert!(vcx.debug_bounds("gcol-0").is_none());
    // The filter only reads: no layout edit came out of any click.
    assert!(fake.read_with(vcx, |f, _| f.calls.borrow().is_empty()));
    // With the option off the filter is not applied, whatever it was left at.
    fake.update(vcx, |f, _| f.ui.group_filter = moe_ui::group_column::GroupFilter::Pinned);
    set_column(&fake, vcx, false);
    assert_eq!(drawn_rows(vcx), 4);
}

/// The dot comes from the sessions and card lanes the sidebar already has: a working session marks its group as working, a card
/// in "needs you" marks it as waiting (and wins), a quiet group and All have none.
#[gpui::test]
fn a_group_icon_shows_a_dot_for_a_running_worker_or_a_card_waiting_for_you(cx: &mut TestAppContext) {
    let (fake, vcx) = grouped_fake(cx);
    set_column(&fake, vcx, true);
    let dots = ["gcol-dot-0-working", "gcol-dot-0-waiting", "gcol-dot-1-working", "gcol-dot-1-waiting", "gcol-dot-pinned-working", "gcol-dot-all-working"];
    let drawn = |vcx: &mut gpui::VisualTestContext| dots.into_iter().filter(|d| vcx.debug_bounds(d).is_some()).collect::<Vec<_>>();
    assert!(drawn(vcx).is_empty(), "nothing runs: no dot");
    let session = |id: u64, dir: &str| moe_host::session::Session::new(id, moe_acp::AgentKind::Claude, dir.into(), moe_core::Level::Off);
    // A session works in proj-a (Empresa); one in proj-b (Pessoal) is idle.
    fake.update(vcx, |f, cx| {
        let mut a = session(1, "/work/proj-a");
        a.running = true;
        f.sessions.0 = vec![a, session(2, "/work/proj-b")];
        cx.notify();
    });
    redraw(vcx);
    assert_eq!(drawn(vcx), ["gcol-dot-0-working"]);
    let (dot, own) = (vcx.debug_bounds("gcol-dot-0-working").unwrap(), vcx.debug_bounds("gcol-0").unwrap());
    let size = f32::from(moe_ui::theme::z(moe_ui::group_column::DOT));
    assert!((f32::from(dot.size.width) - size).abs() < 0.5, "{dot:?}");
    assert!(dot.center().x > own.center().x && dot.center().y > own.center().y, "the dot sits at the icon's bottom right");
    // Pessoal's session holds card 12, which waits for the user.
    fake.update(vcx, |f, cx| {
        f.sessions.0[1].card_id = Some(12);
        f.lanes.insert(12, "needs_you".into());
        cx.notify();
    });
    redraw(vcx);
    assert_eq!(drawn(vcx), ["gcol-dot-0-working", "gcol-dot-1-waiting"]);
    // Waiting wins over working inside one group; an archived session counts for nothing.
    fake.update(vcx, |f, cx| {
        f.sessions.0[0].card_id = Some(13);
        f.lanes.insert(13, "needs_you".into());
        f.sessions.0[1].archived = true;
        cx.notify();
    });
    redraw(vcx);
    assert_eq!(drawn(vcx), ["gcol-dot-0-waiting"]);
    // The dots stay while a filter is on: they are about every group, not about what is listed.
    fake.update(vcx, |f, cx| {
        f.ui.group_filter = moe_ui::group_column::GroupFilter::Group(1);
        cx.notify();
    });
    redraw(vcx);
    assert_eq!(drawn(vcx), ["gcol-dot-0-waiting"]);
}

/// The sidebar closed: the column closes with it and the main area starts where it starts with the option off.
#[gpui::test]
fn the_group_column_closes_with_the_sidebar(cx: &mut TestAppContext) {
    let (fake, vcx) = grouped_fake(cx);
    fake.update(vcx, |f, cx| {
        f.closed = true;
        cx.notify();
    });
    redraw(vcx);
    let sels = ["tb-left", "tb-mid", "composer-box"];
    let off = bounds_of(vcx, &sels);
    assert!(off.iter().all(Option::is_some), "{off:?}");
    for mode in ["light", "dark"] {
        theme(vcx, mode);
        set_column(&fake, vcx, true);
        assert_eq!(bounds_of(vcx, &sels), off, "{mode}: closed, the window is the same with the option on");
        // Open: both are back.
        fake.update(vcx, |f, cx| {
            f.closed = false;
            cx.notify();
        });
        redraw(vcx);
        assert!(vcx.debug_bounds("gcol-all").is_some() && vcx.debug_bounds("sb-top").is_some(), "{mode}");
        fake.update(vcx, |f, _| f.closed = true);
        set_column(&fake, vcx, false);
    }
}

/// The column's texts exist in pt-BR and in en, and the switch does not carry a brand name.
#[test]
fn the_group_column_texts_are_in_both_languages() {
    let want = [
        ("set-group-column", "Coluna de grupos", "Group column"),
        ("gcol-all", "Todos", "All"),
        ("gcol-empty", "Nenhum projeto neste grupo", "No projects in this group"),
        ("gcol-no-pinned", "Nenhum projeto fixado", "No pinned projects"),
    ];
    let (pt, en) = (moe_i18n::I18n::new(moe_i18n::Lang::PtBr), moe_i18n::I18n::new(moe_i18n::Lang::En));
    for (key, pt_text, en_text) in want {
        assert_eq!(pt.t(key), pt_text, "{key}");
        assert_eq!(en.t(key), en_text, "{key}");
    }
    for i in [&pt, &en] {
        let hint = i.t("set-group-column-hint");
        assert!(hint != "set-group-column-hint" && !hint.is_empty());
        assert!(!format!("{} {hint}", i.t("set-group-column")).to_lowercase().contains("discord"));
    }
}
