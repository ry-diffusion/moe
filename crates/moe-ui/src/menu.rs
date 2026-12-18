//! Moe's own menus (card #632): the dropdown on a button and the context menu on any element, with the app's motion.
//!
//! The library's `PopupMenu` stays the engine: items, separators, disabled rows, checked rows, submenus, the keyboard (arrows,
//! Enter, Esc; it has no type-ahead) and its dismissal are all its own. What the library does not offer is a hook around the surface, so
//! the open here is built on the library's public `Popover` (dropdown) and on `anchored` (context menu) and wraps the menu in
//! [`crate::motion::leaving`]: it settles from its anchor on the snappy spring and, when dismissed, stays [`exit_duration`]
//! long fading out (closed to input) before it is really removed. Under Reduce motion that is a short fade and nothing else.
//!
//! The menu contents are the same `Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu` the library takes, so a
//! call site changes only the method name: `.dropdown_menu(f)` → `.moe_dropdown(f)`, `.context_menu(f)` → `.moe_context_menu(f)`.
//!
//! [`NativeMenus`] switches the whole thing back to the library's menus (no animation), for as long as a site needs the old ones.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::component::button::Button;
use gpui::component::menu::{ContextMenuExt as _, DropdownMenu, PopupMenu};
use gpui::component::popover::Popover;
use gpui::{
    anchored, canvas, deferred, point, Bounds, LongPressEvent, TouchPhase, div, px, Anchor, App, Context, DismissEvent, ElementId, Entity, FocusHandle, Focusable as _, Global, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Point, RenderOnce, SharedString, Styled, Subscription, Window,
};

use crate::motion::{exit_duration, leaving, Kind, Motion};

/// What a menu is built from: the library's own signature.
pub type MenuBuilder = dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu;

/// The switch back to the library's menus (default off). Set it with [`NativeMenus::set`].
#[derive(Default)]
pub struct NativeMenus(bool);

impl Global for NativeMenus {}

impl NativeMenus {
    pub fn set(cx: &mut App, native: bool) {
        cx.set_global(NativeMenus(native));
    }

    pub fn on(cx: &App) -> bool {
        cx.try_global::<NativeMenus>().is_some_and(|n| n.0)
    }
}

/// The motion of a menu anchored at `anchor`: one that grows from its bottom edge settles from below.
fn kind_for(anchor: Anchor) -> Kind {
    match anchor {
        Anchor::BottomLeft | Anchor::BottomCenter | Anchor::BottomRight => Kind::MenuUp,
        _ => Kind::Menu,
    }
}

/// A layer over the whole window, under the menu, that swallows the wheel: what is behind an open menu does not scroll (the library's
/// own context menu does the same). It does not occlude, so a click outside still reaches the menu's dismissal.
fn scroll_blocker(window: &Window) -> impl IntoElement {
    let size = window.bounds().size;
    deferred(anchored().position(point(px(0.), px(0.))).child(div().w(size.width).h(size.height).on_scroll(|_, _, cx| cx.stop_propagation())))
        .with_priority(gpui::base::POPUP_PRIORITY)
}

/// How long a dismissed menu stays on screen fading out.
fn linger(cx: &App) -> Duration {
    exit_duration(Motion::reduce(cx))
}

// ───────────────────────────────── dropdown ─────────────────────────────────

