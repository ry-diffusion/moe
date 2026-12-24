//! The Settings panel's view (card #698): the panel's own navigation ([`super::nav`], card #815) beside the pages, which the library's
//! `Settings` draws, over the shell `V`. It draws again only when
//! what the panel shows changed ([`ShellReads::settings_stamp`]), not on every notification of the main window (streaming, terminal ticks).

use gpui::component::input::{InputEvent, InputState};
use gpui::component::setting::{SelectIndex, SettingItem, SettingSection, Settings, SettingsState};
use gpui::{div, prelude::*, px, AnyWindowHandle, Context, Entity, IntoElement, Render, Subscription, Window};

use super::nav::{nav, NavRow, NavSection};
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
    /// The Connections page: the project whose board on GitHub is being set up.
    pub(crate) github: Option<super::github::Form>,
    last_stamp: Option<u64>,
    /// The panel's page and search, kept here so the search can be driven from outside (card #684).
    pub state: Entity<SettingsState>,
    /// The search field of the navigation (card #815). What is typed goes to `state`, and a search set on `state` shows here.
    pub search: Entity<InputState>,
    _sub_search: Subscription,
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
        let search = cx.new(|cx| InputState::new(window, cx));
        let _sub_search = cx.subscribe_in(&search, window, |this, search, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                let q = search.read(cx).value();
                if this.state.read(cx).query(cx) != q {
                    this.state.update(cx, |s, cx| s.set_query(q, window, cx));
                }
            }
        });
        // The page and the search live in `state`, outside this view: redraw when they change, and show a search set from outside.
        let _sub_state = cx.observe_in(&state, window, |this, state, window, cx| {
            let q = state.read(cx).query(cx);
            if this.search.read(cx).value() != q {
                this.search.update(cx, |s, cx| s.set_value(q, window, cx));
            }
            cx.notify();
        });
        Self { main, main_window, rules: Rules::default(), perm_edit: None, github: None, last_stamp: None, state, search, _sub_search, _sub, _sub_focus, _sub_state }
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
            NativeRow::Machines => (i.t("set-machines"), i.t("set-machines-hint")),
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
        let machines = self.native(NativeRow::Machines, window, cx, p);
        let github = super::github::github_group(self, p, cx);
        let m = main.read(cx);
        let i = m.i18n();
        let connections = super::page(i.t("set-connections"))
            .icon(gpui::component::Icon::empty().path(moe_core::ph!("globe-simple")))
            .group(super::group().item(push).items(connect))
            .group(github);
        // Not part of Connections: these machines only run tasks (ADR 0124), while "Connect to another Moe" shows that Moe's sessions.
        let machines = super::page(i.t("set-machines-page"))
            .icon(gpui::component::Icon::empty().path(moe_core::ph!("terminal-window")))
            .group(super::group().item(machines));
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
        // The sections and their pages, in the order the library numbers them.
        let sections: Vec<(String, Vec<super::Page>)> = vec![
            (i.t("set-sec-app"), vec![general, work]),
            (i.t("set-sec-agents"), vec![engines, bots, rules, plugins]),
            (i.t("set-sec-access"), vec![remote, connections, machines, perms]),
            // Last, so the everyday pages keep their places (card #740).
            (i.t("set-sec-advanced"), vec![advanced]),
        ];
        let placeholder = i.t("set-search");
        if self.search.read(cx).presentation().placeholder() != &*placeholder {
            self.search.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
        }

        // The list shows the pages a search leaves, as the library does for the page it draws; with the page on display hidden, the
        // library moves to the first one left, and so does the row marked here.
        let query = self.state.read(cx).query(cx);
        let mut selected = self.state.read(cx).selected_index().page_ix;
        let (mut nav_sections, mut library, mut shown, mut ix) = (Vec::new(), Settings::new("settings"), Vec::new(), 0);
        for (heading, pages) in sections {
            let mut rows = Vec::new();
            let mut section = SettingSection::new(heading.clone());
            for page in pages {
                if page.matches(&query) {
                    shown.push(ix);
                    rows.push(NavRow { ix, title: page.title.clone(), icon: page.icon.clone() });
                }
                section = section.page(page.into_library());
                ix += 1;
            }
            if !rows.is_empty() {
                nav_sections.push(NavSection { heading: heading.into(), rows });
            }
            library = library.section(section);
        }
        if !shown.contains(&selected) {
            selected = shown.first().copied().unwrap_or(selected);
        }
        let state = self.state.clone();
        let pick = move |page_ix: usize, cx: &mut gpui::App| state.update(cx, |s, cx| s.set_selected_index(SelectIndex { page_ix, group_ix: None }, cx));
        let nav = div()
            .h_full()
            .flex_none()
            // Esc empties a search first; with none it goes on to close the panel.
            .on_action(cx.listener(|this, _: &gpui::component::input::Escape, window, cx| {
                if this.search.read(cx).value().is_empty() {
                    cx.propagate();
                    return;
                }
                this.search.update(cx, |s, cx| s.set_value("", window, cx));
                this.state.update(cx, |s, cx| s.set_query("", window, cx));
            }))
            .child(nav(&self.search, nav_sections, selected, pick, p, cx));

        // The library draws the page only: its own sidebar (the search box and a list with every group as a sub-item) has no width and
        // is not laid out (card #815).
        let no_sidebar = gpui::StyleRefinement::default().hidden();
        gpui::component::v_flex().debug_selector(|| "settings-panel".into()).size_full().bg(p.content).text_color(p.text).child(title).child(
            gpui::component::h_flex().flex_1().min_h_0().items_start().child(nav).child(
                div().debug_selector(|| "settings-page".into()).flex_1().min_w_0().h_full().child(library.sidebar_width(px(0.)).sidebar_size_range(px(0.)..px(0.)).sidebar_style(&no_sidebar).state(&self.state)),
            ),
        )
    }
}
