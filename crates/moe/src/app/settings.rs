
use gpui::{Context, Window};
use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_i18n::{I18n, Lang};

use crate::settings::Settings;
use super::*;

impl Moe {
    pub fn save_settings(&self) {
        crate::push::configure(self.push_url.as_deref());
        Settings {
            lang: Some(self.i18n.lang.code().into()),
            agent: Some(self.agent.code().into()),
            cwd: Some(self.cwd.clone()),
            level: Some(self.level.code().into()),
            projects: self.host.projects.clone(),
            plugins: self.host.plugin_overrides.clone(),
            plugin_approved: self.host.plugin_approved.clone(),
            thinking: Some(self.thinking_expanded),
            thinking_display: Some(self.thinking_display.clone()),
            perm_mode: Some(self.new_perm_mode.clone()),
            inspector: Some(self.inspector_open),
            sidebar: Some(self.sidebar_open),
            notifications: Some(self.notifications),
            names: self.host.project_names.clone(),
            icons: self.host.custom_icons.clone(),
            feat_blast_radius: Some(self.feat_blast_radius),
            start_figcraft: Some(self.start_figcraft),
            design_thumb_h: self.design_thumb_h,
            limit_mode: Some(self.host.limit_mode.code().into()),
            auto_archive: Some(self.auto_archive),
            io_warning: Some(self.io_warning),
            appearance: Some(self.appearance.clone()),
            collapsed: { let mut c: Vec<_> = self.collapsed.iter().cloned().collect(); c.sort(); c },
            push_url: self.push_url.clone(),
            keep_awake: Some(self.host.keep_awake_mode),
        }
        .save();
    }

    pub fn set_keep_awake_mode(&mut self, mode: crate::keep_awake::KeepAwakeMode, cx: &mut Context<Self>) {
        tracing::info!(mode = mode.code(), "keep awake mode");
        self.host.keep_awake_mode = mode;
        self.save_settings();
        self.keep_awake_tick();
        cx.notify();
    }

    /// Holds or drops the keep-awake guard for the mode and the agents working now (run on the leases tick).
    pub fn keep_awake_tick(&mut self) {
        use crate::keep_awake::want_awake;
        let working = self.keep_awake_working();
        let now = std::time::Instant::now();
        if working > 0 {
            self.host.keep_awake_quiet_since = None;
        } else if self.host.keep_awake_quiet_since.is_none() {
            self.host.keep_awake_quiet_since = Some(now);
        }
        self.host.keep_awake_count = working;
        let want = want_awake(self.host.keep_awake_mode, working, self.host.keep_awake_quiet_since, now);
        match (want, self.host.keep_awake.is_some()) {
            (true, false) => match crate::platform::KeepAwake::start() {
                Ok(guard) => {
                    tracing::info!(mode = self.host.keep_awake_mode.code(), working, "keep awake on");
                    self.host.keep_awake = Some(guard);
                    self.host.keep_awake_failed = false;
                }
                Err(e) => {
                    if !self.host.keep_awake_failed {
                        tracing::warn!(error = %e, "keep awake failed");
                    }
                    self.host.keep_awake_failed = true;
                }
            },
            (false, false) => self.host.keep_awake_failed = false,
            (false, true) => {
                tracing::info!(mode = self.host.keep_awake_mode.code(), working, "keep awake off");
                self.host.keep_awake = None;
            }
            _ => {}
        }
    }

    /// Agents really working (a turn in flight or woken by a background task) plus gate/integrate runs.
    /// Sleeping agents (plan limit) and agents waiting on the user (permission or question) don't count.
    fn keep_awake_working(&self) -> usize {
        let agents = self
            .host.sessions
            .iter()
            .filter(|s| !s.archived && s.working() && !self.is_asleep(s) && !s.t.items.iter().any(|it| matches!(it, Item::Permission(p) if p.answer.is_none())))
            .count();
        agents + crate::orchestra::gates_running()
    }

