//! The few choices worth remembering between launches, as one JSON value in the
//! database's settings table (imported once from the old settings.json).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::keep_awake::KeepAwakeMode;

/// The saved settings. The field ORDER is the on-disk key order (frozen by `format_tests`), and
/// every reader is lenient like the hand-written loader was: a wrong-typed value is dropped, never
/// an error, so one bad field cannot reset the rest.
#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(deserialize_with = "lenient")]
    pub lang: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub agent: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub cwd: Option<PathBuf>,
    #[serde(deserialize_with = "lenient")]
    pub level: Option<String>,
    /// Project folders shown in the sidebar, in order.
    #[serde(deserialize_with = "lenient_vec")]
    pub projects: Vec<PathBuf>,
    /// Plugin name → enabled, over each plugin's default.
    #[serde(deserialize_with = "lenient_map")]
    pub plugins: BTreeMap<String, bool>,
    /// Plugin name → the permissions the user approved when enabling it (user plugins only run when they still match).
    #[serde(deserialize_with = "lenient_approved")]
    pub plugin_approved: BTreeMap<String, Vec<String>>,
    #[serde(deserialize_with = "lenient")]
    pub thinking: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub thinking_display: Option<String>,
    /// Permission mode new sessions start in (the last one picked).
    #[serde(deserialize_with = "lenient")]
    pub perm_mode: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub inspector: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub sidebar: Option<bool>,
    /// macOS notifications and the Dock badge (on unless turned off).
    #[serde(deserialize_with = "lenient")]
    pub notifications: Option<bool>,
    /// Display names and icons the user gave projects, by folder.
    #[serde(deserialize_with = "lenient_map")]
    pub names: BTreeMap<String, String>,
    #[serde(deserialize_with = "lenient_map")]
    pub icons: BTreeMap<String, String>,
    #[serde(deserialize_with = "lenient")]
    pub feat_blast_radius: Option<bool>,
    /// Start `FigCraft` hidden with Moe for the Design tab (off unless turned on).
    #[serde(deserialize_with = "lenient")]
    pub start_figcraft: Option<bool>,
    /// Height of the Design tab's grid thumbnails (logical px).
    #[serde(deserialize_with = "lenient")]
    pub design_thumb_h: Option<f32>,
    /// What to do when a plan limit is hit: "sleep" (default) or "migrate".
    #[serde(deserialize_with = "lenient")]
    pub limit_mode: Option<String>,
    /// "system" (default), "light" or "dark".
    #[serde(deserialize_with = "lenient")]
    pub appearance: Option<String>,
    /// Archive finished workers/reviewers by themselves and bring them back when needed (on unless turned off).
    #[serde(deserialize_with = "lenient")]
    pub auto_archive: Option<bool>,
    /// The title bar's "Slow I/O" warning (card #302); off until its thresholds are checked on slow disks.
    #[serde(deserialize_with = "lenient")]
    pub io_warning: Option<bool>,
    /// ntfy topic URL for phone pushes (a secret; unset = off).
    #[serde(deserialize_with = "lenient")]
    pub push_url: Option<String>,
    /// Projects whose sidebar group is folded.
    #[serde(deserialize_with = "lenient_vec")]
    pub collapsed: Vec<PathBuf>,
    /// "off", "`while_agents_run`" (default) or "always"; the old manual toggle was a bool under this key.
    #[serde(serialize_with = "ser_keep_awake", deserialize_with = "de_keep_awake")]
    pub keep_awake: Option<KeepAwakeMode>,
}

/// A value of the right type, else the default.
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

/// The elements of an array that parse (anything else is skipped; not an array = empty).
fn lenient_vec<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(a) => a.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect(),
        _ => vec![],
    })
}

/// The entries of an object whose value parses (the rest are skipped; not an object = empty).
fn lenient_map<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<BTreeMap<String, T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Object(o) => o.into_iter().filter_map(|(k, x)| Some((k, serde_json::from_value(x).ok()?))).collect(),
        _ => BTreeMap::new(),
    })
}

/// `plugin_approved`: every key stays, its list keeps only the strings.
fn lenient_approved<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Vec<String>>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Object(o) => o
            .into_iter()
            .map(|(k, x)| (k, x.as_array().map_or_default(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())))
            .collect(),
        _ => BTreeMap::new(),
    })
}

