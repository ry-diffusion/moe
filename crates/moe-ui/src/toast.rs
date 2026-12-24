//! The toast model: notifications from plugins (`ui.notify`) and from Moe itself (`Moe::notify`): stacking, expiry, "+N more",
//! routing to the title bar (ADR 0014, ADR 0059). The model is pure and window-free; the stack in the corner is `Ui::toast_stack` (card #691).

use crate::time::Instant;

use moe_core::notice::{NoteOp, Notification, Progress};

use crate::exit::Exits;

use std::time::Duration;

use gpui::component::{h_flex, v_flex};
use gpui::{Animation, AnimationExt as _, Context, FontWeight, IntoElement, SharedString, div, prelude::*, relative, svg};
use moe_core::ph;

use crate::scale::{LEAD_MD, LEAD_SM, RAD_MD, RAD_SM, SP_1, SP_2, SP_3, SP_4, TXT_MD, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};

/// How long a non-sticky toast without progress stays.
pub const LIFETIME_MS: u64 = 6000;
/// Toasts drawn at once; the rest collapse into "+N more".
pub const MAX_VISIBLE: usize = 4;
pub use moe_core::notice::APP;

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

/// A toast whose lifetime is over at `now`: sticky ones and ones with progress stay.
fn timed_out(t: &Toast, now: u64) -> bool {
    !t.n.sticky && matches!(t.n.progress, Progress::None) && now.saturating_sub(t.at) >= LIFETIME_MS
}

pub struct Toasts {
    items: Vec<Toast>,
    /// Toasts that are leaving (card #633): still in `items` and drawn, until their exit is over. A separate field, so the
    /// model behaves as before when nothing leaves.
    exiting: Exits<(String, String)>,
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
        Self { items: Vec::new(), exiting: Exits::default(), header }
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
            Some(t) => {
                (t.n, t.at) = (n, now);
                // Updated while leaving: it is wanted again, so the exit stops.
                self.exiting.cancel(&(plugin.to_string(), id.to_string()));
            }
            None => self.items.push(Toast { plugin: plugin.into(), id: id.into(), n, at: now }),
        }
    }

    pub fn dismiss(&mut self, plugin: &str, id: &str) {
        self.items.retain(|t| !(t.plugin == plugin && t.id == id));
        self.exiting.forget(&(plugin.to_string(), id.to_string()));
    }

    /// Starts the exit of a toast: it stays in the stack, drawn leaving and closed to input, until [`Toasts::sweep`] after the
    /// exit duration. True when it started now (not for an unknown toast, nor one already leaving).
    pub fn leave(&mut self, plugin: &str, id: &str, now: Instant, reduce: bool) -> bool {
        self.items.iter().any(|t| t.plugin == plugin && t.id == id) && self.exiting.begin((plugin.to_string(), id.to_string()), now, reduce)
    }

    pub fn is_leaving(&self, plugin: &str, id: &str) -> bool {
        self.exiting.is_leaving(&(plugin.to_string(), id.to_string()))
    }

    /// Like [`Toasts::expire`], but what timed out leaves with an exit instead of vanishing. True when something started leaving.
    pub fn expire_leaving(&mut self, at: u64, now: Instant, reduce: bool) -> bool {
        let timed_out: Vec<(String, String)> = self.items.iter().filter(|t| timed_out(t, at)).map(|t| (t.plugin.clone(), t.id.clone())).collect();
        timed_out.into_iter().fold(false, |any, (p, i)| self.leave(&p, &i, now, reduce) | any)
    }

    /// Removes the toasts whose exit is over; true when any went.
    pub fn sweep(&mut self, now: Instant) -> bool {
        let done = self.exiting.finished(now);
        let before = self.items.len();
        self.items.retain(|t| !done.contains(&(t.plugin.clone(), t.id.clone())));
        self.items.len() != before
    }

    /// When the next exit ends (the time to wake at); `None` when nothing leaves.
    pub fn next_exit(&self) -> Option<Instant> {
        self.exiting.next_deadline()
    }

    /// Drops every plugin's toasts, keeping the app's own: a restarted plugin host has no memory of them.
    pub fn retain_app(&mut self) {
        self.items.retain(|t| t.plugin == APP);
    }

    /// Every notice on screen, by owner and id, without the ones that are leaving: what the Host keeps for its clients (card #1124).
    pub fn shown(&self) -> Vec<(String, String, Notification)> {
        self.items.iter().filter(|t| !self.is_leaving(&t.plugin, &t.id)).map(|t| (t.plugin.clone(), t.id.clone(), t.n.clone())).collect()
    }

    pub fn apply(&mut self, op: NoteOp, now: u64) {
        match op {
            NoteOp::Set { plugin, id, n } => self.set(&plugin, &id, n, now),
            NoteOp::Dismiss { plugin, id } => self.dismiss(&plugin, &id),
        }
    }

    #[cfg(test)]
    /// Drops what has timed out; true when something went. Sticky toasts and anything with
    /// progress stay.
    pub fn expire(&mut self, now: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|t| !timed_out(t, now));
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

