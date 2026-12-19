//! The character's tests that need the whole shell. Since card #732 no character is drawn in the chrome: the sidebar's footer
//! has a plain avatar with the user's initials. The places, the state machine and the views are in `moe_ui::avatar_stage`.

#[cfg(test)]
mod tests {
    use moe_ui::avatar_stage::Slot;

    /// The footer draws the plain avatar and no character view exists for it (card #732).
    #[gpui::test]
    fn the_footer_draws_initials_and_no_character(cx: &mut gpui::TestAppContext) {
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
        assert!(m.read_with(vcx, |m, _| m.ui.avatars.view(Slot::Footer)).is_none(), "no character in the footer");
    }
}