fn de_keep_awake<'de, D: Deserializer<'de>>(d: D) -> Result<Option<KeepAwakeMode>, D::Error> {
    Ok(Some(KeepAwakeMode::from_value(&Value::deserialize(d)?)))
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)] // serde's serialize_with signature
fn ser_keep_awake<S: Serializer>(m: &Option<KeepAwakeMode>, s: S) -> Result<S::Ok, S::Error> {
    m.map(KeepAwakeMode::code).serialize(s)
}

/// The app data directory. Under `cfg(test)` or the `test-support` feature it is a per-process
/// temp directory instead, so backups, transcripts saved aside, profiles and the like can never
/// land in the user's real one (a leak made once, in card #350).
pub fn data_dir() -> PathBuf {
    if cfg!(any(test, feature = "test-support")) {
        std::env::temp_dir().join(format!("moe-test-data-{}", std::process::id()))
    } else {
        moe_db::data_dir()
    }
}

impl Settings {
    pub fn load() -> Self {
        let text = crate::store::read("load settings", |db| db.setting("app")).flatten().or_else(|| {
            let old = std::fs::read_to_string(data_dir().join("settings.json")).ok()?;
            tracing::info!("settings imported from settings.json");
            Some(old)
        });
        let Some(text) = text else { return Settings::default() };
        Self::from_json(&text)
    }

    /// Settings from the saved JSON text; unreadable text gives the defaults.
    fn from_json(text: &str) -> Self {
        let mut s: Settings = serde_json::from_str(text).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "settings unreadable; using defaults");
            Settings::default()
        });
        s.projects.retain(|p| p.is_dir());
        // Workers' worktrees that older versions saved as projects by mistake.
        s.projects.retain(|p| {
            let worker = crate::orchestra::is_worker_worktree(p);
            if worker {
                tracing::info!(project = %p.display(), "worker worktree dropped from the projects");
            }
            !worker
        });
        // A file without the key (or a fresh one) gets the default mode.
        s.keep_awake.get_or_insert_default();
        s
    }

    pub fn save(&self) {
        let text = self.to_json();
        crate::store::send("save settings", move |db| db.set_setting("app", &text));
    }

    /// The exact text stored under the `app` setting.
    fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;

    /// Handoff test (card #449, ADR 0015): the plugin switches and what the user approved survive a save and reload.
    #[test]
    fn plugin_switches_and_approvals_round_trip() {
        let saved = Settings {
            plugins: BTreeMap::from([("tool".to_string(), true), ("core".to_string(), false)]),
            plugin_approved: BTreeMap::from([("tool".to_string(), vec!["read:/".to_string(), "exec:/bin/sh".to_string()])]),
            ..Settings::default()
        };
        let back = Settings::from_json(&saved.to_json());
        assert_eq!(back.plugins, saved.plugins);
        assert_eq!(back.plugin_approved, saved.plugin_approved, "order and content of the approved permissions");
        // A wrong-typed approval reads as an empty grant (never as the string), and the others are kept.
        let bad = Settings::from_json(r#"{"plugin_approved": {"tool": "read:/", "ok": ["read:/"]}}"#);
        assert_eq!(bad.plugin_approved["tool"], Vec::<String>::new());
        assert_eq!(bad.plugin_approved["ok"], ["read:/"]);
    }
}

#[cfg(test)]
mod collapsed_tests {
    use super::*;

