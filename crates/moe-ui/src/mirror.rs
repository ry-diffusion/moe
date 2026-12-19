//! The shell's read model for the settings, projects and plugin views (ADR 0055 decision 3, card #461).
//! Plain data only, so it compiles for wasm32 and names no `moe-host` type. The host's lists are copied
//! into it by the writers (`Moe::sync_mirror` in the shell); each piece is an `Arc` replaced only when its
//! value changes, so a view clones a pointer and nothing is copied on render.

use std::path::PathBuf;
use std::sync::Arc;

use moe_core::keep_awake::KeepAwakeMode;
use moe_core::permrules::PermRule;
use moe_core::sleep::LimitMode;

/// An extra agent account, as the settings window lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileInfo {
    pub id: String,
    /// Agent code (`claude`, `codex`).
    pub agent: String,
    pub label: String,
    pub config_dir: PathBuf,
}

/// A plugin, as the settings window's plugin cards show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub name: String,
    pub version: String,
    pub description: String,
    pub permissions: Vec<String>,
    pub builtin: bool,
    pub enabled: bool,
    /// Load error, if it failed.
    pub error: Option<String>,
    /// The icon its manifest declares (card #732).
    pub icon: Option<String>,
}

#[derive(Default)]
pub struct ShellMirror {
    pub projects: Arc<Vec<PathBuf>>,
    pub perm_rules: Arc<Vec<PermRule>>,
    pub agent_profiles: Arc<Vec<ProfileInfo>>,
    pub plugins: Arc<Vec<PluginInfo>>,
    pub keep_awake_mode: KeepAwakeMode,
    pub limit_mode: LimitMode,
}

/// Replaces `slot` when `now` differs: the `Arc` identity changes only with the data.
pub fn replace<T: PartialEq + Clone>(slot: &mut Arc<Vec<T>>, now: &[T]) {
    if slot.as_slice() != now {
        *slot = Arc::new(now.to_vec());
    }
}
