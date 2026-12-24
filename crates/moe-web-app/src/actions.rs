//! The write side of the shell. Part 1 is read only (ADR 0099): everything the user could change is a no-op, the few things a reader does (pick a session, open a row, open the board, page back) are real.

#![allow(unused_variables, clippy::needless_pass_by_value, clippy::unused_self, clippy::too_many_lines, clippy::default_trait_access)]

use std::path::{Path, PathBuf};

use gpui::{AnyView, App, Context, Window};
use moe_ui::shell::{QueueOp, ShellActions};

use crate::WebShell;

impl ShellActions for WebShell {
    fn ui_mut(&mut self) -> &mut moe_ui::ui::Ui { &mut self.ui }
    fn sync_open_session_mirror(&mut self, cx: &mut Context<Self>) { self.pump(cx); }
    fn ask_older(&mut self, sid: u64) -> bool { WebShell::ask_older(self, sid) }
    fn recompute_chat_find(&mut self, jump_first: bool, cx: &mut Context<Self>) {}
    fn apply_restore_scroll(&mut self, sid: u64, rows: &[(usize, usize)], items: usize) {}
    fn note_scroll(&mut self, key: &str, mark: moe_ui::last_view::ScrollMark, cx: &mut Context<Self>) {}
    fn queue_action(&mut self, sid: u64, mid: u64, op: QueueOp, window: &mut Window, cx: &mut Context<Self>) {}
    fn step_chat_find(&mut self, forward: bool, cx: &mut Context<Self>) {}
    fn close_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn jump_to_latest(&mut self, cx: &mut Context<Self>) {}
    fn open_card_ref(&mut self, id: i64, cx: &mut Context<Self>) {}
    fn open_board(&mut self, project: PathBuf, cx: &mut Context<Self>) { self.board_project = Some(project); cx.notify(); }
    fn open_create(&mut self, cx: &mut Context<Self>) {}
    fn fill_composer(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {}
    fn design_open_ref(&mut self, meta: &moe_core::DesignMeta, window: &mut Window, cx: &mut Context<Self>) {}
    fn toggle_open(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) { self.toggle(sid, idx, cx); }
    fn select_session(&mut self, id: u64, cx: &mut Context<Self>) { self.select(id, cx); }
    fn show_artifact(&mut self, sid: u64, id: String, version: Option<u32>, cx: &mut Context<Self>) {}
    fn fork_at(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {}
    fn retry(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {}
    fn edit_message(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {}
    fn perform_rewind(&mut self, sid: u64, idx: usize, restore_files: bool, window: &mut Window, cx: &mut Context<Self>) {}
    fn rename_project(&mut self, project: &Path, name: &str, cx: &mut Context<Self>) {}
    fn pick_project_icon(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn set_project_icon(&mut self, project: &Path, icon: Option<PathBuf>, cx: &mut Context<Self>) {}
    fn send_suggestion(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {}
    fn group_row(&self, sid: u64, idx: usize, p: &moe_ui::theme::Pal, cx: &mut Context<Self>) -> (gpui::AnyElement, bool) { (gpui::IntoElement::into_any_element(gpui::div()), false) }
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
    fn layout_mut(&mut self, sid: u64) -> &mut moe_ui::tiles::Layout { self.layouts.entry(sid).or_default() }
    fn save_layout(&mut self, sid: u64, force: bool) {}
    fn toggle_pane(&mut self, pane: moe_ui::tiles::Pane, window: &mut Window, cx: &mut Context<Self>) { if pane == moe_ui::tiles::Pane::Resources { self.toggle_screen(crate::Screen::TaskManager, window, cx); } }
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
    fn composer_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.submit(window, cx); }
    fn composer_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn composer_pick_images(&mut self, cx: &mut Context<Self>) { self.pick_images(cx); }
    fn composer_pick_folder(&mut self, cx: &mut Context<Self>) {}
    fn composer_attach_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {}
    fn composer_paste(&mut self, cx: &mut Context<Self>) -> bool { self.paste(cx); true }
    fn composer_remove_image(&mut self, n: usize, cx: &mut Context<Self>) { self.remove_attachment(n, cx); }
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
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.toggle_screen(crate::Screen::Settings, window, cx); }
    fn click_session(&mut self, id: u64, modifiers: gpui::Modifiers, visible: &[u64], cx: &mut Context<Self>) {}
    fn move_session(&mut self, moved: u64, before: u64, cx: &mut Context<Self>) {}
    fn select_project(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>) {}
    fn start_orchestrator(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn toggle_project(&mut self, project: PathBuf, cx: &mut Context<Self>) {}
    fn edit_layout(&mut self, op: moe_core::sidebar_layout::LayoutOp, cx: &mut Context<Self>) {}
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
    fn board_move_card(&mut self, id: i64, lane: &str, cx: &mut Context<Self>) -> Result<(), String> { self.move_card(id, lane, cx) }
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
    fn present_open(&mut self, sid: u64, path: String, cx: &mut Context<Self>) { self.fetch_presented(sid, vec![path], cx) }
    fn present_download(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>) { self.fetch_presented(sid, paths, cx) }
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
    fn settings_rule_save(&mut self, path: &Path, text: &str, opened: Option<&str>, force: bool) -> std::io::Result<moe_ui::settings::Saved> { Err(std::io::Error::other("read only")) }
    fn settings_set_perm_rules(&mut self, rules: Vec<moe_core::permrules::PermRule>, cx: &mut Context<Self>) {}
    fn settings_native_item(&mut self, row: moe_ui::settings::NativeRow, window: &mut Window, cx: &mut Context<Self>) -> gpui::component::setting::SettingItem { gpui::component::setting::SettingItem::render(|_, _, _| gpui::div()) }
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
    fn board_cards(&mut self, project: &Path, cx: &mut Context<Self>) -> std::sync::Arc<Vec<moe_proto::CardView>> { self.board.project(&project.to_string_lossy()) }
    fn add_design_ref(&mut self, d: &moe_ui::design_ref::DesignDrag, cx: &mut Context<Self>) {}
    fn dismiss_toast(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>) {}
    fn app_toast_action(&mut self, id: &str, action: &str, cx: &mut Context<Self>) {}
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn toggle_lang(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn copy_last(&mut self, cx: &mut Context<Self>) {}
    fn open_current_board(&mut self, cx: &mut Context<Self>) {}
    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {}
    fn open_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {}

    fn begin_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.paste_text.is_empty() {
            let text = std::mem::take(&mut self.paste_text);
            let now = self.textarea.read(cx).value().to_string();
            self.textarea.update(cx, |t, cx| t.set_value(format!("{now}{text}"), window, cx));
        }
    }
    fn composer_props(&self, p: &moe_ui::theme::Pal, gutter: gpui::Pixels, cx: &mut Context<Self>) -> moe_ui::composer::ComposerProps {
        use moe_ui::composer::{AgentOpt, ModelPick};
        let agent = AgentOpt { code: "claude".into(), name: "Claude".into() };
        let writes = self.scope.writes();
        let typed = !self.textarea.read(cx).value().trim().is_empty();
        let running = {
            use moe_proto::SessionsRead as _;
            self.current.and_then(|id| self.roster.get(id)).is_some_and(moe_proto::SessionRead::running)
        };
        moe_ui::composer::ComposerProps {
            input: self.textarea.clone(), running, empty: !writes || (!typed && self.attachments.is_empty()), multiline: false, wide: false, gutter, images: self.attachments.iter().filter(|a| a.file_name.is_none()).map(|a| a.img.clone()).collect(), files: self.attachments.iter().filter_map(|a| a.file_name.as_ref().map(|name| moe_core::FileRef { path: String::new(), name: name.clone(), size: a.img.bytes.len() as u64, ..Default::default() })).collect(), design_chips: vec![],
            // The chips of files show how far their pieces went (card #749, ADR 0104), and the cap per file sits at the right.
            file_uploads: self.attachments.iter().filter(|a| a.file_name.is_some()).map(|a| Some(a.progress())).collect(),
            attach_hint: (writes && !self.attachments.is_empty()).then(|| self.i18n.ta("upload-cap", &[("size", moe_core::text::fmt_bytes(crate::compose::MAX_BLOB_BYTES as u64).into())])),
            // A read device sees no attach, send or remove at all (ADR 0064): the daemon would refuse them anyway.
            read_only: !writes,
            slash: None, sleep: None, folder: "moe".into(), branch: None, can_pick_folder: false,
            // A browser runs nothing itself: the session runs on the host it is connected to, named in the title bar.
            machines: None,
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