    #[test]
    fn collapsed_projects_round_trip_and_default_to_open() {
        assert_eq!(Settings::from_json("{}").collapsed, Vec::<PathBuf>::new());
        assert_eq!(Settings::from_json(r#"{"collapsed": ["/a", 3, "/b"]}"#).collapsed, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
        let saved = Settings { collapsed: vec![PathBuf::from("/x")], ..Settings::default() }.to_json();
        assert_eq!(Settings::from_json(&saved).collapsed, vec![PathBuf::from("/x")]);
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;
    /// Every field set to something a real file could hold.
    fn full() -> Settings {
        Settings {
            lang: Some("pt-BR".into()),
            agent: Some("claude".into()),
            cwd: Some(PathBuf::from("/")),
            level: Some("highlights".into()),
            projects: vec![PathBuf::from("/")],
            plugins: BTreeMap::from([("a".to_string(), true), ("b".to_string(), false)]),
            plugin_approved: BTreeMap::from([("a".to_string(), vec!["exec".to_string(), "net".to_string()])]),
            thinking: Some(true),
            thinking_display: Some("summarized".into()),
            perm_mode: Some("plan".into()),
            inspector: Some(false),
            sidebar: Some(true),
            notifications: Some(false),
            names: BTreeMap::from([("/".to_string(), "Root".to_string())]),
            icons: BTreeMap::from([("/".to_string(), "rocket".to_string())]),
            feat_blast_radius: Some(true),
            start_figcraft: Some(false),
            design_thumb_h: Some(96.5),
            limit_mode: Some("migrate".into()),
            auto_archive: Some(true),
            io_warning: Some(false),
            collapsed: vec![PathBuf::from("/x")],
            appearance: Some("dark".into()),
            push_url: Some("https://ntfy.sh/t".into()),
            keep_awake: Some(KeepAwakeMode::Always),
        }
    }

    /// What older versions wrote for `full()`: this text is frozen, a refactor must not change it.
    const FULL_JSON: &str = "{\"lang\":\"pt-BR\",\"agent\":\"claude\",\"cwd\":\"/\",\"level\":\"highlights\",\"projects\":[\"/\"],\"plugins\":{\"a\":true,\"b\":false},\"plugin_approved\":{\"a\":[\"exec\",\"net\"]},\"thinking\":true,\"thinking_display\":\"summarized\",\"perm_mode\":\"plan\",\"inspector\":false,\"sidebar\":true,\"notifications\":false,\"names\":{\"/\":\"Root\"},\"icons\":{\"/\":\"rocket\"},\"feat_blast_radius\":true,\"start_figcraft\":false,\"design_thumb_h\":96.5,\"limit_mode\":\"migrate\",\"appearance\":\"dark\",\"auto_archive\":true,\"io_warning\":false,\"push_url\":\"https://ntfy.sh/t\",\"collapsed\":[\"/x\"],\"keep_awake\":\"always\"}";

    #[test]
    fn save_writes_the_same_bytes_as_before() {
        assert_eq!(full().to_json(), FULL_JSON);
        assert_eq!(Settings::default().to_json(), DEFAULT_JSON);
    }

    const DEFAULT_JSON: &str = "{\"lang\":null,\"agent\":null,\"cwd\":null,\"level\":null,\"projects\":[],\"plugins\":{},\"plugin_approved\":{},\"thinking\":null,\"thinking_display\":null,\"perm_mode\":null,\"inspector\":null,\"sidebar\":null,\"notifications\":null,\"names\":{},\"icons\":{},\"feat_blast_radius\":null,\"start_figcraft\":null,\"design_thumb_h\":null,\"limit_mode\":null,\"appearance\":null,\"auto_archive\":null,\"io_warning\":null,\"push_url\":null,\"collapsed\":[],\"keep_awake\":null}";

    #[test]
    fn an_old_file_loads_to_the_same_struct() {
        assert_eq!(Settings::from_json(FULL_JSON), full());
        // Old files lacking newer fields, wrong-typed values and the legacy bool keep_awake.
        let old = r#"{"lang":"en","projects":["/","/definitely/not/here"],"thinking":"yes","keep_awake":true,"plugins":{"p":true,"q":3}}"#;
        let s = Settings::from_json(old);
        assert_eq!(s.lang.as_deref(), Some("en"));
        assert_eq!(s.projects, vec![PathBuf::from("/")]);
        assert_eq!(s.thinking, None);
        assert_eq!(s.keep_awake, Some(KeepAwakeMode::Always));
        assert_eq!(s.plugins, BTreeMap::from([("p".to_string(), true)]));
        assert_eq!(s.agent, None);
        assert_eq!(s.collapsed, Vec::<PathBuf>::new());
        // Garbage or empty: defaults (keep_awake gets its default mode, as before).
        let d = Settings::from_json("not json");
        assert_eq!(d, Settings { keep_awake: Some(KeepAwakeMode::default()), ..Settings::default() });
        assert_eq!(Settings::from_json("{}"), d);
    }
}

#[cfg(test)]
mod data_dir_guard {
    #[test]
    fn tests_never_get_the_real_data_dir() {
        let dir = super::data_dir();
        assert!(!dir.starts_with(moe_db::data_dir()), "{}", dir.display());
    }
}
