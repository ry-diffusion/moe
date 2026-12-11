//! The settings a command writes and `SettingsChanged` reports (ADR 0058), as one typed value. On the wire it is
//! the flat object older builds already read: `{"autopilot":true,"council_product_agent":"claude",..}`.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The engine and model one council role is set to. `None` is "auto" (cleared).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CouncilPick {
    pub agent: Option<String>,
    pub model: Option<String>,
}

/// New effective values by name; a field that is `None` did not change. `project` of the carrying event says whose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsValues {
    /// `autopilot`
    pub autopilot: Option<bool>,
    /// `gate`: the consequences gate (global).
    pub gate: Option<bool>,
    /// `fsd`: Full Self Developing.
    pub fsd: Option<bool>,
    /// `council_overturned`: the id of the decision that was overturned.
    pub council_overturned: Option<i64>,
    /// `council_<role>_agent` and `council_<role>_model`, by role.
    pub council: BTreeMap<String, CouncilPick>,
    /// `attribution`: the signature mode (`none`, `agent` or `custom`, ADR 0057).
    pub attribution: Option<String>,
    /// `attribution_commit`: the custom commit trailer.
    pub attribution_commit: Option<String>,
    /// `attribution_pr`: the custom pull request footer.
    pub attribution_pr: Option<String>,
}

impl SettingsValues {
    pub fn autopilot(on: bool) -> Self {
        Self { autopilot: Some(on), ..Self::default() }
    }

    pub fn gate(on: bool) -> Self {
        Self { gate: Some(on), ..Self::default() }
    }

    pub fn fsd(on: bool) -> Self {
        Self { fsd: Some(on), ..Self::default() }
    }

    pub fn council_overturned(decision: i64) -> Self {
        Self { council_overturned: Some(decision), ..Self::default() }
    }

    pub fn council_pick(role: &str, agent: Option<&str>, model: Option<&str>) -> Self {
        let pick = CouncilPick { agent: agent.map(str::to_string), model: model.map(str::to_string) };
        Self { council: BTreeMap::from([(role.to_string(), pick)]), ..Self::default() }
    }
}

impl Serialize for SettingsValues {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        if let Some(v) = &self.autopilot {
            m.serialize_entry("autopilot", v)?;
        }
        if let Some(v) = &self.gate {
            m.serialize_entry("gate", v)?;
        }
        if let Some(v) = &self.fsd {
            m.serialize_entry("fsd", v)?;
        }
        if let Some(v) = &self.council_overturned {
            m.serialize_entry("council_overturned", v)?;
        }
        if let Some(v) = &self.attribution {
            m.serialize_entry("attribution", v)?;
        }
        if let Some(v) = &self.attribution_commit {
            m.serialize_entry("attribution_commit", v)?;
        }
        if let Some(v) = &self.attribution_pr {
            m.serialize_entry("attribution_pr", v)?;
        }
        // A cleared pick is written as null, so a reader can tell "auto" from "not in this change".
        for (role, pick) in &self.council {
            m.serialize_entry(&format!("council_{role}_agent"), &pick.agent)?;
            m.serialize_entry(&format!("council_{role}_model"), &pick.model)?;
        }
        m.end()
    }
}

impl<'de> Deserialize<'de> for SettingsValues {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = SettingsValues;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object of setting names to values")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<SettingsValues, A::Error> {
                let mut out = SettingsValues::default();
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "autopilot" => out.autopilot = map.next_value()?,
                        "gate" => out.gate = map.next_value()?,
                        "fsd" => out.fsd = map.next_value()?,
                        "council_overturned" => out.council_overturned = map.next_value()?,
                        "attribution" => out.attribution = map.next_value()?,
                        "attribution_commit" => out.attribution_commit = map.next_value()?,
                        "attribution_pr" => out.attribution_pr = map.next_value()?,
                        other => match council_key(other) {
                            Some((role, true)) => out.council.entry(role.to_string()).or_default().agent = map.next_value()?,
                            Some((role, false)) => out.council.entry(role.to_string()).or_default().model = map.next_value()?,
                            // A setting a newer daemon added.
                            None => {
                                map.next_value::<IgnoredAny>()?;
                            }
                        },
                    }
                }
                Ok(out)
            }
        }
        d.deserialize_map(V)
    }
}

/// `council_<role>_agent` or `council_<role>_model`: the role and whether it is the agent.
fn council_key(key: &str) -> Option<(&str, bool)> {
    let rest = key.strip_prefix("council_")?;
    rest.strip_suffix("_agent").map(|r| (r, true)).or_else(|| rest.strip_suffix("_model").map(|r| (r, false))).filter(|(r, _)| !r.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_is_the_flat_object_older_builds_read() {
        let mut v = SettingsValues::autopilot(true);
        v.council = SettingsValues::council_pick("product", Some("claude"), None).council;
        let json = serde_json::to_string(&v).unwrap();
        assert_eq!(json, r#"{"autopilot":true,"council_product_agent":"claude","council_product_model":null}"#);
        assert_eq!(serde_json::from_str::<SettingsValues>(&json).unwrap(), v);
    }

    #[test]
    fn a_setting_from_a_newer_daemon_is_ignored() {
        let v: SettingsValues = serde_json::from_str(r#"{"gate":false,"theme":{"dark":true},"council__agent":"x"}"#).unwrap();
        assert_eq!(v, SettingsValues::gate(false));
    }
}
