//! What a screen asks of the shell (card #656). The screens are `impl Ui`; they cannot call `Moe`, so the few things the chat does to the
//! shell go through this trait, which `Moe` implements. Small on purpose: it grows with the screens that move, one action at a time.

use gpui::{Context, Window};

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
}
