//! Glue between Moe's sessions and the plugin host (WIT types, bundled plugin folder, change counters).
//! Moved from the shell's `app/plugins.rs` as it was (card #354).

use std::path::PathBuf;

use moe_core::Next;
use moe_core::orchestrator::{Decision, StopWhy};
use moe_plugins::wit;

use moe_i18n::I18n;

use crate::host::Host;
use crate::session::Session;

/// Bundled plugins: in the .app's Resources, or the repo's assets when running from cargo.
pub fn builtin_plugins_dir() -> PathBuf {
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("../Resources/plugins")));
    bundled.filter(|d| d.is_dir()).unwrap_or_else(|| {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/plugins"))
    })
}

pub fn wit_session(s: &Session) -> wit::Session {
    let u = &s.t.usage;
    wit::Session {
        id: s.id,
        title: s.display_title().to_string(),
        project: s.folder(),
        cwd: s.cwd.display().to_string(),
        agent: s.agent.code().to_string(),
        branch: s.branch(),
        acp_id: s.acp_id.clone(),
        usage: wit::Usage {
            cost_usd: u.cost.as_ref().filter(|(_, c)| c == "USD").map(|(a, _)| *a),
            tokens: u.tokens,
            turns: u.turns,
            agent_secs: u.agent_secs,
            context: if u.ctx_size > 0 {
                u.ctx_used as f32 / u.ctx_size as f32
            } else {
                0.
            },
        },
        last_message: s.t.last_agent_text().map(str::to_string),
    }
}

pub fn wit_decision(d: &Decision) -> (wit::Decision, Option<String>) {
    match d {
        Decision::Done => (wit::Decision::Done, None),
        Decision::Continue(Next::FixNow { what }) => (wit::Decision::FixNow, Some(what.clone())),
        Decision::Continue(Next::Verify) => (wit::Decision::Verify, None),
        Decision::Continue(Next::NextStep { step, .. }) => {
            (wit::Decision::NextStep, Some(step.clone()))
        }
        Decision::Continue(Next::Resume) => (wit::Decision::Resume, None),
        Decision::Stop {
            reason: StopWhy::Loop { what, .. },
        } => (wit::Decision::Loop, Some(what.clone())),
        Decision::Stop {
            reason: StopWhy::RoundLimit,
        } => (wit::Decision::RoundLimit, None),
        Decision::Stop {
            reason: StopWhy::Cancelled,
        } => (wit::Decision::Cancelled, None),
        Decision::Stop {
            reason: StopWhy::Refused,
        } => (wit::Decision::Refused, None),
    }
}

/// What the plugin host's counters (ui, cards) moving since `seen` ask of the app: (repaint, reload the cards cache).
pub fn plugin_changes(seen: (u64, u64), now: (u64, u64)) -> (bool, bool) {
    (now.0 != seen.0, now.1 != seen.1)
}

/// Labels for an orchestrator decision.
pub fn decision_text(i: &I18n, d: &Decision) -> String {
    let v = |s: &String| -> moe_i18n::Value<'static> { s.clone().into() };
    match d {
        Decision::Done => i.t("orch-done"),
        Decision::Continue(Next::FixNow { what }) => i.ta("orch-fix", &[("what", v(what))]),
        Decision::Continue(Next::Verify) => i.t("orch-verify"),
        Decision::Continue(Next::NextStep { step, done, total }) => i.ta(
            "orch-next",
            &[
                ("step", v(step)),
                ("done", (*done).into()),
                ("total", (*total).into()),
            ],
        ),
        Decision::Continue(Next::Resume) => i.t("orch-resume"),
        Decision::Stop {
            reason: StopWhy::Loop { what, times },
        } => i.ta("orch-loop", &[("what", v(what)), ("n", (*times).into())]),
        Decision::Stop {
            reason: StopWhy::RoundLimit,
        } => i.t("orch-limit"),
        Decision::Stop {
            reason: StopWhy::Cancelled,
        } => i.t("orch-cancelled"),
        Decision::Stop {
            reason: StopWhy::Refused,
        } => i.t("orch-refused"),
    }
}

/// What one plugin pump asks of the shell: the commands plugins issued (the shell runs them: send, clipboard, open),
/// whether to repaint, and whether to reload the cards cache.
#[derive(Debug, Default)]
pub struct PluginTick {
    pub commands: Vec<moe_plugins::Command>,
    pub repaint: bool,
    pub reload_cards: bool,
}

/// Where a `#<id>` card reference leads.
#[derive(Debug, PartialEq, Eq)]
pub enum CardTarget {
    /// The card's worker session.
    Session(u64),
    /// Its project's board.
    Board(PathBuf),
    Nothing,
}

impl Host {
    /// Takes what plugins asked for and reads their change counters.
    pub fn plugin_tick(&mut self) -> PluginTick {
        let commands = self.plugins.take_commands();
        let (v, cv) = {
            let s = self
                .plugins
                .shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (s.version, s.cards_version)
        };
        let (repaint, reload_cards) =
            plugin_changes((self.plugin_version, self.plugin_cards_version), (v, cv));
        (self.plugin_version, self.plugin_cards_version) = (v, cv);
        PluginTick {
            commands,
            repaint,
            reload_cards,
        }
    }

