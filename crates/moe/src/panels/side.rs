//! The Conversa paralela pane is `impl Ui` in `moe_ui::side` (card #687); what stays here is the send: it forks a session.

use gpui::{Context, Window};

use crate::app::Moe;

impl Moe {
    /// A message in the side chat: its own session (hidden from the sidebar) that got the
    /// main conversation as context and is told not to change anything unless asked.
    pub fn side_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.panels.side_input.read(cx).value().trim().to_string();
        let Some(main) = self.current_id() else { return };
        if text.is_empty() {
            return;
        }
        self.panels.side_input.update(cx, |s, cx| s.set_value("", window, cx));
        let existing = self.panels.side_of(main).filter(|id| self.sessions().get(*id).is_some());
        let id = if let Some(id) = existing { id } else {
            let Some((agent, cwd, title, context)) = self.side_fork_source(main) else { return };
            let id = self.create_session(agent, cwd, Some(main), cx);
            self.post_edit(id, moe_host::edit::SessionEdit::Assign(moe_host::sessions::side_assign(&title, &context)));
            self.panels.sides().insert(main, id);
            tracing::info!(main, side = id, "side chat started");
            id
        };
        if self.sessions().get(id).is_some_and(moe_proto::SessionRead::running) {
            return;
        }
        self.send_user(id, text, vec![], cx);
        cx.notify();
    }
}
