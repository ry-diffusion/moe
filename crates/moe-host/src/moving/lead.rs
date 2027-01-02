//! Which window leads a move. Two that lead the same one would do no harm, for each step is judged by the Host; but they would carry the package
//! twice, and say two things to the person. It is in memory only: who may open a conversation is never decided here.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::Refused;

/// A window that is connected and asks for nothing in this long does not lead any more: its connection may be dead with nobody told. One that
/// leads says so again well before, while the other Host is at work.
pub const LEADS_FOR: Duration = Duration::from_secs(60);

/// More than anyone has at once. The ids come from outside.
const MOST: usize = 256;

struct Lead {
    window: String,
    client: u64,
    seen: Instant,
}

#[derive(Default)]
pub struct Leads(HashMap<String, Lead>);

impl Leads {
    fn living(&self, id: &str, busy: bool, here: &impl Fn(u64) -> bool) -> Option<&Lead> {
        self.0.get(id).filter(|l| busy || here(l.client) && l.seen.elapsed() < LEADS_FOR)
    }

    /// `window`, which is `client` now, leads `id`. `busy`: a step of it is at work; `here`: whether a client is connected. True when who
    /// leads changed.
    pub fn take(&mut self, id: &str, window: &str, client: u64, busy: bool, here: impl Fn(u64) -> bool) -> Result<bool, Refused> {
        let lead = self.living(id, busy, &here);
        if lead.is_some_and(|l| l.window != window) || lead.is_none() && busy {
            return Err(Refused::Led);
        }
        let new = lead.is_none();
        self.0.retain(|_, l| here(l.client) && l.seen.elapsed() < LEADS_FOR);
        if self.0.len() >= MOST {
            return Err(Refused::Busy);
        }
        self.0.insert(id.into(), Lead { window: window.into(), client, seen: Instant::now() });
        Ok(new)
    }

    /// True when it did.
    pub fn leave(&mut self, id: &str, window: &str) -> bool {
        self.0.get(id).is_some_and(|l| l.window == window) && self.0.remove(id).is_some()
    }

    /// Whether `client` may ask for a step of `id`.
    pub fn steps(&mut self, id: &str, client: u64) -> Result<(), Refused> {
        let lead = self.0.get_mut(id).filter(|l| l.client == client).ok_or(Refused::Led)?;
        lead.seen = Instant::now();
        Ok(())
    }

    /// Whether one that is not `client` leads it now.
    pub fn by_another(&self, id: &str, client: u64, busy: bool, here: impl Fn(u64) -> bool) -> bool {
        self.living(id, busy, &here).map_or(busy, |l| l.client != client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_window_leads_until_it_goes_or_says_so() {
        let mut all = Leads::default();
        assert!(all.steps("m", 1).is_err(), "nobody leads yet");
        assert_eq!(all.take("m", "one", 1, false, |_| true), Ok(true));
        assert_eq!(all.take("m", "one", 1, false, |_| true), Ok(false), "said again");
        assert_eq!(all.take("m", "two", 2, false, |_| true), Err(Refused::Led));
        assert!(all.steps("m", 1).is_ok() && all.steps("m", 2).is_err());
        assert!(all.by_another("m", 2, false, |_| true) && !all.by_another("m", 1, false, |_| true));
        // Its connection fell, and it comes back with another before the old one is known to be dead.
        assert_eq!(all.take("m", "one", 3, false, |_| true), Ok(false));
        assert!(all.steps("m", 1).is_err() && all.steps("m", 3).is_ok());
        // It went, but a step it asked for is at work.
        assert_eq!(all.take("m", "two", 2, true, |c| c != 3), Err(Refused::Led));
        assert_eq!(all.take("m", "two", 2, false, |c| c != 3), Ok(true));
        assert!(!all.leave("m", "one") && all.leave("m", "two"));
        assert!(all.steps("m", 2).is_err());
        // One that begins has no id to lead by yet.
        assert_eq!(all.take("n", "two", 2, true, |_| true), Err(Refused::Led));
        assert!(all.by_another("n", 2, true, |_| true));
    }

    #[test]
    fn one_that_says_nothing_for_long_does_not_lead() {
        let mut all = Leads::default();
        all.take("m", "one", 1, false, |_| true).unwrap();
        let Some(long_ago) = Instant::now().checked_sub(LEADS_FOR) else { return };
        all.0.get_mut("m").unwrap().seen = long_ago;
        assert_eq!(all.take("m", "two", 2, true, |_| true), Err(Refused::Led), "a step of it is at work");
        assert_eq!(all.take("m", "two", 2, false, |_| true), Ok(true));
    }

    #[test]
    fn ids_from_outside_do_not_fill_the_memory() {
        let mut all = Leads::default();
        for i in 0..MOST {
            all.take(&i.to_string(), "one", 1, false, |_| true).unwrap();
        }
        assert_eq!(all.take("more", "one", 1, false, |_| true), Err(Refused::Busy));
        assert!(all.take("more", "two", 2, false, |c| c == 2).is_ok(), "the ones of who went are gone");
    }
}
