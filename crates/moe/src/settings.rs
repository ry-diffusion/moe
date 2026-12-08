//! The few choices worth remembering between launches, as one JSON value in the
//! database's settings table (imported once from the old settings.json).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};

#[derive(Default)]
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
    v["collapsed"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(PathBuf::from).collect()).unwrap_or_default()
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
        let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "settings unreadable; using defaults");
            Value::Null
        });
        let s = |k: &str| v[k].as_str().map(str::to_string);
        let mut projects: Vec<PathBuf> = v["projects"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(PathBuf::from).filter(|p| p.is_dir()).collect()).unwrap_or_default();
        // Workers' worktrees that older versions saved as projects by mistake.
        projects.retain(|p| {
            let worker = crate::orchestra::is_worker_worktree(p);
            if worker {
                tracing::info!(project = %p.display(), "worker worktree dropped from the projects");
            }
            !worker
        });
        let map = |k: &str| -> BTreeMap<String, String> { v[k].as_object().map(|o| o.iter().filter_map(|(k, x)| x.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default() };
        let plugins = v["plugins"].as_object().map(|o| o.iter().filter_map(|(k, x)| x.as_bool().map(|b| (k.clone(), b))).collect()).unwrap_or_default();
        let plugin_approved = v["plugin_approved"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), x.as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default())).collect()).unwrap_or_default();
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
        let v = json!({
            "lang": self.lang, "agent": self.agent, "cwd": self.cwd, "level": self.level, "projects": self.projects, "plugins": self.plugins, "plugin_approved": self.plugin_approved,
            "thinking": self.thinking, "thinking_display": self.thinking_display, "perm_mode": self.perm_mode, "inspector": self.inspector, "sidebar": self.sidebar, "notifications": self.notifications, "names": self.names, "icons": self.icons,
            "feat_blast_radius": self.feat_blast_radius, "start_figcraft": self.start_figcraft, "design_thumb_h": self.design_thumb_h, "limit_mode": self.limit_mode, "appearance": self.appearance, "auto_archive": self.auto_archive, "io_warning": self.io_warning, "push_url": self.push_url, "collapsed": self.collapsed, "keep_awake": self.keep_awake.map(crate::keep_awake::KeepAwakeMode::code),
        });
        let text = v.to_string();
        crate::store::send("save settings", move |db| db.set_setting("app", &text));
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
