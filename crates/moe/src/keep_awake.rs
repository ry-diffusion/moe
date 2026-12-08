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

    /// The mode saved in the settings JSON. A missing value gets the default. The old manual toggle
    /// (a boolean under the same key, which Moe never wrote itself) is read as a fallback: on means
    /// Always, off stays Off, so only users with no earlier choice get the new default.
    pub fn from_settings(v: &Value) -> Self {
        Self::from_value(&v["keep_awake"])
    }

    /// The mode for a saved `keep_awake` value (see `from_settings`).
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
        assert_eq!(KeepAwakeMode::from_settings(&json!({})), KeepAwakeMode::WhileAgentsRun);
        assert_eq!(KeepAwakeMode::from_settings(&json!({"keep_awake": false})), KeepAwakeMode::Off);
        assert_eq!(KeepAwakeMode::from_settings(&json!({"keep_awake": true})), KeepAwakeMode::Always);
        assert_eq!(KeepAwakeMode::from_settings(&json!({"keep_awake": "off"})), KeepAwakeMode::Off);
        assert_eq!(KeepAwakeMode::from_settings(&json!({"keep_awake": "always"})), KeepAwakeMode::Always);
        assert_eq!(KeepAwakeMode::from_settings(&json!({"keep_awake": "bogus"})), KeepAwakeMode::WhileAgentsRun);
        for m in KeepAwakeMode::ALL {
            assert_eq!(KeepAwakeMode::from_code(m.code()), Some(m));
        }
    }
}
