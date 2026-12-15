//! The Conversa paralela pane (card #687): a quiet fork of the session, drawn as a short chat with its own input. `side_panel` is `impl Ui`;
//! the side session, its input and the transcript come through [`ShellReads`]. Sending stays in the shell (`Moe::side_send`): it forks a session.

use gpui::component::input::Textarea;
use gpui::component::text::TextView;
use gpui::component::{h_flex, v_flex};
use gpui::{div, prelude::*, AnyElement, ElementId, SharedString};
use moe_core::Item;
use moe_i18n::I18n;

use crate::kit::{thinking_glyph, thinking_verb_label};
use crate::shell::ShellReads;
use crate::theme::{z, Pal};
use crate::theme::{LEAD_BASE, RAD_LG, SP_2, SP_3, SP_4, SP_5, TXT_BASE, TXT_MD};
use crate::ui::Ui;

impl Ui {
    pub fn side_panel(&self, i: &I18n, reads: &impl ShellReads, sid: u64, p: &Pal) -> AnyElement {
        let p = *p;
        let side = reads.side_of(sid).and_then(|id| reads.sessions().get(id));
        let mut col = v_flex().gap(z(SP_3)).p(z(SP_4));
        match side {
            None => {
                col = col.child(div().debug_selector(|| "side-empty".into()).pt(z(SP_5)).text_center().text_size(z(TXT_BASE)).text_color(p.subtle).child(i.t("side-empty")));
            }
            Some(s) => {
                let items = reads.items_of(s);
                for (n, it) in items.iter().enumerate().map(|(n, it)| (n + items.base(), it)) {
                    let k = (s.id() << 20) as usize + n;
                    match it {
                        Item::User { text, .. } => {
                            col = col.child(h_flex().debug_selector(move || format!("side-user-{n}")).justify_end().child(div().max_w(gpui::relative(0.85)).px(z(SP_3)).py(z(SP_2)).rounded(z(RAD_LG)).bg(p.fill).text_size(z(TXT_BASE)).child(text.clone())));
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
                    col = col.child(h_flex().gap(z(SP_2)).text_size(z(TXT_MD)).text_color(p.subtle).child(thinking_glyph(ElementId::Name("side-glyph".into()), p.acc)).child(thinking_verb_label(ElementId::Name(format!("side-verbs-{}", s.id()).into()), i.lang, crate::chat::thinking_seed(reads.items_of(s), s.id()), p.text)));
                }
            }
        }
        v_flex()
            .size_full()
            .child(div().id("side-scroll").debug_selector(|| "side-scroll".into()).flex_1().min_h_0().overflow_y_scroll().child(col))
            .child(div().p(z(SP_3)).child(div().debug_selector(|| "side-input".into()).rounded(z(RAD_LG)).border_1().border_color(p.border).bg(p.card).px(z(SP_3)).py(z(SP_2)).text_size(z(TXT_BASE)).child(Textarea::new(reads.side_input()).appearance(false))))
            .into_any_element()
    }
}
