//! Moe's motion, in one place (card #620). Every spring, duration and travel distance of the app is named here;
//! a screen never writes its own curve. `scripts/check-motion.sh` greps the other files for inline curves.
//!
//! The springs follow `SwiftUI`: a `response` (the period, in seconds) and a damping ratio (1.0 = no bounce).
//! They run on gpui's `with_spring`, so they are interruptible (a retarget in mid-flight continues from the
//! current position and velocity, with no jump) and they stop asking for frames the moment they settle: nothing
//! animates, and nothing re-renders, once a transition is over.
//!
//! Reduce motion (the macOS accessibility setting, mirrored in [`Motion`]) turns every transition into a short
//! fade: no offset, no scale, no height change. gpui's own `cx.reduce_motion()` is left alone on purpose: it jumps
//! straight to the end state, with no fade at all.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Global, InteractiveElement, IntoElement, ParentElement, SpringAnimation, SpringConfig, Styled, px,
};

/// A SwiftUI-style spring: `response` is the period in seconds, `damping` the ratio (1.0 = critically damped).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub response: f32,
    pub damping: f32,
}

impl Spring {
    /// Unit mass: stiffness = (2π/response)², damping = 2·ratio·(2π/response).
    pub fn config(self) -> SpringConfig {
        let w = std::f32::consts::TAU / self.response;
        SpringConfig::new(w * w, 2. * self.damping * w, 1.)
    }
}

/// ~0.35 s, no bounce: things that come in and go out (dialogs, popovers, menus, banners, chat lines, tabs).
pub const SMOOTH: Spring = Spring { response: 0.35, damping: 1.0 };
/// ~0.25 s with a slight bounce, only where the gesture asks for it (a tool card's height).
pub const SNAPPY: Spring = Spring { response: 0.25, damping: 0.85 };

/// What an exit runs on (card #633): the smooth spring, faster, so leaving is shorter than arriving.
pub const EXIT: Spring = Spring { response: 0.16, damping: 1.0 };
/// How long an exiting item stays in the tree: the [`EXIT`] spring settled within 1 %, rounded up. The model removes the item
/// after this, on a timer of exactly this length (never on the render clock: nothing renders while it waits).
pub const EXIT_DURATION: Duration = Duration::from_millis(200);

/// The wait before an exiting item leaves the model. Under Reduce motion it is the [`REDUCED_FADE`], the only fade.
pub fn exit_duration(reduce: bool) -> Duration {
    if reduce { REDUCED_FADE } else { EXIT_DURATION }
}

/// How long a live arrival keeps its entry wrapper: past the slowest spring's settle, so nothing is cut short, and short
/// enough that a row scrolled back into view much later does not play again.
pub const ENTER_WINDOW: Duration = Duration::from_millis(1500);

/// Durations of the timeline-driven one-shots (geometry that is not a spring: a panel's width, a progress fill). All use
/// [`ease_move`]. gpui's own reduce-motion flag makes them land on the end state at once.
pub const STEP_IN: Duration = Duration::from_millis(220);
pub const PANEL: Duration = Duration::from_millis(240);
pub const SLIDE: Duration = Duration::from_millis(160);
pub const PANE_IN: Duration = Duration::from_millis(300);
pub const FILL: Duration = Duration::from_millis(500);
pub const SPLASH: Duration = Duration::from_millis(600);

/// The only fade under reduce motion.
pub const REDUCED_FADE: Duration = Duration::from_millis(150);

/// Dialogs, sheets and confirmations settle from this far above (GPUI cannot scale a plain element).
pub const SETTLE_DISTANCE: f32 = 4.;
/// Popovers and menus slide in from their origin by this much.
pub const SLIDE_DISTANCE: f32 = 6.;
/// Moe's menus settle from this far off their anchor.
pub const MENU_DISTANCE: f32 = 4.;
/// A new chat line rises by this much.
pub const RISE_DISTANCE: f32 = 6.;
/// Toasts and banners come from this far above.
pub const BANNER_DISTANCE: f32 = 10.;

