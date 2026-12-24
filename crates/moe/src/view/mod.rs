//! What the shell gathers for the screens (ADR 0097): the window's frame is `moe_ui::Ui::frame`; here are the data it asks for (the title bar's
//! model, the composer's props, the menus) and the tests that need a whole `Moe`.

use gpui::{
    Context, Hsla, IntoElement, Render, Window,
    prelude::*};

use crate::app::Moe;
use crate::theme::Pal;
use moe_proto::SessionRead;

pub(crate) mod avatars;
mod chat;
pub(crate) use chat::rows_in;
#[cfg(test)]
pub(crate) use chat::transcript_rows;
mod chrome;
pub(crate) mod composer;
pub(crate) use moe_ui::iobox::{dialog_body, open_dialog_with};
pub(crate) use moe_ui::iobox::open_preview_dialog;
mod popovers;
mod session_index;
mod sidebar_footer;
mod sidebar_menus;
mod sidebar_top;

use moe_ui::card_badge::leading_card_id;
use popovers::ContextPopover;
use popovers::LimitRow;
use popovers::session_context_usage;




// Claude Desktop (CDS) icon scale calibrated for Moe's ZOOM (1.2):
// md = 20px (z(SP_4) ≈ 20.4px), sm = 16px (z(SP_4) ≈ 16.8px), xs = 12-13px (z(SP_3) ≈ 13.8px).



pub(crate) use moe_ui::kit::tokens_text;





#[cfg(test)]
pub(super) use moe_ui::sidebar_list::pulse_animation;

pub(crate) fn color_of(p: &Pal, c: moe_plugins::wit_ui::Color) -> Hsla {
    use moe_plugins::wit_ui::Color;
    match c {
        Color::Accent => p.acc,
        Color::Red => p.red,
        Color::Amber => p.amber,
        Color::Green => p.green,
        Color::Muted => p.subtle,
    }
}




#[cfg(test)]
mod glyph_tests {
    use super::*;
    use gpui::{AnimationExt as _, ElementId, div};
    use moe_ui::kit::{glyph_frame, thinking_glyph, thinking_verb_label};
    use std::{cell::Cell, rc::Rc, time::Duration};
    use crate::theme::{SP_1, z};

    struct Host {
        renders: Rc<Cell<usize>>,
        glyph: bool,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            div().child(if self.glyph { thinking_glyph(ElementId::Name("g".into()), Hsla::default()).into_any_element() } else { div().into_any_element() })
        }
    }

    #[test]
    fn frames_are_unchanged() {
        // Same frame the old continuous mapping gave at every 120 ms step and mid-step.
        let want = ["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"];
        for (i, w) in want.iter().enumerate() {
            assert_eq!(glyph_frame(i as f32 / 10.), *w);
            assert_eq!(glyph_frame((i as f32 + 0.5) / 10.), *w);
        }
        assert_eq!(glyph_frame(1.0), "✢");
    }

    /// A working glyph re-renders its view once per 120 ms frame (10 a cycle) and requests no display-link
    /// frames, so the window is not laid out every frame.
    #[gpui::test]
    fn glyph_tick_renders_at_frame_rate_not_per_display_frame(cx: &mut gpui::TestAppContext) {
        let renders = Rc::new(Cell::new(0));
        let r = renders.clone();
        let (_, vcx) = cx.add_window_view(move |_, _| Host { renders: r, glyph: true });
        let base = renders.get();
        // No display-link frame is pending: nothing for a 60-120 Hz loop to run.
        let pending = vcx.update(gpui::Window::simulate_next_frame);
        assert_eq!(pending, 0);
        for _ in 0..10 {
            vcx.executor().advance_clock(Duration::from_millis(120));
            vcx.run_until_parked();
        }
        let n = renders.get() - base;
        assert!((9..=11).contains(&n), "10 frames in one 1200 ms cycle, got {n} renders");
    }

    struct AllHost;

    impl Render for AllHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(div().size(z(SP_1)).with_animation("pulse", pulse_animation(), gpui::Styled::opacity))
                .child(crate::spinner::ispinner("spin", 20., Hsla::default()))
                .child(thinking_verb_label(ElementId::Name("verbs".into()), moe_i18n::Lang::PtBr, 1, Hsla::white()))
                // A running tool headline, a thinking preview and the connecting label.
                .child(moe_ui::shimmer::ShimmerText::new("cargo build").id("mc-sh").highlight_color(Hsla::white()).duration(Duration::from_millis(3000)))
                .child(moe_ui::shimmer::ShimmerText::new("compacting").id("compact-sh").duration(Duration::from_millis(3000)))
                .child(thinking_glyph(ElementId::Name("g".into()), Hsla::default()))
        }
    }

    /// A working agent's row pulse, toolbar spinner, verbs and glyph request no display-frame redraws.
    #[gpui::test]
    fn working_animations_request_no_display_frames(cx: &mut gpui::TestAppContext) {
        cx.update(gpui::component::init);
        let (_, vcx) = cx.add_window_view(|_, _| AllHost);
        assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0);
        for _ in 0..30 {
            vcx.executor().advance_clock(Duration::from_millis(100));
            vcx.run_until_parked();
            assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0);
        }
    }

    #[gpui::test]
    fn no_glyph_no_renders(cx: &mut gpui::TestAppContext) {
        let renders = Rc::new(Cell::new(0));
        let r = renders.clone();
        let (_, vcx) = cx.add_window_view(move |_, _| Host { renders: r, glyph: false });
        let base = renders.get();
        vcx.executor().advance_clock(Duration::from_millis(1200));
        vcx.run_until_parked();
        assert_eq!(renders.get(), base);
    }
}

