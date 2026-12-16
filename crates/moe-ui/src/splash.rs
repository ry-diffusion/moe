//! The startup screen while plugins compile and load (card #691): the mark, the name, a spinner and what is loading.

use gpui::{AnimationExt as _, AnyElement, FontWeight, IntoElement, div, img, prelude::*};
use gpui::component::v_flex;

use crate::scale::{SP_4, TXT_HEAD, TXT_MD};
use crate::shell::ShellReads;
use crate::spinner::ispinner;
use crate::theme::{Pal, z};

impl crate::Ui {
    /// Startup screen while plugins compile/load.
    pub fn splash(&self, shell: &impl ShellReads, p: &Pal) -> AnyElement {
        let p = *p;
        let i = shell.i18n();
        let text = match shell.loading_plugin() {
            Some(name) => i.ta("boot-plugin", &[("name", name.into())]),
            None => i.t("boot"),
        };
        v_flex()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .items_center()
            .justify_center()
            .gap(z(SP_4))
            .bg(p.content.opacity(1.))
            .child(img("moe/mark.png").size(z(96.)).with_animation("splash-mark", crate::motion::timed(crate::motion::SPLASH), |el, v| el.opacity(v).size(z(96.) * (0.875 + 0.125 * v))))
            .child(div().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child("Moe"))
            .child(ispinner("splash-spinner", 20., p.muted))
            .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(text))
            .into_any_element()
    }
}
