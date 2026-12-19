//! The character's tests that need the whole shell. Since card #732 no character is drawn in the chrome: the welcome screen has
//! a title only and the sidebar's footer a plain avatar with the user's initials. The places, the state machine and the views are
//! in `moe_ui::avatar_stage`; they are left for the group chat and for the transcript of before card #734.

#[cfg(test)]
mod tests {
    /// The welcome screen and the sidebar are both on screen: neither makes a character view, in either theme (card #732).
    #[gpui::test]
    fn no_character_is_drawn_outside_a_transcript(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        for mode in ["light", "dark"] {
            m.update_in(vcx, |_, window, cx| {
                moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
                cx.notify();
            });
            for _ in 0..20 {
                vcx.executor().advance_clock(std::time::Duration::from_millis(66));
                vcx.run_until_parked();
            }
            assert!(m.read_with(vcx, |m, _| matches!(m.current_screen(), moe_ui::nav::Screen::NewChat)), "{mode}: the welcome screen");
            assert!(vcx.debug_bounds("hero-title").is_some(), "{mode}: the welcome screen draws its title");
            assert!(vcx.debug_bounds("sb-footer").is_some(), "{mode}: and the sidebar its footer");
            assert_eq!(m.read_with(vcx, |m, _| m.ui.avatars.slots()), vec![], "{mode}: no character view exists");
        }
    }

    /// The footer draws the plain avatar: a small square with initials beside the name.
    #[gpui::test]
    fn the_footer_draws_initials(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        let avatar = vcx.debug_bounds("sb-account-avatar").expect("the plain avatar");
        let side = moe_ui::theme::z(moe_ui::sidebar_footer::AVATAR);
        assert!((avatar.size.width - side).abs() <= gpui::px(1.) && (avatar.size.height - side).abs() <= gpui::px(1.), "a small square: {avatar:?}");
        assert!(vcx.debug_bounds("sb-account-name").is_some(), "the name beside it");
    }
}
