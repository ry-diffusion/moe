//! The toast model: notifications from plugins (`ui.notify`) and from Moe itself (`Moe::notify`): stacking, expiry, "+N more",
//! routing to the title bar (ADR 0014, ADR 0059). Pure, window-free; the drawing is in `crates/moe/src/toast.rs`.

use crate::time::Instant;

use moe_core::notice::{NoteOp, Notification, Progress};

use crate::exit::Exits;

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
}
