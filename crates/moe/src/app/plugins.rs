use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{ClipboardItem, Context};
use moe_core::orchestrator::{Decision, StopWhy};
use moe_plugins::wit;
use moe_core::Next;
use moe_i18n::I18n;

use crate::session::Session;
use super::*;

/// Bundled plugins: in the .app's Resources, or the repo's assets when running from cargo.
pub fn builtin_plugins_dir() -> PathBuf {
    let bundled = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("../Resources/plugins")));
    bundled.filter(|d| d.is_dir()).unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/plugins")))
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
            context: if u.ctx_size > 0 { u.ctx_used as f32 / u.ctx_size as f32 } else { 0. },
        },
        last_message: s.t.last_agent_text().map(str::to_string),
    }
}

pub(super) fn wit_decision(d: &Decision) -> (wit::Decision, Option<String>) {
    match d {
        Decision::Done => (wit::Decision::Done, None),
        Decision::Continue(Next::FixNow { what }) => (wit::Decision::FixNow, Some(what.clone())),
        Decision::Continue(Next::Verify) => (wit::Decision::Verify, None),
        Decision::Continue(Next::NextStep { step, .. }) => (wit::Decision::NextStep, Some(step.clone())),
        Decision::Continue(Next::Resume) => (wit::Decision::Resume, None),
        Decision::Stop { reason: StopWhy::Loop { what, .. } } => (wit::Decision::Loop, Some(what.clone())),
        Decision::Stop { reason: StopWhy::RoundLimit } => (wit::Decision::RoundLimit, None),
        Decision::Stop { reason: StopWhy::Cancelled } => (wit::Decision::Cancelled, None),
        Decision::Stop { reason: StopWhy::Refused } => (wit::Decision::Refused, None),
    }
}

/// Labels for an orchestrator decision.
pub fn decision_text(i: &I18n, d: &Decision) -> String {
    let v = |s: &String| -> moe_i18n::Value<'static> { s.clone().into() };
    match d {
        Decision::Done => i.t("orch-done"),
        Decision::Continue(Next::FixNow { what }) => i.ta("orch-fix", &[("what", v(what))]),
        Decision::Continue(Next::Verify) => i.t("orch-verify"),
        Decision::Continue(Next::NextStep { step, done, total }) => i.ta("orch-next", &[("step", v(step)), ("done", (*done).into()), ("total", (*total).into())]),
        Decision::Continue(Next::Resume) => i.t("orch-resume"),
        Decision::Stop { reason: StopWhy::Loop { what, times } } => i.ta("orch-loop", &[("what", v(what)), ("n", (*times).into())]),
        Decision::Stop { reason: StopWhy::RoundLimit } => i.t("orch-limit"),
        Decision::Stop { reason: StopWhy::Cancelled } => i.t("orch-cancelled"),
        Decision::Stop { reason: StopWhy::Refused } => i.t("orch-refused"),
    }
}

/// What the plugin host's counters (ui, cards) moving since `seen` ask of the app: (repaint, reload the cards cache).
pub(super) fn plugin_changes(seen: (u64, u64), now: (u64, u64)) -> (bool, bool) {
    (now.0 != seen.0, now.1 != seen.1)
}

impl Moe {
    /// Runs what plugins asked for and repaints when their UI changed.
    pub(super) fn pump_plugins(&mut self, cx: &mut Context<Self>) {
        if self.pump_toasts() {
            cx.notify();
        }
        for c in self.host.plugins.take_commands() {
            tracing::info!(?c, "plugin command");
            match c {
                moe_plugins::Command::Send { session, text } => {
                    if self.host.sessions.iter().any(|s| s.id == session && !s.running) {
                        self.send_user(session, text, vec![], cx);
                    } else {
                        tracing::warn!(session, "plugin send dropped: no such idle session");
                    }
                }
                moe_plugins::Command::Copy(t) => cx.write_to_clipboard(ClipboardItem::new_string(t)),
                moe_plugins::Command::Open(p) => {
                    if let Err(e) = moe_ui::platform::platform(cx).open_path(std::ffi::OsStr::new(&p)) {
                        tracing::warn!(path = %p, error = %e, "open failed");
                    }
                }
                moe_plugins::Command::OpenView { plugin, id } => {
                    if let Some(sid) = self.host.current {
                        self.show_plugin_view(sid, plugin, id, cx);
                    }
                }
            }
        }
        // The session rows are read before the first frame (`Moe::new`) and plugins load in the background (card #319):
        // the splash only holds for a beat, never for wasm compilation. Bands, panels and menus appear when a plugin is up.
        if self.booting && self.boot_started.elapsed() > Duration::from_millis(900) {
            tracing::info!(ms = self.boot_started.elapsed().as_millis() as u64, "startup screen done");
            self.booting = false;
            cx.notify();
        }
        let (v, cv) = {
            let s = self.host.plugins.shared.lock().unwrap();
            (s.version, s.cards_version)
        };
        let (repaint, reload) = plugin_changes((self.host.plugin_version, self.host.plugin_cards_version), (v, cv));
        (self.host.plugin_version, self.host.plugin_cards_version) = (v, cv);
        // Busy toggles and band changes only repaint; the cards cache reloads when a plugin changed cards.
        if reload {
            self.refresh_cards_cache();
        }
        if repaint || reload {
            cx.notify();
        }
        if self.host.settings_refreshed.elapsed() >= crate::store::SETTING_TTL {
            self.refresh_settings(cx);
        }
        // Poll Claude plan usage limits on startup and every 3 minutes in the background.
        if self.host.limits_fetched.is_none_or(|t| t.elapsed() >= Duration::from_secs(180)) {
            self.refresh_claude_limits(cx);
        }
    }

