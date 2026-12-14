use std::path::PathBuf;
use std::sync::OnceLock;

use gpui::{AnyElement, Context, ElementId, FontWeight, Hsla, IntoElement, SharedString, div};
use gpui::component::button::Button;
use gpui::component::menu::PopupMenuItem;
use gpui::component::{Icon, TitleBar, h_flex};

use crate::app::{Moe, TranscriptView};
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_5, RAD_SM, RAD_MD, TXT_SM, TXT_MD, TXT_BASE, GLYPH_LG};
use super::*;

/// Cached list of installed external editors (avoids per-frame filesystem lookups).
fn installed_editors(cx: &gpui::App) -> &'static [&'static str] {
    static EDITORS: OnceLock<Vec<&'static str>> = OnceLock::new();
    EDITORS.get_or_init(|| moe_ui::platform::platform(cx).installed_editors())
}

/// Claude Desktop-sized ghost icon button (32px control, 20px md icon).
pub(super) fn cds_icon_btn(
    id: impl Into<ElementId>,
    ic: &'static str,
    ic_size: f32,
    active: bool,
    enabled: bool,
    tip: String,
    p: Pal,
) -> gpui::Stateful<gpui::Div> {
    let fg = if !enabled {
        p.subtle.opacity(0.45)
    } else if active {
        p.text
    } else {
        p.muted
    };
    div()
        .id(id)
        .size(z(GLYPH_LG))
        .flex_none()
        .rounded(z(RAD_SM))
        .flex()
        .items_center()
        .justify_center()
        .when(active, |d| d.bg(p.fill))
        .when(enabled, |d| {
            d.cursor_pointer().hover(move |st| st.bg(p.hover).text_color(p.text))
        })
        .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
        .child(icon(ic, ic_size, fg))
}

impl Moe {
    // ---- top ---------------------------------------------------------------

