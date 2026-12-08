//! The few choices worth remembering between launches, as one JSON value in the
//! database's settings table (imported once from the old settings.json).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};

#[derive(Default, Debug, PartialEq)]
pub struct Settings {
    pub lang: Option<String>,
    pub agent: Option<String>,
    pub cwd: Option<PathBuf>,
    pub level: Option<String>,
    /// Project folders shown in the sidebar, in order.
    pub projects: Vec<PathBuf>,
    /// Plugin name → enabled, over each plugin's default.
    pub plugins: BTreeMap<String, bool>,
    /// Plugin name → the permissions the user approved when enabling it (user plugins only run when they still match).
    pub plugin_approved: BTreeMap<String, Vec<String>>,
    pub thinking: Option<bool>,
    pub thinking_display: Option<String>,
    /// Permission mode new sessions start in (the last one picked).
    pub perm_mode: Option<String>,
    pub inspector: Option<bool>,
    pub sidebar: Option<bool>,
    /// macOS notifications and the Dock badge (on unless turned off).
    pub notifications: Option<bool>,
    /// Display names and icons the user gave projects, by folder.
    pub names: BTreeMap<String, String>,
    pub icons: BTreeMap<String, String>,
    pub feat_blast_radius: Option<bool>,
    /// Start `FigCraft` hidden with Moe for the Design tab (off unless turned on).
    pub start_figcraft: Option<bool>,
    /// Height of the Design tab's grid thumbnails (logical px).
    pub design_thumb_h: Option<f32>,
    /// What to do when a plan limit is hit: "sleep" (default) or "migrate".
    pub limit_mode: Option<String>,
    /// Archive finished workers/reviewers by themselves and bring them back when needed (on unless turned off).
    pub auto_archive: Option<bool>,
    /// The title bar's "Slow I/O" warning (card #302); off until its thresholds are checked on slow disks.
    pub io_warning: Option<bool>,
    /// Projects whose sidebar group is folded.
    pub collapsed: Vec<PathBuf>,
    /// "system" (default), "light" or "dark".
    pub appearance: Option<String>,
    /// ntfy topic URL for phone pushes (a secret; unset = off).
    pub push_url: Option<String>,
    /// "off", "`while_agents_run`" (default) or "always"; the old manual toggle was a bool under this key.
    pub keep_awake: Option<crate::keep_awake::KeepAwakeMode>,
}

/// The folded sidebar projects saved under `collapsed` (missing or malformed entries are skipped).
fn parse_collapsed(v: &Value) -> Vec<PathBuf> {
    v["collapsed"].as_array().map_or_default(|a| a.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
}

pub fn data_dir() -> PathBuf {
    moe_db::data_dir()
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
        let v: Value = serde_json::from_str(text).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "settings unreadable; using defaults");
            Value::Null
        });
        let s = |k: &str| v[k].as_str().map(str::to_string);
        let mut projects: Vec<PathBuf> = v["projects"].as_array().map_or_default(|a| a.iter().filter_map(Value::as_str).map(PathBuf::from).filter(|p| p.is_dir()).collect());
        // Workers' worktrees that older versions saved as projects by mistake.
        projects.retain(|p| {
            let worker = crate::orchestra::is_worker_worktree(p);
            if worker {
                tracing::info!(project = %p.display(), "worker worktree dropped from the projects");
            }
            !worker
        });
        let map = |k: &str| -> BTreeMap<String, String> { v[k].as_object().map_or_default(|o| o.iter().filter_map(|(k, x)| x.as_str().map(|s| (k.clone(), s.to_string()))).collect()) };
        let plugins = v["plugins"].as_object().map_or_default(|o| o.iter().filter_map(|(k, x)| x.as_bool().map(|b| (k.clone(), b))).collect());
        let plugin_approved = v["plugin_approved"].as_object().map_or_default(|o| o.iter().map(|(k, x)| (k.clone(), x.as_array().map_or_default(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()))).collect());
        Settings {
            lang: s("lang"),
            agent: s("agent"),
            cwd: s("cwd").map(PathBuf::from),
            level: s("level"),
            projects,
            plugins,
            plugin_approved,
            thinking: v["thinking"].as_bool(),
            thinking_display: s("thinking_display"),
            perm_mode: s("perm_mode"),
            inspector: v["inspector"].as_bool(),
            sidebar: v["sidebar"].as_bool(),
            notifications: v["notifications"].as_bool(),
            names: map("names"),
            icons: map("icons"),
            feat_blast_radius: v["feat_blast_radius"].as_bool(),
            start_figcraft: v["start_figcraft"].as_bool(),
            design_thumb_h: v["design_thumb_h"].as_f64().map(|x| x as f32),
            limit_mode: s("limit_mode"),
            appearance: s("appearance"),
            auto_archive: v["auto_archive"].as_bool(),
            io_warning: v["io_warning"].as_bool(),
            collapsed: parse_collapsed(&v),
            push_url: s("push_url"),
            keep_awake: Some(crate::keep_awake::KeepAwakeMode::from_settings(&v)),
        }
    }

    pub fn save(&self) {
        let text = self.to_json();
        crate::store::send("save settings", move |db| db.set_setting("app", &text));
    }

    /// The exact text stored under the `app` setting.
    fn to_json(&self) -> String {
        let v = json!({
            "lang": self.lang, "agent": self.agent, "cwd": self.cwd, "level": self.level, "projects": self.projects, "plugins": self.plugins, "plugin_approved": self.plugin_approved,
            "thinking": self.thinking, "thinking_display": self.thinking_display, "perm_mode": self.perm_mode, "inspector": self.inspector, "sidebar": self.sidebar, "notifications": self.notifications, "names": self.names, "icons": self.icons,
            "feat_blast_radius": self.feat_blast_radius, "start_figcraft": self.start_figcraft, "design_thumb_h": self.design_thumb_h, "limit_mode": self.limit_mode, "appearance": self.appearance, "auto_archive": self.auto_archive, "io_warning": self.io_warning, "push_url": self.push_url, "collapsed": self.collapsed, "keep_awake": self.keep_awake.map(crate::keep_awake::KeepAwakeMode::code),
        });
        v.to_string()
    }
}

#[cfg(test)]
mod collapsed_tests {
    use super::*;

    #[test]
    fn collapsed_projects_round_trip_and_default_to_open() {
        assert_eq!(parse_collapsed(&json!({})), Vec::<PathBuf>::new());
        assert_eq!(parse_collapsed(&json!({"collapsed": ["/a", 3, "/b"]})), vec![PathBuf::from("/a"), PathBuf::from("/b")]);
        let saved = json!({"collapsed": vec![PathBuf::from("/x")]});
        assert_eq!(parse_collapsed(&saved), vec![PathBuf::from("/x")]);
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;
    use crate::keep_awake::KeepAwakeMode;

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
        assert!(s.collapsed.is_empty());
        // Garbage or empty: defaults (keep_awake gets its default mode, as before).
        let d = Settings::from_json("not json");
        assert_eq!(d, Settings { keep_awake: Some(KeepAwakeMode::default()), ..Settings::default() });
        assert_eq!(Settings::from_json("{}"), d);
    }
}