/// `.moe_dropdown(f)` on a `Button`: the library's `dropdown_menu` with Moe's motion.
pub trait MoeDropdown: DropdownMenu {
    fn moe_dropdown(self, f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> MoeDropdownMenu<Self> {
        self.moe_dropdown_with_anchor(Anchor::TopLeft, f)
    }

    fn moe_dropdown_with_anchor(mut self, anchor: impl Into<Anchor>, f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> MoeDropdownMenu<Self> {
        let id = self.interactivity().element_id.clone().unwrap_or(0.into());
        MoeDropdownMenu { id: SharedString::from(format!("moe-dropdown:{id:?}")).into(), anchor: anchor.into(), trigger: self, builder: Rc::new(f) }
    }
}

impl MoeDropdown for Button {}

#[derive(IntoElement)]
pub struct MoeDropdownMenu<T: DropdownMenu> {
    id: ElementId,
    anchor: Anchor,
    trigger: T,
    builder: Rc<MenuBuilder>,
}

#[derive(Default)]
struct DropdownState {
    menu: Option<Entity<PopupMenu>>,
    closing: bool,
}

impl<T: DropdownMenu> RenderOnce for MoeDropdownMenu<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, anchor, trigger, builder } = self;
        if NativeMenus::on(cx) {
            let builder = builder.clone();
            return trigger.dropdown_menu_with_anchor(anchor, move |m, w, c| builder(m, w, c)).into_any_element();
        }
        let state = window.use_keyed_state(id.clone(), cx, |_, _| DropdownState::default());
        let kind = kind_for(anchor);
        Popover::new(SharedString::from(format!("popover:{id:?}")))
            .appearance(false)
            .overlay_closable(false)
            .trigger(trigger)
            .anchor(anchor)
            .content(move |_, window, cx| {
                let existing = state.read(cx).menu.clone();
                let (menu, closing) = if let Some(menu) = existing {
                    (menu, state.read(cx).closing)
                } else {
                    {
                        let builder = builder.clone();
                        let menu = PopupMenu::build(window, cx, move |m, w, c| builder(m, w, c));
                        state.update(cx, |s, _| {
                            s.menu = Some(menu.clone());
                            s.closing = false;
                        });
                        menu.focus_handle(cx).focus(window, cx);
                        // The menu asks to be dismissed (Esc, a pick, a click outside): fade it out, then close the popover.
                        // Weak handles: the listener lives as long as `menu`, which `state` owns.
                        let popover = cx.entity().downgrade();
                        let st = state.downgrade();
                        window
                            .subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
                                let Some(state) = st.upgrade() else { return };
                                if state.read(cx).closing {
                                    return;
                                }
                                state.update(cx, |s, _| s.closing = true);
                                window.refresh();
                                let wait = linger(cx);
                                let (popover, st) = (popover.clone(), st.clone());
                                window
                                    .spawn(cx, async move |cx| {
                                        cx.background_executor().timer(wait).await;
                                        cx.update(|window, cx| {
                                            _ = popover.update(cx, |p, cx| p.dismiss(window, cx));
                                            _ = st.update(cx, |s, _| {
                                                s.menu = None;
                                                s.closing = false;
                                            });
                                            window.refresh();
                                        })
                                        .ok();
                                    })
                                    .detach();
                            })
                            .detach();
                        (menu, false)
                    }
                };
                div().child(scroll_blocker(window)).child(leaving(
                    div().debug_selector(|| "moe-menu".into()).child(menu),
                    SharedString::from(format!("surface:{id:?}")),
                    kind,
                    !closing,
                    cx,
                ))
            })
            .into_any_element()
    }
}

// ─────────────────────────────── context menu ───────────────────────────────

/// `.moe_context_menu(f)` on an element: a right click or a long press opens the menu at the pointer, and Shift+F10 (or the Menu key)
/// opens it under the focused element.
pub trait MoeContextMenuExt: InteractiveElement + ParentElement + Styled + IntoElement + Sized + 'static {
    #[track_caller]
    fn moe_context_menu(mut self, f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> MoeContextMenu<Self> {
        let caller = std::panic::Location::caller();
        let id = self
            .interactivity()
            .element_id
            .clone()
            .map_or_else(|| ElementId::CodeLocation(*caller), |id| ElementId::Name(format!("moe-context-menu-{id:?}").into()));
        MoeContextMenu { id, el: self, builder: Rc::new(f) }
    }
}

impl<E: InteractiveElement + ParentElement + Styled + IntoElement + Sized + 'static> MoeContextMenuExt for E {}

