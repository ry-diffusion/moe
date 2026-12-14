//! The "leaving" state of things that appear and disappear (card #633): toasts, bands, popovers, the `/` and `@` list, a tab.
//!
//! The model does not drop the item when it is closed: it marks it leaving, the view keeps drawing it for
//! [`crate::motion::exit_duration`] (fade + a slight settle, closed to input, see [`crate::motion::leaving`]) and then the
//! model lets it go. Both types are pure: time comes in as an `Instant`, so a test drives them with no window.
//!
//! The wait is a deadline, not a frame count: [`Exits::next_deadline`] and [`Lingering::deadline`] tell the owner when to wake
//! (one timer of the exit's own length). Nothing renders while it waits, so the CPU idles through it.

use std::{collections::HashMap, hash::Hash, time::Instant};

use crate::motion::exit_duration;

/// Keyed exits: the items stay in their own model; this holds only which of them are leaving, and until when.
/// A separate field next to the items, so the models keep their plain behaviour (and tests) when nothing leaves.
#[derive(Debug)]
pub struct Exits<K> {
    until: HashMap<K, Instant>,
}

impl<K> Default for Exits<K> {
    fn default() -> Self {
        Self { until: HashMap::new() }
    }
}

impl<K: Eq + Hash + Clone> Exits<K> {
    /// `k` starts leaving. Asking again while it leaves does not restart (nor extend) the exit. True when it started now.
    pub fn begin(&mut self, k: K, now: Instant, reduce: bool) -> bool {
        if self.until.contains_key(&k) {
            return false;
        }
        self.until.insert(k, now + exit_duration(reduce));
        true
    }

    /// `k` is wanted again: the exit stops (the view's spring retargets, so it does not jump). True when it was leaving.
    pub fn cancel(&mut self, k: &K) -> bool {
        self.until.remove(k).is_some()
    }

    pub fn is_leaving(&self, k: &K) -> bool {
        self.until.contains_key(k)
    }

    /// The keys whose exit is over by `now`; they stop leaving, and the owner removes them from its model.
    pub fn finished(&mut self, now: Instant) -> Vec<K> {
        let done: Vec<K> = self.until.iter().filter(|&(_, &u)| u <= now).map(|(k, _)| k.clone()).collect();
        for k in &done {
            self.until.remove(k);
        }
        done
    }

    /// Forgets an exit whose item went away by another road.
    pub fn forget(&mut self, k: &K) {
        self.until.remove(k);
    }

    /// When the next exit ends: the time to wake at. `None` when nothing leaves (no timer, no wake).
    pub fn next_deadline(&self) -> Option<Instant> {
        self.until.values().min().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.until.is_empty()
    }
}

/// One surface whose content is derived from state and vanishes with it (a band, the `/` list, a popover): it keeps the last
/// content it saw, so the view can draw it while it leaves.
#[derive(Debug)]
pub struct Lingering<T> {
    last: Option<T>,
    until: Option<Instant>,
}

impl<T> Default for Lingering<T> {
    fn default() -> Self {
        Self { last: None, until: None }
    }
}

impl<T> Lingering<T> {
    /// Feeds what the surface shows now (`None` = nothing). `Some` shows it, or shows it again if it was leaving (the exit is
    /// interrupted, never completed afterwards). `None` starts the exit of the last content, once.
    pub fn observe(&mut self, now_shown: Option<T>, now: Instant, reduce: bool) {
        match now_shown {
            Some(v) => {
                self.last = Some(v);
                self.until = None;
            }
            None => {
                if self.last.is_some() && self.until.is_none() {
                    self.until = Some(now + exit_duration(reduce));
                }
                self.sweep(now);
            }
        }
    }

    /// Lets go of the content once its exit is over; true when it did.
    pub fn sweep(&mut self, now: Instant) -> bool {
        if self.until.is_some_and(|u| u <= now) {
            self.last = None;
            self.until = None;
            return true;
        }
        false
    }