    pub fn refresh_claude_limits(&mut self, cx: &mut Context<Self>) {
        if self.host.limits_in_flight {
            return;
        }
        self.host.limits_in_flight = true;
        self.host.limits_fetched = Some(Instant::now());
        let profiles = self.host.agent_profiles.clone();
        cx.spawn(async move |this, cx| {
            let (fetched_claude, fetched_codex, fetched_agy, extra_limits, idle_on) = cx
                .background_executor()
                .spawn(async move {
                    let mut extra: Vec<((AgentKind, Option<String>), crate::limits::PlanLimits)> = vec![];
                    for prof in &profiles {
                        let Some(kind) = prof.agent_kind() else { continue };
                        let lim = match kind {
                            AgentKind::Claude => crate::limits::fetch_claude_limits_in(Some(&prof.config_dir)),
                            AgentKind::Codex => crate::limits::fetch_codex_limits_in(Some(&prof.config_dir)),
                            AgentKind::Agy => None,
                        };
                        if let Some(lim) = lim {
                            extra.push(((kind, Some(prof.id.clone())), lim));
                        }
                    }
                    (
                        crate::limits::fetch_claude_limits(),
                        crate::limits::fetch_codex_limits(),
                        crate::limits::fetch_agy_limits(),
                        extra,
                        crate::session::idle_compaction_enabled(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.host.limits_in_flight = false;
                let mut changed = this.idle_compaction_enabled != idle_on;
                this.idle_compaction_enabled = idle_on;
                let mut hit_profiles: Vec<(AgentKind, Option<String>)> = vec![];
                let mut free_profiles: Vec<(AgentKind, Option<String>)> = vec![];
                let now = super::sleep::now_secs();
                if let Some(lim) = fetched_codex
                    && !this.limits_for(AgentKind::Codex, None).is_some_and(|l| l.live_codex)
                {
                    if lim.confirms_free(true, now) {
                        free_profiles.push((AgentKind::Codex, None));
                    }
                    this.host.profile_limits.insert((AgentKind::Codex, None), lim);
                    changed = true;
                }
                if let Some(lim) = fetched_agy {
                    let hit_5h = lim.five_hour_hit();
                    this.host.profile_limits.insert((AgentKind::Agy, None), lim);
                    if hit_5h {
                        hit_profiles.push((AgentKind::Agy, None));
                    }
                    changed = true;
                }
                if let Some(lim) = fetched_claude {
                    let hit_5h = lim.five_hour_hit();
                    if lim.confirms_free(false, now) {
                        free_profiles.push((AgentKind::Claude, None));
                    }
                    this.host.profile_limits.insert((AgentKind::Claude, None), lim);
                    if hit_5h {
                        hit_profiles.push((AgentKind::Claude, None));
                    }
                    changed = true;
                }
                for ((kind, pid), lim) in extra_limits {
                    if kind == AgentKind::Codex && this.limits_for(kind, pid.as_deref()).is_some_and(|l| l.live_codex) {
                        continue;
                    }
                    let hit_5h = kind == AgentKind::Claude
                        && lim.five_hour_hit();
                    if kind != AgentKind::Agy && lim.confirms_free(kind == AgentKind::Codex, now) {
                        free_profiles.push((kind, pid.clone()));
                    }
                    this.host.profile_limits.insert((kind, pid.clone()), lim);
                    if hit_5h {
                        hit_profiles.push((kind, pid));
                    }
                    changed = true;
                }
                for (kind, pid) in hit_profiles {
                    this.quota_hit(kind, pid.as_deref(), cx);
                }
                for (kind, pid) in free_profiles {
                    this.quota_free_seen(kind, pid.as_deref(), cx);
                }
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Reads the board once (cards plus batched events, frames, blockers, council), rebuilds every
    /// cache from it and returns the fresh cards (urgent first, oldest first) for the steps that follow.
    pub fn refresh_cards_cache(&mut self) -> Vec<moe_db::Card> {
        self.refresh_board().0
    }

    /// Like `refresh_cards_cache`, with the report revisions the same read loaded.
    pub fn refresh_board(&mut self) -> (Vec<moe_db::Card>, crate::orchestra::Revs) {
        let snap = super::load_board_snapshot();
        self.apply_board_snapshot(snap)
    }

    /// Installs `snap` in the caches; the card list comes back so callers need not read it again.
    pub(crate) fn apply_board_snapshot(&mut self, snap: super::BoardSnapshot) -> (Vec<moe_db::Card>, crate::orchestra::Revs) {
        let super::BoardSnapshot { cards, meta, council, revs, personas } = snap;
        // One change set: the cards that differ from the cache go to the board's followers, a vanished card asks them to resync.
        if self.hub.board_watched() {
            for c in cards.iter().filter(|c| self.host.cards_by_id.get(&c.id) != Some(c)) {
                self.publish_card(c);
            }
            let ids: std::collections::HashSet<i64> = cards.iter().map(|c| c.id).collect();
            if self.host.cards_by_id.keys().any(|id| !ids.contains(id)) {
                self.hub.board_resync();
            }
        }
        self.host.personas_by_card = Arc::new(personas);
        self.host.cards_by_id = Arc::new(cards.iter().map(|c| (c.id, c.clone())).collect());
        self.host.cards_sorted = Arc::new(super::cache::sorted_cards(cards.iter().cloned()));
        // Built here, not per row per frame.
        let flags = cards.iter().map(|c| {
            let back = meta.get(&c.id).is_some_and(|m| m.sent_back);
            let reviewing = self.host.sessions.iter().any(|r| r.role == "reviewer" && r.card_id == Some(c.id) && !r.archived);
            (c.id, (back, reviewing))
        });
        self.host.card_flags = Arc::new(flags.collect());
        self.host.card_meta = Arc::new(meta);
        self.host.council_cache = Arc::new(council);
        (cards, revs)
    }

    /// Opens the worker session for card `#id`, or its project board if no worker session exists.
    pub fn open_card_ref(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(card) = self.host.cards_by_id.get(&id).cloned() else { return };
        if let Some(wid) = card
            .session_key
            .as_ref()
            .and_then(|k| self.host.sessions.iter().find(|s| &s.key == k && !s.archived))
            .or_else(|| self.host.sessions.iter().find(|s| s.card_id == Some(id) && !s.archived))
            .map(|s| s.id)
        {
            self.board = None;
            self.select(wid, cx);
            return;
        }
        let proj = PathBuf::from(&card.project);
        if proj.is_dir() {
            self.open_board(proj, cx);
        }
    }

    /// A click on something a plugin drew.
    /// A press on the agent's own plugin band (Claude Code mods), sent back to its engine.
    pub fn agent_ui_press(&self, plugin: &str, handle: u64) {
        let Some(s) = self.cur() else { return };
        if let (Some(c), Some(a)) = (&s.client, &s.acp_id) {
            tracing::info!(plugin, handle, "agent band press");
            c.notify("_moe/ui_press", serde_json::json!({"sessionId": a, "plugin": plugin, "handle": handle}));
        }
    }

    pub fn plugin_action(&self, plugin: &str, action: String) {
        self.host.plugins.action(plugin, action, self.cur().map(wit_session));
    }

    /// Turns a plugin on/off and restarts the plugin host so it takes effect.
    pub fn set_plugin_enabled(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        tracing::info!(plugin = name, on, "plugin toggled");
        self.host.plugin_overrides.insert(name.to_string(), on);
        // Turning a plugin on is the approval of the permissions its card lists.
        if on && let Some(m) = self.host.plugins.plugins().into_iter().find(|m| m.name == name) {
            self.host.plugin_approved.insert(name.to_string(), m.permissions);
        }
        self.save_settings();
        self.host.plugins = moe_plugins::Host::start(&builtin_plugins_dir(), &moe_plugins::plugins_dir(), &self.host.plugin_overrides, &self.host.plugin_approved, self.i18n.lang.code());
        self.toasts.retain_app();
        self.host.plugin_version = u64::MAX;
        self.host.plugin_cards_version = u64::MAX;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::plugin_changes;

    #[test]
    fn a_busy_toggle_repaints_but_does_not_reload_cards() {
        // The host's ui version moved (busy mark, band), its cards version did not.
        assert_eq!(plugin_changes((3, 7), (4, 7)), (true, false));
        assert_eq!(plugin_changes((3, 7), (3, 7)), (false, false));
        // A plugin command that changed cards reloads them.
        assert_eq!(plugin_changes((3, 7), (3, 8)), (false, true));
    }
}
