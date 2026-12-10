//! Read models the settings, projects and plugin views read instead of `Host` (ADR 0055 decision 3,
//! card #461). Each piece is an `Arc` the writer replaces when the value changes: a view clones the
//! `Arc` (a pointer), never the data, and nothing is copied on render. The writers are the few `Moe`
//! methods that change the host's lists (`add_project`, `set_perm_rules`, `set_plugin_enabled`, ...);
//! each ends with [`Moe::sync_mirror`], which replaces only what differs.

use std::path::PathBuf;
use std::sync::Arc;

use moe_core::permrules::PermRule;
use moe_core::sleep::LimitMode;
use moe_host::accounts::AgentProfile;
use moe_host::keep_awake::KeepAwakeMode;
use moe_plugins::Manifest;

use super::Moe;

#[derive(Default)]
pub struct ShellMirror {
    pub projects: Arc<Vec<PathBuf>>,
    pub perm_rules: Arc<Vec<PermRule>>,
    pub agent_profiles: Arc<Vec<AgentProfile>>,
    pub plugins: Arc<Vec<Manifest>>,
    pub keep_awake_mode: KeepAwakeMode,
    pub limit_mode: LimitMode,
}

/// Replaces `slot` when `now` differs: the `Arc` identity changes only with the data.
fn replace<T: PartialEq + Clone>(slot: &mut Arc<Vec<T>>, now: &[T]) {
    if slot.as_slice() != now {
        *slot = Arc::new(now.to_vec());
    }
}

impl Moe {
    /// Brings the mirror up to date with the host. Cheap when nothing changed (small list compares); called by
    /// the writers, never by a view.
    pub fn sync_mirror(&mut self) {
        replace(&mut self.mirror.projects, &self.host.projects);
        replace(&mut self.mirror.perm_rules, &self.host.perm_rules);
        replace(&mut self.mirror.agent_profiles, &self.host.agent_profiles);
        self.mirror.keep_awake_mode = self.host.keep_awake_mode;
        self.mirror.limit_mode = self.host.limit_mode;
    }

    /// The plugin list, which the plugin host owns behind a lock: copied when a plugin tick reports a change.
    pub fn sync_plugin_mirror(&mut self) {
        let now = self.host.plugins.plugins();
        if self.mirror.plugins.as_slice() != now.as_slice() {
            self.mirror.plugins = Arc::new(now);
        }
    }

    /// Sets how a quota hit is handled (the settings window's choice).
    pub fn set_limit_mode(&mut self, mode: LimitMode, cx: &mut gpui::Context<Self>) {
        self.host.limit_mode = mode;
        self.save_settings();
        self.sync_mirror();
        cx.notify();
    }
}
