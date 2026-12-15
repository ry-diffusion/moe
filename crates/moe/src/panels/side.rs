
use gpui::{AnyElement, Context, IntoElement, SharedString, Window, div};
use gpui::component::input::Textarea;
use gpui::component::text::TextView;
use gpui::component::{h_flex, v_flex};
use moe_core::Item;

use crate::app::Moe;
use crate::theme::{Pal, z};
use crate::theme::{SP_2, SP_3, SP_4, SP_5, RAD_LG, TXT_MD, TXT_BASE, LEAD_BASE};
use super::*;

impl Moe {
    // ---- Conversa paralela ------------------------------------------------------------

    pub(super) fn side_panel(&mut self, sid: u64, p: &Pal, _cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        let i = &self.i18n;
        let side = self.panels.side.get(&sid).and_then(|id| self.sessions().get(*id));
        let mut col = v_flex().gap(z(SP_3)).p(z(SP_4));
        match side {
            None => {
                col = col.child(div().debug_selector(|| "side-empty".into()).pt(z(SP_5)).text_center().text_size(z(TXT_BASE)).text_color(p.subtle).child(i.t("side-empty")));
            }
            Some(s) => {
                for (n, it) in self.items_of(s).iter().enumerate().map(|(n, it)| (n + self.items_of(s).base(), it)) {
                    let k = (s.id() << 20) as usize + n;
                    match it {
                        Item::User { text, .. } => {
                            col = col.child(h_flex().debug_selector(move || format!("side-user-{n}")).justify_end().child(div().max_w(relative_85()).px(z(SP_3)).py(z(SP_2)).rounded(z(RAD_LG)).bg(p.fill).text_size(z(TXT_BASE)).child(text.clone())));
                        }
                        Item::Agent { text, .. } => {
                            col = col.child(div().debug_selector(move || format!("side-agent-{n}")).text_size(z(TXT_BASE)).line_height(z(LEAD_BASE)).child(TextView::markdown(SharedString::from(format!("side-md-{k}")), text.clone()).selectable(true)));
                        }
                        Item::Tool(t) => {
                            col = col.child(div().debug_selector(move || format!("side-tool-{n}")).text_size(z(TXT_MD)).text_color(p.subtle).truncate().child(t.title.clone()));
                        }
                        Item::Error { text } => col = col.child(div().text_size(z(TXT_MD)).text_color(p.red).child(text.clone())),
                        _ => {}
                    }
                }
                if s.turn_active() {
                    col = col.child(h_flex().gap(z(SP_2)).text_size(z(TXT_MD)).text_color(p.subtle).child(crate::view::glyph("side-glyph", p.acc)).child(crate::view::thinking_verb_label(gpui::ElementId::Name(format!("side-verbs-{}", s.id()).into()), i.lang, self.thinking_seed(s), p.text)));
                }
            }
        }
        v_flex()
            .size_full()
            .child(div().id("side-scroll").debug_selector(|| "side-scroll".into()).flex_1().min_h_0().overflow_y_scroll().child(col))
            .child(div().p(z(SP_3)).child(div().debug_selector(|| "side-input".into()).rounded(z(RAD_LG)).border_1().border_color(p.border).bg(p.card).px(z(SP_3)).py(z(SP_2)).text_size(z(TXT_BASE)).child(Textarea::new(&self.panels.side_input).appearance(false))))
            .into_any_element()
    }

    /// A message in the side chat: its own session (hidden from the sidebar) that got the
    /// main conversation as context and is told not to change anything unless asked.
    pub fn side_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.panels.side_input.read(cx).value().trim().to_string();
        let Some(main) = self.current_id() else { return };
        if text.is_empty() {
            return;
        }
        self.panels.side_input.update(cx, |s, cx| s.set_value("", window, cx));
        let existing = self.panels.side.get(&main).copied().filter(|id| self.sessions().get(*id).is_some());
        let id = if let Some(id) = existing { id } else {
            let Some((agent, cwd, title, context)) = self.side_fork_source(main) else { return };
            let id = self.create_session(agent, cwd, Some(main), cx);
            // Claude's /btw: a quiet fork on a small model, no orchestrator, never
            // auto-approved, and nothing it says goes back to the main conversation.
            self.post_edit(id, moe_host::edit::SessionEdit::Assign(moe_host::edit::Assign {
                role: Some("side"),
                title: Some(format!("↳ {title}")),
                level: Some(moe_core::Level::Off),
                side_defaults: true,
                preamble: Some(format!(
                    "## The user forked this session from another session\n\nThe user forked this session at this point to ask something on the side; continue from here on whatever they ask. Nothing you say here is reported automatically to the original session this conversation was forked from. Do not change files or run anything with side effects unless the user here asks for it explicitly.\n\n--- the conversation so far ---\n{context}"
                )),
                ..Default::default()
            }));
            self.panels.side.insert(main, id);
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