// ---- The stack (card #691): drawn by the frame, from the shell's `Toasts`. ----

/// A toast's measures (card #732), in design units: one or two lines, never taller than [`TOAST_MAX_H`].
pub const TOAST_W: f32 = 320.;
pub const TOAST_PAD_X: f32 = SP_3;
pub const TOAST_PAD_Y: f32 = SP_2;
/// Two lines (a title line and a detail line), the paddings and the thin progress bar.
pub const TOAST_MAX_H: f32 = 2. * TOAST_PAD_Y + LEAD_MD + LEAD_SM + SP_1;

/// The words of a toast as they are drawn (card #732): the title line, and under it one quiet line with the owner's human name
/// and the body. No plugin id, toast id or other internal name is part of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastText {
    pub title: String,
    /// "Owner · body", the owner alone, the body alone, or nothing (a one-line toast).
    pub detail: Option<String>,
    pub icon: Option<&'static str>,
}

pub fn toast_text(t: &Toast, i: &moe_i18n::I18n) -> ToastText {
    let owner = crate::owner::owner_of(&t.plugin, i);
    let body = t.n.body.as_deref().map(moe_core::one_line).filter(|b| !b.trim().is_empty());
    let detail = match (owner.as_ref().map(|o| o.name.clone()), body) {
        (Some(o), Some(b)) => Some(format!("{o} · {b}")),
        (o, b) => o.or(b),
    };
    ToastText { title: moe_core::one_line(&t.n.title), detail, icon: owner.map(|o| o.icon) }
}