/// What a transition does besides the fade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Dialogs, sheets, confirmations: fade + settle from above.
    Settle,
    /// Popovers and menus: fade + a small slide from the origin (below the trigger → in place).
    Slide,
    /// A new chat line: fade + a small rise.
    Rise,
    /// Toasts and banners: fade + drop from above.
    Banner,
    /// Tab switch: fade only.
    Crossfade,
    /// Moe's own menus (card #632), opening downward: fade + settle [`MENU_DISTANCE`] from the anchor, on the snappy spring.
    Menu,
    /// The same, for a menu that opens upward (anchored at its bottom): it settles from below.
    MenuUp,
}

impl Kind {
    /// The vertical travel at the start; positive = starts below its place.
    pub fn distance(self) -> f32 {
        match self {
            Kind::Settle => -SETTLE_DISTANCE,
            Kind::Slide => -SLIDE_DISTANCE,
            Kind::Rise => RISE_DISTANCE,
            Kind::Banner => -BANNER_DISTANCE,
            Kind::Crossfade => 0.,
            Kind::Menu => -MENU_DISTANCE,
            Kind::MenuUp => MENU_DISTANCE,
        }
    }

    pub fn spring(self) -> Spring {
        match self {
            Kind::Menu | Kind::MenuUp => SNAPPY,
            _ => SMOOTH,
        }
    }
}

/// One frame of a transition: what to apply to the element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub opacity: f32,
    /// Vertical offset in points (0 at rest).
    pub dy: f32,
}

/// The frame at spring `phase` (0 = hidden, 1 = shown; a bouncy spring may pass 1). Under `reduce` only the fade is kept.
pub fn frame(kind: Kind, phase: f32, reduce: bool) -> Frame {
    let opacity = phase.clamp(0., 1.);
    if reduce {
        return Frame { opacity, dy: 0. };
    }
    Frame { opacity, dy: kind.distance() * (1. - phase) }
}

/// An attachment piece in the composer's row: it enters, and the ones after a removed piece slide into the gap (card #681, C-2).
pub const ATTACH: Duration = Duration::from_millis(180);
/// How far a new piece rises while it enters, in points.
pub const ATTACH_RISE: f32 = 6.;
/// How far in from the edges a new piece starts its "growth" (the element tree has no scale transform, so the piece's own
/// room opens around it as it fades in): the padding that closes to nothing.
pub const ATTACH_INSET: f32 = 4.;

/// One frame of a piece entering at `phase` (0 → 1, already eased): opacity, rise and the inset still open. Under `reduce` it
/// is the resting frame from the first one: the animation does not run at all.
pub fn attach_enter(phase: f32, reduce: bool) -> (Frame, f32) {
    if reduce {
        return (Frame { opacity: 1., dy: 0. }, 0.);
    }
    let t = phase.clamp(0., 1.);
    (Frame { opacity: t, dy: ATTACH_RISE * (1. - t) }, ATTACH_INSET * (1. - t))
}

/// The horizontal offset of a piece that slides into the gap a removal left: `shift` at the start, 0 at rest (0 under `reduce`).
pub fn attach_slide(phase: f32, shift: f32, reduce: bool) -> f32 {
    if reduce { 0. } else { shift * (1. - phase.clamp(0., 1.)) }
}

/// A spring you step by hand, for animation that is not a one-shot element transition (the avatar's channels, card #626):
/// the same [`Spring`] numbers as [`SMOOTH`]/[`SNAPPY`], integrated with fixed sub-steps so it is stable at any frame time.
/// Retargeting mid-flight keeps position and velocity, so it is interruptible like the element springs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringValue {
    pub pos: f32,
    pub vel: f32,
}

impl SpringValue {
    pub const fn at(pos: f32) -> Self {
        Self { pos, vel: 0. }
    }

