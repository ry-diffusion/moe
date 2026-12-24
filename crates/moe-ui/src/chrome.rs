//! The title bar (card #708): the sidebar and history buttons, the breadcrumb and title with its session menu, the progress chip, the slow I/O chip,
//! the Orchestrator | Board switch and the plugin and panel buttons. `impl Ui`: what it draws is the [`TitleBarModel`] the shell gathers; every press
//! goes through [`ShellActions`] (minimize, zoom and dragging belong to the native window and are the shell's, ADR 0059 keeps the progress in the bar).

use std::path::PathBuf;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{PopupMenuItem};
use gpui::component::{Icon, Sizable as _, TitleBar, h_flex};
use gpui::{AnyElement, Context, Hsla, IntoElement, Pixels, SharedString, div, prelude::*};
use moe_core::keep_awake::KeepAwakeMode;
use moe_core::ph;

use crate::menu::{MoeDropdown as _};
use crate::kit::{IC_MD, IC_SM, cds_icon_btn, seg_item, seg_track};
use crate::popovers::CardPopover;
use crate::scale::{GLYPH_LG, RAD_SM, SP_1, SP_2, SP_3, TXT_BASE, TXT_MD};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};
use crate::ui::{TranscriptView, Ui};

/// The title bar's height: the reference bar is 54 points (45 units at zoom 1.2), with a 1-point rule under it (card #732).
pub const BAR_H: f32 = 45.;
/// The sidebar's width: the left group of the bar is as wide when the sidebar is open.
pub const SIDEBAR_W: f32 = 248.;

/// A plugin view's button: (plugin, view id, label, icon path, badge dot, is the open view, busy).
pub type PluginButton = (String, String, String, &'static str, Option<Hsla>, bool, bool);

/// What the shell tells the title bar (read once per frame; plain data).
#[derive(Clone)]
pub struct TitleBarModel {
    /// A session is on screen (and not a board).
    pub has_session: bool,
    /// The project whose board is on screen.
    pub board: Option<PathBuf>,
    pub sidebar_open: bool,
    /// The inspector is open (and a session is shown).
    pub inspector_open: bool,
    pub project: String,
    pub title: String,
    /// The title is being edited (`ShellReads::rename_input`).
    pub renaming: bool,
    /// The hover popover of the card the session works on.
    pub card_pop: Option<CardPopover>,
    /// (the project, on the board): the Orchestrator | Board switch.
    pub orch_switch: Option<(PathBuf, bool)>,
    pub awake_mode: KeepAwakeMode,
    /// Sessions holding the keep-awake guard, while one is held.
    pub awake_hold: Option<usize>,
    pub view_mode: TranscriptView,
    pub back: bool,
    pub fwd: bool,
    pub side_on: bool,
    pub current: Option<u64>,
    pub plugin_buttons: Vec<PluginButton>,
    /// A plugin is working that has no view yet: a spinner stands in for its button.
    pub pending_busy: bool,
    /// The slowest database operations (what, max ms, times) while the I/O is slow.
    pub slow_io: Option<Vec<(String, u64, usize)>>,
    /// A remote client's host and this device's scope (card #749): "● office Mac | Control". `None` on the desktop.
    pub host_pill: Option<HostPill>,
}

/// The pill of a remote client: the host it reaches, whether the link is up, and what this device may do there (ADR 0064).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostPill {
    pub host: String,
    pub up: bool,
    pub control: bool,
}

/// The pill itself: a dot for the link, the host, a thin line and the scope.
pub fn host_pill(h: &HostPill, i: &moe_i18n::I18n, p: &Pal) -> AnyElement {
    let tip = i.ta(if h.up { "web-host-up" } else { "web-host-down" }, &[("host", h.host.clone().into())]);
    let scope = i.t(if h.control { "web-scope-control" } else { "web-scope-read" });
    h_flex()
        .id("tb-host")
        .debug_selector(|| "tb-host".into())
        .flex_none()
        .items_center()
        .gap(z(SP_2))
        .px(z(SP_3))
        .h(z(24.))
        .rounded_full()
        .border_1()
        .border_color(p.border)
        .bg(p.hover.opacity(0.5))
        .text_size(z(TXT_MD))
        .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
        .child(div().size(z(7.)).rounded_full().when(h.up, |d| d.bg(p.green)).when(!h.up, |d| d.border_1().border_color(p.subtle)))
        .child(div().max_w(z(180.)).truncate().text_color(p.text).child(h.host.clone()))
        .child(div().w(z(1.)).h(z(12.)).bg(p.border))
        .child(div().debug_selector(|| "tb-host-scope".into()).text_color(p.muted).child(scope))
        .into_any_element()
}

