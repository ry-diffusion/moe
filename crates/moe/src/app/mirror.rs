//! The shell's side of the read model (`moe_ui::mirror`, ADR 0055, card #461): the writers of the host's
//! lists call [`Moe::sync_mirror`], which copies in only what differs. Views read `Moe::mirror`, never `host`.

use std::sync::Arc;

use moe_core::sleep::LimitMode;
use moe_host::accounts::AgentProfile;
use moe_ui::mirror::{PluginInfo, ProfileInfo, replace};

use super::Moe;

fn profile_info(p: &AgentProfile) -> ProfileInfo {
    ProfileInfo { id: p.id.clone(), agent: p.agent.clone(), label: p.label.clone(), config_dir: p.config_dir.clone() }
}

fn plugin_info(m: moe_plugins::Manifest) -> PluginInfo {
    PluginInfo { name: m.name, version: m.version, description: m.description, permissions: m.permissions, builtin: m.builtin, enabled: m.enabled, error: m.error, icon: m.icon }
}

/// The mirrored profiles as the host's own type, for the calls that spawn the login or probe the account.
pub fn agent_profiles(m: &moe_ui::mirror::ShellMirror) -> Vec<AgentProfile> {
    m.agent_profiles.iter().map(|p| AgentProfile { id: p.id.clone(), agent: p.agent.clone(), label: p.label.clone(), config_dir: p.config_dir.clone() }).collect()
}

impl Moe {
    /// Brings the mirror up to date with the snapshot the Host published (card #509: the facts travel in it, nothing asks the actor).
    /// Cheap when nothing changed (small list compares); called by the writers and on every snapshot refresh, never by a view.
    pub fn sync_mirror(&mut self) {
        let snap = self.snap.clone();
        replace(&mut self.mirror.projects, &snap.projects);
        replace(&mut self.mirror.perm_rules, &snap.perm_rules);
        let profiles: Vec<ProfileInfo> = snap.agent_profiles.iter().map(profile_info).collect();
        replace(&mut self.mirror.agent_profiles, &profiles);
        self.mirror.keep_awake_mode = snap.keep_awake_mode;
        self.mirror.limit_mode = snap.limit_mode;
    }

    /// `sync_mirror` for a handler that only posted its change: the actor republishes after it and wakes the shell, which syncs from the
    /// new snapshot (`refresh_snapshot`); this folds in what is already there and repaints.
    pub fn sync_mirror_later(&mut self, cx: &mut gpui::Context<Self>) {
        self.sync_mirror();
        cx.notify();
    }

    /// The plugin list, which the plugin host owns behind a lock: copied when a plugin tick reports a change.
    pub fn sync_plugin_mirror(&mut self) {
        let now: Vec<PluginInfo> = self.door_plugin_manifests().into_iter().map(plugin_info).collect();
        if self.mirror.plugins.as_slice() != now.as_slice() {
            self.mirror.plugins = Arc::new(now);
        }
    }

    /// `sync_plugin_mirror` for a handler: no wait (card #507).
    pub fn sync_plugin_mirror_later(&self, cx: &mut gpui::Context<Self>) {
        let manifests = self.door_plugin_manifests_async();
        cx.spawn(async move |this, cx| {
            let Some(manifests) = manifests.await else { return };
            this.update(cx, |this, cx| {
                let now: Vec<PluginInfo> = manifests.into_iter().map(plugin_info).collect();
                if this.mirror.plugins.as_slice() != now.as_slice() {
                    this.mirror.plugins = Arc::new(now);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// True once per stretch when the laptop is unplugged while a keep-awake guard is held (the host decides and
    /// clears its flag). Lives here so the orchestra view code reads no `Host` (ADR 0055, card #461).
    pub fn lid_warning_due(&self) -> impl std::future::Future<Output = Option<bool>> + Send + 'static + use<> {
        self.door_take_lid_warning()
    }

    /// Sets how a quota hit is handled (the settings window's choice).
    pub fn set_limit_mode(&mut self, mode: LimitMode, cx: &mut gpui::Context<Self>) {
        self.door_set_limit_mode(mode);
        self.save_settings();
        self.sync_mirror();
        cx.notify();
    }
}