    /// Advances `dt` seconds toward `target` (semi-implicit Euler, at most 1/240 s a sub-step).
    pub fn step(&mut self, target: f32, spring: Spring, dt: f32) {
        let w = std::f32::consts::TAU / spring.response;
        let (k, c) = (w * w, 2. * spring.damping * w);
        let n = (dt * 240.).ceil().max(1.) as u32;
        let h = dt / n as f32;
        for _ in 0..n {
            self.vel += (k * (target - self.pos) - c * self.vel) * h;
            self.pos += self.vel * h;
        }
    }

    /// Close enough to `target`, and slow enough, to stop asking for frames.
    pub fn settled(&self, target: f32) -> bool {
        (self.pos - target).abs() < 0.002 && self.vel.abs() < 0.01
    }

    /// Lands on `target` at once (Reduce motion: the expression changes, nothing moves).
    pub fn snap(&mut self, target: f32) {
        *self = Self::at(target);
    }
}

/// The user's motion preference. A global so a surface reads it where it renders.
#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    pub reduce: bool,
}

impl Global for Motion {}

impl Motion {
    pub fn reduce(cx: &App) -> bool {
        cx.try_global::<Motion>().is_some_and(|m| m.reduce)
    }

    pub fn set_reduce(cx: &mut App, reduce: bool) {
        cx.set_global(Motion { reduce });
    }
}

/// `el` fades (and moves, per `kind`) in when it first appears under `id`. Keep the id stable while it is on screen:
/// the spring's state lives under it. Nothing is requested once it has settled.
pub fn enter<E: Styled + IntoElement + 'static>(el: E, id: impl Into<gpui::ElementId>, kind: Kind, cx: &App) -> AnyElement {
    let id = id.into();
    if Motion::reduce(cx) {
        return el
            .with_animation(id, Animation::new(REDUCED_FADE), |el, t| {
                let f = frame(Kind::Crossfade, t, true);
                #[cfg(test)]
                tests::LAST.with(|l| l.set(Some(f)));
                el.opacity(f.opacity)
            })
            .into_any_element();
    }
    el.with_spring(id, SpringAnimation::new(kind.spring().config()).to(true).from(false).with_epsilon(0.002), move |el, phase| {
        let f = frame(kind, phase.0, false);
        #[cfg(test)]
        tests::LAST.with(|l| l.set(Some(f)));
        el.opacity(f.opacity).relative().top(px(f.dy))
    })
    .into_any_element()
}

/// Like [`enter`], but follows `shown` in both directions (an exit runs the same spring back; a retarget keeps its velocity).
pub fn toggle<E: Styled + IntoElement + 'static>(el: E, id: impl Into<gpui::ElementId>, kind: Kind, shown: bool, cx: &App) -> AnyElement {
    let id = id.into();
    if Motion::reduce(cx) {
        let (from, to) = if shown { (0., 1.) } else { (1., 0.) };
        return el
            .with_animation(gpui::ElementId::NamedChild(std::sync::Arc::new(id), if shown { "in" } else { "out" }.into()), Animation::new(REDUCED_FADE), move |el, t| el.opacity(from + (to - from) * t))
            .into_any_element();
    }
    let spring = if shown { kind.spring() } else { EXIT };
    el.with_spring(id, SpringAnimation::new(spring.config()).to(shown).from(!shown).with_epsilon(0.002), move |el, phase| {
        let f = frame(kind, phase.0, false);
        #[cfg(test)]
        tests::LAST.with(|l| l.set(Some(f)));
        el.opacity(f.opacity).relative().top(px(f.dy))
    })
    .into_any_element()
}

