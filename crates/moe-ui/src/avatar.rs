//! The bot avatar (card #626): a mascot drawn in code with a state machine behind it. Since card #643 it is the blob of
//! the Moe logo (Moe in the accent, Fujoshi in pink-lilac with a monocle); the mood lives in the squash, the eyes and a bounce.
//!
//! [`AvatarState`] is pure (no window, no clock): feed it events and `step(dt)`, read a [`Pose`]. Every expression
//! channel is a [`SpringValue`] on [`SMOOTH`] or [`SNAPPY`] from `motion.rs`, so a change of mood in mid-flight
//! continues from where the chibi is instead of jumping. [`AvatarView`] runs it: frames only while something moves
//! (30 fps while she acts; 15 fps for a blink, 12 for a tilt and 8 for the z z z, only during the bursts). Idle and asleep she *rests*: after
//! [`REST_AFTER`] seconds without an event she holds one frame and the frame timer is off; a blink every 4-8 s, now and
//! then a head tilt, and the "z z z" of sleep every ~3 s are bursts that wake it for a moment (card #636). No frames
//! while the window is not visible, none under Reduce motion, where the expression changes and nothing else does. [`still`] draws one expression with no state at all, for the
//! avatars of old messages.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, Hsla, IntoElement, Path, PathBuilder, Render, Styled as _, Window, canvas, div, point, px, prelude::*};

