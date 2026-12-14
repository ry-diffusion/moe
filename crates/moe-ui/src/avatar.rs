//! The bot avatar (card #626): a chibi drawn in code with a state machine behind it.
//!
//! [`AvatarState`] is pure (no window, no clock): feed it events and `step(dt)`, read a [`Pose`]. Every expression
//! channel is a [`SpringValue`] on [`SMOOTH`] or [`SNAPPY`] from `motion.rs`, so a change of mood in mid-flight
//! continues from where the chibi is instead of jumping. [`AvatarView`] runs it: a timer only while something moves
//! (30 fps while she acts, 15 idle, 10 asleep), none while the window is not visible, none under Reduce motion,
//! where the expression changes and nothing else does. [`still`] draws one expression with no state at all, for the
//! avatars of old messages.

use std::time::Duration;

use gpui::{Context, Hsla, IntoElement, Path, PathBuilder, Render, Styled as _, Window, canvas, div, point, px, prelude::*};

use crate::avatar_art::{Paint, Pose, Seg, Shape, shapes};
pub use crate::avatar_art::Character;
use crate::motion::{Motion, SMOOTH, SNAPPY, Spring, SpringValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mood {
    /// Breathes, blinks at random, now and then tilts her head.
    Idle,
    /// Eyes up, a bubble with three dots.
    Thinking,
    /// The mouth follows the text as it arrives.
    Speaking,
    /// A hop, sparkles (and hearts for Fujoshi). Returns to idle by itself.
    Happy,
    /// Wilts, a tear. Returns to idle by itself.
    Sad,
    /// Idle for a long time: eyes closed, "z z z".
    Sleeping,
}

/// Seconds of idle before she dozes off.
pub const SLEEP_AFTER: f32 = 90.;
/// How long Happy and Sad last before she settles back to idle.
const HAPPY_FOR: f32 = 2.6;
const SAD_FOR: f32 = 4.0;
/// The mouth keeps moving this long after the last text chunk.
const TALK_TAIL: f32 = 0.45;

/// The Reduce-motion look of the looping decorations (a frozen, pleasant phase).
const STILL_PHASE: f32 = 0.31;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ch {
    Tilt,
    Droop,
    Hop,
    EyeOpen,
    EyeHappy,
    LookX,
    LookY,
    Brow,
    Mouth,
    Smile,
    Blush,
    Arms,
    Perk,
    Dots,
    Sparkle,
    Tear,
    Zzz,
    Hearts,
}

const N: usize = 18;

impl Ch {
    /// Quick things (the hop, the mouth, the lids, the pop of a bubble) use the bouncy spring; the rest ease.
    fn spring(self) -> Spring {
        match self {
            Ch::Hop | Ch::Mouth | Ch::EyeOpen | Ch::Dots | Ch::Arms | Ch::Sparkle => SNAPPY,
            _ => SMOOTH,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AvatarState {
    mood: Mood,
    /// Seconds in the current mood.
    age: f32,
    clock: f32,
    idle_for: f32,
    reduced: bool,
    ch: [SpringValue; N],
    rng: u64,
    blink_in: f32,
    blink_for: f32,
    tilt_in: f32,
    tilt_for: f32,
    tilt_to: f32,
    talk_until: f32,
    talk_beat: f32,
}

impl AvatarState {
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            mood: Mood::Idle,
            age: 0.,
            clock: 0.,
            idle_for: 0.,
            reduced: false,
            ch: [SpringValue::at(0.); N],
            rng: seed | 1,
            blink_in: 2.,
            blink_for: 0.,
            tilt_in: 5.,
            tilt_for: 0.,
            tilt_to: 0.,
            talk_until: -1.,
            talk_beat: 0.,
        };
        s.snap();
        s
    }

    pub fn mood(&self) -> Mood {
        self.mood
    }

    pub fn is_reduced(&self) -> bool {
        self.reduced
    }

    fn rand(&mut self) -> f32 {
        // xorshift64*: deterministic, so a test can replay a whole session.
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn set_mood(&mut self, mood: Mood) {
        if mood == self.mood {
            if matches!(mood, Mood::Happy | Mood::Sad) {
                self.age = 0.; // happy again: another hop
            }
            return;
        }
        // Waking up from a nap startles her: a little pop on the hop channel.
        if self.mood == Mood::Sleeping && !self.reduced {
            self.ch[Ch::Hop as usize].vel += 18.;
        }
        self.mood = mood;
        self.age = 0.;
        self.idle_for = 0.;
        if mood == Mood::Idle {
            self.blink_in = 1. + self.rand() * 2.;
        }
        if self.reduced {
            self.snap();
        }
    }

    /// Text arrived (`chars` of it): the mouth moves for a moment. Also puts her in Speaking.
    pub fn speak(&mut self, chars: usize) {
        self.set_mood(Mood::Speaking);
        self.idle_for = 0.;
        self.talk_until = self.clock + TALK_TAIL;
        // Every chunk is a syllable; longer chunks open wider.
        self.talk_beat = (chars as f32 / 24.).clamp(0.5, 1.);
        if self.reduced {
            self.snap();
        }
    }

    /// Under Reduce motion the expression changes and nothing moves.
    pub fn set_reduced(&mut self, reduced: bool) {
        if reduced != self.reduced {
            self.reduced = reduced;
            if reduced {
                self.snap();
            }
        }
    }

    /// True while a timer should keep calling [`step`](Self::step).
    pub fn animating(&self) -> bool {
        if self.reduced {
            return false;
        }
        // Idle breathes forever, so it always animates (slowly); the rest settle only when the mood is over.
        true
    }

    /// Time between frames for the mood: 30 fps while she acts, 15 idle, 10 asleep.
    pub fn frame_interval(&self) -> Duration {
        match self.mood {
            Mood::Idle => Duration::from_millis(66),
            Mood::Sleeping => Duration::from_millis(100),
            _ => Duration::from_millis(33),
        }
    }

    fn targets(&mut self, dt: f32) -> [f32; N] {
        let mut t = [0f32; N];
        let set = |t: &mut [f32; N], c: Ch, v: f32| t[c as usize] = v;
        let calm = !self.reduced;
        t[Ch::EyeOpen as usize] = 1.;
        t[Ch::Perk as usize] = 0.8;
        t[Ch::Smile as usize] = 0.25;
        t[Ch::Blush as usize] = 0.;

        match self.mood {
            Mood::Idle => {
                // Blink at random intervals, tilt the head now and then.
                if calm {
                    self.blink_in -= dt;
                    if self.blink_in <= 0. && self.blink_for <= 0. {
                        self.blink_for = 0.14;
                        self.blink_in = 2. + self.rand() * 4.5;
                        // Sometimes a double blink.
                        if self.rand() < 0.2 {
                            self.blink_in = 0.35;
                        }
                    }
                    self.tilt_in -= dt;
                    if self.tilt_in <= 0. && self.tilt_for <= 0. {
                        self.tilt_for = 1.3 + self.rand();
                        self.tilt_to = if self.rand() < 0.5 { -0.13 } else { 0.13 };
                        self.tilt_in = 5. + self.rand() * 6.;
                    }
                    if self.tilt_for > 0. {
                        self.tilt_for -= dt;
                        set(&mut t, Ch::Tilt, self.tilt_to);
                        set(&mut t, Ch::LookX, self.tilt_to * 4.);
                    }
                }
                if self.idle_for > SLEEP_AFTER {
                    self.mood = Mood::Sleeping;
                    self.age = 0.;
                }
            }
            Mood::Thinking => {
                set(&mut t, Ch::LookX, 0.55);
                set(&mut t, Ch::LookY, -0.85);
                set(&mut t, Ch::Tilt, 0.1);
                set(&mut t, Ch::Brow, 0.7);
                set(&mut t, Ch::Dots, 1.);
                set(&mut t, Ch::Perk, 1.);
                set(&mut t, Ch::Smile, 0.);
                set(&mut t, Ch::Mouth, 0.);
            }
            Mood::Speaking => {
                let talking = self.clock < self.talk_until;
                if talking && calm {
                    // Syllables at about 7 Hz, with a slower swell over them.
                    let beat = (self.clock * 14.).sin().abs() * (0.65 + 0.35 * (self.clock * 4.7).sin());
                    set(&mut t, Ch::Mouth, 0.2 + 0.8 * beat * self.talk_beat);
                    set(&mut t, Ch::Tilt, 0.04 * (self.clock * 3.).sin());
                } else if talking {
                    set(&mut t, Ch::Mouth, 0.5);
                } else {
                    set(&mut t, Ch::Mouth, 0.);
                }
                set(&mut t, Ch::Brow, 0.2);
                set(&mut t, Ch::Smile, 0.5);
            }
            Mood::Happy => {
                set(&mut t, Ch::EyeHappy, 1.);
                set(&mut t, Ch::Smile, 1.);
                set(&mut t, Ch::Mouth, 0.55);
                set(&mut t, Ch::Blush, 1.);
                set(&mut t, Ch::Brow, 0.6);
                set(&mut t, Ch::Arms, 1.);
                set(&mut t, Ch::Sparkle, 1.);
                set(&mut t, Ch::Hearts, 1.);
                set(&mut t, Ch::Perk, 1.);
                if calm && self.age < 1.3 {
                    // Two quick hops that fade out, on the bouncy spring.
                    set(&mut t, Ch::Hop, 5. * (self.age * 9.).sin().abs() * (1. - self.age / 1.3));
                }
                if self.age > HAPPY_FOR {
                    self.set_mood(Mood::Idle);
                }
            }
            Mood::Sad => {
                set(&mut t, Ch::Droop, 1.);
                set(&mut t, Ch::Smile, -0.9);
                set(&mut t, Ch::Brow, -1.);
                set(&mut t, Ch::LookY, 0.7);
                set(&mut t, Ch::Tear, 1.);
                set(&mut t, Ch::EyeOpen, 0.85);
                set(&mut t, Ch::Perk, 0.);
                set(&mut t, Ch::Tilt, -0.05);
                if self.age > SAD_FOR {
                    self.set_mood(Mood::Idle);
                }
            }
            Mood::Sleeping => {
                set(&mut t, Ch::EyeOpen, 0.);
                set(&mut t, Ch::Droop, 0.55);
                set(&mut t, Ch::Tilt, 0.16);
                set(&mut t, Ch::Zzz, 1.);
                set(&mut t, Ch::Mouth, 0.);
                set(&mut t, Ch::Smile, 0.1);
                set(&mut t, Ch::Perk, 0.2);
            }
        }
        if self.blink_for > 0. {
            self.blink_for -= dt;
            if self.mood == Mood::Idle {
                set(&mut t, Ch::EyeOpen, 0.);
            }
        }
        t
    }

    /// Advances `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0., 0.25);
        self.clock += dt;
        self.age += dt;
        if matches!(self.mood, Mood::Idle) {
            self.idle_for += dt;
        }
        let t = self.targets(dt);
        if self.reduced {
            for (c, v) in self.ch.iter_mut().zip(t) {
                c.snap(v);
            }
            return;
        }
        let springs = [Ch::Tilt, Ch::Droop, Ch::Hop, Ch::EyeOpen, Ch::EyeHappy, Ch::LookX, Ch::LookY, Ch::Brow, Ch::Mouth, Ch::Smile, Ch::Blush, Ch::Arms, Ch::Perk, Ch::Dots, Ch::Sparkle, Ch::Tear, Ch::Zzz, Ch::Hearts];
        for c in springs {
            self.ch[c as usize].step(t[c as usize], c.spring(), dt);
        }
    }

    /// Lands every channel on its target at once.
    pub fn snap(&mut self) {
        let t = self.targets(0.);
        for (c, v) in self.ch.iter_mut().zip(t) {
            c.snap(v);
        }
    }

    pub fn pose(&self) -> Pose {
        let g = |c: Ch| self.ch[c as usize].pos;
        let still = self.reduced;
        let breath = if still { 0. } else { (self.clock * if self.mood == Mood::Sleeping { 1.1 } else { 1.7 }).sin() };
        Pose {
            tilt: g(Ch::Tilt),
            droop: g(Ch::Droop).clamp(0., 1.2),
            hop: g(Ch::Hop).max(0.),
            squash: breath * if self.mood == Mood::Sleeping { 0.03 } else { 0.018 },
            eye_open: g(Ch::EyeOpen).clamp(0., 1.1),
            eye_happy: g(Ch::EyeHappy),
            look_x: g(Ch::LookX).clamp(-1., 1.),
            look_y: g(Ch::LookY).clamp(-1., 1.),
            brow: g(Ch::Brow).clamp(-1., 1.),
            mouth_open: g(Ch::Mouth).clamp(0., 1.),
            smile: g(Ch::Smile).clamp(-1., 1.),
            blush: g(Ch::Blush).clamp(0., 1.),
            arms: g(Ch::Arms).clamp(0., 1.1),
            ahoge_sway: if still { 0. } else { 0.1 * (self.clock * 2.1).sin() + 0.05 * (self.clock * 0.7).sin() },
            ahoge_perk: g(Ch::Perk).clamp(0., 1.),
            dots: g(Ch::Dots).clamp(0., 1.2),
            sparkle: g(Ch::Sparkle).clamp(0., 1.),
            tear: g(Ch::Tear).clamp(0., 1.),
            zzz: g(Ch::Zzz).clamp(0., 1.),
            hearts: g(Ch::Hearts).clamp(0., 1.),
            phase: if still { STILL_PHASE } else { self.clock },
        }
    }
}

/// A fixed expression with no state: what the avatars of earlier messages draw.
pub fn still_pose(mood: Mood) -> Pose {
    let mut s = AvatarState::new(1);
    s.set_reduced(true);
    s.set_mood(mood);
    s.snap();
    s.pose()
}

fn build(shape: &Shape, origin: gpui::Point<gpui::Pixels>, k: f32) -> Option<Path> {
    let pt = |p: crate::avatar_art::P| point(origin.x + px(p.0 * k), origin.y + px(p.1 * k));
    let mut b = match shape.paint {
        Paint::Fill(_) => PathBuilder::fill(),
        Paint::Stroke(_, w) => PathBuilder::stroke(px((w * k).max(1.))),
    };
    for seg in &shape.segs {
        match *seg {
            Seg::M(p) => b.move_to(pt(p)),
            Seg::L(p) => b.line_to(pt(p)),
            Seg::C(c1, c2, to) => b.cubic_bezier_to(pt(to), pt(c1), pt(c2)),
            Seg::Z => b.close(),
        }
    }
    b.build().ok()
}

fn paint_scene(who: Character, pose: Pose, accent: Hsla, bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window) {
    let side = f32::from(bounds.size.width.min(bounds.size.height));
    let k = side / 100.;
    let origin = point(bounds.origin.x + (bounds.size.width - px(side)) * 0.5, bounds.origin.y + (bounds.size.height - px(side)) * 0.5);
    for shape in shapes(who, &pose, accent) {
        let color = match shape.paint {
            Paint::Fill(c) | Paint::Stroke(c, _) => c,
        };
        if color.a <= 0.003 {
            continue;
        }
        if let Some(path) = build(&shape, origin, k) {
            window.paint_path(path, color);
        }
    }
}

/// One frame of `pose`, `size` points square.
pub fn pose_element(who: Character, pose: Pose, accent: Hsla, size: f32) -> impl IntoElement {
    div().size(px(size)).flex_none().child(canvas(|_, _, _| (), move |bounds, (), window, _| paint_scene(who, pose, accent, bounds, window)).size_full())
}

/// A fixed expression, no timers: for old messages.
pub fn still(who: Character, mood: Mood, accent: Hsla, size: f32) -> impl IntoElement {
    pose_element(who, still_pose(mood), accent, size)
}

/// The live avatar: owns the state machine and its timer.
pub struct AvatarView {
    who: Character,
    accent: Hsla,
    size: f32,
    state: AvatarState,
    ticking: bool,
    frames: u64,
    /// Wakes the timer when a hidden window shows again; subscribed on the first render (that is where the window is).
    visibility: Option<gpui::Subscription>,
}

impl AvatarView {
    pub fn new(who: Character, accent: Hsla, size: f32, cx: &mut Context<Self>) -> Self {
        let mut state = AvatarState::new(0x9E37_79B9 ^ ((who as u64 + 1) * 7919));
        state.set_reduced(Motion::reduce(cx));
        Self { who, accent, size, state, ticking: false, frames: 0, visibility: None }
    }

    pub fn mood(&self) -> Mood {
        self.state.mood()
    }

    pub fn character(&self) -> Character {
        self.who
    }

    pub fn is_ticking(&self) -> bool {
        self.ticking
    }

    /// Animation frames stepped since creation (each one a redraw); the tests and the CPU probe read it.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn set_mood(&mut self, mood: Mood, cx: &mut Context<Self>) {
        if self.state.mood() != mood || matches!(mood, Mood::Happy | Mood::Sad) {
            self.state.set_mood(mood);
            cx.notify();
        }
    }

    pub fn speak(&mut self, chars: usize, cx: &mut Context<Self>) {
        self.state.speak(chars);
        cx.notify();
    }

    pub fn set_character(&mut self, who: Character, accent: Hsla, cx: &mut Context<Self>) {
        if self.who != who || self.accent != accent {
            self.who = who;
            self.accent = accent;
            cx.notify();
        }
    }

    fn wants_frames(&self, window: &Window) -> bool {
        window.is_visible() && self.state.animating()
    }

    fn ensure_ticking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ticking || !self.wants_frames(window) {
            return;
        }
        self.ticking = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(every) = this.update(cx, |v, _| v.state.frame_interval()) else { break };
                cx.background_executor().timer(every).await;
                let go = this.update_in(cx, |v, window, cx| {
                    v.state.step(every.as_secs_f32());
                    v.frames += 1;
                    cx.notify();
                    let go = v.wants_frames(window);
                    v.ticking = go;
                    go
                });
                if !go.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Render for AvatarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduce = Motion::reduce(cx);
        if reduce != self.state.is_reduced() {
            self.state.set_reduced(reduce);
        }
        if self.visibility.is_none() {
            // Hidden or covered window: the timer stops by itself (see `ensure_ticking`); when it shows again, wake it.
            let this = cx.entity().downgrade();
            self.visibility = Some(window.observe_window_visibility(move |_, _, cx| {
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
        self.ensure_ticking(window, cx);
        pose_element(self.who, self.state.pose(), self.accent, self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::hsla;

    fn accent() -> Hsla {
        hsla(0.6, 0.8, 0.55, 1.)
    }

    fn run(s: &mut AvatarState, secs: f32) {
        for _ in 0..(secs * 30.) as usize {
            s.step(1. / 30.);
        }
    }

    const MOODS: [Mood; 6] = [Mood::Idle, Mood::Thinking, Mood::Speaking, Mood::Happy, Mood::Sad, Mood::Sleeping];

    #[test]
    fn every_mood_draws_something_for_both_characters() {
        for who in [Character::Moe, Character::Fujoshi] {
            for m in MOODS {
                let sh = shapes(who, &still_pose(m), accent());
                assert!(sh.len() > 20, "{who:?} {m:?} drew {} shapes", sh.len());
                for shape in &sh {
                    for seg in &shape.segs {
                        let pts: Vec<_> = match *seg {
                            Seg::M(p) | Seg::L(p) => vec![p],
                            Seg::C(a, b, c) => vec![a, b, c],
                            Seg::Z => vec![],
                        };
                        assert!(pts.iter().all(|p| p.0.is_finite() && p.1.is_finite() && (-30. ..130.).contains(&p.0) && (-30. ..130.).contains(&p.1)), "{who:?} {m:?} off the box: {pts:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn moods_look_different_and_characters_too() {
        let mut seen = Vec::new();
        for m in MOODS {
            let sh = shapes(Character::Moe, &still_pose(m), accent());
            assert!(!seen.contains(&sh), "{m:?} looks like another mood");
            seen.push(sh);
        }
        for m in MOODS {
            assert_ne!(shapes(Character::Moe, &still_pose(m), accent()), shapes(Character::Fujoshi, &still_pose(m), accent()), "{m:?}");
        }
    }

    #[test]
    fn only_fujoshi_gets_hearts_and_glasses() {
        let happy = Pose { hearts: 1., ..still_pose(Mood::Happy) };
        let none = Pose { hearts: 0., ..happy };
        let n = |who, p: &Pose| shapes(who, p, accent()).len();
        assert_eq!(n(Character::Moe, &happy), n(Character::Moe, &none), "Moe has no hearts");
        assert!(n(Character::Fujoshi, &happy) >= n(Character::Fujoshi, &none) + 3, "Fujoshi floats three hearts");
        assert!(n(Character::Fujoshi, &none) > n(Character::Moe, &none), "glasses, bow and twin tails are hers");
    }

    #[test]
    fn transitions_end_in_the_right_state() {
        let mut s = AvatarState::new(7);
        for (m, want_dots, want_tear) in [(Mood::Thinking, 1., 0.), (Mood::Sad, 0., 1.), (Mood::Thinking, 1., 0.)] {
            s.set_mood(m);
            run(&mut s, 2.);
            let p = s.pose();
            assert!((p.dots - want_dots).abs() < 0.02, "{m:?} dots {}", p.dots);
            assert!((p.tear - want_tear).abs() < 0.02, "{m:?} tear {}", p.tear);
        }
        // Happy and Sad hand back to idle on their own.
        s.set_mood(Mood::Happy);
        run(&mut s, HAPPY_FOR + 1.);
        assert_eq!(s.mood(), Mood::Idle);
        s.set_mood(Mood::Sad);
        run(&mut s, SAD_FOR + 1.);
        assert_eq!(s.mood(), Mood::Idle);
        assert!(s.pose().tear < 0.02 && s.pose().droop < 0.02, "settled back upright");
    }

    #[test]
    fn a_transition_is_interruptible_and_continuous() {
        let mut s = AvatarState::new(3);
        s.set_mood(Mood::Sad);
        run(&mut s, 0.3);
        let mid = s.pose().droop;
        assert!(mid > 0.05 && mid < 0.99, "mid-flight: {mid}");
        s.set_mood(Mood::Thinking);
        s.step(1. / 30.);
        let next = s.pose().droop;
        assert!((next - mid).abs() < 0.3, "no jump when retargeted: {mid} -> {next}");
        run(&mut s, 2.);
        assert!(s.pose().droop < 0.02);
    }

    #[test]
    fn the_mouth_follows_the_text_and_closes_after() {
        let mut s = AvatarState::new(5);
        s.speak(40);
        let mut opened = 0.0f32;
        let mut closed_after = false;
        for i in 0..90 {
            if i < 30 {
                s.speak(40); // text keeps arriving for a second
            }
            s.step(1. / 30.);
            opened = opened.max(s.pose().mouth_open);
            closed_after = i > 70 && s.pose().mouth_open < 0.05;
        }
        assert!(opened > 0.4, "mouth opened: {opened}");
        assert!(closed_after, "mouth closed once the text stopped");
        assert_eq!(s.mood(), Mood::Speaking);
    }

    #[test]
    fn idle_blinks_at_random_and_eventually_sleeps() {
        let mut s = AvatarState::new(11);
        let mut blinks = 0;
        let mut was_open = true;
        for _ in 0..(30 * 30) {
            s.step(1. / 30.);
            let open = s.pose().eye_open > 0.3;
            if was_open && !open {
                blinks += 1;
            }
            was_open = open;
        }
        assert!((3..=15).contains(&blinks), "about one blink every few seconds, got {blinks} in 30 s");
        run(&mut s, SLEEP_AFTER);
        assert_eq!(s.mood(), Mood::Sleeping);
        assert!(s.pose().zzz > 0.9 && s.pose().eye_open < 0.1);
        s.set_mood(Mood::Thinking);
        run(&mut s, 1.5);
        assert!(s.pose().zzz < 0.02 && s.pose().eye_open > 0.9, "woke up");
    }

    #[test]
    fn reduce_motion_holds_still_but_still_changes_expression() {
        let mut s = AvatarState::new(9);
        s.set_reduced(true);
        assert!(!s.animating());
        s.set_mood(Mood::Happy);
        let a = s.pose();
        run(&mut s, 2.); // still inside the happy window
        assert_eq!(s.pose(), a, "no motion at all");
        assert_eq!(a.hop, 0.);
        assert!(a.eye_happy > 0.99 && a.sparkle > 0.99, "but the expression is the happy one");
        s.set_mood(Mood::Sad);
        assert!(s.pose().tear > 0.99 && s.pose().eye_happy < 0.01, "and it changes at once");
    }

    #[test]
    fn frames_stay_at_or_under_30_fps() {
        for m in MOODS {
            let mut s = AvatarState::new(1);
            s.set_mood(m);
            assert!(s.frame_interval() >= Duration::from_millis(33), "{m:?}");
        }
    }

    /// Draws every mood of both characters into one SVG sheet, to look at the art: `AVATAR_SVG=/path/sheet.svg cargo test -p moe-ui dump_sheet -- --ignored`.
    #[test]
    #[ignore = "writes a file; for looking at the art"]
    fn dump_sheet() {
        let Ok(path) = std::env::var("AVATAR_SVG") else { return };
        let mut out = String::from("<svg xmlns='http://www.w3.org/2000/svg' width='1260' height='430' viewBox='0 0 1260 430'><rect width='100%' height='100%' fill='#f4f1ec'/>");
        let rgb = |c: Hsla| {
            let r = gpui::Rgba::from(c);
            format!("rgb({},{},{})", (r.r * 255.) as u8, (r.g * 255.) as u8, (r.b * 255.) as u8)
        };
        for (row, who) in [Character::Moe, Character::Fujoshi].into_iter().enumerate() {
            for (col, m) in MOODS.into_iter().enumerate() {
                let mut st = AvatarState::new(1);
                st.set_mood(m);
                for _ in 0..40 {
                    st.step(1. / 30.);
                }
                // Happy mid-hop looks best a little after the first beat.
                out += &format!("<g transform='translate({},{}) scale(2.0)'>", col * 210, row * 215);
                for sh in shapes(who, &st.pose(), accent()) {
                    let d: String = sh
                        .segs
                        .iter()
                        .map(|g| match *g {
                            Seg::M(p) => format!("M{:.2} {:.2}", p.0, p.1),
                            Seg::L(p) => format!("L{:.2} {:.2}", p.0, p.1),
                            Seg::C(a, b, c) => format!("C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}", a.0, a.1, b.0, b.1, c.0, c.1),
                            Seg::Z => "Z".into(),
                        })
                        .collect();
                    match sh.paint {
                        Paint::Fill(c) => out += &format!("<path d='{d}' fill='{}' fill-opacity='{:.2}'/>", rgb(c), c.a),
                        Paint::Stroke(c, w) => out += &format!("<path d='{d}' fill='none' stroke='{}' stroke-opacity='{:.2}' stroke-width='{w}' stroke-linecap='round' stroke-linejoin='round'/>", rgb(c), c.a),
                    }
                }
                out += "</g>";
            }
        }
        out += "</svg>";
        std::fs::write(path, out).unwrap();
    }

    // --- with a window ---

    use gpui::TestAppContext;

    #[gpui::test]
    fn the_view_ticks_while_visible_and_stops_when_reduced(cx: &mut TestAppContext) {
        let (view, vcx) = cx.add_window_view(|_, cx| AvatarView::new(Character::Moe, accent(), 48., cx));
        let ents = view.clone();
        ents.update(vcx, |v, cx| v.set_mood(Mood::Thinking, cx));
        let f0 = ents.read_with(vcx, |v, _| v.frames());
        for _ in 0..30 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        let f1 = ents.read_with(vcx, |v, _| v.frames());
        assert!(f1 - f0 >= 25 && f1 - f0 <= 35, "about 30 frames a second, got {}", f1 - f0);
        assert!(ents.read_with(vcx, |v, _| v.is_ticking()));

        vcx.update(|_, cx| Motion::set_reduce(cx, true));
        ents.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        let f2 = ents.read_with(vcx, |v, _| v.frames());
        for _ in 0..60 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        let f3 = ents.read_with(vcx, |v, _| v.frames());
        assert!(f3 - f2 <= 2, "under Reduce motion nothing is redrawn, got {} frames", f3 - f2);
        assert!(!ents.read_with(vcx, |v, _| v.is_ticking()));
    }
}
