
use gpui::{Context, Window};
use moe_acp::AgentKind;
use moe_core::Level;
use moe_i18n::{I18n, Lang};

use moe_host::settings::Settings;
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
            progress_in_header: Some(self.toasts.header()),
            auto_continue: Some(self.host.auto_continue),
            appearance: Some(self.appearance.clone()),
            collapsed: { let mut c: Vec<_> = self.collapsed.iter().cloned().collect(); c.sort(); c },
            push_url: self.push_url.clone(),
            keep_awake: Some(self.host.keep_awake_mode),
        }
        .save();
    }

    pub fn set_keep_awake_mode(&mut self, mode: moe_host::keep_awake::KeepAwakeMode, cx: &mut Context<Self>) {
        tracing::info!(mode = mode.code(), "keep awake mode");
        self.host.keep_awake_mode = mode;
        self.sync_mirror();
        self.save_settings();
        self.keep_awake_tick();
        cx.notify();
    }

    /// Holds or drops the keep-awake guard for the mode and the agents working now (run on the leases tick).
    pub fn keep_awake_tick(&mut self) {
        self.host.keep_awake_tick();
    }

    pub fn set_perm_mode(&mut self, mode: String, cx: &mut Context<Self>) {
        tracing::info!(%mode, "permission mode");
        self.host.set_perm_mode(&mode);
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
        if let Some(save) = self.host.set_choice(&model, &effort) {
            if let Some(sid) = save {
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
        self.host.set_level(level);
        self.save_settings();
        cx.notify();
    }

    pub fn set_agent(&mut self, agent: AgentKind, cx: &mut Context<Self>) {
        self.agent = agent;
        let models = self.models_for(agent);
        if let Some(id) = self.host.set_agent_unstarted(agent, models) {
            self.save(id);
        }
        self.save_settings();
        cx.notify();
    }
}