#[derive(IntoElement)]
pub struct MoeContextMenu<E: InteractiveElement + ParentElement + Styled + IntoElement + 'static> {
    id: ElementId,
    el: E,
    builder: Rc<MenuBuilder>,
}

#[derive(Default)]
struct ContextState {
    menu: Option<Entity<PopupMenu>>,
    at: Point<Pixels>,
    closing: bool,
    /// Where focus was when the menu opened: it goes back there when the menu has left.
    previous: Option<FocusHandle>,
    sub: Option<Subscription>,
    /// The element's bounds as of its last paint: where Shift+F10 opens the menu, and what a long press must land in.
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl<E: InteractiveElement + ParentElement + Styled + IntoElement + 'static> RenderOnce for MoeContextMenu<E> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, el, builder } = self;
        if NativeMenus::on(cx) {
            let builder = builder.clone();
            return el.context_menu(move |m, w, c| builder(m, w, c)).into_any_element();
        }
        let state = window.use_keyed_state(id.clone(), cx, |_, _| ContextState::default());
        let view = window.current_view();
        let (menu, at, closing) = {
            let s = state.read(cx);
            (s.menu.clone(), s.at, s.closing)
        };
        let bounds = state.read(cx).bounds.clone();
        let (key_state, key_builder, key_bounds) = (state.clone(), builder.clone(), bounds.clone());
        let (press_state, press_builder, press_bounds) = (state.clone(), builder.clone(), bounds.clone());
        let open_state = state.clone();
        let el = el
            .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                cx.stop_propagation();
                open_at(&open_state, builder.clone(), ev.position, view, window, cx);
            })
            .on_key_down(move |ev, window, cx| {
                let k = &ev.keystroke;
                let m = k.modifiers;
                let chord = (k.key == "f10" && m.shift && !m.control && !m.alt && !m.platform) || (k.key == "menu" && !m.modified());
                if !chord || key_state.read(cx).menu.is_some() {
                    return;
                }
                cx.stop_propagation();
                let b = key_bounds.get();
                open_at(&key_state, key_builder.clone(), point(b.origin.x, b.origin.y + b.size.height), view, window, cx);
            })
            .child(canvas(
                |_, _, _| (),
                move |b, (), window, _| {
                    press_bounds.set(b);
                    let (state, builder, bounds) = (press_state.clone(), press_builder.clone(), press_bounds.clone());
                    window.on_mouse_event(move |ev: &LongPressEvent, phase, window, cx| {
                        let on_it = bounds.get().contains(&ev.start_position);
                        if phase.bubble() && ev.phase == TouchPhase::Started && on_it && !window.default_prevented() && state.read(cx).menu.is_none() {
                            // Claim the gesture, as the library's own long-press listeners do.
                            window.prevent_default();
                            cx.stop_propagation();
                            open_at(&state, builder.clone(), ev.start_position, view, window, cx);
                        }
                    });
                },
            ).absolute().size_full());
        let surface = menu.map(|menu| {
            let kind = Kind::Menu;
            div().child(scroll_blocker(window)).child(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).anchor(Anchor::TopLeft).child(leaving(
                div().debug_selector(|| "moe-menu".into()).child(menu),
                SharedString::from(format!("surface:{id:?}")),
                kind,
                !closing,
                cx,
            )))
            .with_priority(gpui::base::POPUP_PRIORITY))
        });
        el.children(surface.map(IntoElement::into_any_element)).into_any_element()
    }
}