impl crate::Ui {
    /// The stack, anchored bottom-right above the composer: the corner the eye is already on
    /// while typing, clear of the title bar and the inspector.
    pub fn toast_stack<V: ShellActions + ShellReads>(&self, shell: &V, p: &Pal, cx: &mut Context<V>) -> impl IntoElement + use<V> {
        let toasts = shell.toasts();
        let (shown, more) = toasts.visible();
        let p = *p;
        let i = shell.i18n();
        let mut col = v_flex().absolute().right(z(SP_4)).bottom(z(110.)).w(z(TOAST_W)).gap(z(SP_2)).items_end();
        for t in shown {
            let (plugin, id) = (t.plugin.clone(), t.id.clone());
            let color = crate::progress_chip::notice_color_of(&p, t.n.color);
            let key = format!("toast-{plugin}-{id}");
            let leaving = toasts.is_leaving(&plugin, &id);
            let text = toast_text(t, i);
            // The action sits on the title's line, in the notice's colour: the one point of colour of the toast.
            let actions = t.n.buttons.iter().enumerate().map(|(n, b)| {
                let (pl, tid, action) = (plugin.clone(), id.clone(), b.action.clone());
                div()
                    .id(SharedString::from(format!("{key}-b{n}")))
                    .debug_selector({
                        let sel = format!("toast-b{n}-{id}");
                        move || sel
                    })
                    .flex()
                    .flex_none()
                    .h_full()
                    .items_center()
                    .cursor_pointer()
                    .px(z(SP_2))
                    .rounded(z(RAD_SM))
                    .text_size(z(TXT_MD))
                    .line_height(z(LEAD_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color)
                    .hover(move |s| s.bg(p.hover))
                    .active(move |s| s.bg(p.fill))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if pl == APP {
                            this.app_toast_action(&tid, &action, cx);
                        } else {
                            this.plugin_action(&pl, action.clone());
                        }
                    }))
                    .child(b.label.clone())
            });
            let close = {
                let (pl, i2) = (plugin.clone(), id.clone());
                div()
                    .id(SharedString::from(format!("{key}-x")))
                    .debug_selector({
                        let sel = format!("toast-x-{id}");
                        move || sel
                    })
                    .flex_none()
                    .cursor_pointer()
                    .p(z(SP_1))
                    .rounded(z(RAD_SM))
                    .hover(move |s| s.bg(p.hover))
                    .active(move |s| s.bg(p.fill))
                    .on_click(cx.listener(move |this, _, _, cx| this.dismiss_toast(&pl, &i2, cx)))
                    .child(svg().path(ph!("x")).size(z(SP_3)).text_color(p.subtle))
            };
            let mark = match text.icon {
                Some(ic) => crate::kit::icon(ic, 13., color).into_any_element(),
                None => div().size(z(SP_2)).flex_none().rounded_full().bg(color).into_any_element(),
            };
            let mut card = v_flex()
                .debug_selector({
                    let sel = format!("toast-{id}");
                    move || sel
                })
                .relative()
                .w_full()
                .max_h(z(TOAST_MAX_H))
                .overflow_hidden()
                .px(z(TOAST_PAD_X))
                .py(z(TOAST_PAD_Y))
                .rounded(z(RAD_MD))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow(p.card_shadow())
                .child(
                    h_flex()
                        .debug_selector({
                            let sel = format!("toast-line-{id}");
                            move || sel
                        })
                        .w_full()
                        .min_w_0()
                        .h(z(LEAD_MD))
                        .gap(z(SP_2))
                        .items_center()
                        .child(mark)
                        .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(text.title))
                        .children(actions)
                        .child(close),
                )
                .children(text.detail.map(|d| div().w_full().min_w_0().h(z(LEAD_SM)).pl(z(SP_2) + z(13.)).truncate().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.muted).child(d)));
            // The progress is a hairline along the bottom edge: it adds no line to the toast.
            let edge = |fill: gpui::AnyElement| div().absolute().left_0().right_0().bottom_0().h(z(2.)).bg(p.fill).overflow_hidden().child(fill);
            card = match t.n.progress {
                Progress::None => card,
                Progress::Fraction(f) => card.child(edge(div().h_full().w(relative(f.clamp(0., 1.) as f32)).bg(color).into_any_element())),
                Progress::Indeterminate => card.child(edge(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .w(relative(0.3))
                        .bg(color)
                        .with_animation(
                            SharedString::from(format!("{key}-bar")),
                            // Stepped (~20 Hz) like #332: an unstepped repeat redraws the whole window every display frame.
                            Animation::new(Duration::from_millis(1200)).repeat().with_steps(24),
                            |el, v| el.left(relative(-0.3 + 1.3 * v)),
                        )
                        .into_any_element(),
                )),
            };
            col = col.child(crate::motion::leaving(card, SharedString::from(format!("{key}-in")), crate::motion::Kind::Banner, !leaving, cx));
        }
        if more > 0 {
            col = col.child(div().px(z(SP_3)).py(z(SP_1)).rounded_full().bg(p.card).text_size(z(TXT_SM)).text_color(p.subtle).child(i.ta("toast-more", &[("n", (more as i64).into())])));
        }
        col
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_core::notice::{Button, Color};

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
        x.buttons = vec![Button { label: "Open".into(), action: "open".into() }];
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

    /// Card #732: what a toast says has the owner's human name and no internal id, on at most two lines.
    #[test]
    fn a_toast_says_who_it_is_from_in_words_and_fits_two_lines() {
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = moe_i18n::I18n::new(lang);
            let mut failed = n("CI falhou em main", true, Progress::None);
            failed.body = Some("build e teste falharam".into());
            let t = Toast { plugin: "scm".into(), id: "ci-main".into(), n: with_buttons(failed), at: 0 };
            let text = toast_text(&t, &i);
            assert_eq!(text.title, "CI falhou em main");
            let detail = text.detail.clone().expect("the owner and the body share the second line");
            assert!(detail.ends_with("· build e teste falharam"), "{detail}");
            assert!(text.icon.is_some(), "the owner has an icon");
            let all = format!("{} {detail}", text.title).to_lowercase();
            for internal in ["scm", "ci-main", "epoch", "sid"] {
                assert!(!all.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| w == internal), "{}: {internal:?} is on screen: {all}", lang.code());
            }
            // The app's own toast has no owner line: a title alone is one line.
            let own = Toast { plugin: APP.into(), id: "card".into(), n: n("Card integrado", false, Progress::None), at: 0 };
            assert_eq!(toast_text(&own, &i), ToastText { title: "Card integrado".into(), detail: None, icon: None });
        }
        // Two lines and the paddings; tighter above and below than at the sides.
        const { assert!(TOAST_MAX_H <= 64.) };
        const { assert!(TOAST_PAD_Y < TOAST_PAD_X) };
    }
}