    pub(super) fn title_bar(&self, p: &Pal, viewport: gpui::Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let i = &self.i18n;
        let p = *p;
        let open = self.sidebar_open;
        let has_session = self.current_id().is_some() && self.board.is_none();
        let iopen = self.inspector_open && has_session;
        let folder = self.current().map_or(self.cwd.as_path(), |s| s.cwd());
        let project = self.board.as_deref().or_else(|| {
            self.projects().iter().find(|path| {
                path.as_path() == folder || self.worktrees_of(path).iter().any(|tree| tree.path == folder)
            }).map(PathBuf::as_path)
        }).unwrap_or(folder);
        let project = self.project_name(project);
        let title = if self.board.is_some() {
            i.t("m-board")
        } else {
            self.current().map_or_else(|| project.clone(), |s| {
                let raw = s.display_title();
                if raw.is_empty() {
                    i.t("untitled")
                } else if s.role() == "coordinator" && is_orchestrator_title(raw) {
                    i.t("orchestrator")
                } else {
                    raw.to_string()
                }
            })
        };
        // Orchestrator ↔ Board: shown on a project's board and on its orchestrator chat.
        let orch_switch: Option<(PathBuf, bool)> = match (&self.board, self.current()) {
            (Some(b), _) => Some((b.clone(), true)),
            (None, Some(s)) if s.role() == "coordinator" => Some((s.cwd().to_path_buf(), false)),
            _ => None,
        };
        let entity = cx.entity();
        let awake_mode = self.mirror.keep_awake_mode;
        let awake_names: Vec<(moe_host::keep_awake::KeepAwakeMode, String)> =
            moe_host::keep_awake::KeepAwakeMode::ALL.into_iter().map(|m| (m, i.t(&format!("keep-awake-{}", m.code())))).collect();
        let awake_line = self.keep_awake_hold().map(|n| i.ta("m-keep-awake-on", &[("n", n.into())]));
        let view_mode = self.view_mode;
        let editors: Vec<&'static str> = installed_editors(cx).to_vec();
        let tr: Vec<String> = [
            "m-open-in", "m-rename", "m-fork", "m-share", "m-view", "m-keep-awake", "m-keep-awake-hint", "m-archive", "m-delete", "view-normal", "view-thinking", "view-verbose", "finder", "terminal",
        ]
        .iter()
        .map(|k| i.t(k))
        .collect();
        let tool = |id: &'static str, ic: &'static str, on: bool, enabled: bool, tip: String| {
            cds_icon_btn(id, ic, IC_MD, on, enabled, tip, p)
        };
        let title_el: AnyElement = if self.renaming.is_some() {
            div().w(z(320.)).max_w_full().child(gpui::component::input::Input::new(&self.rename_input).small()).into_any_element()
        } else {
            h_flex()
                .gap(z(SP_2))
                .min_w_0()
                .when(has_session || self.board.is_some(), |d| d
                    .child(div().min_w_0().max_w(z(114.)).truncate().text_size(z(TXT_SM)).text_color(p.subtle).child(project))
                    .child(div().flex_none().text_size(z(TXT_MD)).text_color(p.subtle).child("/")))
                .child(
                    div()
                        .id("tb-title")
                        .debug_selector(|| "tb-title".into())
                        .min_w_0()
                        .truncate()
                        .text_size(z(TXT_BASE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(title)
                        .when_some(self.current().and_then(leading_card_id).and_then(|cid| self.card_popover_for(cid)), |d, pop| {
                            d.tooltip(move |_, cx| cx.new(|_| pop.clone()).into())
                        })
                        // Double-click renames, like Claude.
                        .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                            if ev.click_count() >= 2 {
                                this.start_rename(window, cx);
                            }
                        })),
                )
                .when(has_session, |d| {
                    d.child(Button::new("session-menu").ghost().xsmall().icon(Icon::empty().path(ph!("caret-down"))).tooltip(i.t("session-menu")).dropdown_menu(move |menu, window, cx| {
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
                                        e.update(cx, |m, cx| {
                                            m.view_mode = mode;
                                            cx.notify();
                                        });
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
                            .item(PopupMenuItem::new(tr[2].clone()).on_click(move |_, _, cx| e2.update(cx, crate::app::Moe::fork)))
                            .separator()
                            .item(PopupMenuItem::new(tr[3].clone()).on_click(move |_, _, cx| e3.update(cx, crate::app::Moe::share)))
                            .separator()
                            .item(PopupMenuItem::submenu(tr[4].clone(), view_sub))
                            .separator()
                            .item(PopupMenuItem::submenu(awake_line.clone().unwrap_or_else(|| tr[5].clone()), awake_sub))
                            .separator()
                            .item(PopupMenuItem::new(tr[7].clone()).on_click(move |_, _, cx| e5.update(cx, crate::app::Moe::archive)))
                            .item(PopupMenuItem::new(tr[8].clone()).on_click(move |_, _, cx| e6.update(cx, crate::app::Moe::delete_current)))
                    }))
                })
                .into_any_element()
        };
        let (back, fwd) = (self.can_go(true), self.can_go(false));
        let side_on = self.current_id().and_then(|s| self.layout_of(s)).is_some_and(crate::tiles::Layout::side_open);
        let plugin_views = self.plugin_views_snapshot();
        let active_plugin_view = self.current_id().and_then(|s| self.shown_plugin_key(s, &plugin_views));
        let (plugin_buttons, pending_busy): (Vec<(String, String, String, &'static str, Option<Hsla>, bool, bool)>, bool) = {
            self.with_plugin_shared(|sh| {
            let btns: Vec<_> = sh
                .views
                .iter()
                .map(|((pl, id), v)| {
                    let is_on = active_plugin_view.as_ref().is_some_and(|k| k.0 == *pl && k.1 == *id);
                    let dot = v.badge.as_ref().map(|b| color_of(&p, b.color));
                    let busy = sh.busy.contains(pl);
                    (pl.clone(), id.clone(), v.title.clone(), crate::panels::plugin_icon_path(v.icon.as_deref()), dot, is_on, busy)
                })
                .collect();
            let pending = sh.busy.iter().any(|pl| !sh.views.keys().any(|(vp, _)| vp == pl));
            (btns, pending)
            })
        };
        let cur_sid = self.current_id();
        // Plugin progress notices (ADR 0059): memory only, between the title and the controls.
        let progress_chip = {
            let items = self.toasts.bar_items();
            (!items.is_empty()).then(|| {
                let one = i.ta("progress-one", &[("title", items[0].n.title.as_str().into())]);
                let many = i.ta("progress-many", &[("n", (items.len() as i64).into())]);
                super::progress_chip::progress_chip(&items, viewport < z(super::progress_chip::NARROW_PX), many, one, cx.entity(), Some(self.pop_state(crate::app::exits::Pop::Progress)), p)
            })
        };
        #[cfg(target_os = "macos")]
        let left_pad = 82.;
        #[cfg(not(target_os = "macos"))]
        let left_pad = 12.;
        TitleBar::new().h(z(BAR_H)).pl(z(left_pad)).bg(gpui::transparent_black()).border_b_1().border_color(p.line).child(
            h_flex().debug_selector(|| "tb-row".into()).w(viewport - z(left_pad)).h_full().min_w_0().overflow_hidden()
                .child(
                    h_flex().flex_none().h_full().gap(z(SP_1)).pr(z(SP_2))
                        .when(open, |d| d.w(z(SIDEBAR_W - left_pad)).border_r_1().border_color(p.line))
                        .child(tool("toggle-sidebar", ph!("sidebar-simple"), open, true, format!("{} (⌃⌘S)", i.t("sidebar"))).on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))))
                        .when(!open, |d| d.child(div().flex_none().debug_selector(|| "tb-new".into()).child(super::sidebar_top::new_button("tb-new", i.t("new-menu"), p, super::sidebar_top::new_menu(cx.entity())))))
                        .child(tool("tb-back", ph!("caret-left"), false, back, format!("{} (⌘[)", i.t("m-back"))).when(back, |d| d.on_click(cx.listener(|this, _, _, cx| this.go(true, cx)))))
                        .child(tool("tb-fwd", ph!("caret-right"), false, fwd, format!("{} (⌘])", i.t("m-forward"))).when(fwd, |d| d.on_click(cx.listener(|this, _, _, cx| this.go(false, cx))))),
                )
                .child(
                    h_flex().debug_selector(|| "tb-mid".into()).flex_1().min_w_0().h_full().pl(z(SP_3)).pr(z(SP_3)).gap(z(SP_2))
                        .child(div().flex_1().min_w_0().overflow_hidden().child(title_el))
                        .children(progress_chip)
                        .when(self.io_slow, |d| {
                            // Memory only: the stats were read on the plugin tick (card #302).
                            let rows = moe_host::iostats::slowest(6).into_iter().map(|s| (s.what, i.ta("slow-io-row", &[("ms", s.max_ms.into()), ("n", s.count.into())]))).collect();
                            let pop = super::popovers::SlowIoPopover { title: i.t("slow-io"), body: i.t("slow-io-body"), slowest_title: i.t("slow-io-slowest"), rows };
                            let (open, leaving) = self.pop_state(crate::app::exits::Pop::SlowIo);
                            let moe = cx.entity();
                            d.child(
                                gpui::component::popover::Popover::new("slow-io-popover")
                                    .open(open)
                                    .on_open_change(move |open, _, cx| {
                                        let open = *open;
                                        moe.update(cx, |this, cx| this.pop_set(crate::app::exits::Pop::SlowIo, open, cx));
                                    })
                                    .anchor(gpui::Anchor::TopRight)
                                    .appearance(false)
                                    .trigger(
                                        Button::new("tb-slow-io").ghost().xsmall().icon(Icon::empty().path(ph!("warning-circle")).text_color(p.amber)).label(i.t("slow-io")).text_color(p.amber),
                                    )
                                    .content(move |_, _, cx| {
                                        let e = cx.new(|_| pop.clone());
                                        moe_ui::motion::leaving(gpui::div().child(e), "slow-io-in", moe_ui::motion::Kind::Slide, !leaving, cx)
                                    }),
                            )
                        })
                        .when_some(orch_switch, |d, (proj, on_board)| {
                            let seg = |id: &'static str, label: String, on: bool| {
                                div().id(id).flex_none().h(z(SP_5)).px(z(SP_3)).flex().items_center().rounded(z(RAD_SM)).text_size(z(TXT_SM)).cursor_pointer()
                                    .when(on, |d| d.bg(p.fill).text_color(p.text).font_weight(FontWeight::SEMIBOLD))
                                    .when(!on, |d| d.text_color(p.muted).hover(move |st| st.text_color(p.text)))
                                    .child(label)
                            };
                            let (pa, pb) = (proj.clone(), proj);
                            d.child(
                                h_flex().flex_none().gap(z(SP_1)).p(z(SP_1)).rounded(z(RAD_MD)).border_1().border_color(p.line)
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
                                    let fg = if on { p.text } else { p.muted };
                                    let mut btn = div()
                                        .id(btn_id)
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
                                        .child(crate::view::icon_busy(SharedString::from(format!("tb-pl-sp-{pl}-{id}")), ic, IC_MD, fg, busy, p.chrome))
                                        .relative();
                                    if let Some(dot_c) = dot {
                                        btn = btn.child(
                                            div()
                                                .absolute()
                                                .top(z(SP_1))
                                                .right(z(SP_1))
                                                .size(z(SP_1))
                                                .rounded_full()
                                                .bg(dot_c),
                                        );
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
                                .child(tool("tb-activity", ph!("list-checks"), iopen, true, format!("{} (⌥⌘I)", i.t("activity-panel"))).on_click(cx.listener(|this, _, _, cx| this.toggle_inspector(cx))))
                                .child(tool("tb-panes", ph!("columns"), side_on, true, i.t(if side_on { "panel-hide" } else { "panel-show" })).on_click(cx.listener(|this, _, window, cx| this.toggle_side_area(window, cx)))),
                        )),
                ),
        )
    }
}

