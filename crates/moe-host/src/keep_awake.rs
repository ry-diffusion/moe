//! Keep the Mac awake (card #307): the `keep_awake` setting, the pure rule that decides when the
//! guard is held, and the settings migration from the old manual toggle.

use std::time::{Duration, Instant};

use serde_json::Value;

/// How long the guard outlives the last working agent, so gaps between turns don't flap it.
pub const QUIET_HOLD: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KeepAwakeMode {
    Off,
    #[default]
    WhileAgentsRun,
    Always,
}

impl KeepAwakeMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::WhileAgentsRun, Self::Always];

    pub fn code(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::WhileAgentsRun => "while_agents_run",
            Self::Always => "always",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.code() == code)
    }

    /// The mode for a saved `keep_awake` value. A missing value gets the default. The old manual toggle
    /// (a boolean under the same key, which Moe never wrote itself) is read as a fallback: on means
    /// Always, off stays Off, so only users with no earlier choice get the new default.
    pub fn from_value(v: &Value) -> Self {
        match v {
            Value::String(s) => Self::from_code(s).unwrap_or_default(),
            Value::Bool(true) => Self::Always,
            Value::Bool(false) => Self::Off,
            _ => Self::default(),
        }
    }
}

/// Whether the guard should be held now. `working` counts agents really working plus gate/integrate runs;
/// `quiet_since` is when that count last dropped to zero.
pub fn want_awake(mode: KeepAwakeMode, working: usize, quiet_since: Option<Instant>, now: Instant) -> bool {
    match mode {
        KeepAwakeMode::Off => false,
        KeepAwakeMode::Always => true,
        KeepAwakeMode::WhileAgentsRun => working > 0 || quiet_since.is_some_and(|t| now.saturating_duration_since(t) < QUIET_HOLD),
    }
}

/// Two ticks further apart than this mean the Mac slept in between: the tick runs every 60 s, and the
/// monotonic clock stops during sleep, so the wall clock is what tells (card #459).
pub const SLEEP_GAP: Duration = Duration::from_secs(150);

/// Whether the Mac slept between two ticks.
pub fn slept_between(last: std::time::SystemTime, now: std::time::SystemTime) -> bool {
    now.duration_since(last).is_ok_and(|gap| gap > SLEEP_GAP)
}

/// Why Moe warns that a closed lid on battery puts the Mac to sleep whatever is held (ADR 0054, out of scope there).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LidTrigger {
    /// The power source went from AC to battery while agents work.
    WentOnBattery,
    /// The guard was just taken with the Mac already on battery.
    StartedOnBattery,
    /// The Mac woke after a "Clamshell Sleep" that began while the guard was held.
    ClamshellWake,
}

/// The pure rule: warn when a trigger fired, the guard is held and this working stretch has not warned yet.
pub fn should_warn(held: bool, warned_this_stretch: bool, trigger: Option<LidTrigger>) -> bool {
    held && !warned_this_stretch && trigger.is_some()
}

/// `Some(true)` is on battery. Only a change from AC to battery counts; an unknown reading never does.
pub fn battery_trigger(prev_on_battery: Option<bool>, on_battery: Option<bool>) -> Option<LidTrigger> {
    (prev_on_battery == Some(false) && on_battery == Some(true)).then_some(LidTrigger::WentOnBattery)
}

/// What the lid warning remembers between ticks. A stretch is one unbroken hold of the guard.
#[derive(Clone, Debug, Default)]
pub struct LidWatch {
    warned: bool,
    prev_on_battery: Option<bool>,
    last_tick: Option<std::time::SystemTime>,
    held_at_last_tick: bool,
    held_at_last_reading: bool,
}

impl LidWatch {
    /// One keep-awake tick's power reading. Returns whether to warn now: a change to battery while held, or the guard taken on battery.
    pub fn observe(&mut self, held: bool, on_battery: Option<bool>) -> bool {
        if !held {
            self.warned = false;
        }
        let was_held = std::mem::replace(&mut self.held_at_last_reading, held);
        let started = held && !was_held;
        let trigger = battery_trigger(self.prev_on_battery, on_battery).or((started && on_battery == Some(true)).then_some(LidTrigger::StartedOnBattery));
        if on_battery.is_some() {
            self.prev_on_battery = on_battery;
        }
        let warn = should_warn(held, self.warned, trigger);
        self.warned |= warn;
        warn
    }

