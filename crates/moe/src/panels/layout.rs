use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Bounds, Context, CursorStyle, FontWeight, IntoElement, MouseButton, Pixels, Point, SharedString, Window, div, px};
use gpui::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui::component::{h_flex, v_flex};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, SP_5, RAD_SM, RAD_MD, ROW_LIST, ROW_MAIN, TXT_SM, TXT_MD, TXT_BASE};
use crate::tiles::{Dir, Frame, Layout, Node, Pane, Placement};
use super::*;

pub fn pane_icon(p: Pane) -> &'static str {
    match p {
        Pane::Changes => ph!("git-branch"),
        Pane::Browser => ph!("globe-simple"),
        Pane::Terminal => ph!("terminal-window"),
        Pane::Side => ph!("chat-circle"),
        Pane::Tasks => ph!("list-checks"),
        Pane::Design => ph!("pencil-simple"),
        Pane::Resources => ph!("tree-structure"),
        Pane::Artifact => ph!("file-text"),
        Pane::Plugin => ph!("lightning"),
        Pane::Chat | Pane::Picker => ph!("columns"),
    }
}

pub fn pane_key(p: Pane) -> &'static str {
    match p {
        Pane::Changes => "changes",
        Pane::Browser => "panel-browser",
        Pane::Terminal => "panel-terminal",
        Pane::Side => "panel-side",
        Pane::Tasks => "panel-tasks",
        Pane::Design => "panel-design",
        Pane::Resources => "panel-resources",
        Pane::Artifact => "panel-artifact",
        Pane::Plugin => "panel-plugin",
        Pane::Chat | Pane::Picker => "panel-pick",
    }
}

pub fn pane_shortcut(p: Pane) -> &'static str {
    match p {
        Pane::Changes => "⇧⌘D",
        Pane::Browser => "⇧⌘B",
        Pane::Terminal => "⌘J",
        Pane::Side => "⌘;",
        Pane::Design => "⇧⌘E",
        _ => "",
    }
}

impl Moe {
    pub fn layout_of(&self, sid: u64) -> Option<&Layout> {
        self.layouts.get(&sid)
    }

    pub(crate) fn layout_mut(&mut self, sid: u64) -> &mut Layout {
        if !self.layouts.contains_key(&sid) {
            let key = self.session_key_of(sid);
            let saved = moe_host::store::read("tiles", |db| db.setting(&format!("tiles:{key}"))).flatten().and_then(|t| serde_json::from_str::<Layout>(&t).ok());
            let mut layout = saved.unwrap_or_default();
            layout.alloc_ids();
            self.layouts.insert(sid, layout);
        }
        self.layouts.get_mut(&sid).expect("inserted above")
    }

    pub(super) fn save_layout(&mut self, sid: u64, force: bool) {
        if !force && self.panels.last_save.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        self.panels.last_save = Some(Instant::now());
        let key = self.session_key_of(sid);
        if let Some(l) = self.layouts.get(&sid) {
            let json = serde_json::to_string(l).unwrap_or_default();
            moe_host::store::send("tiles", move |db| db.set_setting(&format!("tiles:{key}"), &json));
            if let Some(f) = l.side_flex() {
                moe_host::store::send("pane flex", move |db| db.set_setting("pane_flex", &f.to_string()));
                self.pane_flex = f;
            }
        }
    }

    /// Opens or closes a pane in the current session (Claude's toggleSidePane).
    pub fn toggle_pane(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.current_id() else { return };
        let flex = self.pane_flex;
        let opened = self.layout_mut(sid).toggle(pane, flex);
        tracing::info!(?pane, opened, "pane toggled");
        if opened {
            *self.panels.opened.entry(pane).or_default() += 1;
        }
        if opened && pane == Pane::Terminal {
            window.focus(&self.panels.term_focus, cx);
        }
        if opened && pane == Pane::Resources && self.layout_mut(sid).is_popup(pane) {
            window.focus(&self.panels.popup_focus, cx);
        }
        if opened && pane == Pane::Side {
            self.panels.side_input.update(cx, |s, cx| s.focus(window, cx));
        }
        self.save_layout(sid, true);
        cx.notify();
    }

    /// Hides or restores the whole dock for the selected session.
    pub fn toggle_side_area(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.current_id() else { return };
        let flex = self.pane_flex;
        let layout = self.layout_mut(sid);
        layout.toggle_side(flex);
        if !layout.side_open() {
            self.composer.update(cx, |s, cx| s.focus(window, cx));
        }
        self.save_layout(sid, true);
        cx.notify();
    }

