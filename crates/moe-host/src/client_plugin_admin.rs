//! The plugins as a client cares for them (card MOE-1224): the list, on and off, the user's folder, and a new one made from the template.
//! The path is the one of [`client_panels`](crate::client_panels); who may send which command is the daemon's `policy`: all but the list are
//! for the host's own computer only (ADR 0064). Turning one on is the approval of the permissions its entry lists (ADR 0015).

use std::path::{Path, PathBuf};

use moe_proto::{Command, ErrorCode, PluginCreated, PluginInfo, Plugins, ProtoError, Reason, Reply, RequestId};

use crate::actor::HostHandle;
use crate::agent_event::UiEffect;
use crate::client_board::{closing, on};
use crate::client_write::{Answer, refuse};
use crate::host::Host;
use crate::hub::Hub;
use crate::settings;

/// The template of `moe-plugin new`.
const TEMPLATE: [(&str, &str); 4] = [
    ("package.json", include_str!("../../../plugins/sdk/templates/basic/package.json")),
    ("plugin.json", include_str!("../../../plugins/sdk/templates/basic/plugin.json")),
    ("tsconfig.json", include_str!("../../../plugins/sdk/templates/basic/tsconfig.json")),
    ("src/index.ts", include_str!("../../../plugins/sdk/templates/basic/src/index.ts")),
];

/// The commands this module answers.
pub(crate) fn is_plugin_command(cmd: &Command) -> bool {
    matches!(cmd, Command::ListPlugins | Command::SetPluginEnabled { .. } | Command::OpenPluginsFolder | Command::CreatePlugin { .. })
}

/// Where the user's own plugins are.
pub fn folder() -> PathBuf {
    settings::data_dir().join("plugins")
}

impl Host {
    /// Answers `cmd` when its work is done, as [`Host::serve_board_command`] does.
    pub(crate) fn serve_plugin_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let ts = || u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let Some(me) = self.mailbox.clone() else { return hub.reply(cid, id, Err(closing()), ts()) };
        let hub = hub.clone();
        self.runtime
            .spawn(async move {
                let r = plugin_command(&me, &cmd).await;
                if let Err(e) = &r {
                    tracing::info!(%id, kind = cmd.kind(), code = ?e.code, reason = ?e.reason, message = %e.message, "plugin command refused");
                }
                me.post_named("plugin_command", move |_| hub.reply(cid, id, r, ts()));
            })
            .detach();
    }
}

/// One of the commands of [`is_plugin_command`], for a client or for the interface in the same process.
pub async fn plugin_command(h: &HostHandle, cmd: &Command) -> Answer {
    match cmd.clone() {
        Command::ListPlugins => {
            let info = |m: moe_plugins::Manifest| PluginInfo { name: m.name, version: m.version, description: m.description, builtin: m.builtin, enabled: m.enabled, error: m.error, permissions: m.permissions, icon: m.icon };
            let plugins = found(h).await?.into_iter().map(info).collect();
            Ok(Plugins { plugins, folder: folder().display().to_string() }.into())
        }
        Command::SetPluginEnabled { name, on: enabled } => {
            if !found(h).await?.iter().any(|m| m.name == name) {
                return Err(refuse(ErrorCode::NotFound, Reason::PluginNotFound, "no such plugin"));
            }
            let (all, approved) = on(h, move |h| {
                let lang = h.i18n.lang.code();
                h.set_plugin_enabled(&name, enabled, lang);
                h.park_ui_effect(UiEffect::PluginsChanged);
                Ok((serde_json::json!(h.plugin_overrides), serde_json::json!(h.plugin_approved)))
            })
            .await?;
            if settings::save_key("plugins", all).await && settings::save_key("plugin_approved", approved).await { Ok(Reply::Ack) } else { Err(failed("the choice could not be saved")) }
        }
        Command::OpenPluginsFolder => {
            let dir = folder();
            smol::unblock(move || {
                std::fs::create_dir_all(&dir)?;
                // Tests never open a window on the machine that runs them.
                if cfg!(any(test, feature = "test-support")) { Ok(()) } else { crate::platform::open_path(dir.as_os_str()) }
            }).await.map_err(failed)?;
            Ok(Reply::Ack)
        }
        Command::CreatePlugin { name } => {
            let name = name.trim().to_string();
            if name.is_empty() || name.len() > 64 || name.starts_with('-') || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
                return Err(refuse(ErrorCode::BadRequest, Reason::NameInvalid, "lowercase letters, digits and dashes"));
            }
            if found(h).await?.iter().any(|m| m.name == name) {
                return Err(taken());
            }
            let dir = folder().join(&name);
            let path = dir.display().to_string();
            smol::unblock(move || scaffold(&dir, &name)).await.map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { taken() } else { failed(e) })?;
            Ok(PluginCreated { path }.into())
        }
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a plugin command", other.kind()))),
    }
}

/// Every plugin there is. They are looked for on a thread of their own, again after one is turned on or off: this waits for it.
async fn found(h: &HostHandle) -> Result<Vec<moe_plugins::Manifest>, ProtoError> {
    for _ in 0..250 {
        if let Some(all) = on(h, |h| Ok(h.plugins.listed().then(|| h.plugins.plugins()))).await? {
            return Ok(all);
        }
        smol::Timer::after(std::time::Duration::from_millis(20)).await;
    }
    Err(failed("the plugins are still being read"))
}

fn failed(e: impl std::fmt::Display) -> ProtoError {
    refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string())
}

fn taken() -> ProtoError {
    refuse(ErrorCode::Conflict, Reason::NameTaken, "there is a plugin with this name")
}

/// The source of a new plugin in `dir`, which must not exist. It is off and does not load until someone builds it.
fn scaffold(dir: &Path, name: &str) -> std::io::Result<()> {
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(dir)?;
    let write = || {
        std::fs::create_dir(dir.join("src"))?;
        TEMPLATE.iter().try_for_each(|(file, text)| std::fs::write(dir.join(file), text.replace("__NAME__", name)))
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_dir_all(dir);
    })
}