pub use crate::avatar_art::{Character, Detail};
use crate::avatar_art::{Paint, Pose, Seg, Shape, shapes};
use crate::motion::{Motion, SMOOTH, SNAPPY, Spring, SpringValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mood {
    /// Breathes, blinks at random, now and then tilts her head.
    Idle,
    /// Eyes up, a bubble with three dots.
    Thinking,
    /// A small bounce per chunk of text as it arrives.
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
/// Idle without an event for this long: she stops breathing and holds the rest frame.
pub const REST_AFTER: f32 = 5.;
/// Sleeping: one burst of "z z z" lasts this long, then she rests for [`ZZZ_GAP`].
const ZZZ_BURST: f32 = 1.4;
const ZZZ_GAP: f32 = 3.0;
/// How long Happy and Sad last before she settles back to idle.
const HAPPY_FOR: f32 = 2.6;
const SAD_FOR: f32 = 4.0;
/// The bounce keeps going this long after the last text chunk.
const TALK_TAIL: f32 = 0.45;
/// The hover hop of the footer chibi lasts this long (under the 400 ms of the brief).
pub const POKE_FOR: f32 = 0.32;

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
    Talk,
    Dots,
    Sparkle,
    Tear,
    Zzz,
    Hearts,
}

const N: usize = 13;

impl Ch {
    /// Quick things (the hop, the bounce of speech, the lids, the pop of a bubble) use the bouncy spring; the rest ease.
    fn spring(self) -> Spring {
        match self {
            Ch::Hop | Ch::Talk | Ch::EyeOpen | Ch::Dots | Ch::Sparkle => SNAPPY,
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
    /// The blink in flight is the first of a double one.
    blink_double: bool,
    tilt_in: f32,
    tilt_for: f32,
    tilt_to: f32,
    talk_until: f32,
    talk_beat: f32,
    /// Sleeping: seconds until the next "z z z" burst, how much of the current one is left, and its own clock.
    zzz_in: f32,
    zzz_for: f32,
    zzz_clock: f32,
    /// Every channel sits on its target (set by `step`).
    settled: bool,
    /// Not the chibi that animates: idle and asleep she holds the rest frame, no blinks, no tilts, no z z z.
    parked: bool,
    /// Seconds left of the hover hop (card #643); 0 when none.
    poke_for: f32,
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
            blink_double: false,
            tilt_in: 5.,
            tilt_for: 0.,
            tilt_to: 0.,
            talk_until: -1.,
            talk_beat: 0.,
            zzz_in: 0.4,
            zzz_for: 0.,
            zzz_clock: 0.,
            settled: true,
            parked: false,
            poke_for: 0.,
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
        self.settled = false;
        if mood == Mood::Idle {
            self.blink_in = 1. + self.rand() * 2.;
        }
        if mood == Mood::Sleeping {
            self.zzz_in = 0.4;
            self.zzz_for = 0.;
        }
        if self.reduced {
            self.snap();
        }
    }

    /// Text arrived (`chars` of it): it bounces for a moment. Also puts it in Speaking.
    pub fn speak(&mut self, chars: usize) {
        self.set_mood(Mood::Speaking);
        self.idle_for = 0.;
        self.talk_until = self.clock + TALK_TAIL;
        // Every chunk is a syllable; longer chunks open wider.
        self.talk_beat = (chars as f32 / 24.).clamp(0.5, 1.);
        self.settled = false;
        if self.reduced {
            self.snap();
        }
    }

    /// The pointer is over her: one short hop (about [`POKE_FOR`] long), whatever the mood. Nothing under Reduce motion.
    pub fn poke(&mut self) {
        if !self.reduced && self.poke_for <= 0. {
            self.poke_for = POKE_FOR;
            self.settled = false;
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

    /// The chibi that does not animate (another one is the lead): idle and asleep it only holds the rest frame.
    pub fn set_parked(&mut self, parked: bool) {
        self.parked = parked;
    }

    pub fn is_parked(&self) -> bool {
        self.parked
    }

    /// Holding the rest frame: idle or asleep, settled, no blink, tilt or "z z z" under way or due. Nothing needs a
    /// frame until [`rest_wait`](Self::rest_wait) runs out (or an event comes). The active moods never rest.
    pub fn at_rest(&self) -> bool {
        if !self.settled
            || self.poke_for > 0.
            || self.blink_for > 0.
            || self.tilt_for > 0.
            || self.zzz_for > 0.
        {
            return false;
        }
        match self.mood {
            Mood::Idle => self.parked || (self.idle_for >= REST_AFTER && self.blink_in > 0. && self.tilt_in > 0. && self.idle_for < SLEEP_AFTER),
            Mood::Sleeping => self.parked || self.zzz_in > 0.,
            _ => false,
        }
    }

    /// True while a timer should keep calling [`step`](Self::step): not under Reduce motion, not at rest.
    pub fn animating(&self) -> bool {
        !self.reduced && !self.at_rest()
    }

    /// At rest: how long until the next burst. `None` when nothing is due (parked, or not at rest).
    pub fn rest_wait(&self) -> Option<Duration> {
        if !self.at_rest() || self.parked {
            return None;
        }
        let s = match self.mood {
            Mood::Idle => self.blink_in.min(self.tilt_in).min(SLEEP_AFTER - self.idle_for),
            _ => self.zzz_in,
        };
        Some(Duration::from_secs_f32(s.max(0.01)))
    }

    /// Skips `dt` seconds of rest in one go: the timers run down and nothing else moves.
    pub fn fast_forward(&mut self, dt: f32) {
        if !self.at_rest() {
            return;
        }
        self.clock += dt;
        match self.mood {
            Mood::Idle => {
                self.idle_for += dt;
                self.blink_in -= dt;
                self.tilt_in -= dt;
            }
            _ => self.zzz_in -= dt,
        }
    }

    /// Time between frames for the mood: 30 fps while she acts, 15/12 fps in an idle burst, 8 asleep.
    pub fn frame_interval(&self) -> Duration {
        if self.poke_for > 0. {
            return Duration::from_millis(33);
        }
        match self.mood {
            // A head tilt is slow: 12 fps shows it as smooth as 15 and costs a fifth less. A blink needs its 15.
            Mood::Idle if self.blink_for <= 0. => Duration::from_millis(83),
            Mood::Idle => Duration::from_millis(66),
            Mood::Sleeping => Duration::from_millis(125),
            _ => Duration::from_millis(33),
        }
    }

    fn targets(&mut self, dt: f32) -> [f32; N] {
        let mut t = [0f32; N];
        let set = |t: &mut [f32; N], c: Ch, v: f32| t[c as usize] = v;
        let calm = !self.reduced;
        t[Ch::EyeOpen as usize] = 1.;

        match self.mood {
            Mood::Idle => {
                // Blink at random intervals, tilt the head now and then.
                if calm {
                    if !self.parked {
                        self.blink_in -= dt;
                        if self.blink_in <= 0. && self.blink_for <= 0. {
                            self.blink_for = 0.1;
                            self.blink_in = 4. + self.rand() * 4.;
                            // Sometimes a double blink (never two in a row).
                            let second = self.blink_double;
                            self.blink_double = false;
                            if !second && self.rand() < 0.2 {
                                self.blink_in = 0.35;
                                self.blink_double = true;
                            }
                        }
                        self.tilt_in -= dt;
                        if self.tilt_in <= 0. && self.tilt_for <= 0. {
                            self.tilt_for = 0.7 + self.rand() * 0.4;
                            self.tilt_to = if self.rand() < 0.5 { -0.13 } else { 0.13 };
                            self.tilt_in = 40. + self.rand() * 40.;
                        }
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
                    self.zzz_in = 0.4;
                    self.zzz_for = 0.;
                }
            }
            Mood::Thinking => {
                // Eyes up and to the side, and a slow sway of the whole blob.
                let sway = if calm { (self.clock * 1.4).sin() } else { 0. };
                set(&mut t, Ch::LookX, 0.55 + 0.25 * sway);
                set(&mut t, Ch::LookY, -0.85);
                set(&mut t, Ch::Tilt, 0.08 + 0.07 * sway);
                set(&mut t, Ch::Dots, 1.);
                set(&mut t, Ch::Talk, 0.);
            }
            Mood::Speaking => {
                let talking = self.clock < self.talk_until;
                // Eyes on the reader: also what tells a speaking mascot from an idle one when nothing moves.
                set(&mut t, Ch::LookX, -0.3);
                if talking && calm {
                    // A bounce per syllable, about 3.5 a second, with a slower swell over them.
                    let beat = (self.clock * 11.).sin().abs() * (0.65 + 0.35 * (self.clock * 4.7).sin());
                    set(&mut t, Ch::Talk, 0.2 + 0.8 * beat * self.talk_beat);
                    set(&mut t, Ch::Tilt, 0.04 * (self.clock * 3.).sin());
                } else {
                    set(&mut t, Ch::Talk, 0.);
                }
            }
            Mood::Happy => {
                set(&mut t, Ch::EyeHappy, 1.);
                set(&mut t, Ch::Sparkle, 1.);
                set(&mut t, Ch::Hearts, 1.);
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
                set(&mut t, Ch::LookY, 0.7);
                set(&mut t, Ch::Tear, 1.);
                set(&mut t, Ch::EyeOpen, 0.85);
                set(&mut t, Ch::Tilt, -0.05);
                if self.age > SAD_FOR {
                    self.set_mood(Mood::Idle);
                }
            }
            Mood::Sleeping => {
                set(&mut t, Ch::EyeOpen, 0.);
                set(&mut t, Ch::Droop, 0.55);
                set(&mut t, Ch::Tilt, 0.16);
                // The "z z z" is a burst now and then (a frozen sheet of them under Reduce motion).
                if calm {
                    if self.zzz_for > 0. {
                        self.zzz_for -= dt;
                        self.zzz_clock += dt;
                        if self.zzz_for <= 0. {
                            self.zzz_in = ZZZ_GAP;
                        }
                    } else if !self.parked {
                        self.zzz_in -= dt;
                        if self.zzz_in <= 0. {
                            self.zzz_for = ZZZ_BURST;
                            self.zzz_clock = 0.;
                        }
                    }
                }
                set(&mut t, Ch::Zzz, if !calm || self.zzz_for > 0. { 1. } else { 0. });
                set(&mut t, Ch::Talk, 0.);
            }
        }
        if self.poke_for > 0. {
            // One quick hop on a sine, written straight onto the channel (no spring: it ends exactly on time).
            self.poke_for = (self.poke_for - dt).max(0.);
            let x = 1. - self.poke_for / POKE_FOR;
            let hop = 6. * (x * std::f32::consts::PI).sin();
            self.ch[Ch::Hop as usize].snap(hop);
            set(&mut t, Ch::Hop, hop);
        }
        if self.blink_for > 0. {
            self.blink_for -= dt;
            if self.mood == Mood::Idle && !self.reduced {
                // A blink is two crisp frames (shut, open), not a spring: the cheapest burst that still reads as a blink.
                let v = if self.blink_for > 0. { 0. } else { 1. };
                self.ch[Ch::EyeOpen as usize].snap(v);
                set(&mut t, Ch::EyeOpen, v);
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
            self.settled = true;
            return;
        }
        let springs = [Ch::Tilt, Ch::Droop, Ch::Hop, Ch::EyeOpen, Ch::EyeHappy, Ch::LookX, Ch::LookY, Ch::Talk, Ch::Dots, Ch::Sparkle, Ch::Tear, Ch::Zzz, Ch::Hearts];
        for c in springs {
            self.ch[c as usize].step(t[c as usize], c.spring(), dt);
        }
        // Within a hair of the target is settled: the last 1% is invisible and costs half a second of frames.
        self.settled = self.ch.iter().zip(t).all(|(c, v)| (c.pos - v).abs() < 0.012 && c.vel.abs() < 0.15);
    }

    /// Lands every channel on its target at once.
    pub fn snap(&mut self) {
        let t = self.targets(0.);
        for (c, v) in self.ch.iter_mut().zip(t) {
            c.snap(v);
        }
        self.settled = true;
    }

    pub fn pose(&self) -> Pose {
        let g = |c: Ch| self.ch[c as usize].pos;
        let still = self.reduced;
        // Breathing and the sway of thinking fade out as she settles into the rest frame (Idle) and are gone while she
        // sleeps: the rest frame is one still picture, so the frame timer can be off.
        let gain = match self.mood {
            Mood::Idle if self.parked => 0.,
            Mood::Idle => (REST_AFTER - self.idle_for).clamp(0., 1.),
            Mood::Sleeping => 0.,
            _ => 1.,
        };
        let breath = if still { 0. } else { (self.clock * 1.7).sin() * gain };
        Pose {
            tilt: g(Ch::Tilt),
            droop: g(Ch::Droop).clamp(0., 1.2),
            // Speaking is a small bounce, one per syllable.
            hop: g(Ch::Hop).max(0.) + g(Ch::Talk).clamp(0., 1.) * 3.5,
            squash: breath * 0.04,
            eye_open: g(Ch::EyeOpen).clamp(0., 1.1),
            eye_happy: g(Ch::EyeHappy),
            look_x: g(Ch::LookX).clamp(-1., 1.),
            look_y: g(Ch::LookY).clamp(-1., 1.),
            dots: g(Ch::Dots).clamp(0., 1.2),
            sparkle: g(Ch::Sparkle).clamp(0., 1.),
            tear: g(Ch::Tear).clamp(0., 1.),
            zzz: g(Ch::Zzz).clamp(0., 1.),
            hearts: g(Ch::Hearts).clamp(0., 1.),
            phase: match self.mood {
                _ if still => STILL_PHASE,
                Mood::Idle => STILL_PHASE,
                Mood::Sleeping => self.zzz_clock,
                _ => self.clock,
            },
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

/// The built paths of one frame, in window coordinates, with what they were built from.
#[derive(Default)]
struct Built {
    key: Option<(Character, Hsla, Pose, gpui::Point<gpui::Pixels>, f32)>,
    paths: Vec<(Path, Hsla)>,
}

/// The tessellated paths of the rest frame (card #636), shared with the paint closure: while the pose, the character,
/// the accent and the place on screen stay the same, a re-render paints these again instead of tessellating again.
#[derive(Clone, Default)]
pub struct RestPaths {
    built: Rc<RefCell<Built>>,
    builds: Rc<Cell<u64>>,
}

impl RestPaths {
    /// How many times the frame was tessellated (the tests read it).
    pub fn builds(&self) -> u64 {
        self.builds.get()
    }
}

fn paint_scene(who: Character, pose: Pose, accent: Hsla, bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window, cache: Option<&RestPaths>) {
    let side = f32::from(bounds.size.width.min(bounds.size.height));
    let k = side / 100.;
    let origin = point(bounds.origin.x + (bounds.size.width - px(side)) * 0.5, bounds.origin.y + (bounds.size.height - px(side)) * 0.5);
    let key = (who, accent, pose, origin, side);
    if let Some(c) = cache {
        let b = c.built.borrow();
        if b.key.as_ref() == Some(&key) {
            for (path, color) in &b.paths {
                window.paint_path(path.clone(), *color);
            }
            return;
        }
    }
    let mut built = Vec::new();
    for shape in shapes(who, &pose, accent, Detail::for_size(side)) {
        let color = match shape.paint {
            Paint::Fill(c) | Paint::Stroke(c, _) => c,
        };
        if color.a <= 0.003 {
            continue;
        }
        if let Some(path) = build(&shape, origin, k) {
            window.paint_path(path.clone(), color);
            built.push((path, color));
        }
    }
    if let Some(c) = cache {
        c.builds.set(c.builds.get() + 1);
        *c.built.borrow_mut() = Built { key: Some(key), paths: built };
    }
}

/// One frame of `pose`, `size` points square.
pub fn pose_element(who: Character, pose: Pose, accent: Hsla, size: f32) -> impl IntoElement {
    div().size(px(size)).flex_none().child(canvas(|_, _, _| (), move |bounds, (), window, _| paint_scene(who, pose, accent, bounds, window, None)).size_full())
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
    /// A timer task is alive (it steps frames, or sleeps until the next burst).
    ticking: bool,
    /// That task is in a rest sleep: an event must restart it, see [`wake`](Self::wake).
    resting: bool,
    /// Bumped by a wake; a task whose epoch is old ends without touching anything.
    epoch: u64,
    frames: u64,
    rest_paths: RestPaths,
    /// Wakes the timer when a hidden window shows again; subscribed on the first render (that is where the window is).
    visibility: Option<gpui::Subscription>,
}

enum Tick {
    Frame(Duration),
    Rest(Duration),
    Stop,
}

impl AvatarView {
    pub fn new(who: Character, accent: Hsla, size: f32, cx: &mut Context<Self>) -> Self {
        let mut state = AvatarState::new(0x9E37_79B9 ^ ((who as u64 + 1) * 7919));
        state.set_reduced(Motion::reduce(cx));
        Self { who, accent, size, state, ticking: false, resting: false, epoch: 0, frames: 0, rest_paths: RestPaths::default(), visibility: None }
    }

    pub fn mood(&self) -> Mood {
        self.state.mood()
    }

    pub fn character(&self) -> Character {
        self.who
    }

    /// A timer task is alive: stepping frames, or asleep until the next burst.
    pub fn is_ticking(&self) -> bool {
        self.ticking
    }

    /// Holding the rest frame (no frames are stepped).
    pub fn is_resting(&self) -> bool {
        self.state.at_rest()
    }

    pub fn is_parked(&self) -> bool {
        self.state.is_parked()
    }

    /// Animation frames stepped since creation (each one a redraw); the tests and the CPU probe read it.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// How many times the rest frame was tessellated.
    pub fn rest_builds(&self) -> u64 {
        self.rest_paths.builds()
    }

    /// An event: a task asleep on a rest timer is replaced (the render that follows starts a fresh one).
    fn wake(&mut self) {
        if self.resting {
            self.epoch += 1;
            self.resting = false;
            self.ticking = false;
        }
    }

    pub fn set_mood(&mut self, mood: Mood, cx: &mut Context<Self>) {
        if self.state.mood() != mood || matches!(mood, Mood::Happy | Mood::Sad) {
            self.wake();
            self.state.set_mood(mood);
            cx.notify();
        }
    }

    /// The pointer came over it: one short hop (nothing under Reduce motion).
    pub fn poke(&mut self, cx: &mut Context<Self>) {
        if self.state.is_reduced() {
            return;
        }
        self.wake();
        self.state.poke();
        cx.notify();
    }

    pub fn speak(&mut self, chars: usize, cx: &mut Context<Self>) {
        self.wake();
        self.state.speak(chars);
        cx.notify();
    }

    /// Only the lead chibi of the screen blinks, tilts and dreams; a parked one holds its rest frame.
    pub fn set_parked(&mut self, parked: bool, cx: &mut Context<Self>) {
        if self.state.is_parked() != parked {
            self.wake();
            self.state.set_parked(parked);
            cx.notify();
        }
    }

    pub fn set_character(&mut self, who: Character, accent: Hsla, cx: &mut Context<Self>) {
        if self.who != who || self.accent != accent {
            self.who = who;
            self.accent = accent;
            cx.notify();
        }
    }

    fn wants_frames(&self, window: &Window) -> bool {
        window.is_visible() && !self.state.is_reduced()
    }

    fn next_tick(&mut self, epoch: u64) -> Tick {
        if self.epoch != epoch {
            return Tick::Stop;
        }
        if self.state.at_rest() {
            if let Some(wait) = self.state.rest_wait() {
                self.resting = true;
                return Tick::Rest(wait);
            }
            // Parked: nothing is due until an event (its render starts the timer again).
            self.resting = false;
            self.ticking = false;
            return Tick::Stop;
        }
        self.resting = false;
        Tick::Frame(self.state.frame_interval())
    }

    fn ensure_ticking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ticking || !self.wants_frames(window) || (self.state.at_rest() && self.state.rest_wait().is_none()) {
            return;
        }
        self.ticking = true;
        let epoch = self.epoch;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(tick) = this.update(cx, |v, _| v.next_tick(epoch)) else { break };
                let (every, rest) = match tick {
                    Tick::Stop => break,
                    Tick::Frame(d) => (d, false),
                    Tick::Rest(d) => (d, true),
                };
                cx.background_executor().timer(every).await;
                let go = this.update_in(cx, |v, window, cx| {
                    if v.epoch != epoch {
                        return false; // an event replaced this task
                    }
                    if rest {
                        v.state.fast_forward(every.as_secs_f32());
                    } else {
                        v.state.step(every.as_secs_f32());
                        v.frames += 1;
                        cx.notify();
                    }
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
        let (who, accent, pose) = (self.who, self.accent, self.state.pose());
        // At rest the same frame is painted again and again: keep its tessellation.
        let cache = (self.state.at_rest() || self.state.is_reduced()).then(|| self.rest_paths.clone());
        div().size(px(self.size)).flex_none().child(canvas(|_, _, _| (), move |bounds, (), window, _| paint_scene(who, pose, accent, bounds, window, cache.as_ref())).size_full())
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
                let sh = shapes(who, &still_pose(m), accent(), Detail::Full);
                assert!(sh.len() >= 6, "{who:?} {m:?} drew {} shapes", sh.len());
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
            let sh = shapes(Character::Moe, &still_pose(m), accent(), Detail::Full);
            assert!(!seen.contains(&sh), "{m:?} looks like another mood");
            seen.push(sh);
        }
        for m in MOODS {
            assert_ne!(shapes(Character::Moe, &still_pose(m), accent(), Detail::Full), shapes(Character::Fujoshi, &still_pose(m), accent(), Detail::Full), "{m:?}");
        }
    }

    #[test]
    fn only_fujoshi_gets_hearts_and_a_monocle() {
        let happy = Pose { hearts: 1., ..still_pose(Mood::Happy) };
        let none = Pose { hearts: 0., ..happy };
        let n = |who, p: &Pose| shapes(who, p, accent(), Detail::Full).len();
        assert_eq!(n(Character::Moe, &happy), n(Character::Moe, &none), "Moe has no hearts");
        assert!(n(Character::Fujoshi, &happy) >= n(Character::Fujoshi, &none) + 3, "Fujoshi floats three hearts");
        assert!(n(Character::Fujoshi, &none) > n(Character::Moe, &none), "the monocle is hers");
    }

    #[test]
    fn the_small_drawing_is_its_own_with_a_thicker_outline() {
        let width = |d| {
            shapes(Character::Moe, &still_pose(Mood::Idle), accent(), d)
                .iter()
                .find_map(|s| match s.paint {
                    Paint::Stroke(_, w) => Some(w),
                    Paint::Fill(_) => None,
                })
        };
        assert!(
            width(Detail::Small) > width(Detail::Full),
            "{:?} vs {:?}",
            width(Detail::Small),
            width(Detail::Full)
        );
        assert_eq!(Detail::for_size(26.), Detail::Small);
        assert_eq!(Detail::for_size(32.), Detail::Small);
        assert_eq!(Detail::for_size(33.), Detail::Full);
        for who in [Character::Moe, Character::Fujoshi] {
            for m in MOODS {
                assert_ne!(
                    shapes(who, &still_pose(m), accent(), Detail::Small),
                    shapes(who, &still_pose(m), accent(), Detail::Full),
                    "{who:?} {m:?}"
                );
            }
        }
    }

    #[test]
    fn a_poke_is_one_short_hop_and_nothing_under_reduce_motion() {
        let mut s = AvatarState::new(3);
        s.poke();
        assert!(s.animating());
        let mut peak = 0.0f32;
        // 11 frames of 1/30 s: 367 ms, under the 400 ms of the brief.
        for _ in 0..11 {
            s.step(1. / 30.);
            peak = peak.max(s.pose().hop);
        }
        assert!(peak > 3., "it hops: {peak}");
        assert!(
            s.pose().hop < 0.1,
            "and has landed by 400 ms: {}",
            s.pose().hop
        );
        let mut r = AvatarState::new(3);
        r.set_reduced(true);
        r.poke();
        r.step(0.1);
        assert_eq!(r.pose().hop, 0.);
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
    fn it_bounces_with_the_text_and_settles_after() {
        let mut s = AvatarState::new(5);
        s.speak(40);
        let mut opened = 0.0f32;
        let mut closed_after = false;
        for i in 0..90 {
            if i < 30 {
                s.speak(40); // text keeps arriving for a second
            }
            s.step(1. / 30.);
            opened = opened.max(s.pose().hop);
            closed_after = i > 70 && s.pose().hop < 0.1;
        }
        assert!(opened > 1.2, "bounced: {opened}");
        assert!(closed_after, "still once the text stopped");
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
        let mut zzz = 0f32;
        for _ in 0..(6 * 30) {
            s.step(1. / 30.);
            zzz = zzz.max(s.pose().zzz);
        }
        assert!(zzz > 0.9 && s.pose().eye_open < 0.1, "asleep: eyes shut, z z z in a burst ({zzz})");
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

    /// What the view's timer does, in virtual time: a frame when something moves, one jump when she rests.
    /// Returns (seconds spent in frames, frames stepped).
    fn drive(s: &mut AvatarState, secs: f32) -> (f32, u32) {
        let (mut t, mut active, mut frames) = (0., 0., 0);
        while t < secs {
            if s.at_rest() {
                match s.rest_wait() {
                    Some(w) => {
                        s.fast_forward(w.as_secs_f32());
                        t += w.as_secs_f32();
                    }
                    None => return (active, frames),
                }
            } else {
                let dt = s.frame_interval().as_secs_f32();
                s.step(dt);
                t += dt;
                active += dt;
                frames += 1;
            }
        }
        (active, frames)
    }

    /// Steps frames until she rests (a burst in flight ends first).
    fn settle(s: &mut AvatarState) {
        for _ in 0..(20 * 30) {
            if s.at_rest() {
                return;
            }
            s.step(1. / 30.);
        }
    }

    #[test]
    fn idle_rests_after_five_seconds_and_wakes_in_short_bursts() {
        let mut s = AvatarState::new(21);
        assert!(s.animating(), "a new chibi breathes first");
        let (_, _) = drive(&mut s, REST_AFTER + 1.);
        let (active, frames) = drive(&mut s, 60.);
        // Blinks (~0.5 s every 4-8 s) and now and then a tilt: far from the 100% of the old 15 fps loop.
        assert!(active < 60. * 0.3, "bursts only, got {active} s of frames in 60 s ({frames} frames)");
        assert!(frames > 5, "but she still blinks: {frames}");
        // Between two bursts nothing moves: the rest frame is one picture.
        let mut s = AvatarState::new(22);
        drive(&mut s, 30.);
        let mut rested = 0;
        for _ in 0..40 {
            settle(&mut s);
            if s.at_rest() {
                rested += 1;
                let a = s.pose();
                s.fast_forward(0.2);
                assert_eq!(s.pose(), a, "the rest frame does not change");
                let w = s.rest_wait().map_or(0.1, |w| w.as_secs_f32());
                s.fast_forward(w);
            }
        }
        assert!(rested >= 30, "she comes back to rest after every burst, {rested}/40");
    }

    #[test]
    fn blinks_come_every_four_to_eight_seconds() {
        let mut s = AvatarState::new(5);
        s.set_mood(Mood::Idle);
        let (mut t, mut last, mut gaps) = (0., None::<f32>, Vec::new());
        let mut was_open = true;
        while t < 100. {
            let dt = if s.at_rest() { let w = s.rest_wait().unwrap().as_secs_f32(); s.fast_forward(w); w } else { s.step(1. / 30.); 1. / 30. };
            t += dt;
            let open = s.pose().eye_open > 0.3;
            if was_open && !open {
                if let Some(l) = last {
                    gaps.push(t - l);
                }
                last = Some(t);
            }
            was_open = open;
            if s.mood() == Mood::Sleeping {
                break;
            }
        }
        // (A double blink is 0.35 s after the first.)
        let normal: Vec<_> = gaps.iter().filter(|g| **g > 1.).collect();
        assert!(normal.len() >= 5 && normal.iter().all(|g| (3.5..=9.).contains(*g)), "gaps {gaps:?}");
    }

    #[test]
    fn active_moods_never_rest_and_events_end_the_rest() {
        let mut s = AvatarState::new(8);
        for m in [Mood::Thinking, Mood::Speaking, Mood::Happy, Mood::Sad] {
            s.set_mood(m);
            for _ in 0..(2 * 30) {
                s.step(1. / 30.);
                assert!(s.animating() && !s.at_rest(), "{m:?} animates");
            }
        }
        s.set_mood(Mood::Idle);
        drive(&mut s, 12.);
        settle(&mut s);
        assert!(s.at_rest() && !s.animating());
        s.set_mood(Mood::Thinking);
        assert!(s.animating(), "a mood change ends the rest");
        s.set_mood(Mood::Idle);
        drive(&mut s, 12.);
        settle(&mut s);
        s.speak(10);
        assert!(s.animating() && s.mood() == Mood::Speaking, "so does text arriving");
        // Happy and Sad settle back to rest on their own.
        s.set_mood(Mood::Happy);
        drive(&mut s, HAPPY_FOR + REST_AFTER + 4.);
        settle(&mut s);
        assert!(s.at_rest() && s.mood() == Mood::Idle);
    }

    #[test]
    fn a_parked_chibi_holds_still_and_a_lead_one_blinks() {
        let mut s = AvatarState::new(4);
        s.set_parked(true);
        let (_, frames) = drive(&mut s, 60.);
        assert!(s.at_rest() && s.rest_wait().is_none(), "no bursts due: the timer is off for good");
        assert!(frames < 5 * 15 + 30, "only the settling second: {frames}");
        let a = s.pose();
        s.set_mood(Mood::Thinking);
        assert!(s.animating(), "parked chibis still react");
        s.set_mood(Mood::Idle);
        s.set_parked(false);
        drive(&mut s, 30.);
        assert_ne!(s.pose(), a, "unparked she lives again (or at least blinked/tilted)");
        let _ = a;
    }

    #[test]
    fn asleep_she_dreams_in_bursts_about_every_three_seconds() {
        let mut s = AvatarState::new(6);
        s.set_mood(Mood::Sleeping);
        drive(&mut s, 3.);
        let (mut t, mut bursts, mut up) = (0., 0, false);
        let mut rest_time = 0.;
        while t < 60. {
            let dt = if s.at_rest() {
                let w = s.rest_wait().unwrap().as_secs_f32();
                s.fast_forward(w);
                rest_time += w;
                w
            } else {
                s.step(0.1);
                0.1
            };
            t += dt;
            let z = s.pose().zzz > 0.5;
            if z && !up {
                bursts += 1;
            }
            up = z;
        }
        assert!((8..=16).contains(&bursts), "a burst every ~4-5 s here (1.8 s + 3 s rest), got {bursts} in 60 s");
        assert!(rest_time > 60. * 0.4, "resting between: {rest_time}");
        // A sleeper never wakes by herself.
        assert_eq!(s.mood(), Mood::Sleeping);
    }

    #[test]
    fn frames_stay_at_or_under_30_fps() {
        for m in MOODS {
            let mut s = AvatarState::new(1);
            s.set_mood(m);
            assert!(s.frame_interval() >= Duration::from_millis(33), "{m:?}");
        }
    }

    /// The contact sheet (card #643): 6 moods x 2 characters x sizes 24, 48 and 128, each at the drawing its size uses.
    /// `AVATAR_SVG=/path/sheet.svg cargo test -p moe-ui dump_sheet -- --ignored`, then `rsvg-convert sheet.svg -o sheet.png`.
    #[test]
    #[ignore = "writes a file; for looking at the art"]
    fn dump_sheet() {
        let Ok(path) = std::env::var("AVATAR_SVG") else { return };
        let (cw, block) = (150., 230.);
        let mut out = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='{}'><rect width='100%' height='100%' fill='#f4f1ec'/>", cw * 6., block * 2.);
        let rgb = |c: Hsla| {
            let r = gpui::Rgba::from(c);
            format!("rgb({},{},{})", (r.r * 255.) as u8, (r.g * 255.) as u8, (r.b * 255.) as u8)
        };
        for (row, who) in [Character::Moe, Character::Fujoshi].into_iter().enumerate() {
            for (col, m) in MOODS.into_iter().enumerate() {
                let mut st = AvatarState::new(1);
                st.set_mood(m);
                for i in 0..40 {
                    if m == Mood::Speaking && i < 36 {
                        st.speak(30);
                    }
                    st.step(1. / 30.);
                }
                let mut y = row as f32 * block + 6.;
                for size in [128., 48., 24.] {
                    out += &format!("<g transform='translate({},{y}) scale({})'>", col as f32 * cw + 10., size / 100.);
                    for sh in shapes(who, &st.pose(), accent(), Detail::for_size(size)) {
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
                            Paint::Stroke(c, w) => out += &format!("<path d='{d}' fill='none' stroke='{}' stroke-opacity='{:.2}' stroke-width='{}' stroke-linecap='round' stroke-linejoin='round'/>", rgb(c), c.a, w.max(1. / (size / 100.))),
                        }
                    }
                    out += "</g>";
                    y += size + 10.;
                }
            }
        }
        out += "</svg>";
        std::fs::write(path, out).unwrap();
    }

    // --- with a window ---

    use gpui::TestAppContext;

    #[gpui::test]
    fn the_view_rests_between_bursts_and_keeps_its_tessellation(cx: &mut TestAppContext) {
        let (view, vcx) = cx.add_window_view(|_, cx| AvatarView::new(Character::Moe, accent(), 48., cx));
        let ents = view.clone();
        let mut at_rest = 0;
        let f0 = ents.read_with(vcx, |v, _| v.frames());
        for _ in 0..(60 * 15) {
            vcx.executor().advance_clock(Duration::from_millis(66));
            vcx.run_until_parked();
            if ents.read_with(vcx, |v, _| v.is_resting()) {
                at_rest += 1;
            }
        }
        let frames = ents.read_with(vcx, |v, _| v.frames()) - f0;
        assert!(at_rest > 60 * 15 / 2, "at rest most of 60 s, {at_rest}/900 samples");
        assert!(frames < 60 * 15 * 4 / 10, "bursts, not a loop: {frames} frames in 60 s (the loop was 900)");
        // Wait for a rest, then re-render: the paths are not tessellated again.
        while !ents.read_with(vcx, |v, _| v.is_resting()) {
            vcx.executor().advance_clock(Duration::from_millis(66));
            vcx.run_until_parked();
        }
        ents.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        let b0 = ents.read_with(vcx, |v, _| v.rest_builds());
        assert!(b0 >= 1);
        for _ in 0..3 {
            ents.update(vcx, |_, cx| cx.notify());
            vcx.run_until_parked();
        }
        assert_eq!(ents.read_with(vcx, |v, _| v.rest_builds()), b0, "re-renders at rest reuse the paths");
        // An event wakes it at once, not at the end of the rest timer.
        let f1 = ents.read_with(vcx, |v, _| v.frames());
        ents.update(vcx, |v, cx| v.set_mood(Mood::Thinking, cx));
        for _ in 0..6 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        assert!(ents.read_with(vcx, |v, _| v.frames()) - f1 >= 4, "thinking animates right away");
    }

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
