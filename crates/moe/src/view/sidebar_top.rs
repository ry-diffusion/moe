//! The sidebar's top row (card #492): the views live in `moe_ui::sidebar_top`; what stays here are the tests that need the whole `Moe`.

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::TestAppContext;
    use moe_ui::sidebar_top::NewAction;

    use crate::app::characterization::moe;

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