    /// What to draw, and whether it is leaving. `None` once it is gone.
    pub fn shown(&self) -> Option<(&T, bool)> {
        self.last.as_ref().map(|v| (v, self.until.is_some()))
    }

    pub fn is_leaving(&self) -> bool {
        self.until.is_some()
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.until
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::motion::{EXIT, EXIT_DURATION, REDUCED_FADE, SMOOTH};

    fn t0() -> Instant {
        Instant::now()
    }

    #[test]
    fn the_exit_is_shorter_than_the_entry_and_covers_the_spring() {
        let settle = |s: crate::motion::Spring| s.config().settle_time(gpui::SpringState::default(), 1., 0.01);
        assert!(settle(EXIT) <= EXIT_DURATION, "the item stays until the spring is done: {:?}", settle(EXIT));
        assert!(EXIT_DURATION < settle(SMOOTH), "shorter than the entry");
        assert_eq!(exit_duration(false), EXIT_DURATION);
        assert_eq!(exit_duration(true), REDUCED_FADE);
    }

    #[test]
    fn a_key_leaves_for_the_exit_duration_and_then_is_finished() {
        let (mut e, t) = (Exits::<&str>::default(), t0());
        assert!(e.begin("a", t, false));
        assert!(!e.begin("a", t + Duration::from_millis(50), false), "asking again does not restart it");
        assert_eq!(e.next_deadline(), Some(t + EXIT_DURATION));
        assert!(e.finished(t + EXIT_DURATION - Duration::from_millis(1)).is_empty(), "still in the tree");
        assert!(e.is_leaving(&"a"));
        assert_eq!(e.finished(t + EXIT_DURATION), ["a"]);
        assert!(e.next_deadline().is_none(), "nothing left to wake for");
    }

    #[test]
    fn reduce_motion_waits_the_fade_not_the_spring() {
        let (mut e, t) = (Exits::<&str>::default(), t0());
        e.begin("a", t, true);
        assert_eq!(e.next_deadline(), Some(t + REDUCED_FADE));
        assert_eq!(e.finished(t + REDUCED_FADE), ["a"]);
    }

    #[test]
    fn reopening_cancels_the_exit_for_good() {
        let (mut e, t) = (Exits::<&str>::default(), t0());
        e.begin("a", t, false);
        assert!(e.cancel(&"a"));
        assert!(e.finished(t + 10 * EXIT_DURATION).is_empty(), "a cancelled exit never removes the item");
        assert!(!e.cancel(&"a"));
    }

    #[test]
    fn a_surface_lingers_with_its_last_content_then_goes() {
        let (mut l, t) = (Lingering::<&str>::default(), t0());
        l.observe(Some("band"), t, false);
        assert_eq!(l.shown(), Some((&"band", false)));
        l.observe(None, t + Duration::from_millis(10), false);
        assert_eq!(l.shown(), Some((&"band", true)), "drawn while it leaves");
        l.observe(None, t + Duration::from_millis(100), false);
        assert_eq!(l.deadline(), Some(t + Duration::from_millis(10) + EXIT_DURATION), "observing again does not move the deadline");
        l.observe(None, t + Duration::from_millis(10) + EXIT_DURATION, false);
        assert_eq!(l.shown(), None);
        assert!(l.deadline().is_none());
    }

    #[test]
    fn a_surface_shown_again_mid_exit_is_not_removed_afterwards() {
        let (mut l, t) = (Lingering::<&str>::default(), t0());
        l.observe(Some("a"), t, false);
        l.observe(None, t, false);
        l.observe(Some("b"), t + Duration::from_millis(80), false);
        assert_eq!(l.shown(), Some((&"b", false)), "back, with the new content");
        assert!(!l.sweep(t + 10 * EXIT_DURATION), "the old deadline is dead");
        assert_eq!(l.shown(), Some((&"b", false)));
    }

    #[test]
    fn nothing_shown_never_arms_a_wake() {
        let (mut l, t) = (Lingering::<u8>::default(), t0());
        l.observe(None, t, false);
        assert!(l.deadline().is_none() && l.shown().is_none());
    }
}