/// The `orch-session` prefix ("Orchestrator · ") of every language: a title saved in either one
/// still counts after the language is switched.
fn orchestrator_prefixes() -> &'static [String] {
    static PREFIXES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    PREFIXES.get_or_init(|| {
        [moe_i18n::Lang::En, moe_i18n::Lang::PtBr]
            .into_iter()
            .map(|l| moe_i18n::I18n::new(l).ta("orch-session", &[("name", String::new().into())]))
            .collect()
    })
}

/// Whether `title` is an orchestrator session title (the key `orch-session` filled with a project name).
fn is_orchestrator_title(title: &str) -> bool {
    orchestrator_prefixes().iter().any(|p| title.starts_with(p.as_str()))
}

#[cfg(test)]
mod orchestrator_title_tests {
    use super::*;

    #[test]
    fn recognises_the_orchestrator_title_in_both_languages() {
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let t = moe_i18n::I18n::new(lang).ta("orch-session", &[("name", "moe".to_string().into())]);
            assert!(is_orchestrator_title(&t), "{t}");
        }
        assert!(is_orchestrator_title("Orquestrador · moe"));
        assert!(is_orchestrator_title("Orchestrator · moe"));
        assert!(!is_orchestrator_title("Fix the orchestrator"));
        assert!(!is_orchestrator_title("Orchestrator"));
    }
}
