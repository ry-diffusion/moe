//! The sidebar's top row (card #492): the search field across the width and a compact "+" at its right edge.
//! The "+" opens a menu of the three ways to start something. They are the handlers the old "New project" row,
//! the "+" next to "Projects" and the File menu already called; only the entry point moved.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui::component::{Sizable as _, h_flex};
use gpui::{AnyElement, Context, Entity, IntoElement, Window, div, prelude::*};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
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
    pub(super) const ALL: [Self; 4] = [Self::Idea, Self::Conversation, Self::Project, Self::ExistingFolder];

    fn label_key(self) -> &'static str {
        match self {
            Self::Idea => "create-menu",
            Self::Conversation => "new-menu-chat",
            Self::Project => "new-project",
            Self::ExistingFolder => "new-menu-folder",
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

/// The "+" menu body for `entity`.
pub(super) fn new_menu(entity: Entity<Moe>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |mut menu, _, cx| {
        for a in NewAction::ALL {
            let label = format!("{}  {}", entity.read(cx).i18n.t(a.label_key()), a.hint()).trim_end().to_string();
            let e = entity.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| e.update(cx, |m, cx| a.run(m, window, cx))));
        }
        menu.min_w(z(210.))
    }
}

/// The "+" button. `label` is both its tooltip and its accessible name; the menu opens from the keyboard (Enter/Space) too.
pub(super) fn new_button(label: String, p: Pal, menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> AnyElement {
    Button::new("sb-new").ghost().small().tooltip(label).child(icon(ph!("plus"), IC_MD, p.muted)).dropdown_menu(menu).into_any_element()
}

/// The redesigned layout's menu button: the big "New chat" row below is the obvious start, so this one is the quiet
/// "more ways to start" (an idea, a project, a folder); "Start from an idea" (card #624) lives here, next to the "New chat" row.
pub(super) fn more_button(label: String, p: Pal, menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> AnyElement {
    Button::new("sb-new").ghost().small().tooltip(label).child(icon(ph!("folder-plus"), IC_MD, p.muted)).dropdown_menu(menu).into_any_element()
}

/// The obvious "New chat" row at the top of the redesigned sidebar: a full-width accent-outlined button with the shortcut.
/// It is a real button, so Tab reaches it and Enter/Space press it; `label` is its accessible name.
pub(super) fn new_chat_row(label: String, p: Pal, on_click: impl Fn(&mut Window, &mut gpui::App) + 'static) -> AnyElement {
    Button::new("sb-new-chat")
        .outline()
        .small()
        .w_full()
        .tooltip(format!("{label}  ⌘N"))
        .child(
            h_flex()
                .w_full()
                .gap(z(8.))
                .items_center()
                .child(icon(ph!("plus"), IC_MD, p.acc))
                .child(div().flex_1().min_w_0().truncate().text_size(z(13.5)).text_color(p.text).child(label))
                .child(div().flex_none().text_size(z(11.5)).text_color(p.subtle).child("⌘N")),
        )
        .on_click(move |_, window, cx| on_click(window, cx))
        .into_any_element()
}

/// `search_box` fills the row, the "+" keeps its natural size at the right: a narrow sidebar shrinks the field only.
pub(super) fn top_row(search_box: impl IntoElement, plus: AnyElement) -> impl IntoElement {
    h_flex()
        .id("sb-top")
        .debug_selector(|| "sb-top".into())
        .w_full()
        .gap(z(4.))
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
            let plus = new_button("New…".into(), p, |m, _, _| m);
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
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = moe_i18n::I18n::new(lang);
            for k in ["new-menu", "create-menu", "new-menu-chat", "new-project", "new-menu-folder"] {
                assert_ne!(i.t(k), k, "{} has {k}", lang.code());
            }
        }
    }
}