/// Builds the menu at `at` (after the press, so focus has settled) and wires its dismissal to the fade-out.
fn open_at(state: &Entity<ContextState>, builder: Rc<MenuBuilder>, at: Point<Pixels>, view: gpui::EntityId, window: &mut Window, cx: &mut App) {
    let state = state.clone();
    window.defer(cx, move |window, cx| {
        let menu = PopupMenu::build(window, cx, move |m, w, c| builder(m, w, c));
        // Nothing to offer: nothing is drawn, nothing would dismiss it.
        if menu.read(cx).is_empty() {
            return;
        }
        let previous = window.focused(cx);
        let sub = {
            let st = state.downgrade();
            window.subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
                let Some(state) = st.upgrade() else { return };
                if state.read(cx).closing {
                    return;
                }
                state.update(cx, |s, _| s.closing = true);
                cx.notify(view);
                let wait = linger(cx);
                let st = st.clone();
                window
                    .spawn(cx, async move |cx| {
                        cx.background_executor().timer(wait).await;
                        cx.update(|window, cx| {
                            let back = st
                                .update(cx, |s, _| {
                                    s.menu = None;
                                    s.closing = false;
                                    s.sub = None;
                                    s.previous.take()
                                })
                                .ok()
                                .flatten();
                            if let Some(h) = back {
                                h.focus(window, cx);
                            }
                            cx.notify(view);
                        })
                        .ok();
                    })
                    .detach();
            })
        };
        menu.focus_handle(cx).focus(window, cx);
        state.update(cx, |s, _| {
            *s = ContextState { menu: Some(menu), at, closing: false, previous, sub: Some(sub), bounds: s.bounds.clone() };
        });
        cx.notify(view);
    });
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::component::button::Button;
    use gpui::component::menu::PopupMenuItem;
    use gpui::{point, size, Render, TestAppContext, VisualTestContext};

    use super::*;
    use crate::motion::{EXIT_DURATION, REDUCED_FADE};

    type Log = Rc<RefCell<Vec<&'static str>>>;

    /// A dropdown button on the left and a context-menu row on the right: the shapes of the 12 sites.
    struct Host {
        log: Log,
        focus: FocusHandle,
        /// Wheel events that reached the strip behind the menus.
        wheel: Rc<Cell<u32>>,
    }

    fn menu_items(log: Log) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |menu, _, _| {
            let pick = |name: &'static str, log: &Log| {
                let log = log.clone();
                move |_: &gpui::ClickEvent, _: &mut Window, _: &mut App| log.borrow_mut().push(name)
            };
            menu.item(PopupMenuItem::new("First").on_click(pick("first", &log)))
                .item(PopupMenuItem::new("Off").disabled(true).on_click(pick("off", &log)))
                .separator()
                .item(PopupMenuItem::new("Third").checked(true).on_click(pick("third", &log)))
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(div().w(px(120.)).h(px(30.)).child(Button::new("trigger").label("Menu").moe_dropdown(menu_items(self.log.clone()))))
                .child(
                    div()
                        .id("row")
                        .track_focus(&self.focus)
                        .debug_selector(|| "row".into())
                        .mt(px(100.))
                        .w(px(300.))
                        .h(px(40.))
                        .moe_context_menu(menu_items(self.log.clone())),
                )
                .child(div().id("behind").absolute().left(px(400.)).top(px(300.)).w(px(200.)).h(px(100.)).on_scroll({
                    let wheel = self.wheel.clone();
                    move |_, _, _| wheel.set(wheel.get() + 1)
                }))
        }
    }

    fn open_window(cx: &mut TestAppContext, native: bool, reduce: bool) -> (Log, &mut VisualTestContext) {
        let (log, _, vcx) = open_window_with(cx, native, reduce);
        (log, vcx)
    }

    fn open_window_with(cx: &mut TestAppContext, native: bool, reduce: bool) -> (Log, Rc<Cell<u32>>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui::component::init(cx);
            NativeMenus::set(cx, native);
            Motion::set_reduce(cx, reduce);
        });
        let log = Log::default();
        let l = log.clone();
        let wheel = Rc::new(Cell::new(0));
        let w = wheel.clone();
        let (_, vcx) = cx.add_window_view(move |_, cx| Host { log: l, focus: cx.focus_handle(), wheel: w });
        vcx.simulate_resize(size(px(600.), px(400.)));
        (log, wheel, vcx)
    }

    fn settle(vcx: &mut VisualTestContext, by: Duration) {
        vcx.executor().advance_clock(by);
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }

    fn shown(vcx: &mut VisualTestContext) -> bool {
        vcx.debug_bounds("moe-menu").is_some()
    }

    fn open_dropdown(vcx: &mut VisualTestContext) {
        vcx.simulate_click(point(px(20.), px(15.)), gpui::Modifiers::default());
        settle(vcx, Duration::from_millis(50));
    }

    fn open_context(vcx: &mut VisualTestContext) {
        vcx.simulate_event(gpui::MouseDownEvent { position: point(px(50.), px(150.)), button: MouseButton::Right, modifiers: gpui::Modifiers::default(), click_count: 1, first_mouse: false });
        settle(vcx, Duration::from_millis(50));
    }

    /// The same keys on both engines give the same final state: down, down (the disabled row is skipped), Enter.
    fn pick_by_keyboard(native: bool, context: bool, cx: &mut TestAppContext) -> Vec<&'static str> {
        let (log, vcx) = open_window(cx, native, false);
        if context { open_context(vcx) } else { open_dropdown(vcx) }
        assert!(native || shown(vcx), "menu is open");
        vcx.simulate_keystrokes("down down enter");
        settle(vcx, EXIT_DURATION + Duration::from_millis(100));
        assert!(!shown(vcx), "and gone after the pick (native={native})");
        log.borrow().clone()
    }

    #[gpui::test]
    fn dropdown_keyboard_matches_the_library_menu(cx: &mut TestAppContext) {
        let mine = pick_by_keyboard(false, false, cx);
        let theirs = pick_by_keyboard(true, false, cx);
        assert_eq!(mine, theirs, "same final state");
        assert_eq!(mine.len(), 1, "one pick: {mine:?}");
        assert_ne!(mine[0], "off", "a disabled row is never picked");
    }

    #[gpui::test]
    fn context_menu_keyboard_matches_the_library_menu(cx: &mut TestAppContext) {
        let mine = pick_by_keyboard(false, true, cx);
        let theirs = pick_by_keyboard(true, true, cx);
        assert_eq!(mine, theirs, "same final state");
        assert_eq!(mine.len(), 1, "one pick: {mine:?}");
    }

    /// A submenu opens with Right and its item is picked with Enter, on both engines.
    #[gpui::test]
    fn a_submenu_opens_with_the_right_arrow(cx: &mut TestAppContext) {
        let mut results = vec![];
        for native in [false, true] {
            cx.update(|cx| {
                gpui::component::init(cx);
                NativeMenus::set(cx, native);
            });
            let log = Log::default();
            let l = log.clone();
            let (_, vcx) = cx.add_window_view(move |_, _| SubHost { log: l });
            vcx.simulate_resize(size(px(600.), px(400.)));
            vcx.simulate_click(point(px(20.), px(15.)), gpui::Modifiers::default());
            settle(vcx, Duration::from_millis(50));
            vcx.simulate_keystrokes("down right down enter");
            settle(vcx, EXIT_DURATION + Duration::from_millis(100));
            results.push(log.borrow().clone());
        }
        assert_eq!(results[0], results[1], "same final state");
        assert_eq!(results[0], vec!["inner-b"]);
    }

    struct SubHost {
        log: Log,
    }

    impl Render for SubHost {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let log = self.log.clone();
            let _ = (window, cx);
            div().size_full().child(Button::new("trigger").label("Menu").moe_dropdown(move |menu, window, cx| {
                let l = log.clone();
                let sub = PopupMenu::build(window, cx, move |m, _, _| {
                    let (a, b) = (l.clone(), l.clone());
                    m.item(PopupMenuItem::new("A").on_click(move |_, _, _| a.borrow_mut().push("inner-a")))
                        .item(PopupMenuItem::new("B").on_click(move |_, _, _| b.borrow_mut().push("inner-b")))
                });
                menu.item(PopupMenuItem::submenu("More", sub))
            }))
        }
    }

    #[gpui::test]
    fn escape_closes_without_a_pick(cx: &mut TestAppContext) {
        for context in [false, true] {
            let (log, vcx) = open_window(cx, false, false);
            if context { open_context(vcx) } else { open_dropdown(vcx) }
            assert!(shown(vcx), "open (context={context})");
            vcx.simulate_keystrokes("escape");
            settle(vcx, Duration::from_millis(40));
            assert!(shown(vcx), "still fading out 40 ms after Esc (context={context})");
            settle(vcx, EXIT_DURATION);
            assert!(!shown(vcx), "gone after the exit (context={context})");
            assert!(log.borrow().is_empty());
        }
    }

    #[gpui::test]
    fn a_click_outside_closes_it(cx: &mut TestAppContext) {
        for context in [false, true] {
            let (log, vcx) = open_window(cx, false, false);
            if context { open_context(vcx) } else { open_dropdown(vcx) }
            assert!(shown(vcx));
            vcx.simulate_click(point(px(550.), px(380.)), gpui::Modifiers::default());
            settle(vcx, EXIT_DURATION + Duration::from_millis(100));
            assert!(!shown(vcx), "closed by the click outside (context={context})");
            assert!(log.borrow().is_empty());
        }
    }

    /// Idle CPU: once a menu has left no animation asks for another frame (the exit did, as the control shows).
    #[gpui::test]
    fn nothing_runs_once_the_menu_has_left(cx: &mut TestAppContext) {
        for (context, reduce) in [(false, false), (true, false), (false, true)] {
            let (_, vcx) = open_window(cx, false, reduce);
            if context { open_context(vcx) } else { open_dropdown(vcx) }
            vcx.simulate_keystrokes("escape");
            vcx.executor().advance_clock(Duration::from_millis(20));
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let asked = vcx.update(gpui::Window::simulate_next_frame);
            assert!(asked > 0, "the exit asks for frames (context={context}, reduce={reduce})");
            settle(vcx, EXIT_DURATION + Duration::from_millis(100));
            settle(vcx, Duration::from_millis(50));
            assert!(!shown(vcx));
            vcx.update(gpui::Window::simulate_next_frame);
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let left = vcx.update(gpui::Window::simulate_next_frame);
            assert_eq!(left, 0, "no frame requested after the exit (context={context}, reduce={reduce})");
        }
    }

    #[gpui::test]
    fn a_menu_can_be_opened_again_after_it_left(cx: &mut TestAppContext) {
        let (log, vcx) = open_window(cx, false, false);
        for _ in 0..2 {
            open_dropdown(vcx);
            assert!(shown(vcx));
            vcx.simulate_keystrokes("down enter");
            settle(vcx, EXIT_DURATION + Duration::from_millis(100));
            assert!(!shown(vcx));
        }
        assert_eq!(*log.borrow(), vec!["first", "first"]);
    }

    /// Reduce motion: the menu leaves after the short fade (no spring), and takes no longer than that.
    #[gpui::test]
    fn reduce_motion_leaves_after_the_short_fade(cx: &mut TestAppContext) {
        let (_, vcx) = open_window(cx, false, true);
        open_dropdown(vcx);
        assert!(shown(vcx));
        vcx.simulate_keystrokes("escape");
        settle(vcx, REDUCED_FADE / 2);
        assert!(shown(vcx), "mid-fade");
        settle(vcx, REDUCED_FADE);
        assert!(!shown(vcx), "gone after the fade");
        assert_eq!(vcx.update(|_, cx| linger(cx)), REDUCED_FADE);
    }

    fn focus_row(vcx: &mut VisualTestContext) {
        vcx.update(|w, cx| {
            let handle = w.root::<Host>().flatten().unwrap().read(cx).focus.clone();
            handle.focus(w, cx);
        });
    }

    /// Shift+F10 (and the Menu key) open the menu of the focused element, under it; with or without Reduce motion.
    #[gpui::test]
    fn shift_f10_opens_the_focused_elements_menu(cx: &mut TestAppContext) {
        for (reduce, keys) in [(false, "shift-f10"), (true, "shift-f10"), (false, "menu")] {
            let (log, vcx) = open_window(cx, false, reduce);
            focus_row(vcx);
            assert!(!shown(vcx));
            vcx.simulate_keystrokes(keys);
            settle(vcx, Duration::from_millis(50));
            assert!(shown(vcx), "{keys} opens it (reduce={reduce})");
            let row = vcx.debug_bounds("row").unwrap();
            let menu = vcx.debug_bounds("moe-menu").unwrap();
            assert!(menu.origin.y >= row.bottom() - px(6.), "under the row: {menu:?} vs {row:?}");
            vcx.simulate_keystrokes("down enter");
            settle(vcx, EXIT_DURATION + Duration::from_millis(100));
            assert!(!shown(vcx));
            assert_eq!(*log.borrow(), vec!["first"], "the keyboard works as after a right click");
        }
    }

    /// Chords with the platform key (secondary-) or a bare F10 are not the menu's: they pass.
    #[gpui::test]
    fn other_chords_do_not_open_it(cx: &mut TestAppContext) {
        let (_, vcx) = open_window(cx, false, false);
        focus_row(vcx);
        for keys in ["f10", "secondary-shift-f10", "ctrl-shift-f10", "secondary-menu"] {
            vcx.simulate_keystrokes(keys);
            settle(vcx, Duration::from_millis(50));
            assert!(!shown(vcx), "{keys} leaves it closed");
        }
    }

    #[gpui::test]
    fn a_long_press_opens_the_menu_where_it_lands(cx: &mut TestAppContext) {
        let press = |at: gpui::Point<Pixels>| gpui::LongPressEvent { phase: TouchPhase::Started, start_position: at, position: at };
        let (_, vcx) = open_window(cx, false, false);
        vcx.simulate_event(press(point(px(500.), px(350.))));
        settle(vcx, Duration::from_millis(50));
        assert!(!shown(vcx), "a long press elsewhere does nothing");
        vcx.simulate_event(press(point(px(50.), px(150.))));
        settle(vcx, Duration::from_millis(50));
        assert!(shown(vcx), "a long press on the row opens it");
        let menu = vcx.debug_bounds("moe-menu").unwrap();
        assert!((menu.origin.x - px(50.)).abs() < px(6.) && (menu.origin.y - px(150.)).abs() < px(6.), "at the finger: {menu:?}");
    }

    /// Nothing behind an open menu scrolls, for both menus; it scrolls again once the menu has left.
    #[gpui::test]
    fn the_wheel_is_blocked_behind_an_open_menu(cx: &mut TestAppContext) {
        let wheel_at = |vcx: &mut VisualTestContext| {
            vcx.simulate_event(gpui::ScrollEvent {
                position: point(px(500.), px(350.)),
                delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-20.))),
                modifiers: gpui::Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: gpui::ScrollSource::Pointer,
            });
        };
        for context in [false, true] {
            let (_, wheel, vcx) = open_window_with(cx, false, false);
            wheel_at(vcx);
            assert_eq!(wheel.get(), 1, "scrolls with no menu (context={context})");
            if context { open_context(vcx) } else { open_dropdown(vcx) }
            assert!(shown(vcx));
            wheel_at(vcx);
            assert_eq!(wheel.get(), 1, "blocked while open (context={context})");
            vcx.simulate_keystrokes("escape");
            settle(vcx, EXIT_DURATION + Duration::from_millis(100));
            wheel_at(vcx);
            assert_eq!(wheel.get(), 2, "scrolls again once it has left (context={context})");
        }
    }

    #[test]
    fn upward_menus_settle_from_below() {
        assert_eq!(kind_for(Anchor::BottomLeft), Kind::MenuUp);
        assert_eq!(kind_for(Anchor::TopLeft), Kind::Menu);
        assert!(Kind::Menu.distance() < 0. && Kind::MenuUp.distance() > 0.);
        assert_eq!(Kind::Menu.spring(), crate::motion::SNAPPY);
    }
}