impl Ui {
    pub fn title_bar<V: ShellActions + ShellReads>(&self, shell: &V, p: &Pal, viewport: Pixels, cx: &mut Context<V>) -> impl IntoElement {
        let i = shell.i18n();
        let p = *p;
        let m = shell.title_bar_model(&p);
        let (open, has_session, iopen) = (m.sidebar_open, m.has_session, m.inspector_open);
        let entity = cx.entity();
        let (awake_mode, view_mode) = (m.awake_mode, m.view_mode);
        let awake_names: Vec<(KeepAwakeMode, String)> = KeepAwakeMode::ALL.into_iter().map(|k| (k, i.t(&format!("keep-awake-{}", k.code())))).collect();
        let awake_line = m.awake_hold.map(|n| i.ta("m-keep-awake-on", &[("n", n.into())]));
        let editors: Vec<&'static str> = crate::platform::platform(cx).installed_editors();
        let tr: Vec<String> = [
            "m-open-in", "m-rename", "m-fork", "m-share", "m-view", "m-keep-awake", "m-keep-awake-hint", "m-archive", "m-delete", "view-normal", "view-thinking", "view-verbose", "finder", "terminal",
        ]
        .iter()
        .map(|k| i.t(k))
        .collect();
        let tool = |id: &'static str, ic: &'static str, on: bool, enabled: bool, tip: String| {
            cds_icon_btn(id, ic, IC_MD, on, enabled, tip, p).debug_selector(move || id.into())
        };
        let title_el: AnyElement = if m.renaming {
            div().w(z(320.)).max_w_full().child(gpui::component::input::Input::new(shell.rename_input()).small()).into_any_element()
        } else {
            h_flex()
                .gap(z(SP_2))
                .min_w_0()
                .when(has_session || m.board.is_some(), |d| d
                    // "Project / Session": one size and weight, the project in secondary text (card #732).
                    .child(div().debug_selector(|| "tb-project".into()).min_w_0().max_w(z(140.)).truncate().text_size(z(TXT_BASE)).text_color(p.muted).child(m.project.clone()))
                    .child(div().flex_none().text_size(z(TXT_BASE)).text_color(p.subtle).child("/")))
                .child(
                    div()
                        .id("tb-title")
                        .debug_selector(|| "tb-title".into())
                        .min_w_0()
                        .truncate()
                        .text_size(z(TXT_BASE))
                        .text_color(p.text)
                        .child(m.title.clone())
                        .when_some(m.card_pop.clone(), |d, pop| {
                            d.tooltip(move |_, cx| cx.new(|_| pop.clone()).into())
                        })
                        // Double-click renames, like Claude.
                        .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                            if ev.click_count() >= 2 {
                                // The bar around it maximizes the window on a double click.
                                cx.stop_propagation();
                                this.start_rename(window, cx);
                            }
                        })),
                )
                .when(has_session, |d| {
                    d.child(Button::new("session-menu").ghost().xsmall().icon(Icon::empty().path(ph!("dots-three"))).tooltip(i.t("session-menu")).moe_dropdown(move |menu, window, cx| {
                        let e = entity.clone();
                        let open_in = {
                            let e = e.clone();
                            let editors = editors.clone();
                            let (finder, terminal) = (tr[12].clone(), tr[13].clone());
                            gpui::component::menu::PopupMenu::build(window, cx, |m, _, _| {
                                let mut m = m;
                                let e1 = e.clone();
                                m = m.item(PopupMenuItem::new(finder).on_click(move |_, _, cx| e1.read(cx).open_in(None, cx)));
                                let e2 = e.clone();
                                m = m.item(PopupMenuItem::new(terminal).on_click(move |_, _, cx| e2.read(cx).open_in(Some("Terminal"), cx)));
                                for a in &editors {
                                    let (e3, a2) = (e.clone(), *a);
                                    m = m.item(PopupMenuItem::new(*a).on_click(move |_, _, cx| e3.read(cx).open_in(Some(a2), cx)));
                                }
                                m
                            })
                        };
                        let awake_sub = {
                            let e = e.clone();
                            let names = awake_names.clone();
                            let line = awake_line.clone();
                            gpui::component::menu::PopupMenu::build(window, cx, |m, _, _| {
                                let mut m = m;
                                if let Some(line) = line {
                                    m = m.item(PopupMenuItem::new(line).disabled(true)).separator();
                                }
                                for (mode, name) in names {
                                    let e = e.clone();
                                    m = m.item(PopupMenuItem::new(name).checked(awake_mode == mode).on_click(move |_, _, cx| e.update(cx, |m, cx| m.set_keep_awake_mode(mode, cx))));
                                }
                                m
                            })
                        };
                        let view_sub = {
                            let e = e.clone();
                            let names = [(TranscriptView::Normal, tr[9].clone()), (TranscriptView::Thinking, tr[10].clone()), (TranscriptView::Verbose, tr[11].clone())];
                            gpui::component::menu::PopupMenu::build(window, cx, |m, _, _| {
                                let mut m = m;
                                for (mode, name) in names {
                                    let e = e.clone();
                                    m = m.item(PopupMenuItem::new(name).checked(view_mode == mode).on_click(move |_, _, cx| {
                                        e.update(cx, |m, cx| m.set_view_mode(mode, cx));
                                    }));
                                }
                                m
                            })
                        };
                        let (e1, e2, e3, e5, e6) = (e.clone(), e.clone(), e.clone(), e.clone(), e.clone());
                        menu.min_w(z(260.))
                            .item(PopupMenuItem::submenu(tr[0].clone(), open_in))
                            .separator()
                            .item(PopupMenuItem::new(tr[1].clone()).on_click(move |_, window, cx| e1.update(cx, |m, cx| m.start_rename(window, cx))))
                            .item(PopupMenuItem::new(tr[2].clone()).on_click(move |_, _, cx| e2.update(cx, V::fork)))
                            .separator()
                            .item(PopupMenuItem::new(tr[3].clone()).on_click(move |_, _, cx| e3.update(cx, V::share)))
                            .separator()
                            .item(PopupMenuItem::submenu(tr[4].clone(), view_sub))
                            .separator()
                            .item(PopupMenuItem::submenu(awake_line.clone().unwrap_or_else(|| tr[5].clone()), awake_sub))
                            .separator()
                            .item(PopupMenuItem::new(tr[7].clone()).on_click(move |_, _, cx| e5.update(cx, V::archive)))
                            .item(PopupMenuItem::new(tr[8].clone()).on_click(move |_, _, cx| e6.update(cx, V::delete_current)))
                    }))
                })
                .into_any_element()
        };
        let (back, fwd, side_on, cur_sid) = (m.back, m.fwd, m.side_on, m.current);
        let (plugin_buttons, pending_busy) = (m.plugin_buttons.clone(), m.pending_busy);
        let status_actions = if crate::chat_look::status_place(self.chat_look) == crate::chat_look::StatusPlace::Chin { crate::bands::status_parts(&shell.plugin_bands()).1 } else { Vec::new() };
        // Plugin progress notices (ADR 0059): memory only, between the title and the controls.
        let progress_chip = self.progress_chip(shell, &cx.entity(), viewport < z(crate::progress_chip::NARROW_PX), Some(shell.progress_pop()), &p);
        // Past the traffic lights (they end 81 points from the window's edge). The reference starts its first button at 101
        // points on a 358-point sidebar; Moe's sidebar is narrower (297.6), so the group starts at 91 to end inside it.
        #[cfg(target_os = "macos")]
        let left_pad = 76.;
        #[cfg(not(target_os = "macos"))]
        let left_pad = 12.;
        TitleBar::new().h(z(BAR_H)).pl(z(left_pad)).bg(gpui::transparent_black()).border_b_1().border_color(p.line).child(
            h_flex().debug_selector(|| "tb-row".into()).w(viewport - z(left_pad)).h_full().min_w_0().overflow_hidden()
                .child(
                    h_flex().debug_selector(|| "tb-left".into()).flex_none().h_full().gap(z(2.)).pr(z(SP_2))
                        .when(open, |d| d.w(z(crate::sidebar::left_width(self) - left_pad)).border_r_1().border_color(p.line))
                        .child(tool("toggle-sidebar", ph!("sidebar-simple"), false, true, format!("{} (⌃⌘S)", i.t("sidebar"))).on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))))
                        .when(!open, |d| d.child(div().flex_none().debug_selector(|| "tb-new".into()).child(crate::sidebar_top::new_button("tb-new", i.t("new-menu"), p, crate::sidebar_top::new_menu(cx.entity())))))
                        .child(tool("tb-back", ph!("caret-left"), false, back, format!("{} (⌘[)", i.t("m-back"))).when(back, |d| d.on_click(cx.listener(|this, _, _, cx| this.go(true, cx)))))
                        .child(tool("tb-fwd", ph!("caret-right"), false, fwd, format!("{} (⌘])", i.t("m-forward"))).when(fwd, |d| d.on_click(cx.listener(|this, _, _, cx| this.go(false, cx)))))
                        .when(shell.tabs_enabled(), |d| d.child(div().flex_none().when(open, gpui::Styled::ml_auto).child(crate::sidebar_tabs::tab_switch(shell, p, cx)))),
                )
                .child(
                    // Over the main area the bar is the opaque main surface; only its part over the sidebar is glass (card #732).
                    h_flex().debug_selector(|| "tb-mid".into()).flex_1().min_w_0().h_full().pl(z(SP_3)).pr(z(SP_3)).gap(z(SP_2)).when(open, |d| d.bg(p.content))
                        .child(div().flex_1().min_w_0().overflow_hidden().child(title_el))
                        .children(progress_chip)
                        .children(m.host_pill.as_ref().map(|h| host_pill(h, i, &p)))
                        .when_some(m.slow_io.clone(), |d, slowest| {
                            // Memory only: the stats were read on the plugin tick (card #302).
                            let rows = slowest.into_iter().map(|(what, ms, n)| (what, i.ta("slow-io-row", &[("ms", ms.into()), ("n", n.into())]))).collect();
                            let pop = crate::popovers::SlowIoPopover { title: i.t("slow-io"), body: i.t("slow-io-body"), slowest_title: i.t("slow-io-slowest"), rows };
                            let (open, leaving) = shell.slow_io_pop();
                            let moe = cx.entity();
                            d.child(
                                gpui::component::popover::Popover::new("slow-io-popover")
                                    .open(open)
                                    .on_open_change(move |open, _, cx| {
                                        let open = *open;
                                        moe.update(cx, |this, cx| this.slow_io_pop_set(open, cx));
                                    })
                                    .anchor(gpui::Anchor::TopRight)
                                    .appearance(false)
                                    .trigger(
                                        Button::new("tb-slow-io").ghost().xsmall().icon(Icon::empty().path(ph!("warning-circle")).text_color(p.amber)).label(i.t("slow-io")).text_color(p.amber),
                                    )
                                    .content(move |_, _, cx| {
                                        let e = cx.new(|_| pop.clone());
                                        crate::motion::leaving(gpui::div().child(e), "slow-io-in", crate::motion::Kind::Slide, !leaving, cx)
                                    }),
                            )
                        })
                        .when_some(m.orch_switch.clone(), |d, (proj, on_board)| {
                            // The same segmented switch as Chat | Code, with words in the title's size (card #732).
                            let seg = |id: &'static str, label: String, on: bool| {
                                seg_item(id, on, p).debug_selector(move || id.into()).px(z(SP_3)).text_size(z(TXT_BASE)).child(label)
                            };
                            let (pa, pb) = (proj.clone(), proj);
                            d.child(
                                seg_track("sw-track", p).debug_selector(|| "sw-track".into())
                                    .child(seg("sw-orch", i.t("view-orch"), !on_board).on_click(cx.listener(move |this, _, _, cx| {
                                        if on_board {
                                            this.start_orchestrator(pa.clone(), cx);
                                        }
                                    })))
                                    .child(seg("sw-board", i.t("view-board"), on_board).on_click(cx.listener(move |this, _, _, cx| {
                                        if !on_board {
                                            this.open_board(pb.clone(), cx);
                                        }
                                    }))),
                            )
                        })
                        .when(has_session, |d| d.child(
                            h_flex().flex_none().gap(z(SP_1))
                                .children(plugin_buttons.into_iter().map(|(pl, id, label, ic, dot, on, busy)| {
                                    let btn_id = SharedString::from(format!("tb-pl-{pl}-{id}"));
                                    let btn_sel = btn_id.clone();
                                    let fg = if on { p.text } else { p.muted };
                                    let mut btn = div()
                                        .id(btn_id)
                                        .debug_selector(move || btn_sel.to_string())
                                        .size(z(GLYPH_LG))
                                        .flex_none()
                                        .rounded(z(RAD_SM))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .when(on, |d| d.bg(p.fill))
                                        .hover(move |st| st.bg(p.hover).text_color(p.text))
                                        .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(label.clone()).build(w, cx))
                                        .child(crate::kit::icon_busy(SharedString::from(format!("tb-pl-sp-{pl}-{id}")), ic, IC_MD, fg, busy, p.content))
                                        .relative();
                                    // A view with news carries a small neutral dot: the bar has no loud colour (card #732). The
                                    // plugin's own colour stays in its view.
                                    if dot.is_some() {
                                        let dot_sel = format!("tb-pl-dot-{pl}-{id}");
                                        btn = btn.child(div().debug_selector(move || dot_sel.clone()).absolute().top(z(SP_1)).right(z(SP_1)).size(z(SP_1)).rounded_full().bg(p.muted));
                                    }
                                    btn.on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(sid) = cur_sid {
                                            this.toggle_plugin_view(sid, pl.clone(), id.clone(), cx);
                                        }
                                    }))
                                }))
                                .when(pending_busy, |d| {
                                    let tip = i.t("panel-plugin-loading");
                                    d.child(
                                        div()
                                            .id("tb-pl-loading")
                                            .size(z(GLYPH_LG))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(z(RAD_SM))
                                            .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                                            .child(crate::spinner::ispinner("tb-pl-loading-sp", IC_SM, p.muted)),
                                    )
                                })
                                // The plugins' actions (Review, Audit, Board, Details…) and modes: one menu, an icon like its neighbours (card #732).
                                .when(!status_actions.is_empty(), |d| {
                                    let (acts, e) = (status_actions.clone(), cx.entity());
                                    d.child(div().debug_selector(|| "tb-status".into()).flex_none().child(
                                        Button::new("tb-status").ghost().small().w(z(GLYPH_LG)).h(z(GLYPH_LG)).icon(Icon::empty().path(ph!("lightning")).text_color(p.muted)).tooltip(i.t("tb-status-actions")).moe_dropdown(move |menu, _, _| {
                                            let mut menu = menu.min_w(z(200.));
                                            let modes = acts.iter().filter(|a| a.mode.is_some()).count();
                                            for (n, a) in acts.iter().enumerate() {
                                                if n == modes && modes > 0 {
                                                    menu = menu.separator();
                                                }
                                                let (e, plugin, action) = (e.clone(), a.plugin.clone(), a.action.clone());
                                                menu = menu.item(PopupMenuItem::new(a.label.clone()).checked(a.mode == Some(true)).on_click(move |_, _, cx| e.update(cx, |m, _| m.plugin_action(&plugin, action.clone()))));
                                            }
                                            menu
                                        }),
                                    ))
                                })
                                .child(tool("tb-activity", ph!("list-checks"), iopen, true, format!("{} (⌥⌘I)", i.t("activity-panel"))).on_click(cx.listener(|this, _, _, cx| this.toggle_inspector(cx))))
                                .child(tool("tb-panes", ph!("columns"), side_on, true, i.t(if side_on { "panel-hide" } else { "panel-show" })).on_click(cx.listener(|this, _, window, cx| this.toggle_side_area(window, cx)))),
                        )),
                ),
        )
    }
}