    pub fn set_perm_mode(&mut self, mode: String, cx: &mut Context<Self>) {
        tracing::info!(%mode, "permission mode");
        if let Some(s) = self.host.current.and_then(|id| self.host.sessions.iter_mut().find(|s| s.id == id)) {
            s.perm_mode.clone_from(&mode);
            s.choice_dirty = true;
            // Takes effect now, not on the next message: answer what is already waiting.
            let pending: Vec<usize> = s.t.items.iter().enumerate().filter_map(|(i, it)| matches!(it, Item::Permission(p) if p.answer.is_none()).then_some(i)).collect();
            for i in pending {
                auto_answer(s, i);
            }
        }
        self.new_perm_mode = mode;
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.inspector_open = !self.inspector_open;
        self.inspector_anim += 1;
        self.save_settings();
        cx.notify();
    }

    /// Model/effort from the composer's picker: for the open session (sent with its next
    /// prompt) or for the next new one.
    pub fn set_choice(&mut self, model: Option<String>, effort: Option<String>, cx: &mut Context<Self>) {
        tracing::info!(?model, ?effort, "model picked");
        if let Some(s) = self.host.current.and_then(|id| self.host.sessions.iter_mut().find(|s| s.id == id)) {
            // Efforts depend on the model: drop one the new model does not offer.
            let keep = effort.filter(|e| model.as_ref().or(s.model.as_ref()).and_then(|m| s.models.iter().find(|x| &x.id == m)).is_none_or(|m| m.efforts.contains(e)));
            s.model = model;
            s.effort = keep;
            s.choice_dirty = true;
            if s.agent == AgentKind::Agy {
                let sid = s.id;
                self.save(sid);
            }
        } else {
            self.new_model = model;
            self.new_effort = effort;
        }
        cx.notify();
    }

    /// Settings (⌘,) as a dialog over the main window, like Claude's.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::{ParentElement as _, Styled as _};
        use gpui::component::WindowExt as _;
        if window.has_active_dialog(cx) {
            return;
        }
        let main = cx.entity();
        let view = cx.new(|cx| crate::settings_window::SettingsWindow::new(main, window.window_handle(), window, cx));
        tracing::info!("settings opened");
        let bg = crate::theme::Pal::of(cx).content;
        // Solid + full-bleed (p_0 + overflow_hidden, no top title bar) so the Settings sidebar runs
        // edge-to-edge top-to-bottom like macOS System Settings; the × close button stays top-right.
        window.open_dialog(cx, move |d, _, _| {
            d.bg(bg)
                .p_0()
                .overflow_hidden()
                .w(crate::theme::z(820.))
                .child(gpui::div().h(crate::theme::z(580.)).child(view.clone()))
        });
    }

    pub fn toggle_lang(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_lang(self.i18n.lang.toggle(), window, cx);
    }

    pub fn set_lang(&mut self, lang: Lang, _window: &mut Window, cx: &mut Context<Self>) {
        self.i18n = I18n::new(lang);
        self.host.plugins.set_lang(lang.code());
        cx.set_menus(crate::menus(&self.i18n));
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        self.sidebar_anim += 1;
        self.save_settings();
        cx.notify();
    }

    pub fn set_level(&mut self, level: Level, cx: &mut Context<Self>) {
        self.level = level;
        if let Some(id) = self.host.current
            && let Some(s) = self.session_mut(id)
        {
            s.level = level;
        }
        self.save_settings();
        cx.notify();
    }

    pub fn set_agent(&mut self, agent: AgentKind, cx: &mut Context<Self>) {
        self.agent = agent;
        let models = self.models_for(agent);
        // Also switch an unstarted current session so picking an engine before turn 1 works live.
        if let Some(id) = self.host.current
            && let Some(s) = self.session_mut(id)
            && s.client.is_none()
            && s.acp_id.is_none()
            && !s.running
            && s.t.usage.turns == 0
        {
            s.agent = agent;
            s.models = models;
            s.model = None;
            s.effort = None;
            self.save(id);
        }
        self.save_settings();
        cx.notify();
    }
}
