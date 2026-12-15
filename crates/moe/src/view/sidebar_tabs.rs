//! The Chat | Code switcher in the title bar (cards #647 and #668), like the Claude app's, and the Chat tab's list of chats.

use std::sync::Arc;

use gpui::component::menu::ContextMenuExt as _;
use gpui::component::{h_flex, v_flex};
use gpui::{Context, FontWeight, IntoElement, div, prelude::*};
use moe_proto::SessionRead;
use moe_ui::tab::MainTab;

use super::session_index::SessionIndex;
use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, RAD_SM, GLYPH_LG, TXT_MD, TXT_BASE};
use super::{IC_MD, ROW_H, icon};

/// The switcher exists unless `MOE_CHAT_TAB=0` rolled the window back to the single screen.
pub(super) fn shown() -> bool {
    crate::app::tabs_enabled()
}

fn label_key(t: MainTab) -> &'static str {
    match t {
        MainTab::Chat => "tab-chat",
        MainTab::Code => "tab-code",
    }
}

fn tab_icon(t: MainTab) -> &'static str {
    match t {
        MainTab::Chat => ph!("chat-circle"),
        MainTab::Code => ph!("code"),
    }
}

impl Moe {
    /// The Chat | Code switcher of the title bar, icons only like the Claude app's: a speech bubble and `</>`. The segment
    /// on screen is filled; the tooltip names each one. Clicking the other one switches tab.
    pub(super) fn tab_switch(&self, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.tab();
        let mut row = h_flex().id("sb-tabs").debug_selector(|| "sb-tabs".into()).flex_none().h(z(GLYPH_LG)).rounded(z(RAD_SM)).bg(p.fill);
        for t in MainTab::ALL {
            let on = t == now;
            let tip = self.i18n.t(label_key(t));
            row = row.child(
                h_flex()
                    .id(("sb-tab", t as usize))
                    .debug_selector(move || format!("sb-tab-{}", t.encode()))
                    .size(z(GLYPH_LG))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(z(RAD_SM))
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.sel))
                    .when(!on, |d| d.hover(move |st| st.bg(p.hover)))
                    .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                    .child(icon(tab_icon(t), IC_MD, if on { p.acc } else { p.muted }))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tab(t, cx))),
            );
        }
        row
    }

    /// One chat as a channel: its name and the small avatars of who is in it (the Fujoshi and the projects that joined).
    fn channel_row(&self, s: &dyn SessionRead, visible: &Arc<Vec<u64>>, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, on) = (s.id(), self.current_id() == Some(s.id()));
        let title = if s.display_title().is_empty() { self.i18n.t("group-new-chat") } else { s.display_title().to_string() };
        let vis = visible.clone();
        let faces = self.ui.channel_faces(self, id, &p, cx);
        h_flex()
            .id(("channel", id as usize))
            .debug_selector(move || format!("channel-{id}"))
            .w_full()
            .h(z(ROW_H))
            .px(z(SP_2))
            .gap(z(SP_2))
            .items_center()
            .rounded(z(RAD_SM))
            .cursor_pointer()
            .text_size(z(TXT_BASE))
            .when(on, |d| d.bg(p.sel).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!on, |d| d.text_color(p.muted).hover(move |st| st.bg(p.hover).text_color(p.text)))
            .child(icon(ph!("chat-circle"), 15., if on { p.acc } else { p.subtle }))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(faces)
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| this.click_session(id, ev.modifiers(), &vis, cx)))
            .context_menu(self.session_menu(s, None, cx))
    }

    /// The Chat tab's list: every unarchived chat of the chats home, newest activity first as the list keeps them.
    pub(super) fn chat_channels(&self, ix: &SessionIndex<'_>, visible: &Arc<Vec<u64>>, p: Pal, cx: &mut Context<Self>) -> gpui::Div {
        let _ = ix;
        let mut list = v_flex().gap(z(SP_1));
        let chats: Vec<&dyn SessionRead> = self.sessions().all().filter(|s| !s.archived() && self.is_group_chat(s.id())).collect();
        if chats.is_empty() {
            return list.child(div().px(z(SP_3)).py(z(SP_2)).text_size(z(TXT_MD)).text_color(p.subtle).child(self.i18n.t("chats-empty")));
        }
        for s in chats {
            list = list.child(self.channel_row(s, visible, p, cx));
        }
        list
    }
}
