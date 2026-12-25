
use gpui::{Context, Window};
use moe_acp::AgentKind;
use moe_core::Level;
use moe_i18n::{I18n, Lang};

use moe_host::settings::Settings;
use super::*;

impl Moe {
    pub fn save_settings(&self) {
        crate::push::configure(self.push_url.as_deref());
        // The Host's half of the settings is read where it lives (on the actor), after every change posted before this one: the UI
        // thread hands over its own half, owned, and does not wait (card #507).
        let (lang, agent, cwd, level) = (self.i18n.lang.code().to_string(), self.agent.code().to_string(), self.cwd.clone(), self.level.code().to_string());
        let (thinking, perm_mode) = (self.thinking_expanded, self.new_perm_mode.clone());
        let (inspector, sidebar, notifications) = (self.inspector_open, self.sidebar_open, self.notifications);
        let (feat_blast_radius, start_figcraft, design_thumb_h) = (self.blast_radius.load(std::sync::atomic::Ordering::Relaxed), self.start_figcraft, self.design_thumb_h);
        let (auto_archive, io_warning, progress_in_header) = (self.auto_archive, self.io_warning, self.toasts.header());
        self.door_set_auto_archive(auto_archive);
        let (appearance, push_url) = (self.appearance.clone(), self.push_url.clone());
        // Card #855: the full tasks line is written only once it is on; the compact default leaves the file as it was.
        let tasks_full = self.ui.tasks_full.then_some(true);
        let chat_style = self.ui.style.to_setting();
        // Card #771: written only once it is on, so a settings file of someone who never touched it stays byte-for-byte the same.
        let group_column = self.ui.group_column.then_some(true);
        let paused_folded = self.ui.paused_folded.then_some(true);
        let collapsed = {
            let mut c: Vec<_> = self.collapsed.iter().cloned().collect();
            c.sort();
            c
        };
        self.door_save_settings(move |h| Settings {
            lang: Some(lang),
            agent: Some(agent),
            cwd: Some(cwd),
            level: Some(level),
            projects: h.projects,
            plugins: h.plugins,
            plugin_approved: h.plugin_approved,
            thinking: Some(thinking),
            thinking_display: Some(h.thinking_display),
            perm_mode: Some(perm_mode),
            inspector: Some(inspector),
            sidebar: Some(sidebar),
            notifications: Some(notifications),
            names: h.names,
            icons: h.icons,
            feat_blast_radius: Some(feat_blast_radius),
            start_figcraft: Some(start_figcraft),
            design_thumb_h,
            limit_mode: Some(h.limit_mode.code().into()),
            auto_archive: Some(auto_archive),
            io_warning: Some(io_warning),
            progress_in_header: Some(progress_in_header),
            auto_continue: Some(h.auto_continue),
            appearance: Some(appearance),
            collapsed,
            push_url,
            keep_awake: Some(h.keep_awake),
            sidebar_layout: h.sidebar_layout,
            tasks_full,
            chat_style,
            group_column,
            paused_folded,
        });
    }

    /// How thinking shows, as the Host published it.
    pub fn thinking_display(&self) -> &str {
        &self.snap.thinking_display
    }

    /// The window's choice of how thinking shows: the Host keeps it for the next connect and the saved settings (card #514).
    pub fn set_thinking_display(&mut self, value: String) {
        self.door_set_thinking_display(value);
        self.save_settings();
    }

    pub fn set_keep_awake_mode(&mut self, mode: moe_host::keep_awake::KeepAwakeMode, cx: &mut Context<Self>) {
        tracing::info!(mode = mode.code(), "keep awake mode");
        self.door_set_keep_awake_mode(mode);
        self.sync_mirror_later(cx);
        self.save_settings();
        self.keep_awake_tick();
        cx.notify();
    }

    /// Holds or drops the keep-awake guard for the mode and the agents working now (run on the leases tick).
    pub fn keep_awake_tick(&mut self) {
        self.door_keep_awake_tick();
    }

    pub fn set_perm_mode(&mut self, mode: String, cx: &mut Context<Self>) {
        tracing::info!(%mode, "permission mode");
        self.door_set_perm_mode(&mode);
        self.new_perm_mode = mode;
        self.door_new_session_defaults();
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        // In a group chat the right side is the members list (card #647).
        if self.current_id().is_some_and(|id| self.is_group_chat(id)) {
            self.members_open = !self.members_open;
            cx.notify();
            return;
        }
        self.inspector_open = !self.inspector_open;
        self.inspector_anim += 1;
        self.save_settings();
        cx.notify();
    }

