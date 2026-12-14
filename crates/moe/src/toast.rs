//! Toasts: notifications in the corner of the window, from plugins (`ui.notify`) and from Moe
//! itself (`Moe::notify`). `Toasts` is the pure model (stacking, expiry, "+N more"); `render`
//! draws it.

use std::time::Duration;

use gpui::{Animation, AnimationExt as _, Context, FontWeight, IntoElement, SharedString, div, prelude::*, relative, svg};
use gpui::component::{h_flex, v_flex};
use moe_plugins::{NoteOp, wit_ui::{Notification, Progress}};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::view::color_of;

/// How long a non-sticky toast without progress stays.
pub const LIFETIME_MS: u64 = 6000;
/// Toasts drawn at once; the rest collapse into "+N more".
pub const MAX_VISIBLE: usize = 4;
/// Owner name of toasts the app raises itself.
pub const APP: &str = "Moe";

pub struct Toast {
    pub plugin: String,
    pub id: String,
    pub n: Notification,
    /// When it was shown or last updated (ms), which restarts its lifetime.
    pub at: u64,
}

/// Where a notification is drawn (ADR 0059).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// A compact item in the title bar.
    Bar,
    /// A card in the bottom-right stack (ADR 0014).
    Toast,
}

/// Progress without buttons goes to the title bar; everything else is a toast. With `header` off, all toasts.
/// A notice whose progress ends routes to `Toast` on its own, so the final state follows the toast rules.
pub fn route(n: &Notification, header: bool) -> Route {
    if header && !matches!(n.progress, Progress::None) && n.buttons.is_empty() { Route::Bar } else { Route::Toast }
}

pub struct Toasts {
    items: Vec<Toast>,
    /// The "progress in the title bar" setting (ADR 0059).
    header: bool,
}

impl Default for Toasts {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Toasts {
    pub fn new(header: bool) -> Self {
        Self { items: Vec::new(), header }
    }

    pub fn header(&self) -> bool {
        self.header
    }

    pub fn set_header(&mut self, on: bool) {
        self.header = on;
    }

    /// The progress items for the title bar, oldest first (stable order for the popover).
    pub fn bar_items(&self) -> Vec<&Toast> {
        self.items.iter().filter(|t| route(&t.n, self.header) == Route::Bar).collect()
    }

    /// Shows a toast, or updates in place the one with the same (plugin, id).
    pub fn set(&mut self, plugin: &str, id: &str, n: Notification, now: u64) {
        match self.items.iter_mut().find(|t| t.plugin == plugin && t.id == id) {
            Some(t) => (t.n, t.at) = (n, now),
            None => self.items.push(Toast { plugin: plugin.into(), id: id.into(), n, at: now }),
        }
    }

    pub fn dismiss(&mut self, plugin: &str, id: &str) {
        self.items.retain(|t| !(t.plugin == plugin && t.id == id));
    }

    /// Drops every plugin's toasts, keeping the app's own: a restarted plugin host has no memory of them.
    pub fn retain_app(&mut self) {
        self.items.retain(|t| t.plugin == APP);
    }

    pub fn apply(&mut self, op: NoteOp, now: u64) {
        match op {
            NoteOp::Set { plugin, id, n } => self.set(&plugin, &id, n, now),
            NoteOp::Dismiss { plugin, id } => self.dismiss(&plugin, &id),
        }
    }

    /// Drops what has timed out; true when something went. Sticky toasts and anything with
    /// progress stay.
    pub fn expire(&mut self, now: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|t| t.n.sticky || !matches!(t.n.progress, Progress::None) || now.saturating_sub(t.at) < LIFETIME_MS);
        self.items.len() != before
    }

    /// The toast stack: newest first (by first appearance), at most `MAX_VISIBLE`, and how many are hidden.
    /// Bar items are not here.
    pub fn visible(&self) -> (Vec<&Toast>, usize) {
        let all: Vec<&Toast> = self.items.iter().rev().filter(|t| route(&t.n, self.header) == Route::Toast).collect();
        let more = all.len().saturating_sub(MAX_VISIBLE);
        (all.into_iter().take(MAX_VISIBLE).collect(), more)
    }
}

impl Moe {
    /// Raises a toast from the app itself; button clicks route to `Moe::app_toast_action`.
    pub fn notify(&mut self, id: &str, n: Notification) {
        let now = self.boot_started.elapsed().as_millis() as u64;
        self.toasts.set(APP, id, n, now);
    }