/// An item whose visibility the model owns (card #633): [`toggle`] while it is shown, and while it is leaving (`shown` false)
/// it is also closed to input here, at the routing layer: an overlay takes every mouse event over it (nothing reaches the item's
/// own handlers) and its descendants get no key. Showing it again (`shown` true) retargets the same spring from where it is.
pub fn leaving<E: Styled + IntoElement + ParentElement + InteractiveElement + 'static>(el: E, id: impl Into<gpui::ElementId>, kind: Kind, shown: bool, cx: &App) -> AnyElement {
    let el = if shown {
        el
    } else {
        el.relative().capture_key_down(|_, _, cx| cx.stop_propagation()).child(gpui::div().absolute().top_0().left_0().size_full().occlude())
    };
    toggle(el, id, kind, shown, cx)
}

/// A spring sampled into a curve for the places that only take an easing (the library's dialog entrance): the time it
/// takes to settle within 1 % and 33 evenly spaced samples of its position.
pub fn sampled(spring: Spring) -> (Duration, Vec<f32>) {
    let (d, f) = gpui::sampled_easing(spring.config(), 0.01);
    (d, (0..=32).map(|i| f(i as f32 / 32.)).collect())
}

/// Points the library's theme motion at this module, so a dialog (`DialogEntrance::FadeSlide`) uses the smooth spring
/// and settles [`SETTLE_DISTANCE`] points. `rem` is the window's rem size in points.
pub fn apply_tokens(t: &mut gpui::component::MotionTokens, rem: f32) {
    use gpui::base::motion::{Easing, LinearStop};
    let (d, samples) = sampled(SMOOTH);
    t.duration_normal = d;
    if let Ok(e) = Easing::linear_stops(samples.into_iter().map(LinearStop::new)) {
        t.easing_enter = e.clone();
        t.easing_exit = e;
    }
    t.distance_short = gpui::rems(SETTLE_DISTANCE / rem);
}

/// Ease-out quint, the one curve for timeline-driven moves (the morph, a panel's width): fast start, long soft landing.
pub fn ease_move(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(5)
}

/// A one-shot animation of `duration` along [`ease_move`].
pub fn timed(duration: Duration) -> Animation {
    Animation::new(duration).with_easing(ease_move)
}

/// One beat of the three dots of "is typing…" (card #647).
pub const TYPING: Duration = Duration::from_millis(1200);

/// A dot of "is typing…": a pulse that loops (0 → 1 → 0 over [`TYPING`], 8 frames a beat); dot `n` of three lags the one before by a third
/// of a beat, so the three ripple. The caller draws it still under Reduce motion.
pub fn typing_dot(n: u64) -> Animation {
    Animation::new(TYPING)
        .repeat()
        .with_easing(move |t| {
            let phase = (t + 1. - n as f32 / 3.).fract();
            1. - (2. * phase - 1.).abs()
        })
        .with_steps(12)
}

/// The nth item of a staggered entrance: 300 ms plus 70 ms each.
pub fn stagger(n: usize) -> Animation {
    timed(Duration::from_millis(300 + 70 * n as u64))
}

/// What [`reveal`] hands to gpui: the library's measured, clipped vertical reveal at a spring's progress.
struct Reveal {
    id: gpui::ElementId,
    progress: f32,
    child: AnyElement,
}

impl IntoElement for Reveal {
    type Element = gpui::base::motion::MotionReveal;

    fn into_element(self) -> Self::Element {
        gpui::base::motion::MotionReveal::new(self.id, self.progress, self.child)
    }
}

