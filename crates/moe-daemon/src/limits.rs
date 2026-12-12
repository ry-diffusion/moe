//! Rate limits (ADR 0049 section 7.7). Every function takes `now` in milliseconds from the caller, so tests move the clock by hand and
//! never sleep. Throttling is asked *before* any comparison work: a blocked source costs one map lookup.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// How long a source stays blocked once it used its attempts.
#[derive(Clone, Copy, Debug)]
pub enum Penalty {
    /// The same wait every time.
    Fixed(u64),
    /// `base`, then double at each strike, up to `cap`.
    Backoff { base: u64, cap: u64 },
}

/// The source is blocked for this many more milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocked(pub u64);

#[derive(Default)]
struct State {
    hits: VecDeque<u64>,
    blocked_until: u64,
    strikes: u32,
}

/// `max` attempts per `window` ms for each key; the `max`th attempt blocks the key for the penalty.
pub struct Limiter<K> {
    max: usize,
    window: u64,
    penalty: Penalty,
    keys: HashMap<K, State>,
}

/// The most keys remembered: a flood from many addresses must not grow the map without bound.
const MAX_KEYS: usize = 4096;

impl<K: Hash + Eq + Clone> Limiter<K> {
    pub fn new(max: usize, window: u64, penalty: Penalty) -> Self {
        Self { max: max.max(1), window, penalty, keys: HashMap::new() }
    }

    /// Whether `key` may go on: ask this before doing the work. Does not count.
    pub fn check(&mut self, key: &K, now: u64) -> Result<(), Blocked> {
        match self.keys.get(key) {
            Some(s) if s.blocked_until > now => Err(Blocked(s.blocked_until - now)),
            _ => Ok(()),
        }
    }

    /// Counts one attempt (or one failure). When it is the `max`th inside the window the key is blocked from now on.
    pub fn hit(&mut self, key: &K, now: u64) {
        if self.keys.len() >= MAX_KEYS && !self.keys.contains_key(key) {
            self.keys.retain(|_, s| s.blocked_until > now || s.hits.back().is_some_and(|t| now.saturating_sub(*t) < self.window));
            if self.keys.len() >= MAX_KEYS {
                // Still full of live entries: forget the oldest-looking half rather than refuse to count.
                let drop: Vec<K> = self.keys.keys().take(MAX_KEYS / 2).cloned().collect();
                for k in drop {
                    self.keys.remove(&k);
                }
            }
        }
        let s = self.keys.entry(key.clone()).or_default();
        while s.hits.front().is_some_and(|t| now.saturating_sub(*t) >= self.window) {
            s.hits.pop_front();
        }
        s.hits.push_back(now);
        if s.hits.len() >= self.max {
            let wait = match self.penalty {
                Penalty::Fixed(ms) => ms,
                Penalty::Backoff { base, cap } => base.saturating_mul(1u64 << s.strikes.min(20)).min(cap),
            };
            s.strikes = s.strikes.saturating_add(1);
            s.blocked_until = now.saturating_add(wait);
            s.hits.clear();
        }
    }

    /// A success clears the failures of the key (not a block already set).
    pub fn forgive(&mut self, key: &K) {
        if let Some(s) = self.keys.get_mut(key) {
            s.hits.clear();
        }
    }
}

/// A token bucket: `capacity` commands at once, `per_sec` more every second.
#[derive(Clone, Debug)]
pub struct Bucket {
    capacity: u64,
    per_sec: u64,
    /// Milli-tokens, so a refill of a few milliseconds is not lost.
    level: u64,
    at: u64,
}

impl Bucket {
    pub fn new(capacity: u64, per_sec: u64, now: u64) -> Self {
        Self { capacity, per_sec, level: capacity * 1000, at: now }
    }

    /// Takes one token; `false` when none is left.
    pub fn take(&mut self, now: u64) -> bool {
        let gained = now.saturating_sub(self.at).saturating_mul(self.per_sec);
        self.level = (self.level.saturating_add(gained)).min(self.capacity * 1000);
        self.at = self.at.max(now);
        if self.level >= 1000 {
            self.level -= 1000;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nth_attempt_blocks_and_the_block_ends() {
        let mut l = Limiter::new(3, 60_000, Penalty::Fixed(900_000));
        for i in 0..2 {
            assert!(l.check(&"a", i).is_ok());
            l.hit(&"a", i);
        }
        assert!(l.check(&"a", 2).is_ok());
        l.hit(&"a", 2);
        assert_eq!(l.check(&"a", 3), Err(Blocked(900_000 - 1)));
        assert!(l.check(&"b", 3).is_ok(), "another key is not blocked");
        assert!(l.check(&"a", 900_002).is_ok());
    }

    #[test]
    fn attempts_outside_the_window_do_not_add_up() {
        let mut l = Limiter::new(3, 1_000, Penalty::Fixed(10));
        for t in [0, 2_000, 4_000, 6_000] {
            l.hit(&1, t);
            assert!(l.check(&1, t).is_ok());
        }
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let mut l = Limiter::new(1, 60_000, Penalty::Backoff { base: 1_000, cap: 3_000 });
        let mut now = 0;
        let mut waits = vec![];
        for _ in 0..4 {
            l.hit(&0, now);
            let Err(Blocked(w)) = l.check(&0, now) else { panic!("blocked") };
            waits.push(w);
            now += w;
        }
        assert_eq!(waits, [1_000, 2_000, 3_000, 3_000]);
    }

    #[test]
    fn the_bucket_empties_and_refills_by_the_clock() {
        let mut b = Bucket::new(3, 2, 0);
        assert!(b.take(0) && b.take(0) && b.take(0));
        assert!(!b.take(0));
        assert!(!b.take(400), "0.8 of a token is not one");
        assert!(b.take(500));
        assert!(!b.take(500));
        for _ in 0..3 {
            assert!(b.take(100_000));
        }
        assert!(!b.take(100_000), "the bucket never holds more than its capacity");
    }
}
