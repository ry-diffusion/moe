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
    /// Your message's footer: the dialog to rewind the session to it.
    fn open_rewind_dialog(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>);
    /// The orchestrator's suggestion row: send it.
    fn send_suggestion(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>);
    /// The card of a permission request (or the questions of an ask), still drawn by the shell.
    fn permission_card(&self, sid: u64, idx: usize, perm: &moe_core::Permission, p: &crate::theme::Pal, cx: &mut Context<Self>) -> gpui::AnyElement;
    /// One message of a group chat (`idx` an absolute item index): the row, and whether it continues the author's run above it.
    fn group_row(&self, sid: u64, idx: usize, p: &crate::theme::Pal, cx: &mut Context<Self>) -> (gpui::AnyElement, bool);
    /// The popover shown over a card link, built when asked (it needs the shell's data now, the app context to be made).
    fn card_tooltip(&self, id: i64) -> Option<Box<dyn FnOnce(&mut App) -> AnyView>>;
}

/// What the screens read from the shell (card #657): the sessions, the items of one as a view reads them, and a project's board at a glance.
/// Reads only, no `&mut`: a screen that is `impl Ui` takes `&impl ShellReads` next to its own `&Ui`, so a test can hand it a fake and the
/// shell never has to be a `gpui` entity to be read. What a read needs to warm (textures, segments) lives in the `Ui` itself.
pub trait ShellReads {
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
    /// The panes `sid` shows (the artifact pane reads which artifact is picked).
    fn layout_of(&self, sid: u64) -> Option<&crate::tiles::Layout>;
}