    /// Applies plugin notification changes and expires old toasts; true when the stack changed.
    pub(crate) fn pump_toasts(&mut self) -> bool {
        let now = self.boot_started.elapsed().as_millis() as u64;
        let ops = self.take_plugin_notes();
        let mut changed = !ops.is_empty();
        for op in ops {
            self.toasts.apply(op, now);
        }
        // A queued write that failed: the cache shows the new value, so tell the user it is not on disk.
        for (what, error) in moe_host::store::take_failed_writes() {
            let body = self.i18n.ta("write-failed-body", &[("what", what.into()), ("error", error.as_str().into())]);
            let n = Notification { title: self.i18n.t("write-failed"), body: Some(body), color: moe_plugins::wit_ui::Color::Red, progress: Progress::None, sticky: true, buttons: vec![] };
            self.notify(&format!("write-failed-{what}"), n);
            changed = true;
        }
        // The title bar's "Slow I/O" indicator (card #302) reads iostats on this tick; repaint when it flips.
        let slow = self.io_warning && moe_host::iostats::slow_io();
        if slow != self.io_slow {
            self.io_slow = slow;
            changed = true;
        }
        self.toasts.expire(now) || changed
    }

    /// The stack, anchored bottom-right above the composer: the corner the eye is already on
    /// while typing, clear of the title bar and the inspector.
    pub(crate) fn toast_stack(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let (shown, more) = self.toasts.visible();
        let p = *p;
        let i = &self.i18n;
        let mut col = v_flex().absolute().right(z(16.)).bottom(z(110.)).w(z(320.)).gap(z(8.)).items_end();
        for t in shown {
            let (plugin, id) = (t.plugin.clone(), t.id.clone());
            let color = color_of(&p, t.n.color);
            let key = format!("toast-{plugin}-{id}");
            let mut card = v_flex()
                .w_full()
                .px(z(12.))
                .py(z(10.))
                .gap(z(6.))
                .rounded(z(12.))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow_md()
                .child(
                    h_flex()
                        .gap(z(8.))
                        .items_start()
                        .child(div().mt(z(5.)).size(z(8.)).flex_none().rounded_full().bg(color))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(z(10.5)).text_color(p.subtle).child(plugin.clone()))
                                .child(div().text_size(z(13.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(t.n.title.clone()))
                                .children(t.n.body.clone().map(|b| div().text_size(z(12.)).text_color(p.muted).child(b))),
                        )
                        .child({
                            let (pl, i2) = (plugin.clone(), id.clone());
                            div()
                                .id(SharedString::from(format!("{key}-x")))
                                .cursor_pointer()
                                .p(z(2.))
                                .rounded(z(6.))
                                .hover(move |s| s.bg(p.hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toasts.dismiss(&pl, &i2);
                                    cx.notify();
                                }))
                                .child(svg().path(ph!("x")).size(z(12.)).text_color(p.subtle))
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
                card = card.child(h_flex().gap(z(8.)).justify_end().children(t.n.buttons.iter().enumerate().map(|(n, b)| {
                    let (pl, tid, action) = (plugin.clone(), id.clone(), b.action.clone());
                    div()
                        .id(SharedString::from(format!("{key}-b{n}")))
                        .cursor_pointer()
                        .px(z(8.))
                        .py(z(3.))
                        .rounded(z(6.))
                        .text_size(z(12.))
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
            col = col.child(moe_ui::motion::enter(card, SharedString::from(format!("{key}-in")), moe_ui::motion::Kind::Banner, cx));
        }
        if more > 0 {
            col = col.child(div().px(z(10.)).py(z(3.)).rounded_full().bg(p.card).text_size(z(11.)).text_color(p.subtle).child(i.ta("toast-more", &[("n", (more as i64).into())])));
        }
        col
    }
}

/// The progress track.
fn bar(track: gpui::Hsla) -> gpui::Div {
    div().relative().w_full().h(z(3.)).rounded_full().bg(track).overflow_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_plugins::wit_ui::Color;

    fn n(title: &str, sticky: bool, progress: Progress) -> Notification {
        Notification { title: title.into(), body: None, color: Color::Accent, progress, sticky, buttons: vec![] }
    }
    fn titles(t: &Toasts) -> Vec<String> {
        t.visible().0.iter().map(|x| x.n.title.clone()).collect()
    }

    #[test]
    fn same_plugin_and_id_updates_in_place_and_restarts_the_clock() {
        let mut t = Toasts::default();
        t.set("a", "1", n("one", false, Progress::None), 0);
        t.set("a", "2", n("two", false, Progress::None), 100);
        t.set("b", "1", n("other plugin", false, Progress::None), 200);
        t.set("a", "1", n("one!", false, Progress::None), 5000);
        assert_eq!(titles(&t), ["other plugin", "two", "one!"]);
        assert!(t.expire(6100)); // "two" (100) is gone; "one!" was renewed at 5000
        assert_eq!(titles(&t), ["other plugin", "one!"]);
    }

    #[test]
    fn sticky_and_progress_stay_until_updated_without_progress() {
        let mut t = Toasts::new(false); // ADR 0014 placement: progress is a toast here
        t.set("a", "s", n("sticky", true, Progress::None), 0);
        t.set("a", "p", n("busy", false, Progress::Indeterminate), 0);
        t.set("a", "f", n("half", false, Progress::Fraction(0.5)), 0);
        t.set("a", "x", n("plain", false, Progress::None), 0);
        assert!(t.expire(LIFETIME_MS));
        assert_eq!(titles(&t), ["half", "busy", "sticky"]);
        assert!(!t.expire(10 * LIFETIME_MS));
        t.set("a", "p", n("done", false, Progress::None), 10 * LIFETIME_MS);
        assert!(!t.expire(10 * LIFETIME_MS + LIFETIME_MS - 1));
        assert!(t.expire(11 * LIFETIME_MS));
        assert_eq!(titles(&t), ["half", "sticky"]);
    }

    #[test]
    fn plugin_restart_drops_plugin_toasts_but_not_the_apps() {
        let mut t = Toasts::default();
        t.set("scm", "ci", n("CI running", true, Progress::Indeterminate), 0);
        t.set(APP, "card", n("card #1 integrated", true, Progress::None), 0);
        t.retain_app();
        assert_eq!(titles(&t), ["card #1 integrated"]);
    }

    #[test]
    fn newest_first_capped_with_a_hidden_count() {
        let mut t = Toasts::default();
        for k in 0..6 {
            t.set("a", &k.to_string(), n(&format!("t{k}"), true, Progress::None), 0);
        }
        let (shown, more) = t.visible();
        assert_eq!((shown.len(), more), (MAX_VISIBLE, 2));
        assert_eq!(titles(&t), ["t5", "t4", "t3", "t2"]);
        t.dismiss("a", "5");
        t.dismiss("a", "nope");
        assert_eq!((titles(&t)[0].as_str(), t.visible().1), ("t4", 1));
    }

    fn with_buttons(mut x: Notification) -> Notification {
        x.buttons = vec![moe_plugins::wit_ui::Button { label: "Open".into(), action: "open".into() }];
        x
    }

    #[test]
    fn route_is_a_pure_function_of_progress_and_buttons() {
        assert_eq!(route(&n("ci", true, Progress::Indeterminate), true), Route::Bar);
        assert_eq!(route(&n("ci", false, Progress::Fraction(0.4)), true), Route::Bar);
        assert_eq!(route(&with_buttons(n("ci", true, Progress::Indeterminate)), true), Route::Toast, "buttons stay a toast");
        assert_eq!(route(&n("note", false, Progress::None), true), Route::Toast, "no progress stays a toast");
        assert_eq!(route(&n("ci", true, Progress::Indeterminate), false), Route::Toast, "setting off: ADR 0014");
    }

    #[test]
    fn progress_shows_in_the_bar_and_not_as_a_toast() {
        let mut t = Toasts::default();
        t.set("scm", "ci", n("CI running", true, Progress::Indeterminate), 0);
        t.set("a", "b", with_buttons(n("deploy", true, Progress::Fraction(0.5))), 0);
        t.set("a", "p", n("plain", false, Progress::None), 0);
        assert_eq!(t.bar_items().iter().map(|x| x.n.title.as_str()).collect::<Vec<_>>(), ["CI running"]);
        assert_eq!(titles(&t), ["plain", "deploy"]);
    }

    #[test]
    fn finished_leaves_the_bar_and_a_red_final_is_a_toast() {
        let mut t = Toasts::default();
        t.set("scm", "ci", n("CI running", true, Progress::Indeterminate), 0);
        let mut red = n("CI failed", true, Progress::None);
        red.color = Color::Red;
        t.set("scm", "ci", red, 10);
        assert!(t.bar_items().is_empty());
        assert_eq!(titles(&t), ["CI failed"]);
        assert!(!t.expire(10 + 10 * LIFETIME_MS), "sticky red stays");
        // A plain final fades; a dismiss clears the bar item.
        t.set("a", "x", n("x", false, Progress::Fraction(0.1)), 0);
        t.dismiss("a", "x");
        assert!(t.bar_items().is_empty());
    }

    #[test]
    fn turning_the_setting_off_puts_progress_back_in_the_stack() {
        let mut t = Toasts::default();
        t.set("scm", "ci", n("CI running", true, Progress::Indeterminate), 0);
        t.set_header(false);
        assert!(t.bar_items().is_empty());
        assert_eq!(titles(&t), ["CI running"]);
    }
}
