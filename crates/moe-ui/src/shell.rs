//! What a screen asks of the shell (card #656). The screens are `impl Ui`; they cannot call `Moe`, so the few things the chat does to the
//! shell go through this trait, which `Moe` implements. Small on purpose: it grows with the screens that move, one action at a time.

use std::path::{Path, PathBuf};

use gpui::{AnyView, App, Context, Window};
use moe_proto::client::ItemWindow;
use moe_proto::{SessionRead, SessionsRead};

/// What the user does to a message waiting in the queue (the shell maps it to the Host's queue command).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueOp {
    SendNow,
    Edit,
    Remove,
}

/// The shell's actions the chat view triggers. `Self` is the entity the views are drawn for (`Context<Self>`).
pub trait ShellActions: Sized + 'static {
    /// The screen state, to write (the list's bookkeeping, the find bar, the follow flag).
    fn ui_mut(&mut self) -> &mut crate::ui::Ui;
    /// The open session's mirror catches up with the events and pages that arrived since the last frame (the open conversation's newest page is wanted).
    fn sync_open_session_mirror(&mut self, cx: &mut Context<Self>);
    /// Asks for the page before the mirror's window of `sid` (once); true when the window has older items.
    fn ask_older(&mut self, sid: u64) -> bool;
    /// ⌘F: search again over the rows the chat shows.
    fn recompute_chat_find(&mut self, jump_first: bool, cx: &mut Context<Self>);
    /// The restored chat's rows are built: scroll to where the reader was (once).
    fn apply_restore_scroll(&mut self, sid: u64, rows: &[(usize, usize)], items: usize);
    /// The chat on screen is scrolled to `mark`: remember it (and write it once the reader stops).
    fn note_scroll(&mut self, key: &str, mark: crate::last_view::ScrollMark, cx: &mut Context<Self>);
    /// A button of a queued message (card #648).
    fn queue_action(&mut self, sid: u64, mid: u64, op: QueueOp, window: &mut Window, cx: &mut Context<Self>);
    /// ⌘F: the next or previous match.
    fn step_chat_find(&mut self, forward: bool, cx: &mut Context<Self>);
    /// ⌘F: close the bar.
    fn close_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The "latest" button: scroll to the tail and follow it.
    fn jump_to_latest(&mut self, cx: &mut Context<Self>);
    /// A click on a `#123` link of a message: go to that card's session or board.
    fn open_card_ref(&mut self, id: i64, cx: &mut Context<Self>);
    /// The orchestrator's welcome: a click on the board's counts opens `project`'s board.
    fn open_board(&mut self, project: PathBuf, cx: &mut Context<Self>);
    /// The hero's "create" button.
    fn open_create(&mut self, cx: &mut Context<Self>);
    /// A suggestion pill: put `text` in the composer and focus it.
    fn fill_composer(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>);
    /// A design chip was clicked: open that element in the Design tab.
    fn design_open_ref(&mut self, meta: &moe_core::DesignMeta, window: &mut Window, cx: &mut Context<Self>);
    /// A step's caret: open or close its Input and Output.
    fn toggle_open(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>);
    /// A Moe card of a tool call that names a session: go to it.
    fn select_session(&mut self, id: u64, cx: &mut Context<Self>);
    /// A click on an artifact: show it (the version, or the newest) in the artifact pane.
    fn show_artifact(&mut self, sid: u64, id: String, version: Option<u32>, cx: &mut Context<Self>);
    /// Your message's footer: fork the session from message `idx`.
    fn fork_at(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>);
    /// Your message's footer: send it again.
    fn retry(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>);
    /// Your message's footer: take it back into the composer to edit.
    fn edit_message(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>);
    /// The rewind dialog's button: the session goes back to your message `idx`, with its files too when `restore_files`.
    fn perform_rewind(&mut self, sid: u64, idx: usize, restore_files: bool, window: &mut Window, cx: &mut Context<Self>);
    /// The edit-project dialog: the name is saved, the icon is picked or goes back to the discovered one.
    fn rename_project(&mut self, project: &Path, name: &str, cx: &mut Context<Self>);
    fn pick_project_icon(&mut self, project: PathBuf, cx: &mut Context<Self>);
    fn set_project_icon(&mut self, project: &Path, icon: Option<PathBuf>, cx: &mut Context<Self>);
    /// The orchestrator's suggestion row: send it.
    fn send_suggestion(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>);
    /// One message of a group chat (`idx` an absolute item index): the row, and whether it continues the author's run above it.
    fn group_row(&self, sid: u64, idx: usize, p: &crate::theme::Pal, cx: &mut Context<Self>) -> (gpui::AnyElement, bool);
    /// "Reply" on a message of a group chat: the composer will quote it.
    fn start_reply(&mut self, to: crate::group_chat::ReplyTo, window: &mut Window, cx: &mut Context<Self>);
    /// The reply bar's cross: drop the pending reply.
    fn cancel_reply(&mut self, cx: &mut Context<Self>);
    /// Opens, in the Code tab, the session that answers for `project` in chat `sid`.
    fn open_participant_session(&mut self, sid: u64, project: &Path, cx: &mut Context<Self>);
    /// The Alterações pane is on `sid`: true when it moved to another session or folder since the last frame (the shell dropped its git data).
    fn changes_scope(&mut self, sid: u64) -> bool;
    /// Reads git again in the background when the data is stale or the open file's diff is not there yet.
    fn changes_refresh(&mut self, sid: u64, open: Option<String>, cx: &mut Context<Self>);
    /// Runs `bin args` in `cwd` in the background (a push, a commit, staging); its answer lands in `Ui::changes.git_action_msg`.
    fn run_git_action(&mut self, cwd: PathBuf, bin: &'static str, args: Vec<String>, ok_msg: String, clear_commit: bool, window: &mut Window, cx: &mut Context<Self>);
    /// Sends the review comments (or a request) to the session's agent, queued while it works.
    fn send_review(&mut self, sid: u64, text: String, cx: &mut Context<Self>);
    /// The blast radius button: works the report out in the background and opens its dialog.
    fn open_blast_radius(&mut self, cwd: PathBuf, files: Vec<(String, u64, u64)>, window: &mut Window, cx: &mut Context<Self>);
    /// The popover shown over a card link, built when asked (it needs the shell's data now, the app context to be made).
    fn card_tooltip(&self, id: i64) -> Option<Box<dyn FnOnce(&mut App) -> AnyView>>;

    // ---- The Terminal pane (card #703). One block: the shell owns the shells (a local PTY, or a `term` stream, ADR 0081); the pane draws them. ----
    /// The pane is drawn at `rows` × `cols`: opens the user's shell for `sid` when it has none, sizes the one on screen, keeps the redraw
    /// ticking while it writes. The error is a sentence for the pane (the shell could not start).
    fn term_prepare(&mut self, sid: u64, rows: u16, cols: u16, cx: &mut Context<Self>) -> Result<(), String>;
    /// A click on tab `id` of the strip: show it and give it the keyboard.
    fn term_select(&mut self, sid: u64, id: u32, window: &mut Window, cx: &mut Context<Self>);
    /// A key pressed in the pane: the shell turns it into bytes for the shell on screen (or, when that shell ended, opens a new one).
    fn term_key(&mut self, sid: u64, ev: &gpui::KeyDownEvent, cx: &mut Context<Self>);

    // ---- The Navegador pane (card #703). One block: the shell owns the webview; the pane draws the bar over it. ----
    /// The pane is on screen: makes the webview when there is none and keeps the address bar on the page it shows. The error is a sentence
    /// for the pane (no webview on this device, or it could not start).
    fn browser_prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String>;
    /// Back, forward or reload.
    fn browser_nav(&mut self, to: crate::browser::BrowserNav);
    /// The pick-element button: starts or stops picking (a picked element goes to the composer).
    fn browser_pick(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The webview's area was painted at `bounds`: move the native view onto it.
    fn browser_place(&mut self, bounds: gpui::Bounds<gpui::Pixels>);

    // ---- The Task Manager pane (card #703). One block: the shell samples the machine and does the killing; the pane draws and asks first. ----
    /// The pane is on screen: starts the 2 s sampling loop if it is not running (it ends by itself when the pane is hidden).
    fn res_start(&mut self, cx: &mut Context<Self>);
    /// "Measure": works out the apparent size of every listed worktree in the background.
    fn res_measure(&mut self, cx: &mut Context<Self>);
    /// "Measure" of the build folders (card #1095): finds them and works out their real disk use in the background. A shell with no
    /// disk of its own (the browser) ignores it.
    fn res_measure_builds(&mut self, cx: &mut Context<Self>) {
        let _ = cx;
    }
    /// A confirmed kill of `procs` (`(pid, name)`, a process and what runs below it) owned by `owner` (a label for the log).
    fn res_kill(&mut self, owner: &str, procs: Vec<(u32, String)>, cx: &mut Context<Self>);
    /// A confirmed stop of the agent of session `sid`.
    fn res_stop_session(&mut self, sid: u64, cx: &mut Context<Self>);
    /// A confirmed removal of a done card's worktree (the shell refuses one whose card is not done).
    fn res_remove_worktree(&mut self, wt: crate::taskmgr::ResWt, window: &mut Window, cx: &mut Context<Self>);

    // ---- The dock (card #703). One block: the shell owns the saved layouts and what a placement changes; the dock draws and drags. ----
    /// The layout of `sid`'s panes, loaded on first use (the dock edits it, then asks for it to be saved).
    fn layout_mut(&mut self, sid: u64) -> &mut crate::tiles::Layout;
    /// Saves `sid`'s layout (`force`: now, else at most every 400 ms, while a drag is going).
    fn save_layout(&mut self, sid: u64, force: bool);
    /// Opens or closes `pane` in the current session (focus goes where the pane wants it).
    fn toggle_pane(&mut self, pane: crate::tiles::Pane, window: &mut Window, cx: &mut Context<Self>);
    /// Moves a pane between dock, tile and popup (and, for a plugin pane, picks the view it shows).
    fn place_pane(&mut self, sid: u64, pane: crate::tiles::Pane, to: crate::tiles::Placement, view: Option<(String, String)>, window: &mut Window, cx: &mut Context<Self>);
    /// Shows plugin view `id` of `plugin` in the dock, opening the plugin pane if needed.
    fn show_plugin_view(&mut self, sid: u64, plugin: String, id: String, cx: &mut Context<Self>);
    /// Like [`Self::show_plugin_view`], but closes the pane when that view is already the one shown.
    fn toggle_plugin_view(&mut self, sid: u64, plugin: String, id: String, cx: &mut Context<Self>);
    /// The Browser pane is not on screen: hide the native webview (it ignores GPUI's clipping).
    fn hide_browser(&mut self);

    // ---- The plugin view pane (card #703). ----
    /// A click on something a plugin drew: `action` goes back to `plugin` (the plugin host decides what it may run).
    fn plugin_action(&mut self, plugin: &str, action: String);

    // ---- The permission and question cards (card #682, A-5). One block. ----
    /// A button of a permission card: option `option` of permission item `idx`.
    fn ask_answer(&mut self, sid: u64, idx: usize, option: usize, cx: &mut Context<Self>);
    /// "Always in this project" (`Allow`) or "Never" (`Deny`) on a permission card.
    fn ask_answer_rule(&mut self, sid: u64, idx: usize, verdict: moe_core::permrules::Verdict, cx: &mut Context<Self>);
    /// Picks option `o` of the question on screen ("Other" takes the keyboard to its field).
    fn ask_pick(&mut self, sid: u64, idx: usize, o: usize, window: &mut Window, cx: &mut Context<Self>);
    /// Next, Submit, Skip, a page, the highlight; `focus`: a button was clicked, the card keeps the keyboard afterwards.
    fn ask_step(&mut self, sid: u64, idx: usize, step: crate::ask::AskStep, focus: bool, window: &mut Window, cx: &mut Context<Self>);
    /// The council's answer, overruled: this message goes to the session.
    fn ask_overrule(&mut self, sid: u64, text: String, cx: &mut Context<Self>);

    // ---- The composer (card #680, C-1). One block: what the box, its buttons and its pickers ask of the shell. ----
    /// The send button, Enter and ⌘Enter reach the shell through the box's own event; this is the button.
    fn composer_submit(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The stop button: cancel the running turn.
    fn composer_stop(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The "+" button: pick pictures.
    fn composer_pick_images(&mut self, cx: &mut Context<Self>);
    /// The chin's folder: pick the working folder (only before a conversation exists).
    fn composer_pick_folder(&mut self, cx: &mut Context<Self>);
    /// Paths dropped on the box.
    fn composer_attach_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>);
    /// A paste: true when it took an image or files (the box then does not paste text).
    fn composer_paste(&mut self, cx: &mut Context<Self>) -> bool;
    /// The × of attached picture `n`.
    fn composer_remove_image(&mut self, n: usize, cx: &mut Context<Self>);
    /// The × of file chip `n`.
    fn composer_remove_file(&mut self, n: usize, cx: &mut Context<Self>);
    /// A key the "/" list or the suggestion takes before the box does.
    fn composer_key(&mut self, key: crate::composer::ComposerKey, window: &mut Window, cx: &mut Context<Self>);
    /// A click on row `n` of the "/" list.
    fn composer_slash_pick(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>);
    /// A click outside the "/" list.
    fn composer_slash_close(&mut self, cx: &mut Context<Self>);
    /// "Wake now" on the sleep band of `sid`.
    fn composer_wake(&mut self, sid: u64, cx: &mut Context<Self>);
    /// The model picker: choose an engine (by its code) for a conversation that has not started.
    fn composer_set_agent(&mut self, code: &str, cx: &mut Context<Self>);
    /// The model picker of a locked session: migrate it to another engine.
    fn composer_migrate(&mut self, sid: u64, code: &str, cx: &mut Context<Self>);
    /// The model picker: a model and an effort.
    fn composer_set_choice(&mut self, model: Option<String>, effort: Option<String>, cx: &mut Context<Self>);
    /// The mode picker.
    fn composer_set_mode(&mut self, mode: String, cx: &mut Context<Self>);
    /// The context ring's popover asks to open or close.
    fn composer_ring_open(&mut self, open: bool, cx: &mut Context<Self>);
    /// "Where the session runs" (card #749): a machine of the list, by its id.
    fn composer_pick_machine(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>);
    /// Where the open project's tasks and tests run (ADR 0134); None: this computer.
    fn composer_pick_task_machine(&mut self, machine: Option<String>, cx: &mut Context<Self>);
    /// "Add machine…" of the same list.
    fn composer_add_machine(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The tasks item's "Cancel" (card #824): stop run `id`. A shell that runs nothing (the browser) ignores it.
    fn task_cancel(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = (id, cx);
    }
    /// The tasks item's "Open in terminal" (card #824): a Terminal tab that follows run `id`.
    fn task_open_terminal(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let _ = (id, window, cx);
    }
    /// A task note's line (card #856): scroll the chat of session `sid` to the row that holds item `idx` (the run's card). A shell
    /// with no such list ignores it.
    fn reveal_item(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        let _ = (sid, idx, cx);
    }
    /// The create screen's example chip: fill the field with the start of a sentence.
    fn create_example(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>);
    /// "See the plan": make the plan from the words in the field (nothing is written).
    fn create_see_plan(&mut self, cx: &mut Context<Self>);
    /// "Edit" on the plan: back to the idea.
    fn create_edit_idea(&mut self, cx: &mut Context<Self>);
    /// "Change folder": where new projects go.
    fn create_change_parent(&mut self, cx: &mut Context<Self>);
    /// "Looks good, start": the user said yes, the Host writes the folder.
    fn create_confirm(&mut self, cx: &mut Context<Self>);
    /// The create screen's link to the advanced "new project" dialog.
    fn new_project(&mut self, cx: &mut Context<Self>);
    /// A setup step's button: open the page or run the command in a terminal tab.
    fn setup_act(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>);
    /// "Stop" on the step that runs in a terminal tab.
    fn setup_stop(&mut self, cx: &mut Context<Self>);
    /// The small "copy the command" link.
    fn setup_copy(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>);
    /// "I did it", for the steps Moe cannot see.
    fn setup_confirm(&mut self, id: moe_core::starter::SetupId, cx: &mut Context<Self>);
    /// Leaves the setup list for the new project's board.
    fn create_open_board(&mut self, cx: &mut Context<Self>);

    // ---- The sidebar (card #683, S-1). One block: what its title-bar switcher, top row and footer ask of the shell. ----
    /// The Chat | Code switcher: go to tab `to`.
    fn set_tab(&mut self, to: crate::tab::MainTab, cx: &mut Context<Self>);
    /// ⌘N: the new-chat screen.
    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// ⌘O: pick a folder and open it as a project.
    fn pick_folder(&mut self, cx: &mut Context<Self>);
    /// A new chat whose composer starts with "@bot ".
    fn new_chat_with_bot(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>);
    /// The footer menu's "Archived": show or hide the archive list.
    fn toggle_archived(&mut self, cx: &mut Context<Self>);
    /// The footer's devices button and "Settings".
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// A click on a session row: select it, or extend the selection with ⌘ or ⇧ (`visible` is the drawn order, for the range).
    fn click_session(&mut self, id: u64, modifiers: gpui::Modifiers, visible: &[u64], cx: &mut Context<Self>);
    /// A row dropped on another: `moved` goes before `before`, and the order is remembered.
    fn move_session(&mut self, moved: u64, before: u64, cx: &mut Context<Self>);
    /// The "+" of a project row: a new conversation in that project.
    fn select_project(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>);
    /// A click on a project row: open its orchestrator (or start one).
    fn start_orchestrator(&mut self, project: PathBuf, cx: &mut Context<Self>);
    /// The caret of a project row: fold or unfold it.
    fn toggle_project(&mut self, project: PathBuf, cx: &mut Context<Self>);
    /// One edit of the project groups, their order and fold state (card #735); the Host keeps and saves it.
    fn edit_layout(&mut self, op: moe_core::sidebar_layout::LayoutOp, cx: &mut Context<Self>);
    /// The "+" of a branch row: a new conversation in that folder.
    fn new_in(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>);
    /// "More agents" / "Fewer" under an orchestrator.
    fn toggle_agents_open(&mut self, coordinator: u64, cx: &mut Context<Self>);
    /// The "other work folders" row of a project.
    fn toggle_worktrees_shown(&mut self, project: PathBuf, cx: &mut Context<Self>);
    /// The archive list scrolled near its end with `max` the content's height: load the next page.
    fn archived_load_more(&mut self, max: f32, cx: &mut Context<Self>);
    /// The bulk bar: archive these sessions.
    fn archive_via_client(&mut self, ids: Vec<u64>, cx: &mut Context<Self>);
    /// The bulk bar: delete these sessions.
    fn delete_sessions(&mut self, ids: Vec<u64>, cx: &mut Context<Self>);
    /// The bulk bar: drop the selection.
    fn clear_session_selection(&mut self, cx: &mut Context<Self>);
    /// A search hit of the sidebar: open that session with the query highlighted.
    fn open_search_hit(&mut self, sid: u64, query: String, window: &mut Window, cx: &mut Context<Self>);
    /// The context menu of a session row (`bulk`: the selection, when the row is part of one), built by the shell: its commands in a popup.
    fn session_menu(&self, sid: u64, bulk: Option<Vec<u64>>, cx: &Context<Self>) -> crate::sidebar::MenuFn;
    /// The context menu of a project row (the orchestrator's items continue it when `has_coord`).
    fn project_menu(&self, entity: gpui::Entity<Self>, project: &Path, has_coord: bool) -> crate::sidebar::MenuFn;

    // ---- The board (card #701). One block. ----
    /// The "Details" switch of the board: show or hide the lanes, gates and pickers behind the plain words.
    fn toggle_board_details(&mut self, cx: &mut Context<Self>);
    /// Folds the Paused lane to a strip, or opens it again; the choice is kept.
    fn toggle_paused_lane(&mut self, cx: &mut Context<Self>);
    /// The orchestrator's strip and the empty board's button: open the coordinator's session of `project`, or start it.
    fn board_open_orchestrator(&mut self, project: PathBuf, cx: &mut Context<Self>);
    /// A click in one of the board's menus (a pick, the WIP limit, the restart).
    fn board_act(&mut self, project: &Path, act: crate::board::BoardAct, cx: &mut Context<Self>);
    /// A card dropped on (or moved by the menu to) lane `lane`: the write goes to the Host, the board shows the lane at once.
    fn board_move_card(&mut self, id: i64, lane: &str, cx: &mut Context<Self>) -> Result<(), String>;
    /// Sends a command of the board to the Host. The answer comes later: the interface never waits for it.
    fn host_request(&mut self, cmd: moe_proto::Command, cx: &mut Context<Self>) -> gpui::Task<Result<moe_proto::Reply, moe_proto::ProtoError>>;
    /// The Autopilot button: the settings dialog (Autopilot, the consequence gate, the agent council) of `project`.
    fn open_autopilot_dialog(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>);
    /// The inbox's watcher button: opens or closes the panel (and reads the watchers again).
    fn watcher_toggle_panel(&mut self, cx: &mut Context<Self>);
    /// A watcher's pause or resume.
    fn watcher_pause(&mut self, id: String, paused: bool, cx: &mut Context<Self>);
    /// A watcher's remove.
    fn watcher_remove(&mut self, id: String, cx: &mut Context<Self>);
    /// The watcher panel's "watch": reads the field and the ticked triggers and asks the Host.
    fn watcher_add(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>);
    /// "Link design" on a card: lists the frames of the open design document (off the UI thread) into `Ui::board.design_pick`.
    fn design_pick_open(&mut self, card: i64, cx: &mut Context<Self>);
    /// A frame picked in that popup: link it to the card.
    fn design_link(&mut self, card: i64, doc: String, frame: i64, cx: &mut Context<Self>);
    /// A card's "design changed" chip: compare the frame.
    fn design_compare(&mut self, doc: String, frame: i64, window: &mut Window, cx: &mut Context<Self>);
    /// A settings change (Autopilot, the gate, the council, a council pick) as a protocol command.
    fn set_setting(&mut self, cmd: moe_proto::Command, cx: &mut Context<Self>);
    /// The council's decision `id`, overturned.
    fn council_overturn_decision(&mut self, id: i64, cx: &mut Context<Self>);
    /// "Seen" in a card's menu: the design change is acknowledged.
    fn design_seen(&mut self, card: i64, cx: &mut Context<Self>);

    // ---- Files the agent presents (card #699, ADR 0098). One block. Paths are the ones in the item; the shell checks them again against the
    // session's folder (`moe_core::present`) before it reads, opens or copies anything, and never builds a shell string from a name. ----
    /// Looks at presented paths of session `sid` once (off the UI thread): a picture is read, a missing file is marked. Answers into [`crate::ui::Ui::presented`].
    fn present_probe(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>);
    /// "Open": the file with the system's default app.
    fn present_open(&mut self, sid: u64, path: String, cx: &mut Context<Self>);
    /// "Download" (one path: asks where to save) and "Download all" (several: into the Downloads folder).
    fn present_download(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>);

    // ---- The inspector (card #702). One block. ----
    /// The "Commit" button: the agent is asked to review, group and commit the changes in its folder.
    fn commit_changes(&mut self, cx: &mut Context<Self>);

    // ---- The design pane (card #704). One block: the shell holds the connection to `FigCraft` (the control socket, or `figcraft-cli` headless, ADR 0026)
    // and reads off the UI thread; every answer goes back to the matching `Ui::design_*` callback with the `epoch` it was asked at. ----
    /// Finds or reconnects to `FigCraft` for `root` and reads the documents, the outline of `want` (or the active one) and its comments.
    /// Answers `Ui::design_refreshed`.
    fn design_refresh(&mut self, root: PathBuf, want: Option<String>, epoch: u64, cx: &mut Context<Self>);
    /// The pane left its scope (another session or folder): the shell drops the source it held.
    fn design_drop_source(&mut self);
    /// Renders frame `node` of the open document at `scale`. Answers `Ui::design_rendered` with the PNG bytes.
    fn design_render(&mut self, key: crate::design::Key, node: i64, scale: f32, epoch: u64, cx: &mut Context<Self>);
    /// Reads the layer boxes of a frame. Answers `Ui::design_layers_loaded`.
    fn design_layers(&mut self, key: crate::design::LayerKey, epoch: u64, cx: &mut Context<Self>);
    /// Selects layer `layer` in `FigCraft` and reads its style facts. Answers `Ui::design_picked`.
    fn design_pick(&mut self, doc: String, layer: i64, epoch: u64, cx: &mut Context<Self>);
    /// Runs a comment command, then reads the comments again. Answers `Ui::design_commented`.
    fn design_comment(&mut self, op: moe_core::design::CommentOp, doc: String, epoch: u64, cx: &mut Context<Self>);
    /// Opens the document as a running preview in `FigCraft`. A failure answers `Ui::design_preview_failed`.
    fn design_preview(&mut self, doc: String, epoch: u64, cx: &mut Context<Self>);
    /// The grid's thumbnail height changed: the shell keeps it and saves it once the scrolling stops.
    fn design_set_thumb_h(&mut self, h: f32, cx: &mut Context<Self>);
    /// Appends `line` to the composer and focuses it.
    fn design_to_composer(&mut self, line: String, window: &mut Window, cx: &mut Context<Self>);

    // ---- The settings (card #698). One block: what the panel asks of the shell; the keys and effects are the ones the old window had. ----
    /// A switch of the panel (`key` names the field; the shell sets it and saves).
    fn set_setting_flag(&mut self, key: &crate::settings::SettingKey, on: bool, cx: &mut Context<Self>);
    /// A pick or a typed text of the panel (a dropdown's value, an input's text).
    fn set_setting_text(&mut self, key: &crate::settings::SettingKey, value: String, cx: &mut Context<Self>);
    /// Like [`Self::set_setting_text`] for the keys that re-draw the window ([`crate::settings::SettingKey::needs_window`]).
    fn set_setting_text_in(&mut self, key: &crate::settings::SettingKey, value: String, window: &mut Window, cx: &mut Context<Self>);
    /// A plugin's switch.
    fn settings_plugin_enabled(&mut self, name: &str, on: bool, cx: &mut Context<Self>);
    /// "Open the plugins folder": made if missing, then shown by the system.
    fn settings_open_plugins_dir(&mut self, cx: &mut Context<Self>);
    /// Looks at the CLIs and accounts again, off the UI thread (the panel opens, comes to the front, or an account was added).
    fn settings_probe(&mut self, cx: &mut Context<Self>);
    /// What the panel shows changed ([`ShellReads::settings_stamp`]): the shell looks again at what it caches for it (a new account → the probe).
    fn settings_seen(&mut self, cx: &mut Context<Self>);
    /// "Add account" under an engine (by its code).
    fn settings_add_profile(&mut self, engine: &str, cx: &mut Context<Self>);
    /// "Sign in" on an account: its CLI's login runs in the system's terminal.
    fn settings_sign_in(&mut self, profile: &str);
    /// "Remove" on an account.
    fn settings_remove_profile(&mut self, profile: &str, cx: &mut Context<Self>);
    /// "Add bot": a bot of the user with `name`.
    fn settings_bot_add(&mut self, name: String, cx: &mut Context<Self>);
    /// "Delete" on the n-th bot of the user.
    fn settings_bot_delete(&mut self, n: usize, cx: &mut Context<Self>);
    /// Saves a rules file (unless `force`, refused when the disk no longer holds `opened`).
    fn settings_rule_save(&mut self, path: &Path, text: &str, opened: Option<&str>, force: bool) -> std::io::Result<crate::settings::Saved>;
    /// The permission rules, replaced as a whole (an edit or a removal).
    fn settings_set_perm_rules(&mut self, rules: Vec<moe_core::permrules::PermRule>, cx: &mut Context<Self>);
    /// A row only the desktop can serve (the listener and pairing, the push topic, the remote client), drawn by the shell.
    fn settings_native_item(&mut self, row: crate::settings::NativeRow, window: &mut Window, cx: &mut Context<Self>) -> gpui::component::setting::SettingItem;

    // ---- The bands, chrome and popovers (card #708). One block: what the title bar, the progress chip and the plugin bands ask of the shell. ----
    /// The × of a row of the progress list: that notice goes.
    fn dismiss_progress(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>);
    /// The progress popover asks to open or close (a close starts its exit).
    fn progress_pop_set(&mut self, open: bool, cx: &mut Context<Self>);
    /// A press on the agent's own band (Claude Code mods), sent back to its engine by the handle it was drawn with.
    fn agent_ui_press(&self, plugin: &str, handle: u64);
    /// The title bar's sidebar button.
    fn toggle_sidebar(&mut self, cx: &mut Context<Self>);
    /// The title bar's activity button: the inspector opens or closes.
    fn toggle_inspector(&mut self, cx: &mut Context<Self>);
    /// The title bar's panes button: the side area opens or closes.
    fn toggle_side_area(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The history buttons: back (or forward) to the session or board visited before.
    fn go(&mut self, back: bool, cx: &mut Context<Self>);
    /// A double click on the title, or the session menu's "Rename": the title becomes an input.
    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The session menu's "Fork", "Share", "Archive" and "Delete".
    fn fork(&mut self, cx: &mut Context<Self>);
    fn share(&mut self, cx: &mut Context<Self>);
    fn archive(&mut self, cx: &mut Context<Self>);
    fn delete_current(&mut self, cx: &mut Context<Self>);
    /// The session menu's "Open in": the folder in the file manager (`None`), Terminal or an editor.
    fn open_in(&self, app: Option<&str>, cx: &App);
    /// The session menu's keep-awake choice.
    fn set_keep_awake_mode(&mut self, mode: moe_core::keep_awake::KeepAwakeMode, cx: &mut Context<Self>);
    /// The session menu's transcript view choice.
    fn set_view_mode(&mut self, mode: crate::ui::TranscriptView, cx: &mut Context<Self>);
    /// The slow I/O popover asks to open or close (a close starts its exit).
    fn slow_io_pop_set(&mut self, open: bool, cx: &mut Context<Self>);

    // ---- The frame (card #691). One block: what the window's frame asks of the shell. ----
    /// Everything a frame needs ready before it draws and that is not drawing: the exits catch up, the placeholder and the card titles refresh, a new
    /// question takes the keyboard, the attachments get their textures. Called once at the top of the frame.
    fn begin_frame(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The cards of `project`'s board, read through the client.
    fn board_cards(&mut self, project: &Path, cx: &mut Context<Self>) -> std::sync::Arc<Vec<moe_proto::CardView>>;
    /// What the composer shows now (the shell gathers it, the box is `Ui::composer`).
    fn composer_props(&self, p: &crate::theme::Pal, gutter: gpui::Pixels, cx: &mut Context<Self>) -> crate::composer::ComposerProps;
    /// A design element dropped on the chat lands in the composer.
    fn add_design_ref(&mut self, d: &crate::design_ref::DesignDrag, cx: &mut Context<Self>);
    /// The × of a toast.
    fn dismiss_toast(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>);
    /// A button of an app toast (not a plugin's).
    fn app_toast_action(&mut self, id: &str, action: &str, cx: &mut Context<Self>);
    /// The window's key actions (⌘ shortcuts), one method each.
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn toggle_lang(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn copy_last(&mut self, cx: &mut Context<Self>);
    /// ⌘B: the board of the project the open session belongs to.
    fn open_current_board(&mut self, cx: &mut Context<Self>);
    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn open_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

/// The tab that is leaving under the frame's new one (card #633, #691): the Board keeps its project to draw it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutgoingTab {
    Chat,
    Board(PathBuf),
}

/// What the screens read from the shell (card #657): the sessions, the items of one as a view reads them, and a project's board at a glance.
/// Reads only, no `&mut`: a screen that is `impl Ui` takes `&impl ShellReads` next to its own `&Ui`, so a test can hand it a fake and the
/// shell never has to be a `gpui` entity to be read. What a read needs to warm (textures, segments) lives in the `Ui` itself.
pub trait ShellReads {
    /// Held while a region view (card #803) builds its tree outside the shell's own `render`: the native shell counts a wait for the
    /// Host's mailbox there too (card #502). Nothing to hold by default.
    fn render_guard(&self) -> Option<Box<dyn std::any::Any>> {
        None
    }

    /// The composer's tasks item (card #824) for the open session: its runs, its card's gates and the queues used recently. None
    /// draws no item (the browser, or nothing recent).
    fn tasks_chip(&self) -> Option<crate::tasks_chip::TasksChip> {
        None
    }

    /// Whether the files of presented items are on this machine (card #699). A remote client has no approved way to read the host's files yet
    /// (ADR 0064), so it answers false and the cards show Open and Download disabled, with a note.
    fn files_local(&self) -> bool {
        true
    }
    /// Whether a client that does not hold the files can still get a presented file from the host by blob (card #727, ADR 0102).
    fn files_by_blob(&self) -> bool {
        false
    }
    /// The place of card `id` in the machine-wide heavy queue (card #822), when it waits there. Memory only; a remote client has none.
    fn heavy_place(&self, _id: i64) -> Option<usize> {
        None
    }
    /// The screen state, to read.
    fn ui(&self) -> &crate::ui::Ui;
    /// The language of the texts.
    fn i18n(&self) -> &moe_i18n::I18n;
    /// The chat's list.
    fn list(&self) -> &gpui::ListState;
    /// The ⌘F bar's input.
    fn chat_find_input(&self) -> &gpui::Entity<gpui::component::input::InputState>;
    /// The session on screen.
    fn current_id(&self) -> Option<u64>;
    /// The chat's rows of a session (item ranges), walked again only when its items change.
    fn chat_rows(&self, s: &dyn SessionRead) -> std::rc::Rc<Vec<(usize, usize)>>;
    /// What changes when [`Self::items_of`] changes: `(from the mirror, revision)`.
    fn items_rev(&self, s: &dyn SessionRead) -> (bool, u64);
    /// The name of a project folder.
    fn project_name(&self, project: &Path) -> String;
    /// The project's icon file: the user's pick, else the discovered one.
    fn project_icon_file(&self, project: &Path) -> Option<PathBuf>;
    /// What the rewind dialog says of your message `idx` (`None`: it is not a message of yours).
    fn rewind_info(&self, sid: u64, idx: usize) -> Option<crate::dialogs::RewindInfo>;
    /// The name of the working folder a new conversation starts in (the hero says it).
    fn cwd_name(&self) -> String;
    /// The sessions the screens read.
    fn sessions(&self) -> &dyn SessionsRead;
    /// The items of a session: the mirror's window when it holds the session, else the session's own transcript. Absolute indices.
    fn items_of<'a>(&'a self, s: &'a dyn SessionRead) -> ItemWindow<'a>;
    /// How many cards of `project` sit in `lane` (the orchestrator's welcome shows the board's counts).
    fn lane_count(&self, project: &Path, lane: &str) -> usize;
    /// Whether the row `(sid, idx)` is open (a step's detail, a Moe card's note).
    fn is_open(&self, sid: u64, idx: usize) -> bool;
    /// The title of card `id` on the board, when it is there.
    fn card_title(&self, id: i64) -> Option<String>;
    /// How card `id` is written: `MOE-1099`, or `#1099` when it is not known here.
    fn card_code(&self, id: i64) -> String;
    /// The "show thinking" setting: thoughts draw open.
    fn thinking_expanded(&self) -> bool;
    /// How much of the work the chat shows.
    fn view_mode(&self) -> crate::ui::TranscriptView;
    /// The label of an orchestrator decision.
    fn decision_text(&self, i: &moe_i18n::I18n, d: &moe_core::Decision) -> String;
    /// "<1m", "18m", "11h", "3d" since `t`.
    fn ago(&self, t: std::time::SystemTime) -> String;
    /// Whether `sid` is a chat of the Chat tab (a group chat: its messages are drawn as a channel).
    fn is_group_chat(&self, sid: u64) -> bool;
    /// The reply waiting above the composer.
    fn reply_to(&self) -> Option<&crate::group_chat::ReplyTo>;
    /// The name the user's messages carry in a group chat.
    fn user_first_name(&self) -> String;
    /// "14:05" in the user's time zone; empty for a message with no time.
    fn clock(&self, at: u64) -> String;
    /// A project's icon at `size` points (its logo, else its initial on a tinted square).
    fn project_icon(&self, project: &Path, p: &crate::theme::Pal, size: f32) -> gpui::AnyElement;
    /// The project a participant id names, if it is one (`project:<path>`).
    fn project_of(&self, id: &str) -> Option<PathBuf>;
    /// The participant id of a project.
    fn participant_id(&self, project: &Path) -> String;
    /// The Fujoshi's bot id.
    fn fujoshi_id(&self) -> &'static str;
    /// The Fujoshi's name as the user types it.
    fn fujoshi_name(&self) -> &'static str;
    /// The question card's focus: it takes the keys 1-9, the arrows and Enter while it has it.
    fn ask_focus(&self) -> &gpui::FocusHandle;
    /// The question card's "Other" field.
    fn ask_other(&self) -> &gpui::Entity<gpui::component::input::InputState>;
    /// The panes `sid` shows (the artifact pane reads which artifact is picked).
    fn layout_of(&self, sid: u64) -> Option<&crate::tiles::Layout>;
    /// The children of `sid` and its own background tasks (the Tarefas pane).
    fn tasks_of(&self, sid: u64) -> (Vec<crate::tasks::TaskKid>, Vec<moe_core::BgTask>);
    /// What git said for the Alterações pane of `sid`.
    fn changes_view(&self, sid: u64) -> crate::changes::ChangesView;
    /// The commit message input.
    fn commit_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState>;
    /// The input of a review comment.
    fn comment_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState>;
    /// The side conversation a session has, if one was started.
    fn side_of(&self, sid: u64) -> Option<u64>;
    /// The input of the side pane.
    fn side_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState>;
    /// Milliseconds since the Unix epoch: the shell's clock (this crate has none that works on wasm32).
    fn now_ms(&self) -> u64;
    /// What the Terminal pane draws for `sid`; none when this device has no terminal (the pane says so).
    fn term_view(&self, sid: u64) -> Option<crate::terminal::TermView>;
    /// The pane's focus: it takes the keys while it has it.
    fn term_focus(&self) -> &gpui::FocusHandle;
    /// Where the pane was last painted (its grid is sized from it).
    fn term_bounds(&self) -> std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>;
    /// The address bar's input.
    fn web_url(&self) -> &gpui::Entity<gpui::component::input::InputState>;
    /// Whether pick-element mode is on.
    fn browser_picking(&self) -> bool;
    /// Where the webview area was last painted (the pane compares it with the new paint).
    fn web_bounds(&self) -> std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>;
    /// The plugins' views, as the dock and the plugin pane draw them.
    fn plugin_views(&self) -> Vec<crate::plugin::PluginViewEntry>;
    /// The focus a popup takes (Esc closes it while it has it).
    fn popup_focus(&self) -> &gpui::FocusHandle;
    /// The panes the "+" menu and the picker offer for `sid`.
    fn pane_choices(&self, sid: u64) -> Vec<crate::tiles::Pane>;
    /// Whether any plugin has work in flight.
    fn plugins_busy(&self) -> bool;
    /// Whether `plugin` has work in flight.
    fn plugin_is_busy(&self, plugin: &str) -> bool;
    /// What the Task Manager last sampled.
    fn res_data(&self) -> &crate::taskmgr::ResData;
    /// The create screen's state, while it is open.
    fn create_flow(&self) -> Option<&crate::create::CreateFlow>;
    /// The idea field of the create screen.
    fn create_input(&self) -> &gpui::Entity<gpui::component::input::TextareaState>;
    /// The "show details" switch of the board screens (the setup list reads it for the copy link).
    fn board_details(&self) -> bool;

    // ---- The sidebar (card #683, S-1). ----
    /// The tab on screen.
    fn tab(&self) -> crate::tab::MainTab;
    /// False when `MOE_CHAT_TAB=0` rolled the window back to the single screen.
    fn tabs_enabled(&self) -> bool;
    /// The names of the bots the footer and the "+" menu offer to talk to, the first being the default.
    fn door_bot_names(&self) -> Vec<String>;
    /// Whether the sidebar is open, and the counter that restarts its slide.
    fn sidebar_open(&self) -> bool;
    fn sidebar_anim(&self) -> u64;
    /// The projects the Code tab lists (the chats folder left out).
    fn code_projects(&self) -> Vec<PathBuf>;
    /// Whether session `id` is Chat-tab material that Code must not list (card #670).
    fn hidden_from_code(&self, id: u64) -> bool;
    /// The "N working" of the Code sidebar.
    fn code_running_count(&self) -> usize;
    /// The orchestrator session of a project.
    fn coordinator(&self, project: &Path) -> Option<u64>;
    /// The discovered worktrees of a project: (folder, branch).
    fn worktrees_of(&self, project: &Path) -> Vec<(PathBuf, String)>;
    /// Whether a project's row is folded, its "other work folders" are open, an orchestrator's agent list is open.
    fn is_collapsed(&self, project: &Path) -> bool;
    /// How the sidebar groups and orders the projects (card #735); untouched is the flat list.
    fn sidebar_layout(&self) -> moe_core::sidebar_layout::SidebarLayout;
    fn worktrees_shown(&self, project: &Path) -> bool;
    fn agents_open(&self, coordinator: u64) -> bool;
    /// The sessions picked for a bulk action.
    fn selected_sessions(&self) -> &std::collections::HashSet<u64>;
    /// The archive list: shown, how many pages of it are built, and the content height the last page was loaded at.
    fn show_archived(&self) -> bool;
    fn archived_pages(&self) -> usize;
    fn archived_load_guard(&self) -> f32;
    /// The scroll of the project list.
    fn projects_scroll(&self) -> &gpui::ScrollHandle;
    /// The sidebar's search field and the archive's.
    fn sidebar_search(&self) -> &gpui::Entity<gpui::component::input::InputState>;
    fn archived_search(&self) -> &gpui::Entity<gpui::component::input::InputState>;
    /// What each search found (the shell searches off the frame; render only reads).
    fn sb_search(&self) -> &crate::search::SbSearch;
    fn arch_search(&self) -> &crate::search::SbSearch;
    /// Whether a board (not a session) is on screen.
    fn board_open(&self) -> bool;
    /// When session `sid` wakes (unix seconds), if it sleeps, and that as "13:00".
    fn sleeping_until(&self, sid: u64) -> Option<i64>;
    fn sleep_clock(&self, until: i64) -> String;
    /// The hover card of a card, built when asked.
    fn card_popover(&self, id: i64) -> Option<std::rc::Rc<dyn Fn(&mut App) -> AnyView>>;
    /// A card's lane and the flags its badge shows: (lane, sent back, in review, being integrated).
    fn card_badge_state(&self, card_id: i64) -> Option<(String, bool, bool, bool)>;
    /// The persona a worker of card `card_id` goes by (ADR 0046).
    fn persona_name(&self, card_id: i64) -> Option<String>;
    /// Now in the user's time zone (this crate has no clock that works on wasm32).
    fn now_zoned(&self) -> jiff::ZonedDateTime;

    // ---- The board (card #701). One block. ----
    /// What the board's header says for `project`, whose cards are `cards`.
    fn board_head(&self, project: &Path, cards: &[moe_proto::CardView]) -> crate::board_view::BoardHead;
    /// The entries of one of the header's engine menus, read when it opens.
    fn board_picker_entries(&self, project: &Path, which: crate::board_view::Picker) -> Vec<crate::board::MenuEntry>;
    /// The live footer of a card whose worker has a session.
    fn worker_footer_of(&self, card: &moe_proto::CardView) -> Option<crate::board_view::WorkerFooter>;
    /// The project's watchers.
    fn watcher_rows_of(&self, project: &Path) -> Vec<crate::board_view::WatcherRowView>;
    /// What the Autopilot dialog shows for `project`.
    fn autopilot_model(&self, project: &Path) -> crate::autopilot_dialog::AutopilotModel;
    /// The design frame of card `id` that changed under it (document, frame), if one did.
    fn design_changed_of(&self, id: i64) -> Option<(String, i64)>;
    /// The watcher panel's field.
    fn watcher_input(&self) -> &gpui::Entity<gpui::component::input::InputState>;
    /// The board's lanes scroll horizontally together.
    fn board_lanes_scroll(&self) -> &gpui::ScrollHandle;

    // ---- The inspector (card #702). One block. ----
    /// Whether the inspector is open, and the counter that restarts its slide.
    fn inspector_open(&self) -> bool;
    fn inspector_anim(&self) -> u64;
    /// What the inspector derives from the whole transcript of `s`: its Agent calls and the files its diffs touched (the Host answers).
    fn digest(&self, s: &dyn SessionRead) -> std::rc::Rc<moe_proto::SessionDigest>;
    /// The plugins' sections.
    fn inspector_panels(&self) -> Vec<crate::inspector::PluginPanel>;
    /// The names of the MCP servers plugins declare (listed while the agent has not reported its own).
    fn plugin_mcp_names(&self) -> Vec<String>;
    /// Uncommitted changes of a folder: (added, removed, files), when git answered.
    fn git_changes_of(&self, dir: &Path) -> Option<(u64, u64, usize)>;
    /// The user's home folder, to shorten paths to `~`.
    fn home_dir(&self) -> String;
    /// The "idle compaction" line of `s`: (label, value, accent).
    fn idle_compact_row(&self, s: &dyn SessionRead) -> Option<(String, String, bool)>;
    /// The usage limits of the agent `s` runs (or of the default agent without a session).
    fn limit_rows(&self) -> Option<Vec<crate::context_ring::LimitRow>>;
    /// Seconds the turn running now has lasted (0 when none).
    fn turn_secs(&self, s: &dyn SessionRead) -> u64;

    // ---- The design pane (card #704). ----
    /// The folder the pane reads `FigCraft` for (the session's project, else the working folder).
    fn design_root(&self, sid: u64) -> PathBuf;
    /// The grid's thumbnail height the user chose, if they did.
    fn design_thumb_h(&self) -> Option<f32>;

    // ---- The settings (card #698). One block. ----
    /// A switch of the panel.
    fn setting_flag(&self, key: &crate::settings::SettingKey) -> bool;
    /// The value of a dropdown or an input of the panel.
    fn setting_text(&self, key: &crate::settings::SettingKey) -> String;
    /// The `(value, label)` choices of a dropdown, in the language of the window.
    fn setting_options(&self, key: &crate::settings::SettingKey) -> Vec<(String, String)>;
    /// "Moe 2026.12.1 · abc123".
    fn settings_about(&self) -> String;
    /// The worker's model row shows only when the workers have an engine of their own.
    fn settings_worker_model_shown(&self) -> bool;
    /// The projects of the sidebar (rule files, signature rows).
    fn settings_projects(&self) -> Vec<PathBuf>;
    /// The projects whose notices can be batched (a worker's folder is not one).
    fn settings_notice_projects(&self) -> Vec<PathBuf>;
    /// The plugins, as their cards show them.
    fn settings_plugins(&self) -> Vec<crate::settings::PluginCard>;
    /// What the probe of the CLIs and accounts found.
    fn settings_cli(&self) -> crate::settings::CliProbe;
    /// Some engines have no control over the signature: the page says so.
    fn settings_signature_limited(&self) -> bool;
    /// The bots, built-in and the user's.
    fn settings_bots(&self) -> crate::settings::BotsModel;
    /// The files of the Rules page, global first.
    fn settings_rule_files(&self) -> Vec<crate::settings::RuleOption>;
    /// A rules file: `None` when it does not exist.
    fn settings_rule_read(&self, path: &Path) -> std::io::Result<Option<String>>;
    /// The permission rules.
    fn settings_perm_rules(&self) -> Vec<moe_core::permrules::PermRule>;
    /// The folders a permission rule can be scoped to (the sidebar's, plus any a stored rule names).
    fn settings_perm_scopes(&self) -> Vec<String>;
    /// False on a device that cannot serve the native rows (the browser): they draw disabled, with a warning.
    fn settings_native(&self) -> bool;
    /// What the panel shows of the shell, as one number: when it changes the panel draws again (the main window's other changes are ignored).
    fn settings_stamp(&self) -> u64;

    // ---- The bands, chrome and popovers (card #708). ----
    /// The notices plugins raised: the title bar lists the ones with progress.
    fn toasts(&self) -> &crate::toast::Toasts;
    /// The progress popover: whether it is asked open, and whether it is drawn leaving.
    fn progress_pop(&self) -> (bool, bool);
    /// The agent's band as the shell last saw it: the tree and whether it is drawn leaving (it keeps its last tree while it leaves).
    fn agent_band_shown(&self) -> Option<(std::sync::Arc<serde_json::Value>, bool)>;
    /// The plugins' bands, in a fixed order.
    fn plugin_bands(&self) -> Vec<crate::bands::PluginBand>;
    /// What the plugins are loading ([`crate::bands::PluginsLoading`]).
    fn plugins_loading(&self) -> crate::bands::PluginsLoading;
    /// What the title bar draws.
    fn title_bar_model(&self, p: &crate::theme::Pal) -> crate::chrome::TitleBarModel;
    /// The title's input while it is being renamed.
    fn rename_input(&self) -> &gpui::Entity<gpui::component::input::InputState>;
    /// The slow I/O popover: whether it is asked open, and whether it is drawn leaving.
    fn slow_io_pop(&self) -> (bool, bool);

    // ---- The frame (card #691). ----
    /// The project whose board is on screen.
    fn board_project(&self) -> Option<PathBuf>;
    /// The "start a project" flow replaces the chat.
    fn creating(&self) -> bool;
    /// The group chat's members panel is open.
    fn members_open(&self) -> bool;
    /// The startup screen is up while plugins compile.
    fn booting(&self) -> bool;
    /// The tab that left, until its exit is over.
    fn outgoing_tab(&self) -> Option<OutgoingTab>;
    /// The window's root focus handle (the key context).
    fn frame_focus(&self) -> &gpui::FocusHandle;
    /// The plugin that is loading now, for the splash.
    fn loading_plugin(&self) -> Option<String>;
}