/// The window's frame is `moe_ui::Ui::frame` (card #691): the shell hands it its entity and the platform's `Render` trait.
impl Render for Moe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Nothing a frame reads may wait for the Host's mailbox (card #502): the guard counts it if something does.
        let _no_waiting = moe_host::actor::render_scope();
        let started = std::time::Instant::now();
        if self.rewound.iter().any(|(sid, _)| Some(*sid) == self.current_id()) {
            cx.defer_in(window, Self::take_rewound);
        }
        let frame = moe_ui::Ui::frame(self, window, cx);
        self.publish_window_state(window, cx);
        self.ui.frame_stats.record(started.elapsed());
        frame
    }
}

#[cfg(test)]
mod busy_badge_tests {
    use moe_ui::kit::busy_badge_metrics;

    #[test]
    fn badge_is_a_fraction_of_the_icon() {
        let (sp, disc, _) = busy_badge_metrics(20.);
        assert!((0.5..=0.6).contains(&(sp / 20.)));
        assert!(disc > sp && disc < 20.);
    }
}

#[cfg(test)]
pub(crate) use moe_ui::status::status_icon;

/// Card #460 (ADR 0055, follow-up 1): the views read sessions through `Moe::sessions()`, not `host.sessions`. This
/// counts the reads that still go around that door and only lets the number go down; lower `BYPASS_READS` in the same
/// commit that removes a read. The goal is 0, so Host can leave the `Moe` entity without a view noticing.
#[cfg(test)]
mod session_reads_ratchet {
    /// Reads (and writes) that go around the door under `crates/moe/src/view`, comment lines excluded: the host's
    /// sessions, the host's concrete current session (`.cur()`), the selection (`host.current`) and `session_mut`.
    const BYPASS_READS: usize = 0;
    const PATTERNS: [&str; 4] = ["host.sessions", ".cur()", "host.current", "session_mut"];

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("the views directory") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    fn count() -> usize {
        let mut files = Vec::new();
        rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view"), &mut files);
        files
            .iter()
            .map(|p| {
                let src = std::fs::read_to_string(p).expect("a view file");
                // The test module of this file names the pattern in its own text.
                let src = src.split("mod session_reads_ratchet").next().unwrap_or_default();
                let code: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
                let squeezed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
                PATTERNS.iter().map(|pat| squeezed.matches(pat).count()).sum::<usize>()
            })
            .sum()
    }

    #[test]
    fn views_read_sessions_through_the_accessor() {
        let n = count();
        // Equal, not just "at most": a read removed must lower the constant in the same commit, so it can never creep back.
        assert_eq!(n, BYPASS_READS, "{n} bypass reads in the views ({PATTERNS:?}), the ratchet holds {BYPASS_READS}: read through `Moe::sessions()`/`current()`/`current_id()`, and lower BYPASS_READS when a read goes");
    }
}

/// Card #622: every state renders through `status_icon` in light and dark, in a box of the same size,
/// so a row never shifts when its state changes.
#[cfg(test)]
mod status_icon_tests {
    use gpui::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px};
    use moe_ui::status::Status;

    use super::{Pal, status_icon};

    struct Probe(Status, bool);

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (st, dark) = (self.0, self.1);
            div().size(px(200.)).child(div().debug_selector(|| "probe".into()).child(status_icon("probe-sp", 16., st, &Pal::new(dark))))
        }
    }

    #[gpui::test]
    fn each_state_draws_in_light_and_dark_in_one_box(cx: &mut TestAppContext) {
        let mut sizes = vec![];
        for dark in [false, true] {
            for st in Status::ALL {
                let (_, vcx) = cx.add_window_view(|_, _| Probe(st, dark));
                vcx.run_until_parked();
                let b = vcx.debug_bounds("probe").unwrap_or_else(|| panic!("{st:?} dark={dark} drew nothing"));
                sizes.push((st, dark, b.size));
            }
        }
        let first = sizes[0].2;
        for (st, dark, s) in &sizes {
            assert_eq!(*s, first, "{st:?} dark={dark} changes the box");
        }
    }
}
