//! The sidebar's top row (card #492): the search field across the width and a compact "+" at its right edge.
//! The "+" opens a menu of the three ways to start something. They are the handlers the old "New project" row,
//! the "+" next to "Projects" and the File menu already called; only the entry point moved.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui::component::{Icon, Sizable as _, h_flex};
use gpui::{AnyElement, Context, Entity, IntoElement, Styled as _, Window, div, prelude::*};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, GLYPH_LG};
use super::{IC_MD, icon};

/// What the "+" menu starts. Each maps to the handler that already existed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum NewAction {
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
    pub(super) const ALL: [Self; 4] = [Self::Conversation, Self::Project, Self::Idea, Self::ExistingFolder];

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
    pub(super) fn run(self, m: &mut Moe, window: &mut Window, cx: &mut Context<Moe>) {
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
pub(super) fn new_menu(entity: Entity<Moe>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |mut menu, _, cx| {
        for a in NewAction::ALL {
            let label = format!("{}  {}", entity.read(cx).i18n.t(a.label_key()), a.hint()).trim_end().to_string();
            let e = entity.clone();
            menu = menu.item(PopupMenuItem::new(label).icon(Icon::empty().path(a.icon())).on_click(move |_, window, cx| e.update(cx, |m, cx| a.run(m, window, cx))));
        }
        let (bots, talk) = {
            let m = entity.read(cx);
            (m.door_bots().iter().map(|b| b.name.clone()).collect::<Vec<_>>(), m.i18n.t("sb-footer-talk"))
        };
        // No "talk to a bot" in the tabs window: the Fujoshi is in every chat (card #647).
        if !bots.is_empty() && !crate::app::tabs_enabled() {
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
pub(super) fn new_button(id: &'static str, label: String, p: Pal, menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> AnyElement {
    Button::new(id).ghost().small().w(z(GLYPH_LG)).h(z(GLYPH_LG)).tooltip(label).child(icon(ph!("plus"), IC_MD, p.muted)).dropdown_menu(menu).into_any_element()
}

/// `search_box` fills the row, the "+" keeps its natural size at the right: a narrow sidebar shrinks the field only.
pub(super) fn top_row(search_box: impl IntoElement, plus: AnyElement) -> impl IntoElement {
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
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::TestAppContext;

    use super::*;
    use crate::app::characterization::moe;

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

    struct Counting(Rc<Cell<u32>>);

    impl moe_ui::platform::Platform for Counting {
        fn pick_paths(&self, cx: &mut gpui::App, _: moe_ui::platform::PickPaths) -> gpui::Task<Option<Vec<std::path::PathBuf>>> {
            self.0.set(self.0.get() + 1);
            cx.spawn(async move |_| None)
        }
        fn pick_new_path(&self, cx: &mut gpui::App, _: &std::path::Path, _: Option<&str>) -> gpui::Task<Option<std::path::PathBuf>> {
            cx.spawn(async move |_| None)
        }
        fn read_clipboard(&self, _: &gpui::App) -> Option<gpui::ClipboardItem> {
            None
        }
        fn open_path(&self, _: &std::ffi::OsStr) -> std::io::Result<()> {
            Ok(())
        }
        fn open_in_app(&self, _: &std::path::Path, _: Option<&str>) -> std::io::Result<()> {
            Ok(())
        }
        fn installed_editors(&self) -> Vec<&'static str> {
            vec![]
        }
    }

    /// The three menu items reach the handlers the old row, the old "+" and the File menu reached: the conversation
    /// opens the new-chat screen, the other two each ask for one folder picker.
    #[gpui::test]
    fn menu_items_call_the_original_handlers(cx: &mut TestAppContext) {
        let picks = Rc::new(Cell::new(0));
        let (m, vcx) = moe(cx);
        vcx.update(|_, cx| moe_ui::platform::install(cx, Counting(picks.clone())));
        for (action, want_picks) in [(NewAction::Project, 1), (NewAction::ExistingFolder, 2)] {
            m.update_in(vcx, |m, window, cx| action.run(m, window, cx));
            vcx.run_until_parked();
            assert_eq!(picks.get(), want_picks, "{action:?} opens the folder picker once");
        }
        m.update_in(vcx, |m, window, cx| {
            m.board = Some(std::path::PathBuf::from("/tmp/x492"));
            NewAction::Conversation.run(m, window, cx);
        });
        assert!(m.read_with(vcx, |m, _| matches!(m.current_screen(), moe_ui::nav::Screen::NewChat)), "Conversation opens the new chat");
        assert_eq!(picks.get(), 2, "and asks for no folder");
    }

    /// The existing shortcuts (⌘N, ⇧⌘N, ⌘O) still reach their actions, now that the row is gone.
    #[gpui::test]
    fn keyboard_actions_still_work(cx: &mut TestAppContext) {
        let picks = Rc::new(Cell::new(0));
        let (m, vcx) = moe(cx);
        vcx.update(|_, cx| moe_ui::platform::install(cx, Counting(picks.clone())));
        m.update_in(vcx, |m, window, cx| {
            m.board = Some(std::path::PathBuf::from("/tmp/x492"));
            window.focus(&m.focus, cx);
        });
        vcx.dispatch_action(crate::app::NewSession);
        assert!(m.read_with(vcx, |m, _| matches!(m.current_screen(), moe_ui::nav::Screen::NewChat)));
        vcx.dispatch_action(crate::app::NewProject);
        vcx.dispatch_action(crate::app::OpenFolder);
        assert_eq!(picks.get(), 2);
    }

    /// The sidebar in the real window draws the one row, and the "+" menu carries all three actions with labels in both languages.
    #[gpui::test]
    fn sidebar_draws_one_top_row_with_a_labelled_plus(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("sb-top").is_some() && vcx.debug_bounds("sb-new").is_some(), "top row drawn");
        assert!(vcx.debug_bounds("sb-search-wrap").is_some(), "search kept");
        assert!(vcx.debug_bounds("sb-new-chat").is_none(), "the wide New chat button is gone");
        let (s, n) = (vcx.debug_bounds("sb-search-wrap").unwrap(), vcx.debug_bounds("sb-new").unwrap());
        assert!(s.right() <= n.left() + gpui::px(1.), "search and + share a row: {s:?} {n:?}");
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = moe_i18n::I18n::new(lang);
            for k in ["new-menu", "create-menu", "new-menu-chat", "new-menu-project", "new-menu-folder", "sb-footer-talk"] {
                assert_ne!(i.t(k), k, "{} has {k}", lang.code());
            }
        }
    }

    /// With the sidebar collapsed the "+" moves to the title bar.
    #[gpui::test]
    fn collapsed_sidebar_puts_the_plus_in_the_title_bar(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = false;
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("tb-new").is_some(), "the + is in the title bar");
    }
}
