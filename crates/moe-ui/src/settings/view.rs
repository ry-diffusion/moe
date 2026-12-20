//! The Settings panel's view (card #698): the library's `Settings` with the three sections, over the shell `V`. It draws again only when
//! what the panel shows changed ([`ShellReads::settings_stamp`]), not on every notification of the main window (streaming, terminal ticks).

use gpui::component::setting::{SelectIndex, SettingItem, SettingSection, Settings, SettingsState};
use gpui::{div, prelude::*, px, AnyWindowHandle, Context, Entity, IntoElement, Render, Subscription, Window};

use super::permissions::{permissions_page, Edit};
use super::rules::{rules_page, Rules};
use super::{general, NativeRow};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::Pal;

/// The panel's title row (card #740).
pub const TITLE_H: f32 = 44.;

pub struct SettingsView<V: ShellReads + ShellActions> {
    main: Entity<V>,
    main_window: AnyWindowHandle,
    /// The Rules page: the editor and the drafts.
    pub(crate) rules: Rules,
    /// The Permissions page: the rule being edited.
    pub(crate) perm_edit: Option<Edit>,
    last_stamp: Option<u64>,
    /// The panel's page and search, kept here so the search can be driven from outside (card #684).
    pub state: Entity<SettingsState>,
    _sub: Subscription,
    _sub_focus: Subscription,
    _sub_state: Subscription,
}

impl<V: ShellReads + ShellActions> SettingsView<V> {
    pub fn new(main: Entity<V>, main_window: AnyWindowHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // NOTE: the shell holds an exclusive lease on `main` while it opens the panel, so never read it synchronously in here.
        let _sub = cx.observe(&main, |this, main, cx| {
            let stamp = main.read(cx).settings_stamp();
            if this.last_stamp != Some(stamp) {
                this.last_stamp = Some(stamp);
                this.main.clone().update(cx, V::settings_seen);
                cx.notify();
            }
        });
        // ADR 0018: `claude auth login`/`codex login` run in an external terminal, so look at the accounts again whenever the window
        // comes back to the foreground.
        let _sub_focus = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.main.clone().update(cx, V::settings_probe);
            }
        });
        let state = cx.new(|cx| SettingsState::new(window, cx));
        // The page and the search live in `state`, outside this view: redraw when they change.
        let _sub_state = cx.observe(&state, |_, _, cx| cx.notify());
        Self { main, main_window, rules: Rules::default(), perm_edit: None, last_stamp: None, state, _sub, _sub_focus, _sub_state }
    }

    pub(crate) fn main(&self) -> &Entity<V> {
        &self.main
    }

    /// A row only the desktop serves: the shell's, or a disabled line with a warning where there is none.
    fn native(&self, row: NativeRow, window: &mut Window, cx: &mut Context<Self>, p: Pal) -> SettingItem {
        if self.main.read(cx).settings_native() {
            return self.main.clone().update(cx, |m, cx| m.settings_native_item(row, window, cx));
        }
        let i = self.main.read(cx).i18n();
        let (title, hint) = match row {
            NativeRow::Push => (i.t("set-push"), i.t("set-push-hint")),
            NativeRow::Remote => (i.t("set-remote"), i.t("set-remote-hint")),
            NativeRow::Connect => (i.t("set-connect"), String::new()),
        };
        super::native_only_item(title, hint, i.t("set-native-only"), p)
    }
}

impl<V: ShellReads + ShellActions> Render for SettingsView<V> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        if self.last_stamp.is_none() {
            self.last_stamp = Some(self.main.read(cx).settings_stamp());
        }
        let (main, win) = (self.main.clone(), self.main_window);
        let rules = rules_page(self, p, window, cx);
        let perms = permissions_page(self, p, cx);
        let push = self.native(NativeRow::Push, window, cx, p);
        let remote = self.native(NativeRow::Remote, window, cx, p);
        // The remote client is debug-only and off until its security review passes (card #604).
        let connect = cfg!(debug_assertions).then(|| self.native(NativeRow::Connect, window, cx, p));
        let m = main.read(cx);
        let i = m.i18n();
        let connections = super::page(i.t("set-connections"))
            .icon(gpui::component::Icon::empty().path(moe_core::ph!("globe-simple")))
            .group(super::group().item(push).items(connect));
        // Remote is a page of its own (card #749): the switch, the paired devices, the browser's origins and the pairing panel.
        let remote = super::page(i.t("set-remote-page"))
            .icon(gpui::component::Icon::empty().path(moe_core::ph!("laptop")))
            .group(super::group().item(remote));
        let general = general::general_page(&main, win, p, cx);
        let work = general::work_page(&main, win, cx);
        let engines = super::engines::engines_page(&main, win, p, cx);
        let bots = super::bots::bots_page(&main, p, cx);
        let plugins = super::plugins::plugins_page(&main, p, cx);
        let advanced = super::advanced::advanced_page(&main, cx);

        let sidebar_style = gpui::StyleRefinement::default().bg(p.chrome).border_r_1().border_color(p.line).pt(px(14.)).pb(px(12.));
        let header_style = gpui::StyleRefinement::default().pt(px(14.)).pr(px(36.));
        // The title is the panel's own first row (card #740), inside the dialog's border and fill: the dialog draws no title of its own.
        let title = gpui::component::h_flex()
            .debug_selector(|| "settings-title".into())
            .flex_none()
            .h(px(TITLE_H))
            .px(px(16.))
            .border_b_1()
            .border_color(p.line)
            .text_size(px(15.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(i.t("set-title"));
        gpui::component::v_flex().debug_selector(|| "settings-panel".into()).size_full().bg(p.content).text_color(p.text).child(title).child(div().flex_1().min_h_0().child(
            Settings::new("settings")
                .sidebar_width(px(210.))
                .sidebar_style(&sidebar_style)
                .header_style(&header_style)
                .state(&self.state)
                .default_selected_index(SelectIndex { page_ix: 0, group_ix: None })
                .section(SettingSection::new(i.t("set-sec-app")).pages([general, work]))
                .section(SettingSection::new(i.t("set-sec-agents")).pages([engines, bots, rules, plugins]))
                .section(SettingSection::new(i.t("set-sec-access")).pages([remote, connections, perms]))
                // Last, so the everyday pages keep their places (card #740).
                .section(SettingSection::new(i.t("set-sec-advanced")).page(advanced)),
        ))
    }
}
