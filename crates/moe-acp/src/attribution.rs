//! The one "signature in commits and PRs" setting (card #496): what an agent Moe starts may add to the commit
//! messages and PR bodies it writes. The host reads it from the settings, the session's `_meta.moe` carries it, and each
//! adapter turns it into that engine's own control.

use serde_json::{Value, json};

/// What an agent signs its commits and PRs with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Attribution {
    /// No trailer, no footer (the default: Moe's commits are the user's).
    #[default]
    None,
    /// Whatever the agent adds on its own.
    Agent,
    /// This text: a commit message trailer and a PR footer (an empty one adds nothing there).
    Custom { commit: String, pr: String },
}

impl Attribution {
    pub fn code(&self) -> &'static str {
        match self {
            Attribution::None => "none",
            Attribution::Agent => "agent",
            Attribution::Custom { .. } => "custom",
        }
    }

    /// From a stored mode code and the two texts; an unknown or missing code is the default, `None`.
    pub fn from_parts(code: Option<&str>, commit: &str, pr: &str) -> Self {
        match code {
            Some("agent") => Attribution::Agent,
            Some("custom") => Attribution::Custom { commit: commit.into(), pr: pr.into() },
            _ => Attribution::None,
        }
    }

    pub fn commit_text(&self) -> &str {
        match self {
            Attribution::Custom { commit, .. } => commit,
            _ => "",
        }
    }

    pub fn pr_text(&self) -> &str {
        match self {
            Attribution::Custom { pr, .. } => pr,
            _ => "",
        }
    }

    /// The value under `_meta.moe.attribution`.
    pub fn to_meta(&self) -> Value {
        json!({"mode": self.code(), "commit": self.commit_text(), "pr": self.pr_text()})
    }

    /// From `_meta.moe.attribution`; absent or malformed is `None`, never the agent's own signature.
    pub fn from_meta(v: &Value) -> Self {
        Self::from_parts(v["mode"].as_str(), v["commit"].as_str().unwrap_or(""), v["pr"].as_str().unwrap_or(""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_round_trips_and_a_missing_value_is_none() {
        for a in [Attribution::None, Attribution::Agent, Attribution::Custom { commit: "Co-Authored-By: Me <me@x>".into(), pr: "made with Moe".into() }] {
            assert_eq!(Attribution::from_meta(&a.to_meta()), a);
        }
        assert_eq!(Attribution::from_meta(&Value::Null), Attribution::None);
        assert_eq!(Attribution::from_meta(&json!({"mode": "bogus"})), Attribution::None);
    }
}
