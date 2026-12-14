//! The chibis' tests that need the whole shell (card #626, #636, #643); the places, the state machine and the views are in `moe_ui::avatar_stage`.

#[cfg(test)]
mod tests {
    use moe_ui::avatar::Mood;
    use moe_ui::avatar_stage::Slot;

    /// Hero and footer are both on the empty screen: only the big one blinks; the footer holds its rest frame.
    #[gpui::test]
    fn with_two_chibis_in_view_only_one_animates(cx: &mut gpui::TestAppContext) {
        use std::time::Duration;
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        let get = |slot| m.read_with(vcx, |m, _| m.ui.avatars.view(slot));
        let (hero, footer) = (get(Slot::Hero).expect("hero chibi"), get(Slot::Footer).expect("footer chibi"));
        assert!(!hero.read_with(vcx, |v, _| v.is_parked()) && footer.read_with(vcx, |v, _| v.is_parked()), "the big one leads");
        // The hero greets (happy), so the footer is the idle one here: it must hold still all through.
        let (h0, f0) = (hero.read_with(vcx, |v, _| v.frames()), footer.read_with(vcx, |v, _| v.frames()));
        for _ in 0..(40 * 15) {
            vcx.executor().advance_clock(Duration::from_millis(66));
            vcx.run_until_parked();
        }
        let (h1, f1) = (hero.read_with(vcx, |v, _| v.frames()) - h0, footer.read_with(vcx, |v, _| v.frames()) - f0);
        assert!(h1 > 10, "the lead blinks and tilts: {h1}");
        assert!(f1 <= 20, "the parked one only settles, got {f1} frames");
        assert!(footer.read_with(vcx, |v, _| v.is_resting()), "and holds its rest frame");
    }

    /// The footer carries a live chibi where the letter used to be, and it is the only thing ticking on an idle screen.
    #[gpui::test]
    fn the_footer_chibi_is_alive_and_stops_under_reduce_motion(cx: &mut gpui::TestAppContext) {
        use std::time::Duration;
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        let footer = m.read_with(vcx, |m, _| m.ui.avatars.view(Slot::Footer)).expect("footer chibi");
        // On the empty screen the hero leads and the footer is parked, but it still reacts: a finished turn makes it happy.
        footer.update(vcx, |v, cx| v.set_mood(Mood::Happy, cx));
        let f0 = footer.read_with(vcx, |v, _| v.frames());
        for _ in 0..60 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        let f1 = footer.read_with(vcx, |v, _| v.frames());
        assert!((54..=66).contains(&(f1 - f0)), "an active mood runs at about 30 fps, got {} frames in 2 s", f1 - f0);
        vcx.update(|_, cx| moe_ui::motion::Motion::set_reduce(cx, true));
        footer.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        let f2 = footer.read_with(vcx, |v, _| v.frames());
        for _ in 0..30 {
            vcx.executor().advance_clock(Duration::from_millis(66));
            vcx.run_until_parked();
        }
        assert!(footer.read_with(vcx, |v, _| v.frames()) - f2 <= 1, "Reduce motion: no timer, no redraw");
    }

    /// A pointer over the footer mascot makes it hop once, even while it is parked; under Reduce motion nothing moves.
    #[gpui::test]
    fn hovering_the_footer_mascot_hops_it_once(cx: &mut gpui::TestAppContext) {
        use std::time::Duration;
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        let footer = m
            .read_with(vcx, |m, _| {
                m.ui.avatars.view(Slot::Footer)
            })
            .expect("footer mascot");
        assert!(
            footer.read_with(vcx, |v, _| v.is_parked()),
            "the hero leads, the footer is parked"
        );
        let f0 = footer.read_with(vcx, |v, _| v.frames());
        footer.update(vcx, moe_ui::avatar::AvatarView::poke);
        for _ in 0..40 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        let hopped = footer.read_with(vcx, |v, _| v.frames()) - f0;
        assert!(
            (5..=14).contains(&hopped),
            "about 10 frames of 33 ms, got {hopped}"
        );
        assert!(
            footer.read_with(vcx, |v, _| v.is_resting()),
            "and back to the rest frame"
        );
        vcx.update(|_, cx| moe_ui::motion::Motion::set_reduce(cx, true));
        footer.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        let f1 = footer.read_with(vcx, |v, _| v.frames());
        footer.update(vcx, moe_ui::avatar::AvatarView::poke);
        for _ in 0..20 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        assert_eq!(
            footer.read_with(vcx, |v, _| v.frames()),
            f1,
            "Reduce motion: no hop"
        );
    }
}
