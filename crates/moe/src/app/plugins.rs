use std::time::Duration;

use gpui::{ClipboardItem, Context};

use super::*;



impl Moe {
    /// Reads the plugin host's shared UI state under its lock: the one door the views use for bands, panels, views
    /// and load state, so they name no `Host` (ADR 0055, card #484).
    pub fn with_plugin_shared<R>(&self, f: impl FnOnce(&moe_plugins::Shared) -> R) -> R {
        f(&self.door_plugin_shared().lock().unwrap())
    }

    /// Plugins with work in flight.
    pub fn busy_plugins(&self) -> std::collections::HashSet<String> {
        self.door_busy_plugins()
    }

    /// True while `plugin` has work in flight.
    pub fn plugin_is_busy(&self, plugin: &str) -> bool {
        self.door_plugin_is_busy(plugin)
    }

    /// The MCP servers plugins declare (JSON, as the plugin host reports them).
    pub fn plugin_mcp_servers(&self) -> Vec<serde_json::Value> {
        self.door_plugin_mcp_servers()
    }

    /// Takes the notification changes plugins queued since the last call.
    pub(crate) fn take_plugin_notes(&self) -> Vec<moe_plugins::NoteOp> {
        self.door_take_plugin_notes()
    }

    /// Runs what plugins asked for and repaints when their UI changed.
    pub(super) fn pump_plugins(&mut self, cx: &mut Context<Self>) {
        if self.pump_toasts() {
            cx.notify();
        }
        let tick = self.door_plugin_tick();
        for c in tick.commands {
            tracing::info!(?c, "plugin command");
            match c {
                moe_plugins::Command::Send { session, text } => {
                    if self.door_plugin_send_ok(session) {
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
                    if let Some(sid) = self.door_current_id() {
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
        // Busy toggles and band changes only repaint; the cards cache reloads when a plugin changed cards.
        if tick.reload_cards {
            self.refresh_cards_cache();
        }
        if tick.repaint {
            self.sync_plugin_mirror();
        }
        if tick.repaint || tick.reload_cards {
            cx.notify();
        }
        if self.door_settings_stale() {
            self.refresh_settings();
        }
        // Poll Claude plan usage limits on startup and every 3 minutes in the background.
        if self.door_limits_due() {
            self.refresh_claude_limits(cx);
        }
    }

    pub fn refresh_claude_limits(&mut self, cx: &mut Context<Self>) {
        let Some(profiles) = self.door_limits_begin() else { return };
        cx.spawn(async move |this, cx| {
            let (fetched, idle_on) = cx.background_executor().spawn(async move { (moe_host::board::fetch_limits(&profiles), moe_host::session::idle_compaction_enabled()) }).await;
            let _ = this.update(cx, |this, cx| {
                let mut changed = this.idle_compaction_enabled != idle_on;
                this.idle_compaction_enabled = idle_on;
                let applied = this.door_apply_limits(fetched, super::sleep::now_secs());
                changed |= applied.changed;
                for (kind, pid) in applied.hit {
                    this.quota_hit(kind, pid.as_deref(), cx);
                }
                for (kind, pid) in applied.free {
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
    pub fn refresh_board(&mut self) -> (Vec<moe_db::Card>, moe_host::orchestra::Revs) {
        let snap = moe_host::board::load_board_snapshot();
        self.apply_board_snapshot(snap)
    }

    /// Installs `snap` in the caches; the card list comes back so callers need not read it again.
    pub(crate) fn apply_board_snapshot(&mut self, snap: moe_host::board::BoardSnapshot) -> (Vec<moe_db::Card>, moe_host::orchestra::Revs) {
        // One change set: the cards that differ from the cache go to the board's followers, a vanished card asks them to resync.
        let applied = self.door_apply_board_snapshot(snap, self.hub.board_watched());
        for c in &applied.changed {
            self.publish_card(c);
        }
        if applied.resync {
            self.hub.board_resync();
        }
        (applied.cards, applied.revs)
    }

    /// Opens the worker session for card `#id`, or its project board if no worker session exists.
    pub fn open_card_ref(&mut self, id: i64, cx: &mut Context<Self>) {
        let target = self.door_card_target(id);
        cx.spawn(async move |this, cx| {
            let Some(target) = target.await else { return };
            this.update(cx, |this, cx| match target {
                moe_host::plugin_glue::CardTarget::Session(wid) => this.select(wid, cx),
                moe_host::plugin_glue::CardTarget::Board(proj) => this.open_board(proj, cx),
                moe_host::plugin_glue::CardTarget::Nothing => {}
            })
            .ok();
        })
        .detach();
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
        self.door_plugin_action(plugin, action);
    }

    /// Turns a plugin on/off and restarts the plugin host so it takes effect.
    pub fn set_plugin_enabled(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        self.door_set_plugin_enabled(name, on, self.i18n.lang.code());
        self.sync_plugin_mirror_later(cx);
        self.save_settings();
        self.toasts.retain_app();
        cx.notify();
    }
}
