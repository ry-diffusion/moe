//! Toasts drawn in the corner of the window. The model (`Toasts`, `route`) is `moe_ui::toast`.

use std::time::{Duration, Instant};

use gpui::{Animation, AnimationExt as _, Context, FontWeight, IntoElement, SharedString, div, prelude::*, relative, svg};
use gpui::component::{h_flex, v_flex};
use moe_core::notice::{NoteOp, Notification, Progress};

pub use moe_ui::toast::*;

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, RAD_SM, RAD_LG, TXT_SM, TXT_MD};
use crate::view::notice_color_of;

impl Moe {
    /// The × of a toast: it leaves with its exit, then the sweep removes it.
    pub(crate) fn dismiss_toast(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>) {
        let (now, reduce) = (cx.background_executor().now(), moe_ui::motion::Motion::reduce(cx));
        if self.toasts.leave(plugin, id, now, reduce) {
            self.arm_exit_wake(cx);
        }
        cx.notify();
    }

    /// Raises a toast from the app itself; button clicks route to `Moe::app_toast_action`.
    pub fn notify(&mut self, id: &str, n: Notification) {
        let now = self.boot_started.elapsed().as_millis() as u64;
        self.toasts.set(APP, id, n, now);
    }

    /// Applies plugin notification changes and expires old toasts; true when the stack changed.
    pub(crate) fn pump_toasts(&mut self, clock: Instant, reduce: bool) -> bool {
        let now = self.boot_started.elapsed().as_millis() as u64;
        let ops = self.take_plugin_notes();
        let mut changed = !ops.is_empty();
        for op in ops {
            match op {
                // A dismissal leaves with its exit (card #633); the sweep removes it.
                NoteOp::Dismiss { plugin, id } => {
                    self.toasts.leave(&plugin, &id, clock, reduce);
                }
                op @ NoteOp::Set { .. } => self.toasts.apply(op, now),
            }
        }
        // A queued write that failed: the cache shows the new value, so tell the user it is not on disk.
        for (what, error) in moe_host::store::take_failed_writes() {
            let body = self.i18n.ta("write-failed-body", &[("what", what.into()), ("error", error.as_str().into())]);
            let n = Notification { title: self.i18n.t("write-failed"), body: Some(body), color: moe_core::notice::Color::Red, progress: Progress::None, sticky: true, buttons: vec![] };
            self.notify(&format!("write-failed-{what}"), n);
            changed = true;
        }
        // The title bar's "Slow I/O" indicator (card #302) reads iostats on this tick; repaint when it flips.
        let slow = self.io_warning && moe_host::iostats::slow_io();
        if slow != self.io_slow {
            self.io_slow = slow;
            changed = true;
        }
        self.toasts.expire_leaving(now, clock, reduce) || changed
    }

    /// The stack, anchored bottom-right above the composer: the corner the eye is already on
    /// while typing, clear of the title bar and the inspector.
    pub(crate) fn toast_stack(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let (shown, more) = self.toasts.visible();
        let p = *p;
        let i = &self.i18n;
        let mut col = v_flex().absolute().right(z(SP_4)).bottom(z(110.)).w(z(320.)).gap(z(SP_2)).items_end();
        for t in shown {
            let (plugin, id) = (t.plugin.clone(), t.id.clone());
            let color = notice_color_of(&p, t.n.color);
            let key = format!("toast-{plugin}-{id}");
            let leaving = self.toasts.is_leaving(&plugin, &id);
            let mut card = v_flex()
                .w_full()
                .px(z(SP_3))
                .py(z(SP_3))
                .gap(z(SP_2))
                .rounded(z(RAD_LG))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow_md()
                .child(
                    h_flex()
                        .gap(z(SP_2))
                        .items_start()
                        .child(div().mt(z(SP_1)).size(z(SP_2)).flex_none().rounded_full().bg(color))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(plugin.clone()))
                                .child(div().text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(t.n.title.clone()))
                                .children(t.n.body.clone().map(|b| div().text_size(z(TXT_SM)).text_color(p.muted).child(b))),
                        )
                        .child({
                            let (pl, i2) = (plugin.clone(), id.clone());
                            div()
                                .id(SharedString::from(format!("{key}-x")))
                                .debug_selector({
                                    let sel = format!("toast-x-{id}");
                                    move || sel
                                })
                                .cursor_pointer()
                                .p(z(SP_1))
                                .rounded(z(RAD_SM))
                                .hover(move |s| s.bg(p.hover))
                                .on_click(cx.listener(move |this, _, _, cx| this.dismiss_toast(&pl, &i2, cx)))
                                .child(svg().path(ph!("x")).size(z(SP_3)).text_color(p.subtle))
                        }),
                );
            card = match t.n.progress {
                Progress::None => card,
                Progress::Fraction(f) => card.child(bar(p.fill).child(div().h_full().w(relative(f.clamp(0., 1.) as f32)).rounded_full().bg(color))),
                Progress::Indeterminate => card.child(
                    bar(p.fill).child(div().absolute().top_0().h_full().w(relative(0.3)).rounded_full().bg(color).with_animation(
                        SharedString::from(format!("{key}-bar")),
                        // Stepped (~20 Hz) like #332: an unstepped repeat redraws the whole window every display frame.
                        Animation::new(Duration::from_millis(1200)).repeat().with_steps(24),
                        |el, v| el.left(relative(-0.3 + 1.3 * v)),
                    )),
                ),
            };
            if !t.n.buttons.is_empty() {
                card = card.child(h_flex().gap(z(SP_2)).justify_end().children(t.n.buttons.iter().enumerate().map(|(n, b)| {
                    let (pl, tid, action) = (plugin.clone(), id.clone(), b.action.clone());
                    div()
                        .id(SharedString::from(format!("{key}-b{n}")))
                        .cursor_pointer()
                        .px(z(SP_2))
                        .py(z(SP_1))
                        .rounded(z(RAD_SM))
                        .text_size(z(TXT_SM))
                        .text_color(color)
                        .hover(move |s| s.bg(p.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if pl == APP {
                                this.app_toast_action(&tid, &action, cx);
                            } else {
                                this.plugin_action(&pl, action.clone());
                            }
                        }))
                        .child(b.label.clone())
                })));
            }
            col = col.child(moe_ui::motion::leaving(card, SharedString::from(format!("{key}-in")), moe_ui::motion::Kind::Banner, !leaving, cx));
        }
        if more > 0 {
            col = col.child(div().px(z(SP_3)).py(z(SP_1)).rounded_full().bg(p.card).text_size(z(TXT_SM)).text_color(p.subtle).child(i.ta("toast-more", &[("n", (more as i64).into())])));
        }
        col
    }
}

/// The progress track.
fn bar(track: gpui::Hsla) -> gpui::Div {
    div().relative().w_full().h(z(SP_1)).rounded_full().bg(track).overflow_hidden()
}

