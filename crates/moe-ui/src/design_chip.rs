//! The chip a design element makes in the composer and in a sent message (card #659): preview (click to enlarge), name, frame › layer, and a
//! note while it loads or when `FigCraft`'s details are unavailable. A click opens the element in the Design tab through [`ShellActions`].

use std::hash::{Hash, Hasher};

use gpui::component::{h_flex, v_flex};
use gpui::{div, img, prelude::*, px, AnyElement, Context, ElementId, ObjectFit};
use moe_core::{DesignMeta, Img};
use moe_i18n::I18n;

use crate::shell::ShellActions;
use crate::theme::{z, Pal, RAD_MD, SP_1, SP_2, SP_3, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// A stable id for one design element (document, frame, layer): the chip's element ids and the composer's de-duplication use it.
pub fn element_id(meta: &DesignMeta) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    meta.doc.hash(&mut h);
    meta.frame.hash(&mut h);
    meta.layer.as_ref().map(|l| l.0).hash(&mut h);
    h.finish()
}

impl Ui {
    /// One chip: preview (click to enlarge), name, frame › layer, and a note while loading or
    /// when `FigCraft`'s details are unavailable.
    pub fn design_chip<V: ShellActions>(&self, i: &I18n, meta: &DesignMeta, im: Option<&Img>, loading: bool, trailing: Option<AnyElement>, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let path = match &meta.layer {
            Some((_, l)) => format!("{} › {l}", meta.frame_name),
            None => meta.frame_name.clone(),
        };
        let note = if loading {
            Some(i.t("design-chip-loading"))
        } else if meta.facts.is_empty() {
            Some(i.t("design-chip-unavailable"))
        } else {
            None
        };
        h_flex()
            .gap(z(SP_3))
            .p(z(SP_2))
            .items_center()
            .max_w(px(380.))
            .rounded(z(RAD_MD))
            .border_1()
            .border_color(p.border)
            .bg(p.hover.opacity(0.4))
            .child({
                let m = meta.clone();
                let preview = im.and_then(|im| self.texture_cached(im));
                div()
                    .id(ElementId::NamedInteger("dchip-preview".into(), element_id(meta)))
                    .size(z(56.))
                    .flex_none()
                    .rounded(z(RAD_MD))
                    .overflow_hidden()
                    .cursor_pointer()
                    .bg(p.hover)
                    .when_some(preview, |d, texture| d.child(img(texture).size_full().object_fit(ObjectFit::Contain)))
                    .on_click(cx.listener(move |this: &mut V, _, window, cx| this.design_open_ref(&m, window, cx)))
                    .into_any_element()
            })
            .child(
                v_flex()
                    .id(ElementId::NamedInteger("dchip-open".into(), element_id(meta)))
                    .cursor_pointer()
                    .on_click(cx.listener({
                        let m = meta.clone();
                        move |this: &mut V, _, window, cx| this.design_open_ref(&m, window, cx)
                    }))
                    .min_w_0()
                    .gap(z(SP_1))
                    .child(div().text_size(z(TXT_MD)).text_color(p.text).truncate().child(meta.name().to_string()))
                    .child(div().text_size(z(TXT_SM)).text_color(p.muted).truncate().child(path))
                    .when_some(note, |d, n| d.child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(n))),
            )
            .children(trailing)
            .into_any_element()
    }
}
