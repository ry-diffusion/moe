//! The sidebar's top row (card #492): the search field across the width and a compact "+" at its right edge.
//! The "+" opens a menu of the three ways to start something. They are the handlers the old "New project" row,
//! the "+" next to "Projects" and the File menu already called; only the entry point moved.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{PopupMenu, PopupMenuItem};
use gpui::component::{Icon, Sizable as _, h_flex};
use gpui::{AnyElement, Context, Entity, IntoElement, Styled as _, Window, div, prelude::*};

use moe_core::ph;

use crate::menu::{MoeDropdown as _};
use crate::kit::{IC_MD, icon};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{GLYPH_LG, Pal, SP_1, z};

/// What the "+" menu starts. Each maps to the handler that already existed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewAction {
    /// "What do you want to create?" (card #624).
    Idea,
    /// `NewSession` (⌘N).
    Conversation,
    /// `NewProject` (⇧⌘N).
    Project,
    /// `OpenFolder` (⌘O).
    ExistingFolder,
}

impl NewAction {
    pub const ALL: [Self; 4] = [Self::Conversation, Self::Project, Self::Idea, Self::ExistingFolder];

    fn label_key(self) -> &'static str {
        match self {
            Self::Idea => "create-menu",
            Self::Conversation => "new-menu-chat",
            Self::Project => "new-menu-project",
            Self::ExistingFolder => "new-menu-folder",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Idea => ph!("lightning"),
            Self::Conversation => ph!("chat-circle"),
            Self::Project => ph!("folder-plus"),
            Self::ExistingFolder => ph!("folder-simple"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Idea => "",
            Self::Conversation => "⌘N",
            Self::Project => "⇧⌘N",
            Self::ExistingFolder => "⌘O",
        }
    }

    /// The same calls the keyboard actions in `view/mod.rs` make.
    pub fn run<S: ShellActions>(self, m: &mut S, window: &mut Window, cx: &mut Context<S>) {
        tracing::debug!(action = ?self, "sidebar + menu");
        match self {
            Self::Idea => m.open_create(cx),
            Self::Conversation => m.new_session(window, cx),
            Self::Project => m.new_project(cx),
            Self::ExistingFolder => m.pick_folder(cx),
        }
    }
}

/// The "+" menu body for `entity`: the four ways to start, a separator, then "Talk to a bot" with the footer menu's bots.
/// The menu is the component's popup, so arrows, Enter and Esc work, and every item has a label and an icon.
pub fn new_menu<S: ShellActions + ShellReads>(entity: Entity<S>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |mut menu, _, cx| {
        for a in NewAction::ALL {
            let label = format!("{}  {}", entity.read(cx).i18n().t(a.label_key()), a.hint()).trim_end().to_string();
            let e = entity.clone();
            menu = menu.item(PopupMenuItem::new(label).icon(Icon::empty().path(a.icon())).on_click(move |_, window, cx| e.update(cx, |m, cx| a.run(m, window, cx))));
        }
        let (bots, talk, tabs) = {
            let m = entity.read(cx);
            (m.door_bot_names(), m.i18n().t("sb-footer-talk"), m.tabs_enabled())
        };
        // No "talk to a bot" in the tabs window: the Fujoshi is in every chat (card #647).
        if !bots.is_empty() && !tabs {
            menu = menu.separator().item(PopupMenuItem::label(talk));
            for b in bots {
                let e = entity.clone();
                let bot = b.clone();
                menu = menu.item(PopupMenuItem::new(format!("@{b}")).icon(Icon::empty().path(ph!("paper-plane-tilt"))).on_click(move |_, window, cx| {
                    e.update(cx, |m, cx| m.new_chat_with_bot(&bot, window, cx));
                }));
            }
        }
        menu.min_w(z(230.))
    }
}

/// The "+" button, `id` tells the sidebar's from the collapsed title bar's. `label` is its tooltip and accessible name;
/// the menu opens from the keyboard (Enter/Space) too. It is as big as the title bar's icon buttons (27 px).
pub fn new_button(id: &'static str, label: String, p: Pal, menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> AnyElement {
    Button::new(id).ghost().small().w(z(GLYPH_LG)).h(z(GLYPH_LG)).tooltip(label).child(icon(ph!("plus"), IC_MD, p.muted)).moe_dropdown(menu).into_any_element()
}

/// `search_box` fills the row, the "+" keeps its natural size at the right: a narrow sidebar shrinks the field only.
pub fn top_row(search_box: impl IntoElement, plus: AnyElement) -> impl IntoElement {
    h_flex()
        .id("sb-top")
        .debug_selector(|| "sb-top".into())
        .w_full()
        .gap(z(SP_1))
        .items_center()
        .child(div().flex_1().min_w_0().child(search_box))
        .child(div().flex_none().debug_selector(|| "sb-new".into()).child(plus))
}

#[cfg(test)]
mod tests {

    use gpui::TestAppContext;

    use super::*;

    /// The top row in a container `w` points wide, with a plain box standing in for the search field.
    struct Row(f32);

    impl gpui::Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let p = Pal::new(true);
            let plus = new_button("sb-new", "New…".into(), p, |m, _, _| m);
            div().w(gpui::px(self.0)).child(top_row(div().h(gpui::px(30.)).debug_selector(|| "sb-search".into()), plus))
        }
    }

    fn measure(cx: &mut TestAppContext, w: f32) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
        cx.update(gpui::component::init);
        let (_, vcx) = cx.add_window_view(|_, _| Row(w));
        (vcx.debug_bounds("sb-search").expect("search laid out"), vcx.debug_bounds("sb-new").expect("+ laid out"))
    }

    #[gpui::test]
    fn search_fills_the_row_and_plus_sits_at_its_right_at_normal_width(cx: &mut TestAppContext) {
        let (s, n) = measure(cx, 232.);
        assert!(s.right() <= n.left() + gpui::px(0.5), "the + is right of the search: {s:?} {n:?}");
        assert!((f32::from(s.top()) - f32::from(n.top())).abs() < 8., "one row");
        assert!((f32::from(n.right()) - 232.).abs() < 1., "the + hugs the right edge: {n:?}");
        assert!(f32::from(s.size.width) > 150., "the field takes the width: {s:?}");
    }

    #[gpui::test]
    fn narrow_sidebar_shrinks_the_field_and_keeps_the_plus(cx: &mut TestAppContext) {
        let (s_wide, n_wide) = measure(cx, 232.);
        let (s, n) = measure(cx, 90.);
        assert!(s.size.width < s_wide.size.width, "field shrinks");
        assert_eq!(n.size, n_wide.size, "the + keeps its size");
        assert!(n.size.width > gpui::px(10.) && (f32::from(n.right()) - 90.).abs() < 1., "and stays visible at the edge: {n:?}");
        assert!(s.right() <= n.left() + gpui::px(0.5));
    }
}
