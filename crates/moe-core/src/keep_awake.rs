//! The keep-awake setting as data (card #307, moved here by card #461 so read models can name it without moe-host).

use serde_json::Value;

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