    pub fn show_artifact(&mut self, sid: u64, id: String, version: Option<u32>, cx: &mut Context<Self>) {
        let flex = self.pane_flex;
        let layout = self.layout_mut(sid);
        layout.artifact = Some((id, version));
        if !layout.shows(Pane::Artifact) {
            layout.toggle(Pane::Artifact, flex);
            *self.panels.opened.entry(Pane::Artifact).or_default() += 1;
        }
        self.save_layout(sid, true);
        cx.notify();
    }

    /// Loads saved panes before drawing a session for the first time.
    pub fn tiles_view(&mut self, sid: u64, chat: AnyElement, p: &Pal, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let layout = self.layout_mut(sid).clone();
        if !layout.visible(Pane::Browser) {
            self.hide_browser();
        }
        let inner = if layout.side_open() { self.node(sid, &layout.root, &layout, &mut Some(chat), p, window, cx) } else { chat };
        if layout.popups.is_empty() {
            return inner;
        }
        // Popups float over the content area (below the title bar); their frames are clamped to it.
        let area = self.panels.popup_area.clone();
        let measured = area.clone();
        let size = area.get().size;
        let size = if size.width > px(0.) { size } else { window.viewport_size() };
        let win = (f32::from(size.width), f32::from(size.height));
        let top = layout.popups.len().saturating_sub(1);
        let mut el = div().relative().size_full().min_w_0().min_h_0().child(inner)
            .child(gpui::canvas(move |b, _, _| measured.set(b), |_, (), _, _| {}).absolute().inset_0());
        for (i, popup) in layout.popups.iter().enumerate() {
            el = el.child(self.popup_view(sid, popup.pane, popup.frame.clamped(win), i == top, p, window, cx));
        }
        if self.panels.popup_drag.is_some() {
            // Window-level listeners keep the drag alive when the pointer outruns the popup.
            let me = cx.entity();
            el = el.child(gpui::canvas(|_, _, _| {}, move |_, (), window, _| {
                let on_move = me.clone();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        on_move.update(cx, |this, cx| this.popup_dragged(event.position, false, cx));
                    }
                });
                let on_up = me.clone();
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        on_up.update(cx, |this, cx| this.popup_dragged(event.position, true, cx));
                    }
                });
            }).absolute().size_0());
        }
        el.into_any_element()
    }

    /// Moves a pane between dock, tile and popup. The pane's state lives outside the layout, so nothing is rebuilt.
    pub fn place_pane(&mut self, sid: u64, pane: Pane, to: Placement, view: Option<(String, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let flex = self.pane_flex;
        let layout = self.layout_mut(sid);
        if let Some(v) = view {
            layout.plugin_view = Some(v);
        }
        match to {
            Placement::Popup => layout.pop_out(pane),
            Placement::Tile => layout.make_tile(pane, flex),
            Placement::Dock => layout.send_to_dock(pane, flex),
            Placement::Closed => layout.close_pane(pane),
        }
        tracing::info!(?pane, ?to, "pane placement changed");
        *self.panels.opened.entry(pane).or_default() += 1;
        if to == Placement::Popup && !matches!(pane, Pane::Terminal | Pane::Browser) {
            window.focus(&self.panels.popup_focus, cx);
        }
        self.save_layout(sid, true);
        cx.notify();
    }

    /// Pointer movement of a popup drag (`done` = released): moves or resizes it inside the content area.
    fn popup_dragged(&mut self, at: Point<Pixels>, done: bool, cx: &mut Context<Self>) {
        let Some(d) = self.panels.popup_drag else { return };
        let area = self.panels.popup_area.get().size;
        let win = (f32::from(area.width), f32::from(area.height));
        let (dx, dy) = (f32::from(at.x - d.start.x), f32::from(at.y - d.start.y));
        let (x, y, w, h) = d.from;
        let frame = if d.resize { Frame { pos: Some((x, y)), size: (w + dx, h + dy) } } else { Frame { pos: Some((x + dx, y + dy)), size: (w, h) } };
        let (x, y, w, h) = frame.clamped(win);
        self.layout_mut(d.session).set_popup_frame(d.pane, Frame { pos: Some((x, y)), size: (w, h) });
        if done {
            self.panels.popup_drag = None;
            tracing::debug!(pane = ?d.pane, x, y, w, h, "popup frame set");
        }
        self.save_layout(d.session, done);
        cx.notify();
    }

    /// A floating pane: its own header (drag to move, dock back, close) over the pane body, with a resize corner.
    #[allow(clippy::too_many_arguments)]
    fn popup_view(&mut self, sid: u64, pane: Pane, (x, y, w, h): (f32, f32, f32, f32), top: bool, p: &Pal, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        let plugin_views = self.plugin_views_snapshot();
        let (icon, title) = self.pane_heading(sid, pane, &plugin_views);
        let body = self.pane_body(sid, pane, &plugin_views, &p, window, cx);
        let esc = !matches!(pane, Pane::Terminal | Pane::Browser);
        let close = cx.listener(move |this, _, window, cx| this.place_pane(sid, pane, Placement::Closed, None, window, cx));
        let dock_back = cx.listener(move |this, _, window, cx| this.place_pane(sid, pane, Placement::Dock, None, window, cx));
        let menu_entity = cx.entity();
        let tr = self.placement_labels();
        let head_grab = Self::popup_grab(sid, pane, false, (x, y, w, h), cx);
        let corner_grab = Self::popup_grab(sid, pane, true, (x, y, w, h), cx);
        v_flex()
            .id(SharedString::from(format!("popup-{pane:?}")))
            .debug_selector(move || format!("popup-{pane:?}"))
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .bg(p.card)
            .rounded(z(RAD_MD))
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .overflow_hidden()
            .occlude()
            .when(top && esc, |d| d.track_focus(&self.panels.popup_focus).on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.place_pane(sid, pane, Placement::Closed, None, window, cx);
                    cx.stop_propagation();
                }
            })))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.layout_mut(sid).raise_popup(pane);
                cx.notify();
            }))
            .child(
                h_flex()
                    .id(SharedString::from(format!("popup-head-{pane:?}")))
                    .debug_selector(move || format!("popup-head-{pane:?}"))
                    .h(z(ROW_MAIN))
                    .flex_none()
                    .px(z(SP_3))
                    .gap(z(SP_2))
                    .items_center()
                    .bg(p.chrome)
                    .border_b_1()
                    .border_color(p.line)
                    .text_size(z(TXT_MD))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
                    .cursor(CursorStyle::OpenHand)
                    .on_mouse_down(MouseButton::Left, head_grab)
                    .child(crate::view::icon(icon, crate::view::IC_MD, p.muted))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(
                        gpui::component::button::Button::new(SharedString::from(format!("popup-place-{pane:?}")))
                            .ghost()
                            .small()
                            .icon(gpui::component::Icon::empty().path(ph!("arrow-square-out")))
                            .tooltip(self.i18n.t("panel-place"))
                            .dropdown_menu(move |menu, _, _| placement_menu(menu, &menu_entity, sid, pane, Placement::Popup, None, &tr)),
                    )
                    .child(
                        gpui::component::button::Button::new(SharedString::from(format!("popup-dock-{pane:?}")))
                            .ghost()
                            .small()
                            .icon(gpui::component::Icon::empty().path(ph!("sidebar-simple")))
                            .tooltip(self.i18n.t("panel-dock-back"))
                            .on_click(dock_back),
                    )
                    .child(
                        gpui::component::button::Button::new(SharedString::from(format!("popup-x-{pane:?}")))
                            .ghost()
                            .small()
                            .icon(gpui::component::Icon::empty().path(ph!("x")))
                            .tooltip(self.i18n.t("panel-close"))
                            .on_click(close),
                    ),
            )
            .child(div().flex_1().min_h_0().child(body))
            .child(
                div()
                    .id(SharedString::from(format!("popup-resize-{pane:?}")))
                    .absolute()
                    .right_0()
                    .bottom_0()
                    .size(z(SP_4))
                    .cursor(CursorStyle::ResizeUpLeftDownRight)
                    .on_mouse_down(MouseButton::Left, corner_grab),
            )
            .into_any_element()
    }

    /// Mouse-down on a popup's header (move) or corner (resize): starts the drag and raises the popup.
    fn popup_grab(sid: u64, pane: Pane, resize: bool, shown: (f32, f32, f32, f32), cx: &mut Context<Self>) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
            this.layout_mut(sid).raise_popup(pane);
            let area = this.panels.popup_area.get().size;
            let win = (f32::from(area.width), f32::from(area.height));
            let from = this.layout_of(sid).and_then(|l| l.popups.iter().find(|q| q.pane == pane)).map_or(shown, |q| q.frame.clamped(win));
            this.panels.popup_drag = Some(PopupDrag { session: sid, pane, resize, start: event.position, from });
            if !matches!(pane, Pane::Terminal | Pane::Browser) {
                window.focus(&this.panels.popup_focus, cx);
            }
            cx.stop_propagation();
            cx.notify();
        })
    }

    fn placement_labels(&self) -> [String; 3] {
        [self.i18n.t("panel-open-popup"), self.i18n.t("panel-open-tile"), self.i18n.t("panel-to-dock")]
    }

    /// The icon and title a pane shows in its header (a plugin pane shows its active view's).
    fn pane_heading(&self, sid: u64, pane: Pane, plugin_views: &[moe_ui::plugin::PluginViewEntry]) -> (&'static str, String) {
        match (pane == Pane::Plugin).then(|| self.active_plugin_view(sid, plugin_views)).flatten() {
            Some((_, v)) => (plugin_icon_path(v.icon.as_deref()), v.title.clone()),
            None => (pane_icon(pane), self.i18n.t(pane_key(pane))),
        }
    }

    fn pane_body(&mut self, sid: u64, pane: Pane, plugin_views: &[moe_ui::plugin::PluginViewEntry], p: &Pal, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match pane {
            Pane::Picker => self.picker(sid, plugin_views, p, cx),
            Pane::Terminal => moe_ui::Ui::terminal_panel(self, sid, p, window, cx),
            Pane::Browser => moe_ui::Ui::browser_panel(self, p, window, cx),
            Pane::Side => self.ui.side_panel(&self.i18n, self, sid, p),
            Pane::Changes => moe_ui::Ui::changes_panel(self, sid, p, cx),
            Pane::Tasks => self.ui.tasks_panel(&self.i18n, self, sid, p, cx),
            Pane::Design => self.design_panel(sid, p, window, cx),
            Pane::Resources => moe_ui::Ui::taskmgr_panel(self, p, cx),
            Pane::Artifact => self.ui.artifact_panel(&self.i18n, self, sid, p, cx).unwrap_or_else(|| div().into_any_element()),
            Pane::Plugin => moe_ui::Ui::plugin_view_panel(self, sid, plugin_views, p, cx),
            Pane::Chat => div().into_any_element(),
        }
    }

    fn node(&mut self, sid: u64, n: &Node, layout: &Layout, chat: &mut Option<AnyElement>, p: &Pal, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        match n {
            Node::Tile { pane: Pane::Chat, .. } => chat.take().unwrap_or_else(|| div().into_any_element()),
            Node::Tile { pane, .. } => self.pane_tile(sid, *pane, &p, None, window, cx),
            Node::Stack { id, dir, children, .. } => {
                // Side dock stack: tabbed by default, with a one-click toggle to split side-by-side (#37).
                let is_side_dock = *dir == Dir::Column && children.len() > 1 && children.iter().all(|c| !matches!(c, Node::Tile { pane: Pane::Chat, .. }));
                if is_side_dock && !layout.side_split {
                    return self.tabbed_side_dock(sid, layout, &p, window, cx);
                }
                let stack = *id;
                let row = *dir == Dir::Row || (is_side_dock && layout.side_split);
                let handles = children.len().saturating_sub(1);
                let frame = Rc::new(Cell::new(Bounds::default()));
                let measured = frame.clone();
                let mut el = if row { h_flex() } else { v_flex() }.relative().size_full().min_w_0().min_h_0().bg(p.content)
                    .child(gpui::canvas(move |b, _, _| measured.set(b), |_, (), _, _| {}).absolute().inset_0());
                let axis = move |position: Point<Pixels>| if row { position.x } else { position.y };
                let total = children.iter().map(Node::flex).sum::<f32>();
                let mut before = 0.;
                for (i, c) in children.iter().enumerate() {
                    if i > 0 {
                        let fraction = before / total;
                        let handle = div()
                            .id(SharedString::from(format!("split-{stack}-{i}")))
                            .debug_selector(move || format!("split-{stack}-{i}"))
                            .flex_none()
                            .self_stretch()
                            .occlude()
                            .flex()
                            .items_center()
                            .justify_center()
                            // A row splitter is one hairline; its grab area overlaps the neighbours (no gap, no margin).
                            .when(row, |d| d.w(px(SPLITTER_HIT - 1.)).mx(px(-(SPLITTER_HIT - 2.) / 2.)).cursor(CursorStyle::ResizeLeftRight)
                                .child(div().w(px(SPLITTER_LINE)).h_full().bg(p.line)))
                            .when(!row, |d| d.h(px(SPLITTER_HIT)).cursor(CursorStyle::ResizeUpDown))
                            .hover(move |d| d.bg(p.acc.opacity(0.24)))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                this.panels.split_drag = Some(SplitDrag { session: sid, stack, index: i - 1, start: axis(event.position), fraction });
                                cx.stop_propagation();
                            }));
                        el = el.child(handle);
                    }
                    let inner = self.node(sid, c, layout, chat, &p, window, cx);
                    let tile = div().flex_shrink(1.).flex_basis(px(0.)).min_w_0().min_h_0().overflow_hidden();
                    el = el.child(grow(if row { tile.h_full() } else { tile.w_full() }, c.flex()).child(inner));
                    before += c.flex();
                }
                let resize = move |this: &mut Self, point, done, cx: &mut Context<Self>| {
                    let Some(d) = this.panels.split_drag else { return };
                    if d.session != sid || d.stack != stack || this.current_id() != Some(sid) {
                        return;
                    }
                    if done {
                        this.panels.split_drag = None;
                    }
                    let size = frame.get().size;
                    let usable = (if row { size.width } else { size.height }) - px(if row { SPLITTER_LINE } else { SPLITTER_HIT }) * handles as f32;
                    if usable <= px(0.) {
                        return;
                    }
                    let fraction = d.fraction + (axis(point) - d.start) / usable;
                    this.layout_mut(sid).drag(stack, d.index, fraction);
                    this.save_layout(sid, done);
                    cx.notify();
                };
                let (on_move, on_up) = (resize.clone(), resize.clone());
                let split_el = el.on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        on_move(this, event.position, false, cx);
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| on_up(this, event.position, true, cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| resize(this, event.position, true, cx)));
                if is_side_dock && layout.side_split {
                    let tabs_tip = self.i18n.t("panel-dock-tabs");
                    v_flex()
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .child(
                            h_flex()
                                .h(z(ROW_LIST))
                                .flex_none()
                                .px(z(SP_2))
                                .items_center()
                                .justify_end()
                                .bg(p.chrome)
                                .border_b_1()
                                .border_color(p.line)
                                .child(
                                    gpui::component::button::Button::new("dock-to-tabs")
                                        .ghost()
                                        .xsmall()
                                        .icon(gpui::component::Icon::empty().path(ph!("columns")))
                                        .label(tabs_tip)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.layout_mut(sid).toggle_side_split();
                                            this.save_layout(sid, true);
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(div().flex_1().min_h_0().w_full().child(split_el))
                        .into_any_element()
                } else {
                    split_el.into_any_element()
                }
            }
        }
    }

    /// Renders open side panes as a tab bar with a one-click toggle to split side-by-side (#37).
    fn tabbed_side_dock(&mut self, sid: u64, layout: &Layout, p: &Pal, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        let panes = layout.side_panes();
        let active = layout.active_side_pane().unwrap_or(Pane::Picker);
        let plugin_views = self.plugin_views_snapshot();
        let split_tip = self.i18n.t("panel-dock-split");
        let busy_plugins = self.busy_plugins();
        let active_view = self.active_plugin_view(sid, &plugin_views).map(|(k, _)| k.clone());
        // One tab per pane; the plugin pane gets one tab per plugin view, so there's a single bar.
        let mut tabs: Vec<(String, &'static str, String, bool, Option<(String, String)>, bool, Option<moe_ui::plugin::Color>, Pane)> = vec![];
        for pane in panes.iter().copied() {
            if pane == Pane::Plugin && !plugin_views.is_empty() {
                for ((pl, id), v) in &plugin_views {
                    let on = pane == active && active_view.as_ref().is_some_and(|k| k.0 == *pl && k.1 == *id);
                    tabs.push((format!("{pl}-{id}"), plugin_icon_path(v.icon.as_deref()), v.title.clone(), on, Some((pl.clone(), id.clone())), busy_plugins.contains(pl), v.badge.as_ref().map(|b| b.color), pane));
                }
            } else {
                tabs.push((format!("{pane:?}"), pane_icon(pane), self.i18n.t(pane_key(pane)), pane == active, None, false, None, pane));
            }
        }
        let (tab_entity, tab_tr) = (cx.entity(), self.placement_labels());
        let bar = h_flex()
            .id("side-dock-tabs")
            .flex_1()
            .min_w_0()
            .gap(z(SP_1))
            .items_center()
            .overflow_hidden()
            .children(tabs.into_iter().map(|(key, ic, label, is_on, view, busy, badge, pane)| {
                let color = if is_on { p.text } else { p.muted };
                let leading: AnyElement =
                    crate::view::icon_busy(SharedString::from(format!("dock-tab-sp-{key}")), ic, crate::view::IC_SM, color, busy, p.chrome).into_any_element();
                let open = view.clone();
                let (menu_entity, menu_tr, menu_view) = (tab_entity.clone(), tab_tr.clone(), view.clone());
                h_flex()
                    .id(SharedString::from(format!("dock-tab-{key}")))
                    .debug_selector({
                        let key = key.clone();
                        move || format!("dock-tab-{key}")
                    })
                    .h(z(SP_5))
                    .flex_none()
                    .px(z(SP_2))
                    .gap(z(SP_1))
                    .items_center()
                    .rounded(z(RAD_SM))
                    .cursor_pointer()
                    .text_size(z(TXT_SM))
                    .when(is_on, |d| d.bg(p.fill).text_color(p.text).font_weight(FontWeight::MEDIUM))
                    .when(!is_on, |d| d.text_color(p.muted).hover(move |st| st.bg(p.hover).text_color(p.text)))
                    .child(leading)
                    .child(div().max_w(z(120.)).truncate().child(label))
                    .when_some(badge, |d, c| d.child(div().size(z(SP_1)).flex_none().rounded_full().bg(moe_ui::plugin::color_of(&p, c))))
                    .child(
                        div()
                            .id(SharedString::from(format!("dock-tab-x-{key}")))
                            .p(z(SP_1))
                            .rounded(z(RAD_SM))
                            .hover(move |st| st.bg(p.hover))
                            .child(crate::view::icon(ph!("x"), 10., p.subtle))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.layout_mut(sid).close_pane(pane);
                                this.save_layout(sid, true);
                                cx.notify();
                            })),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some((pl, id)) = open.clone() {
                            this.layout_mut(sid).plugin_view = Some((pl, id));
                        }
                        this.layout_mut(sid).focus_tab(pane);
                        this.save_layout(sid, true);
                        cx.notify();
                    }))
                    .context_menu(move |menu, _, _| placement_menu(menu, &menu_entity, sid, pane, Placement::Dock, menu_view.clone(), &menu_tr))
            }))
            .into_any_element();
        let split = gpui::component::button::Button::new("dock-to-split")
            .ghost()
            .small()
            .icon(gpui::component::Icon::empty().path(ph!("columns")))
            .tooltip(split_tip)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.layout_mut(sid).toggle_side_split();
                this.save_layout(sid, true);
                cx.notify();
            }))
            .into_any_element();
        self.pane_tile(sid, active, &p, Some((bar, split)), window, cx)
    }

    /// A pane in its tile: a header (what it is, close) over its content. In the tabbed dock the
    /// header carries the dock's tabs and split toggle instead of its own title.
    fn pane_tile(&mut self, sid: u64, pane: Pane, p: &Pal, dock: Option<(AnyElement, AnyElement)>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        let plugin_views = self.plugin_views_snapshot();
        let active_pv = (pane == Pane::Plugin).then(|| self.active_plugin_view(sid, &plugin_views).cloned()).flatten();
        let title = match &active_pv {
            Some((_, v)) => v.title.clone(),
            None => self.i18n.t(pane_key(pane)),
        };
        let header_icon = match &active_pv {
            Some((_, v)) => plugin_icon_path(v.icon.as_deref()),
            None => pane_icon(pane),
        };
        let body = self.pane_body(sid, pane, &plugin_views, &p, window, cx);
        let menu_entity = cx.entity();
        let items: Vec<(Pane, String, bool)> = self.pane_choices(sid).into_iter()
            .map(|q| (q, self.i18n.t(pane_key(q)), self.layout_of(sid).is_some_and(|l| l.shows(q))))
            .collect();
        let active_key_for_menu = self.shown_plugin_key(sid, &plugin_views);
        let plugin_menu_items: Vec<(String, String, String, bool)> = plugin_views
            .iter()
            .map(|((pl, id), v)| {
                let on = active_key_for_menu.as_ref().is_some_and(|k| k.0 == *pl && k.1 == *id);
                (pl.clone(), id.clone(), v.title.clone(), on)
            })
            .collect();
        let busy_plugins = self.busy_plugins();
        let (place_entity, place_tr) = (cx.entity(), self.placement_labels());
        let place_now = self.layout_of(sid).map_or(Placement::Dock, |l| l.placement(pane));
        let (dock_tabs, dock_split) = dock.unzip();
        let header_left: AnyElement = if let Some(tabs) = dock_tabs {
            tabs
        } else if pane == Pane::Plugin && !plugin_views.is_empty() {
            let active_key = active_pv.as_ref().map(|(k, _)| k);
            if plugin_views.len() > 1 {
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_1))
                    .overflow_hidden()
                    .children(plugin_views.iter().enumerate().map(|(idx, ((pl, id), v))| {
                        let is_active = active_key.is_some_and(|k| k.0 == *pl && k.1 == *id);
                        let is_busy = busy_plugins.contains(pl);
                        let (pl_c, id_c) = (pl.clone(), id.clone());
                        let ic_color = if is_active { p.text } else { p.muted };
                        let leading: AnyElement = crate::view::icon_busy(
                            SharedString::from(format!("pv-tab-sp-{idx}-{pl}-{id}")),
                            plugin_icon_path(v.icon.as_deref()),
                            crate::view::IC_SM,
                            ic_color,
                            is_busy,
                            p.chrome,
                        )
                        .into_any_element();
                        h_flex()
                            .id(SharedString::from(format!("pv-tab-{idx}-{pl}-{id}")))
                            .h(z(SP_5))
                            .px(z(SP_2))
                            .gap(z(SP_1))
                            .rounded(z(RAD_SM))
                            .cursor_pointer()
                            .text_size(z(TXT_MD))
                            .when(is_active, |d| d.bg(p.fill).text_color(p.text).font_weight(FontWeight::MEDIUM))
                            .when(!is_active, |d| d.text_color(p.muted).hover(move |st| st.bg(p.hover).text_color(p.text)))
                            .child(leading)
                            .child(div().max_w(z(130.)).truncate().child(v.title.clone()))
                            .when_some(v.badge.as_ref(), |d, b| {
                                d.child(div().size(z(SP_1)).flex_none().rounded_full().bg(moe_ui::plugin::color_of(&p, b.color)))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.show_plugin_view(sid, pl_c.clone(), id_c.clone(), cx)))
                    }))
                    .into_any_element()
            } else if let Some(((pl, id), v)) = &active_pv {
                let is_busy = busy_plugins.contains(pl);
                let leading: AnyElement =
                    crate::view::icon_busy(SharedString::from(format!("pv-hdr-sp-{pl}-{id}")), header_icon, crate::view::IC_SM, p.text, is_busy, p.chrome).into_any_element();
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_2))
                    .items_center()
                    .child(
                        h_flex()
                            .h(z(SP_5))
                            .px(z(SP_2))
                            .gap(z(SP_2))
                            .rounded(z(RAD_SM))
                            .bg(p.fill)
                            .text_color(p.text)
                            .text_size(z(TXT_MD))
                            .font_weight(FontWeight::MEDIUM)
                            .child(leading)
                            .child(div().min_w_0().truncate().child(v.title.clone())),
                    )
                    .when_some(v.badge.as_ref(), |d, b| d.child(moe_ui::plugin::plugin_badge(b, &p)))
                    .into_any_element()
            } else {
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_2))
                    .items_center()
                    .child(crate::view::icon(header_icon, crate::view::IC_MD, p.muted))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .into_any_element()
            }
        } else {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(z(SP_2))
                .items_center()
                .child(crate::view::icon(header_icon, crate::view::IC_MD, p.muted))
                .child(div().flex_1().min_w_0().truncate().child(title))
                .into_any_element()
        };
        let header_actions: Vec<AnyElement> = match &active_pv {
            Some(((pl, _), v)) => v
                .header_actions
                .iter()
                .enumerate()
                .map(|(idx, bt)| {
                    let pl_c = pl.clone();
                    let act = bt.action.clone();
                    let disabled = bt.disabled;
                    let tip = bt.label.clone();
                    let ic = plugin_icon_path(bt.icon.as_deref());
                    gpui::component::button::Button::new(SharedString::from(format!("pv-ha-{pl}-{idx}")))
                        .ghost()
                        .small()
                        .icon(gpui::component::Icon::empty().path(ic))
                        .tooltip(tip)
                        .disabled(disabled)
                        .on_click(cx.listener(move |this, _, _, _| {
                            if !disabled {
                                this.plugin_action(&pl_c, act.clone());
                            }
                        }))
                        .into_any_element()
                })
                .collect(),
            None => vec![],
        };
        let card = v_flex()
            .size_full()
            .min_w_0()
            .bg(p.card)
            .overflow_hidden()
            .child(
                h_flex()
                    .h(z(ROW_MAIN))
                    .flex_none()
                    .px(z(SP_2))
                    .gap(z(SP_1))
                    .bg(p.chrome)
                    .font_weight(FontWeight::MEDIUM)
                    .border_b_1()
                    .border_color(p.line)
                    .text_size(z(TXT_MD))
                    .text_color(p.muted)
                    .child(header_left)
                    .children(header_actions)
                    .children(dock_split)
                    .child(
                        gpui::component::button::Button::new(SharedString::from(format!("pane-place-{pane:?}")))
                            .ghost()
                            .small()
                            .icon(gpui::component::Icon::empty().path(ph!("arrow-square-out")))
                            .tooltip(self.i18n.t("panel-place"))
                            .dropdown_menu(move |menu, _, _| placement_menu(menu, &place_entity, sid, pane, place_now, None, &place_tr)),
                    )
                    // Claude's "+": every pane + plugin views as checkbox items.
                    .child(
                        gpui::component::button::Button::new(SharedString::from(format!("pane-add-{pane:?}")))
                            .ghost()
                            .small()
                            .icon(gpui::component::Icon::empty().path(ph!("plus")))
                            .tooltip(self.i18n.t("panel-add"))
                            .dropdown_menu(move |menu, _, _| {
                                let mut menu = menu.min_w(z(240.));
                                for (q, label, on) in &items {
                                    let (e, q) = (menu_entity.clone(), *q);
                                    menu = menu.item(gpui::component::menu::PopupMenuItem::new(format!("{label}   {}", pane_shortcut(q))).checked(*on).on_click(move |_, window, cx| e.update(cx, |m, cx| m.toggle_pane(q, window, cx))));
                                }
                                if !plugin_menu_items.is_empty() {
                                    menu = menu.separator();
                                    for (pl, vid, label, on) in &plugin_menu_items {
                                        let (e, pl, vid) = (menu_entity.clone(), pl.clone(), vid.clone());
                                        menu = menu.item(gpui::component::menu::PopupMenuItem::new(label.clone()).checked(*on).on_click(move |_, _, cx| {
                                            e.update(cx, |m, cx| m.toggle_plugin_view(sid, pl.clone(), vid.clone(), cx));
                                        }));
                                    }
                                }
                                menu
                            }),
                    )
                    .child(
                        gpui::component::button::Button::new(SharedString::from(format!("pane-x-{pane:?}")))
                            .ghost()
                            .small()
                            .icon(gpui::component::Icon::empty().path(ph!("x")))
                            .tooltip(self.i18n.t("panel-close"))
                            .on_click(cx.listener(move |this, _, window, cx| this.toggle_pane(pane, window, cx))),
                    ),
            )
            .child(div().flex_1().min_h_0().child(body))
            .with_animation(
                SharedString::from(format!("pane-in-{pane:?}-{}", self.panels.opened.get(&pane).copied().unwrap_or(0))),
                moe_ui::motion::timed(moe_ui::motion::PANE_IN),
                |el, t| el.opacity(t).relative().left(px((1. - t) * 24.)),
            );
        card.into_any_element()
    }

    fn pane_choices(&self, sid: u64) -> Vec<Pane> {
        let mut panes = Pane::MENU.to_vec();
        if self.sessions().get(sid).is_some_and(|s| !s.transcript().artifacts.is_empty()) {
            panes.push(Pane::Artifact);
        }
        panes
    }

    /// No pane chosen: the list, centered, with shortcuts.
    fn picker(&self, sid: u64, plugin_views: &[moe_ui::plugin::PluginViewEntry], p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        let mut list = v_flex().gap(z(SP_1)).w_full().max_w(z(340.)).px(z(SP_3));
        for q in self.pane_choices(sid) {
            let label = self.i18n.t(pane_key(q));
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("pick-{q:?}")))
                    .debug_selector(move || format!("pick-{q:?}"))
                    .h(z(ROW_MAIN))
                    .px(z(SP_3))
                    .gap(z(SP_3))
                    .rounded(z(RAD_MD))
                    .cursor_pointer()
                    .hover(move |st| st.bg(p.hover))
                    .child(crate::view::icon(pane_icon(q), 18., p.muted))
                    .child(div().flex_1().text_size(z(TXT_BASE)).text_color(p.text).child(label))
                    .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(pane_shortcut(q)))
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle_pane(q, window, cx))),
            );
        }
        if !plugin_views.is_empty() {
            list = list
                .child(div().h(z(1.)).my(z(SP_2)).bg(p.line))
                .child(
                    div()
                        .px(z(SP_3))
                        .pb(z(SP_1))
                        .text_size(z(TXT_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.subtle)
                        .child(self.i18n.t("panel-plugins-section")),
                );
            for (idx, ((pl, id), v)) in plugin_views.iter().enumerate() {
                let (pl_c, id_c) = (pl.clone(), id.clone());
                list = list.child(
                    h_flex()
                        .id(SharedString::from(format!("pick-pl-{idx}-{pl}-{id}")))
                        .h(z(ROW_MAIN))
                        .px(z(SP_3))
                        .gap(z(SP_3))
                        .rounded(z(RAD_MD))
                        .cursor_pointer()
                        .hover(move |st| st.bg(p.hover))
                        .child(crate::view::icon(plugin_icon_path(v.icon.as_deref()), 18., p.muted))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(z(TXT_BASE)).text_color(p.text).truncate().child(v.title.clone()))
                                .when_some(v.subtitle.clone(), |d, sub| {
                                    d.child(div().text_size(z(TXT_SM)).text_color(p.subtle).truncate().child(sub))
                                }),
                        )
                        .when_some(v.badge.as_ref(), |d, b| d.child(moe_ui::plugin::plugin_badge(b, &p)))
                        .on_click(cx.listener(move |this, _, _, cx| this.show_plugin_view(sid, pl_c.clone(), id_c.clone(), cx))),
                );
            }
        }
        div().id("pane-picker").size_full().overflow_y_scroll()
            .child(div().min_h_full().flex().items_center().justify_center().child(list))
            .into_any_element()
    }
}

/// "Open as popup / tile, move to dock": the entries that apply to where `pane` is now.
fn placement_menu(mut menu: PopupMenu, e: &gpui::Entity<Moe>, sid: u64, pane: Pane, now: Placement, view: Option<(String, String)>, tr: &[String; 3]) -> PopupMenu {
    for (to, label) in [(Placement::Popup, &tr[0]), (Placement::Tile, &tr[1]), (Placement::Dock, &tr[2])] {
        if to == now {
            continue;
        }
        let (e, view) = (e.clone(), view.clone());
        menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, window, cx| e.update(cx, |m, cx| m.place_pane(sid, pane, to, view.clone(), window, cx))));
    }
    menu
}