    /// Whether a plugin's `send` can go out: the session exists and is idle.
    pub fn plugin_send_ok(&self, session: u64) -> bool {
        self.sessions.iter().any(|s| s.id == session && !s.running)
    }

    /// A click on something a plugin drew.
    pub fn plugin_action(&self, plugin: &str, action: String) {
        self.plugins.action(
            plugin,
            action,
            self.current
                .and_then(|id| self.session(id))
                .map(wit_session),
        );
    }

    /// Turns a plugin on/off and restarts the plugin host so it takes effect (the shell saves the settings).
    /// Turning one on is the approval of the permissions its card lists (ADR 0015).
    pub fn set_plugin_enabled(&mut self, name: &str, on: bool, lang: &str) {
        tracing::info!(plugin = name, on, "plugin toggled");
        self.plugin_overrides.insert(name.to_string(), on);
        if on && let Some(m) = self.plugins.plugins().into_iter().find(|m| m.name == name) {
            self.plugin_approved.insert(name.to_string(), m.permissions);
        }
        self.plugins = moe_plugins::Host::start(
            &builtin_plugins_dir(),
            &moe_plugins::plugins_dir(),
            &self.plugin_overrides,
            &self.plugin_approved,
            lang,
        );
        self.plugin_version = u64::MAX;
        self.plugin_cards_version = u64::MAX;
    }

    /// Where `#<id>` leads: the card's open worker session, else its project's board when the folder exists.
    pub fn card_target(&self, id: i64) -> CardTarget {
        let Some(card) = self.cards_by_id.get(&id) else {
            return CardTarget::Nothing;
        };
        if let Some(wid) = card
            .session_key
            .as_ref()
            .and_then(|k| self.sessions.iter().find(|s| &s.key == k && !s.archived))
            .or_else(|| {
                self.sessions
                    .iter()
                    .find(|s| s.card_id == Some(id) && !s.archived)
            })
            .map(|s| s.id)
        {
            return CardTarget::Session(wid);
        }
        let proj = PathBuf::from(&card.project);
        if proj.is_dir() {
            CardTarget::Board(proj)
        } else {
            CardTarget::Nothing
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CardTarget, Host, plugin_changes};

    #[test]
    fn a_busy_toggle_repaints_but_does_not_reload_cards() {
        // The host's ui version moved (busy mark, band), its cards version did not.
        assert_eq!(plugin_changes((3, 7), (4, 7)), (true, false));
        assert_eq!(plugin_changes((3, 7), (3, 7)), (false, false));
        // A plugin command that changed cards reloads them.
        assert_eq!(plugin_changes((3, 7), (3, 8)), (false, true));
    }

    /// A plugin's `send` only reaches an idle session; an unknown card leads nowhere.
    #[test]
    fn plugin_send_and_card_refs_decide_on_the_host() {
        let mut h = Host::new();
        assert!(!h.plugin_send_ok(1));
        assert_eq!(h.card_target(9), CardTarget::Nothing);
        let t = h.plugin_tick();
        assert_eq!(t.commands.len(), 0);
    }

    /// Card #464: plugin approvals (ADR 0015) and permission rules (#66) written by the Host's settings path read back
    /// unchanged after a restart: a second Host built from what the store holds sees the same lists.
    #[test]
    fn approvals_and_permission_rules_survive_a_restart() {
        use crate::settings::Settings;
        use moe_core::permrules::{PermRule, Verdict};
        use std::collections::BTreeMap;
        let _g = crate::store::STORE_TESTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        h.plugin_overrides.insert("tool".into(), true);
        h.plugin_approved
            .insert("tool".into(), vec!["read:/".into(), "exec:/bin/sh".into()]);
        h.plugin_approved.insert("quiet".into(), vec![]);
        let rules = vec![
            PermRule {
                verdict: Verdict::Allow,
                tool: "Bash".into(),
                pattern: Some("cargo test*".into()),
                project: Some("/p/a".into()),
            },
            PermRule {
                verdict: Verdict::Deny,
                tool: "Bash".into(),
                pattern: Some("rm -rf*".into()),
                project: None,
            },
        ];
        h.set_perm_rules(rules.clone());
        Settings {
            plugins: h.plugin_overrides.clone(),
            plugin_approved: h.plugin_approved.clone(),
            ..Settings::default()
        }
        .save();
        crate::store::flush();

        // The restart: nothing of `h` is used, only what the store holds.
        drop(h);
        let loaded = Settings::load();
        let mut h2 = Host::new();
        h2.plugin_overrides = loaded.plugins;
        h2.plugin_approved = loaded.plugin_approved;
        h2.perm_rules = crate::perm::load_rules();
        assert_eq!(
            h2.plugin_approved,
            BTreeMap::from([
                ("quiet".to_string(), vec![]),
                (
                    "tool".to_string(),
                    vec!["read:/".to_string(), "exec:/bin/sh".to_string()]
                )
            ])
        );
        assert_eq!(h2.plugin_overrides.get("tool"), Some(&true));
        assert_eq!(h2.perm_rules, rules);
        crate::perm::save_rules(&[]);
        Settings::default().save();
        crate::store::flush();
    }
}