/// A card's body opening or closing: its height follows the [`SNAPPY`] spring (a measured, clipped reveal, so the content
/// never reflows), interruptible like every spring. Under Reduce motion the height does not move: the body only fades
/// ([`REDUCED_FADE`]). The caller keeps the body mounted until the close has had [`ENTER_WINDOW`] to finish.
pub fn reveal(body: AnyElement, id: impl Into<gpui::ElementId>, shown: bool, cx: &App) -> AnyElement {
    let id = id.into();
    if Motion::reduce(cx) {
        return toggle(gpui::div().child(body), id, Kind::Crossfade, shown, cx);
    }
    let inner = gpui::ElementId::NamedChild(std::sync::Arc::new(id.clone()), "reveal".into());
    Reveal { id: inner, progress: 1., child: body }
        .with_spring(id, SpringAnimation::new(SNAPPY.config()).to(shown).from(!shown).with_epsilon(0.002), |mut r, phase| {
            #[cfg(test)]
            tests::LAST.with(|l| l.set(Some(Frame { opacity: phase.0, dy: 0. })));
            r.progress = phase.0.clamp(0., 1.);
            r
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attachment_piece_rises_and_fades_in_and_rests_under_reduce_motion() {
        let (start, inset) = attach_enter(0., false);
        assert_eq!((start.opacity, start.dy, inset), (0., ATTACH_RISE, ATTACH_INSET));
        let (end, inset) = attach_enter(1., false);
        assert_eq!((end.opacity, end.dy, inset), (1., 0., 0.));
        for t in [0., 0.5, 1.] {
            assert_eq!(attach_enter(t, true), (Frame { opacity: 1., dy: 0. }, 0.), "no animation under reduce");
            assert_eq!(attach_slide(t, 80., true), 0.);
        }
        assert_eq!((attach_slide(0., 80., false), attach_slide(1., 80., false)), (80., 0.));
        assert_eq!(ATTACH, Duration::from_millis(180));
    }

    #[test]
    fn spring_value_settles_without_bounce_when_smooth_and_overshoots_when_snappy() {
        let (mut a, mut b) = (SpringValue::at(0.), SpringValue::at(0.));
        let (mut max_a, mut max_b) = (0f32, 0f32);
        for _ in 0..90 {
            a.step(1., SMOOTH, 1. / 30.);
            b.step(1., SNAPPY, 1. / 30.);
            max_a = max_a.max(a.pos);
            max_b = max_b.max(b.pos);
        }
        assert!(max_a <= 1.001, "SMOOTH must not overshoot, got {max_a}");
        assert!(max_b > 1.001, "SNAPPY bounces a little, got {max_b}");
        assert!(a.settled(1.) && b.settled(1.));
    }

    #[test]
    fn spring_value_retarget_keeps_velocity() {
        let mut v = SpringValue::at(0.);
        for _ in 0..4 {
            v.step(1., SMOOTH, 1. / 30.);
        }
        let (p, vel) = (v.pos, v.vel);
        assert!(vel > 0.);
        v.step(0., SMOOTH, 1. / 240.);
        assert!((v.pos - p).abs() < 0.05, "no jump on retarget");
    }
    use gpui::{Context, Render, StatefulInteractiveElement as _, Window, div};
    use std::{cell::Cell, rc::Rc};

    thread_local! {
        pub(super) static LAST: Cell<Option<Frame>> = const { Cell::new(None) };
    }

    struct Probe {
        renders: Rc<Cell<usize>>,
        kind: Kind,
        shown: bool,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let body = div().id("body").size(px(40.));
            div().child(if self.shown { enter(body, "probe", self.kind, cx).into_any_element() } else { div().into_any_element() })
        }
    }

    /// Runs frames until nothing asks for another one; returns how many it took.
    fn drive(vcx: &mut gpui::VisualTestContext) -> usize {
        for n in 0..400 {
            vcx.executor().advance_clock(Duration::from_millis(16));
            vcx.run_until_parked();
            if vcx.update(Window::simulate_next_frame) == 0 {
                return n;
            }
        }
        panic!("the transition never finished");
    }

    fn run(kind: Kind, reduce: bool) -> (Frame, Frame, usize, usize, usize) {
        LAST.with(|l| l.set(None));
        let mut out = None;
        let mut cx = gpui::TestAppContext::single();
        cx.update(|cx| Motion::set_reduce(cx, reduce));
        let renders = Rc::new(Cell::new(0));
        let r = renders.clone();
        let (_, vcx) = cx.add_window_view(move |_, _| Probe { renders: r, kind, shown: true });
        let first = LAST.with(Cell::get).expect("rendered once");
        let frames = drive(vcx);
        let last = LAST.with(Cell::get).unwrap();
        let after_done = renders.get();
        for _ in 0..30 {
            vcx.executor().advance_clock(Duration::from_millis(50));
            vcx.run_until_parked();
            assert_eq!(vcx.update(Window::simulate_next_frame), 0, "no frame requested after it ends");
        }
        out.replace((first, last, frames, after_done, renders.get()));
        out.unwrap()
    }

    #[test]
    fn every_kind_starts_hidden_ends_at_rest_and_stops_rendering() {
        for kind in [Kind::Settle, Kind::Slide, Kind::Rise, Kind::Banner, Kind::Menu, Kind::MenuUp] {
            let (first, last, frames, done, later) = run(kind, false);
            assert_eq!(first.opacity, 0., "{kind:?} starts hidden");
            assert_eq!(first.dy, kind.distance(), "{kind:?} starts offset");
            assert_eq!(last, Frame { opacity: 1., dy: 0. }, "{kind:?} ends at rest");
            assert!(frames > 5, "{kind:?} animates over several frames, got {frames}");
            assert_eq!(done, later, "{kind:?} re-renders nothing after it ends");
        }
    }

    #[test]
    fn reduce_motion_renders_only_a_fade() {
        for kind in [Kind::Settle, Kind::Slide, Kind::Rise, Kind::Banner, Kind::Menu, Kind::MenuUp] {
            let (first, last, _, done, later) = run(kind, true);
            assert_eq!((first.opacity, first.dy), (0., 0.), "{kind:?}: starts transparent, in place");
            assert_eq!(last, Frame { opacity: 1., dy: 0. });
            assert_eq!(done, later);
        }
    }

    #[test]
    fn springs_match_swiftui_response() {
        let (w, z) = SMOOTH.config().canonical();
        assert!((w - std::f32::consts::TAU / 0.35).abs() < 1e-3 && (z - 1.).abs() < 1e-4);
        let (_, z) = SNAPPY.config().canonical();
        assert!((z - 0.85).abs() < 1e-4);
    }

    #[test]
    fn smooth_has_no_overshoot_and_settles_near_response() {
        let c = SMOOTH.config();
        let mut s = gpui::SpringState::default();
        let mut max = 0f32;
        for _ in 0..120 {
            s = c.step(s, 1., 1. / 120.);
            max = max.max(s.position);
        }
        assert!(max <= 1.0001, "smooth never passes the target: {max}");
        assert!(c.settle_time(gpui::SpringState::default(), 1., 0.002).as_secs_f32() < 0.9);
    }

    #[test]
    fn snappy_bounces_a_little() {
        let c = SNAPPY.config();
        let mut s = gpui::SpringState::default();
        let mut max = 0f32;
        for _ in 0..120 {
            s = c.step(s, 1., 1. / 120.);
            max = max.max(s.position);
        }
        assert!(max > 1.0 && max < 1.05, "slight bounce, got {max}");
    }

    #[test]
    fn reduce_motion_is_fade_only() {
        for kind in [Kind::Settle, Kind::Slide, Kind::Rise, Kind::Banner, Kind::Crossfade, Kind::Menu, Kind::MenuUp] {
            for p in [0., 0.3, 0.7, 1.] {
                let f = frame(kind, p, true);
                assert_eq!(f.dy, 0., "{kind:?} has no offset under reduce motion");
                assert_eq!(f.opacity, p);
            }
        }
    }

    struct RevealProbe {
        shown: bool,
    }

    impl Render for RevealProbe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let body = div().h(px(100.)).w_full().into_any_element();
            div().w(px(200.)).child(div().debug_selector(|| "outer".into()).child(reveal(body, "rv", self.shown, cx)))
        }
    }

    fn outer_h(vcx: &mut gpui::VisualTestContext) -> f32 {
        vcx.debug_bounds("outer").map_or(-1., |b| b.size.height.as_f32())
    }

    #[test]
    fn a_card_body_reveals_to_its_height_and_back_then_stops() {
        let mut cx = gpui::TestAppContext::single();
        let (host, vcx) = cx.add_window_view(|_, _| RevealProbe { shown: true });
        let first = outer_h(vcx);
        assert!(first < 100., "starts closed-ish, got {first}");
        let mut mid = false;
        for _ in 0..200 {
            vcx.executor().advance_clock(Duration::from_millis(16));
            vcx.run_until_parked();
            let h = outer_h(vcx);
            mid |= h > 5. && h < 95.;
            if vcx.update(Window::simulate_next_frame) == 0 {
                break;
            }
        }
        assert!(mid, "the height passed through the middle");
        assert_eq!(outer_h(vcx), 100.);
        // Close: it goes back to 0 and stops.
        host.update(vcx, |h, cx| {
            h.shown = false;
            cx.notify();
        });
        for _ in 0..200 {
            vcx.executor().advance_clock(Duration::from_millis(16));
            vcx.run_until_parked();
            if vcx.update(Window::simulate_next_frame) == 0 {
                break;
            }
        }
        assert_eq!(outer_h(vcx), 0.);
        for _ in 0..20 {
            vcx.executor().advance_clock(Duration::from_millis(100));
            vcx.run_until_parked();
            assert_eq!(vcx.update(Window::simulate_next_frame), 0);
        }
    }

    #[test]
    fn reduce_motion_never_moves_the_height() {
        let mut cx = gpui::TestAppContext::single();
        cx.update(|cx| Motion::set_reduce(cx, true));
        let (_, vcx) = cx.add_window_view(|_, _| RevealProbe { shown: true });
        for _ in 0..40 {
            assert_eq!(outer_h(vcx), 100., "full height from the first frame");
            vcx.executor().advance_clock(Duration::from_millis(16));
            vcx.run_until_parked();
            vcx.update(Window::simulate_next_frame);
        }
    }

    #[test]
    fn tokens_follow_the_smooth_spring() {
        let mut t = gpui::component::MotionTokens::default();
        apply_tokens(&mut t, 16.);
        let (d, _) = sampled(SMOOTH);
        assert_eq!(t.duration_normal, d);
        assert!(d.as_secs_f32() > 0.2 && d.as_secs_f32() < 0.8, "{d:?}");
        assert_eq!(t.distance_short, gpui::rems(SETTLE_DISTANCE / 16.));
        assert!((t.easing_enter.sample(1.) - 1.).abs() < 0.02 && t.easing_enter.sample(0.) == 0.);
    }

    #[test]
    fn frames_end_at_rest() {
        for kind in [Kind::Settle, Kind::Slide, Kind::Rise, Kind::Banner, Kind::Crossfade, Kind::Menu, Kind::MenuUp] {
            assert_eq!(frame(kind, 1., false), Frame { opacity: 1., dy: 0. });
            assert_eq!(frame(kind, 0., false).opacity, 0.);
        }
    }

    struct Leaver {
        shown: bool,
        reduce_clicks: Rc<Cell<usize>>,
        keys: Rc<Cell<usize>>,
        focus: Option<gpui::FocusHandle>,
    }

    impl Render for Leaver {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (clicks, keys) = (self.reduce_clicks.clone(), self.keys.clone());
            let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
            let body = div()
                .id("item")
                .track_focus(&focus)
                .size(px(40.))
                .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
                .on_key_down(move |_, _, _| keys.set(keys.get() + 1))
                .debug_selector(|| "item".into());
            div().size(px(200.)).child(leaving(body, "leaver", Kind::Banner, self.shown, cx))
        }
    }

    fn leaver(cx: &mut gpui::TestAppContext, reduce: bool) -> (gpui::Entity<Leaver>, &mut gpui::VisualTestContext, Rc<Cell<usize>>) {
        cx.update(|cx| Motion::set_reduce(cx, reduce));
        let clicks = Rc::new(Cell::new(0));
        let c = clicks.clone();
        let (host, vcx) = cx.add_window_view(move |_, _| Leaver { shown: true, reduce_clicks: c, keys: Rc::new(Cell::new(0)), focus: None });
        drive(vcx);
        (host, vcx, clicks)
    }

    fn click(vcx: &mut gpui::VisualTestContext) {
        let at = vcx.debug_bounds("item").unwrap().center();
        vcx.simulate_click(at, gpui::Modifiers::none());
    }

    fn set_shown(host: &gpui::Entity<Leaver>, vcx: &mut gpui::VisualTestContext, shown: bool) {
        host.update(vcx, |h, cx| {
            h.shown = shown;
            cx.notify();
        });
        vcx.run_until_parked();
    }

    #[test]
    fn an_item_that_leaves_takes_no_click_and_one_that_is_back_does() {
        for reduce in [false, true] {
            let mut cx = gpui::TestAppContext::single();
            let (host, vcx, clicks) = leaver(&mut cx, reduce);
            let at = vcx.debug_bounds("item").unwrap().center();
            vcx.simulate_click(at, gpui::Modifiers::none());
            assert_eq!(clicks.get(), 1, "reduce={reduce}: a shown item takes the click");
            set_shown(&host, vcx, false);
            vcx.executor().advance_clock(Duration::from_millis(30));
            vcx.run_until_parked();
            click(vcx);
            assert_eq!(clicks.get(), 1, "reduce={reduce}: no click reaches an item that is leaving");
            set_shown(&host, vcx, true);
            drive(vcx);
            click(vcx);
            assert_eq!(clicks.get(), 2, "reduce={reduce}: shown again, it takes clicks again");
        }
    }

    #[test]
    fn an_item_that_leaves_takes_no_key() {
        let mut cx = gpui::TestAppContext::single();
        let keys = Rc::new(Cell::new(0));
        let k = keys.clone();
        let (host, vcx) = cx.add_window_view(move |_, _| Leaver { shown: true, reduce_clicks: Rc::new(Cell::new(0)), keys: k, focus: None });
        drive(vcx);
        // The key goes to the focused element: focus the item, then press.
        let focus = host.read_with(vcx, |h, _| h.focus.clone().unwrap());
        vcx.update(|w, cx| w.focus(&focus, cx));
        vcx.simulate_keystrokes("a");
        assert_eq!(keys.get(), 1, "a shown item gets the key");
        set_shown(&host, vcx, false);
        vcx.simulate_keystrokes("a");
        assert_eq!(keys.get(), 1, "a leaving item gets none");
    }

    #[test]
    fn leaving_then_shown_again_continues_from_where_the_spring_was_and_settles() {
        let mut cx = gpui::TestAppContext::single();
        let (host, vcx, _) = leaver(&mut cx, false);
        assert_eq!(LAST.with(Cell::get).unwrap().opacity, 1.);
        set_shown(&host, vcx, false);
        for _ in 0..4 {
            vcx.executor().advance_clock(Duration::from_millis(16));
            vcx.run_until_parked();
            vcx.update(Window::simulate_next_frame);
        }
        let mid = LAST.with(Cell::get).unwrap().opacity;
        assert!(mid > 0.02 && mid < 0.98, "mid exit: {mid}");
        set_shown(&host, vcx, true);
        vcx.executor().advance_clock(Duration::from_millis(16));
        vcx.run_until_parked();
        vcx.update(Window::simulate_next_frame);
        let after = LAST.with(Cell::get).unwrap().opacity;
        assert!(after > mid - 0.25, "no jump back to hidden: {mid} then {after}");
        drive(vcx);
        assert_eq!(LAST.with(Cell::get).unwrap().opacity, 1., "it comes back whole");
        for _ in 0..20 {
            vcx.executor().advance_clock(Duration::from_millis(100));
            vcx.run_until_parked();
            assert_eq!(vcx.update(Window::simulate_next_frame), 0, "and stops asking for frames");
        }
    }
}