    /// The wall-clock time of this tick. Returns the previous tick's time when the Mac slept since it while the
    /// guard was held then (the caller asks whether that sleep was a clamshell one).
    pub fn tick_clock(&mut self, now: std::time::SystemTime, held: bool) -> Option<std::time::SystemTime> {
        let prev = self.last_tick.replace(now);
        let was_held = std::mem::replace(&mut self.held_at_last_tick, held);
        prev.filter(|p| was_held && slept_between(*p, now))
    }

    /// The answer to "was that sleep a clamshell one?": warn when so, once per stretch.
    pub fn woke(&mut self, held: bool, clamshell: bool) -> bool {
        let warn = should_warn(held, self.warned, clamshell.then_some(LidTrigger::ClamshellWake));
        self.warned |= warn;
        warn
    }
}

/// The unix time of a `pmset -g log` line start, "2026-12-10 14:22:04 -0300 Sleep ...".
pub fn pmset_line_time(line: &str) -> Option<i64> {
    let stamp = line.get(..25)?;
    jiff::fmt::strtime::parse("%Y-%m-%d %H:%M:%S %z", stamp).ok()?.to_timestamp().ok().map(jiff::Timestamp::as_second)
}

/// Whether `pmset -g log` has a "Clamshell Sleep" sleep entry at or after `since` (unix seconds). Not just the
/// last sleep: with the lid closed the Mac keeps waking in `DarkWake`s, and each goes back to sleep for another reason.
pub fn clamshell_sleep_since<'a>(lines: impl IntoIterator<Item = &'a str>, since: i64) -> bool {
    lines.into_iter().any(|l| {
        let mut words = l.get(26..).unwrap_or("").split_whitespace();
        words.next() == Some("Sleep") && l.contains("'Clamshell Sleep'") && pmset_line_time(l).is_some_and(|t| t >= since)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_mode() {
        let t0 = Instant::now();
        let later = t0 + Duration::from_mins(15);
        assert!(!want_awake(KeepAwakeMode::Off, 3, None, t0));
        assert!(want_awake(KeepAwakeMode::Always, 0, Some(t0), later));
        assert!(want_awake(KeepAwakeMode::WhileAgentsRun, 1, None, t0));
        assert!(!want_awake(KeepAwakeMode::WhileAgentsRun, 0, None, t0));
    }

    #[test]
    fn two_minute_hysteresis() {
        let t0 = Instant::now();
        let m = KeepAwakeMode::WhileAgentsRun;
        assert!(want_awake(m, 0, Some(t0), t0));
        assert!(want_awake(m, 0, Some(t0), t0 + Duration::from_secs(119)));
        assert!(!want_awake(m, 0, Some(t0), t0 + Duration::from_secs(120)));
        // Working again beats a stale quiet_since.
        assert!(want_awake(m, 2, Some(t0), t0 + Duration::from_secs(600)));
    }

    #[test]
    fn migration_keeps_an_earlier_choice() {
        assert_eq!(KeepAwakeMode::from_value(&Value::Null), KeepAwakeMode::WhileAgentsRun);
        assert_eq!(KeepAwakeMode::from_value(&json!(false)), KeepAwakeMode::Off);
        assert_eq!(KeepAwakeMode::from_value(&json!(true)), KeepAwakeMode::Always);
        assert_eq!(KeepAwakeMode::from_value(&json!("off")), KeepAwakeMode::Off);
        assert_eq!(KeepAwakeMode::from_value(&json!("always")), KeepAwakeMode::Always);
        assert_eq!(KeepAwakeMode::from_value(&json!("bogus")), KeepAwakeMode::WhileAgentsRun);
        for m in KeepAwakeMode::ALL {
            assert_eq!(KeepAwakeMode::from_code(m.code()), Some(m));
        }
    }

    fn at(secs: u64) -> std::time::SystemTime {
        std::time::UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn warns_only_when_held_on_a_change_to_battery() {
        assert!(should_warn(true, false, Some(LidTrigger::WentOnBattery)));
        assert!(!should_warn(false, false, Some(LidTrigger::WentOnBattery)), "not held");
        assert!(!should_warn(true, false, None), "no trigger: on AC, or already on battery");
        assert_eq!(battery_trigger(Some(false), Some(true)), Some(LidTrigger::WentOnBattery));
        assert_eq!(battery_trigger(Some(true), Some(true)), None, "was already on battery");
        assert_eq!(battery_trigger(Some(false), Some(false)), None, "AC");
        assert_eq!(battery_trigger(Some(true), Some(false)), None, "plugged in");
        assert_eq!(battery_trigger(None, Some(true)), None, "first reading");
        assert_eq!(battery_trigger(Some(false), None), None, "unreadable");
    }

    #[test]
    fn once_per_working_stretch() {
        let mut w = LidWatch::default();
        assert!(!w.observe(true, Some(false)), "on AC");
        assert!(w.observe(true, Some(true)), "unplugged while working");
        assert!(!w.observe(true, Some(false)));
        assert!(!w.observe(true, Some(true)), "replugged and unplugged again: same stretch");
        assert!(!w.woke(true, true), "a wake in the same stretch does not warn twice");
        // The stretch ends when the guard is released; the next one warns again.
        assert!(!w.observe(false, Some(true)));
        assert!(!w.observe(true, Some(false)));
        assert!(w.observe(true, Some(true)));
    }

    #[test]
    fn unplugged_with_nothing_held_does_not_warn() {
        let mut w = LidWatch::default();
        assert!(!w.observe(false, Some(false)));
        assert!(!w.observe(false, Some(true)));
    }

    #[test]
    fn work_starting_on_battery_warns_once() {
        let mut w = LidWatch::default();
        assert!(!w.observe(false, Some(true)));
        assert!(w.observe(true, Some(true)), "the guard is taken with the Mac already on battery");
        assert!(!w.observe(true, Some(true)), "once per stretch");
        assert!(!w.observe(true, Some(false)));
        assert!(!w.observe(true, Some(true)), "same stretch: the flag is shared");
        assert!(!w.observe(false, Some(true)));
        assert!(w.observe(true, Some(true)), "next stretch warns again");
        let mut w = LidWatch::default();
        assert!(!w.observe(true, Some(false)), "taken on AC");
        let mut w = LidWatch::default();
        assert!(!w.observe(true, None), "unknown power source");
    }

    #[test]
    fn wake_after_a_clamshell_sleep_warns_once() {
        let mut w = LidWatch::default();
        assert_eq!(w.tick_clock(at(1000), true), None, "first tick");
        assert_eq!(w.tick_clock(at(1060), true), None, "a normal minute");
        assert_eq!(w.tick_clock(at(5000), true), Some(at(1060)), "slept in between");
        assert!(w.woke(true, true));
        assert!(!w.woke(true, true), "once");
        let mut w = LidWatch::default();
        w.tick_clock(at(1000), true);
        w.tick_clock(at(5000), true);
        assert!(!w.woke(true, false), "a maintenance sleep is not the lid");
        let mut w = LidWatch::default();
        w.tick_clock(at(1000), false);
        assert_eq!(w.tick_clock(at(5000), true), None, "the guard was not held when it slept");
        assert!(!w.woke(false, true), "not held now");
    }

    #[test]
    fn reads_the_pmset_log() {
        let log = "2026-12-10 09:42:11 -0300 Sleep               \tEntering DarkWake state due to 'Clamshell Sleep':TCPKeepAlive=active Using Batt (Charge:100%) 1 secs\n\
2026-12-10 14:22:04 -0300 Sleep               \tEntering Sleep state due to 'Clamshell Sleep':TCPKeepAlive=active Using Batt (Charge:99%) 105 secs\n\
2026-12-10 14:40:00 -0300 DarkWake            \tDarkWake from Deep Idle [CDNP] : due to rtc Using BATT (Charge:98%) 2 secs\n\
2026-12-10 16:55:46 -0300 Sleep               \tEntering Sleep state due to 'Sleep Service Back to Sleep':TCPKeepAlive=active Using Batt (Charge:98%) 75 secs";
        let t = |s: &str| pmset_line_time(s).unwrap();
        assert_eq!(t("2026-12-10 14:22:04 -0300 Sleep"), t("2026-12-10 17:22:04 +0000 Sleep"));
        let before = t("2026-12-10 14:00:00 -0300 x");
        assert!(clamshell_sleep_since(log.lines(), before), "the 14:22 clamshell sleep, though later sleeps differ");
        assert!(!clamshell_sleep_since(log.lines(), t("2026-12-10 14:23:00 -0300 x")), "nothing after that");
        assert!(!clamshell_sleep_since("garbage\n".lines(), 0));
        assert_eq!(pmset_line_time("short"), None);
    }

}
