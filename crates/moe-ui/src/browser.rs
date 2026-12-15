//! The Navegador pane (card #703): the address bar, back, forward, reload and the pick-element button, over the area a native webview covers.
//! `browser_panel` is `impl Ui`; the webview itself (wry, native only) stays in the shell behind [`ShellActions::browser_prepare`],
//! [`ShellActions::browser_nav`], [`ShellActions::browser_pick`] and [`ShellActions::browser_place`]. A device with no webview (wasm32)
//! answers `browser_prepare` with a sentence and the pane draws that: nothing here panics, and the toolbar only draws over a webview.

use gpui::component::input::Input;
use gpui::component::Sizable as _;
use gpui::component::{h_flex, v_flex};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use moe_core::ph;

use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{GLYPH_LG, RAD_SM, SP_1, SP_2, SP_4};
use crate::ui::Ui;

/// A button of the toolbar that moves the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserNav {
    Back,
    Forward,
    Reload,
}

impl Ui {
    pub fn browser_panel<V: ShellActions + ShellReads>(shell: &mut V, p: &Pal, window: &mut Window, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        // Makes the webview when the pane opens, and keeps the address bar on the page it shows.
        if let Err(e) = shell.browser_prepare(window, cx) {
            return div().p(z(SP_4)).text_color(p.red).child(e).into_any_element();
        }
        let nav = |id: &'static str, ic: &'static str, cx: &mut Context<V>, to: BrowserNav| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .size(z(GLYPH_LG))
                .rounded(z(RAD_SM))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |st| st.bg(p.hover))
                .child(crate::kit::icon(ic, 16., p.muted))
                .on_click(cx.listener(move |this, _, _, _| this.browser_nav(to)))
        };
        let last = shell.web_bounds();
        let picking = shell.browser_picking();
        let pick_tip = if picking { shell.i18n().t("web-pick-stop") } else { shell.i18n().t("web-pick") };
        let view = cx.weak_entity();
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .h(z(40.))
                    .flex_none()
                    .px(z(SP_2))
                    .gap(z(SP_1))
                    .border_b_1()
                    .border_color(p.line)
                    .child(nav("web-back", ph!("caret-left"), cx, BrowserNav::Back))
                    .child(nav("web-fwd", ph!("caret-right"), cx, BrowserNav::Forward))
                    .child(nav("web-reload", ph!("arrow-clockwise"), cx, BrowserNav::Reload))
                    .child(div().flex_1().child(Input::new(shell.web_url()).small()))
                    .child(
                        div()
                            .id("web-pick")
                            .debug_selector(|| "web-pick".into())
                            .size(z(GLYPH_LG))
                            .rounded(z(RAD_SM))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(picking, |d| d.bg(p.acc.opacity(0.18)))
                            .hover(move |st| st.bg(p.hover))
                            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(pick_tip.clone()).build(window, cx))
                            .child(crate::kit::icon(ph!("arrows-out"), 16., if picking { p.acc } else { p.muted }))
                            .on_click(cx.listener(|this, _, window, cx| this.browser_pick(window, cx))),
                    ),
            )
            // The native webview sits over this area. Its frame is set after the frame is painted (cx.defer): moving a native view
            // mid-paint re-enters GPUI.
            // shortcut: the native WKWebView ignores GPUI clipping, so it sits 4px inside the card to keep its square corners off the
            // 12px rounded ones; round its layer if this shows.
            .child(div().flex_1().min_h_0().px(px(4.)).pb(px(4.)).child(gpui::canvas(
                move |b, _, _| b,
                move |b, _, _, cx| {
                    if last.get() != b {
                        last.set(b);
                        let view = view.clone();
                        cx.defer(move |cx| {
                            let _ = view.update(cx, |this, _| this.browser_place(b));
                        });
                    }
                },
            ).size_full()))
            .into_any_element()
    }
}