    /// Model/effort from the composer's picker: for the open session (sent with its next
    /// prompt) or for the next new one.
    pub fn set_choice(&mut self, model: Option<String>, effort: Option<String>, cx: &mut Context<Self>) {
        tracing::info!(?model, ?effort, "model picked");
        // The Host decides whether it is for the open session or the next new one, and saves the session itself.
        let chosen = self.door_set_choice(model.clone(), effort.clone());
        cx.spawn(async move |this, cx| {
            let Some(for_session) = chosen.await else { return };
            this.update(cx, |this, cx| {
                if for_session.is_none() {
                    this.new_model = model;
                    this.new_effort = effort;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Settings (⌘,): a large rounded panel over the app with the title and a ×; ⌘, again or Esc closes it (card #684).
    /// It enters and leaves through `open_dialog_with`, so Reduce motion opens it without the slide.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::{ParentElement as _, Styled as _};
        use gpui::component::WindowExt as _;
        if self.settings_view.as_ref().is_some_and(|w| w.upgrade().is_some()) && window.has_active_dialog(cx) {
            tracing::info!("settings closed (⌘,)");
            self.settings_view = None;
            window.close_dialog(cx);
            return;
        }
        if window.has_active_dialog(cx) {
            return;
        }
        let main = cx.entity();
        let view = cx.new(|cx| moe_ui::settings::SettingsView::new(main, window.window_handle(), window, cx));
        self.settings_view = Some(view.downgrade());
        // The CLIs, the accounts and the stored picks are read off the UI thread; the panel opens at once and fills in.
        self.ss_probe(cx);
        tracing::info!("settings opened");
        let bg = crate::theme::Pal::of(cx).content;
        // Solid (the theme background is transparent so the window blur shows behind the sidebar), no padding: the navigation runs
        // edge to edge under the title row, which the panel draws itself (card #740: the dialog's own title sat outside a panel with
        // no padding).
        crate::view::open_dialog_with(window, cx, move |d, _, cx| {
            d.bg(bg)
                .p_0()
                .overflow_hidden()
                .rounded(crate::theme::z(moe_ui::scale::RAD_LG))
                .w(crate::theme::z(940.))
                .child(crate::view::dialog_body(gpui::div().h(crate::theme::z(600.)).child(view.clone()), cx))
        });
    }

    /// Opens Settings (if it is not open) on page `page_ix` of the panel's order (card #749: the composer's machine picker goes to Connections).
    pub fn open_settings_page(&mut self, page_ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_view.as_ref().and_then(gpui::WeakEntity::upgrade).is_none() {
            self.open_settings(window, cx);
        }
        if let Some(view) = self.settings_view.as_ref().and_then(gpui::WeakEntity::upgrade) {
            let state = view.read(cx).state.clone();
            state.update(cx, |s, cx| s.set_selected_index(gpui::component::setting::SelectIndex { page_ix, group_ix: None }, cx));
        }
    }

    pub fn toggle_lang(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_lang(self.i18n.lang.toggle(), window, cx);
    }

    pub fn set_lang(&mut self, lang: Lang, _window: &mut Window, cx: &mut Context<Self>) {
        self.i18n = I18n::new(lang);
        self.door_plugins_set_lang(lang.code());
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
        self.door_new_session_defaults();
        self.door_set_level(level);
        self.save_settings();
        cx.notify();
    }

    pub fn set_agent(&mut self, agent: AgentKind, cx: &mut Context<Self>) {
        self.agent = agent;
        self.door_new_session_defaults();
        let models = self.models_for(agent);
        // The Host changes the session that has not started and saves it (posted; it needs no answer).
        self.door_set_agent_unstarted(agent, models);
        self.save_settings();
        cx.notify();
    }
}

impl Moe {
    /// The listener controller of this app: the store's devices, the in-process hub every client shares, the real macOS prompt, and the
    /// default port. `Err` when the device store did not open (the section then says so and offers nothing).
    pub(crate) fn remote(&self) -> Result<Arc<moe_daemon::remote::Remote>, String> {
        self.remote
            .get_or_init(|| {
                let db = moe_db::Db::open_default().map_err(|e| format!("the device store did not open: {e}"))?;
                let auth = moe_daemon::auth::Auth::new(db, moe_daemon::auth::system_clock(), moe_daemon::auth::AuthConfig::default(), Some(moe_daemon::cli::audit_file(&moe_db::data_dir())));
                let host = self.host_handle();
                let roots = moe_daemon::remote::roots_of(&host);
                // Available in release too: the token lives in the Keychain (#542, ADR 0091) and the browser path is closed by default (#543, ADR 0101).
                Ok(moe_daemon::remote::Remote::new(auth, self.hub.clone(), roots, moe_daemon::service::DEFAULT_LISTEN_PORT, Arc::new(crate::local_auth::NativeAuth), true))
            })
            .clone()
    }
}

