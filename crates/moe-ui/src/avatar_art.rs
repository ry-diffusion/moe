//! The mascots, drawn in code (card #626; card #643 turned the humanoid chibis into the blob of the Moe logo): Moe and Fujoshi as vector shapes in a 100 x 100 box. No art files, no
//! licence to carry; everything here is MIT with the rest of the repo. [`shapes`] is pure (a pose in, a list of
//! filled and stroked paths out), so it is tested without a window and [`avatar`](crate::avatar) only has to paint it.

use gpui::{Hsla, hsla};

/// A point in the 100 x 100 drawing box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct P(pub f32, pub f32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    M(P),
    L(P),
    /// Cubic: two control points, then the end point.
    C(P, P, P),
    Z,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    Fill(Hsla),
    /// Colour and width in box units.
    Stroke(Hsla, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub segs: Vec<Seg>,
    pub paint: Paint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Character {
    Moe,
    Fujoshi,
}

impl Character {
    /// Moe unless the bot is Fujoshi (matched by name, case-insensitive; the `@` is optional).
    pub fn of_bot(name: &str) -> Self {
        if name.trim().trim_start_matches('@').eq_ignore_ascii_case("fujoshi") { Self::Fujoshi } else { Self::Moe }
    }
}

/// What the drawing needs for one frame. All channels are already smoothed by the state machine.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pose {
    /// Lean, radians (positive leans right).
    pub tilt: f32,
    /// 0 upright, 1 flattened and sad (the eyes sink).
    pub droop: f32,
    /// Vertical hop in box units (up is positive).
    pub hop: f32,
    /// Squash and stretch from breathing, about +-0.04: positive squashes, negative stretches.
    pub squash: f32,
    /// 0 closed .. 1 wide open.
    pub eye_open: f32,
    /// 0 plain eyes .. 1 happy arcs.
    pub eye_happy: f32,
    pub look_x: f32,
    pub look_y: f32,
    /// Weights 0..1 of the decorations.
    pub dots: f32,
    pub sparkle: f32,
    pub tear: f32,
    pub zzz: f32,
    pub hearts: f32,
    /// Looping clock for the decorations, seconds.
    pub phase: f32,
}

#[derive(Clone, Copy)]
struct Tf {
    pivot: P,
    sx: f32,
    sy: f32,
    rot: f32,
    dx: f32,
    dy: f32,
}

impl Tf {
    const ID: Tf = Tf { pivot: P(50., 50.), sx: 1., sy: 1., rot: 0., dx: 0., dy: 0. };

    fn ap(&self, p: P) -> P {
        let (x, y) = ((p.0 - self.pivot.0) * self.sx, (p.1 - self.pivot.1) * self.sy);
        let (s, c) = self.rot.sin_cos();
        P(self.pivot.0 + x * c - y * s + self.dx, self.pivot.1 + x * s + y * c + self.dy)
    }
}

struct Scene {
    out: Vec<Shape>,
    /// Outermost first; a point goes through the last (innermost) one first.
    tfs: Vec<Tf>,
}

const K: f32 = 0.552_284_8;

impl Scene {
    fn push(&mut self, segs: Vec<Seg>, paint: Paint) {
        let tfs = &self.tfs;
        let m = |p: P| tfs.iter().rev().fold(p, |p, t| t.ap(p));
        let segs = segs
            .into_iter()
            .map(|s| match s {
                Seg::M(a) => Seg::M(m(a)),
                Seg::L(a) => Seg::L(m(a)),
                Seg::C(a, b, c) => Seg::C(m(a), m(b), m(c)),
                Seg::Z => Seg::Z,
            })
            .collect();
        self.out.push(Shape { segs, paint });
    }

    fn fill(&mut self, segs: Vec<Seg>, c: Hsla) {
        self.push(segs, Paint::Fill(c));
    }

    fn stroke(&mut self, segs: Vec<Seg>, c: Hsla, w: f32) {
        self.push(segs, Paint::Stroke(c, w));
    }

    fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Hsla) {
        self.push(ellipse(cx, cy, rx, ry), Paint::Fill(c));
    }

    /// Runs `f` with `tf` as the new innermost transform (the enclosing ones still apply after it).
    fn with(&mut self, tf: Tf, f: impl FnOnce(&mut Scene)) {
        self.tfs.push(tf);
        f(self);
        self.tfs.pop();
    }
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Seg> {
    vec![
        Seg::M(P(cx + rx, cy)),
        Seg::C(P(cx + rx, cy + ry * K), P(cx + rx * K, cy + ry), P(cx, cy + ry)),
        Seg::C(P(cx - rx * K, cy + ry), P(cx - rx, cy + ry * K), P(cx - rx, cy)),
        Seg::C(P(cx - rx, cy - ry * K), P(cx - rx * K, cy - ry), P(cx, cy - ry)),
        Seg::C(P(cx + rx * K, cy - ry), P(cx + rx, cy - ry * K), P(cx + rx, cy)),
        Seg::Z,
    ]
}

fn star(cx: f32, cy: f32, r: f32) -> Vec<Seg> {
    let c = P(cx, cy);
    vec![Seg::M(P(cx, cy - r)), Seg::C(c, c, P(cx + r, cy)), Seg::C(c, c, P(cx, cy + r)), Seg::C(c, c, P(cx - r, cy)), Seg::C(c, c, P(cx, cy - r)), Seg::Z]
}

fn heart(cx: f32, cy: f32, s: f32) -> Vec<Seg> {
    let p = |x: f32, y: f32| P(cx + x * s, cy + y * s);
    vec![Seg::M(p(0., 3.)), Seg::C(p(-5., -2.), p(-9., 3.), p(0., 10.)), Seg::C(p(9., 3.), p(5., -2.), p(0., 3.)), Seg::Z]
}

fn a(c: Hsla, alpha: f32) -> Hsla {
    Hsla { a: c.a * alpha.clamp(0., 1.), ..c }
}

/// Which drawing of the mascot: [`Detail::Small`] is for 32 px and under (the footer, the sidebar items, the working
/// line): a thicker outline, bigger eyes and bolder decorations. [`Detail::Full`] is for the empty screen and the
/// answers. The two are tuned apart (see [`Style`]), so changing the footer never touches the empty screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Detail {
    Small,
    Full,
}

impl Detail {
    /// The biggest size, in points, that uses the small drawing.
    pub const SMALL_MAX: f32 = 32.;

    pub fn for_size(size: f32) -> Self {
        if size <= Self::SMALL_MAX {
            Self::Small
        } else {
            Self::Full
        }
    }
}

/// Numbers that differ between the two drawings.
#[derive(Clone, Copy)]
struct Style {
    small: bool,
    /// Outline width in box units (half of it shows outside the shape).
    outline: f32,
    /// Eye half-width and half-height, and the width of the eye lines (shut, happy) and of the monocle.
    eye: (f32, f32),
    line: f32,
    /// Scale of the decorations (bubble, tear, sparkles, z z z).
    deco: f32,
}

impl Style {
    const SMALL: Style = Style {
        small: true,
        outline: 5.,
        eye: (6., 9.6),
        line: 4.2,
        deco: 1.35,
    };
    const FULL: Style = Style {
        small: false,
        outline: 2.6,
        eye: (4.9, 8.),
        line: 2.6,
        deco: 1.0,
    };

    fn of(d: Detail) -> Self {
        match d {
            Detail::Small => Self::SMALL,
            Detail::Full => Self::FULL,
        }
    }
}

struct Look {
    body: Hsla,
    rim: Hsla,
    shine: Hsla,
    ink: Hsla,
}

/// Moe is the blob of the logo, a fixed orange (#d47554, the body of `assets/moe-mark.png`, not the theme's accent);
/// Fujoshi is the same blob in pink-lilac.
fn look(who: Character) -> Look {
    let ink = hsla(0.65, 0.4, 0.14, 1.);
    let body = match who {
        Character::Moe => gpui::rgb(0xd47554).into(),
        Character::Fujoshi => hsla(0.83, 0.55, 0.72, 1.),
    };
    Look {
        body,
        rim: Hsla {
            l: body.l * 0.74,
            s: body.s.min(0.75),
            ..body
        },
        shine: Hsla {
            l: (body.l + 0.18).min(0.94),
            a: 0.85,
            ..body
        },
        ink,
    }
}

/// The blob: a dome with a flat base, as in the logo.
fn blob() -> Vec<Seg> {
    vec![
        Seg::M(P(15., 87.)),
        Seg::C(P(15., 46.), P(29., 12.), P(50., 12.)),
        Seg::C(P(71., 12.), P(85., 46.), P(85., 87.)),
        Seg::C(P(85., 90.5), P(83., 92.), P(80., 92.)),
        Seg::L(P(20., 92.)),
        Seg::C(P(17., 92.), P(15., 90.5), P(15., 87.)),
        Seg::Z,
    ]
}

/// Every shape of one frame, back to front, in box units.
pub fn shapes(who: Character, pose: &Pose, detail: Detail) -> Vec<Shape> {
    let l = look(who);
    let st = Style::of(detail);
    let mut s = Scene {
        out: Vec::with_capacity(24),
        tfs: Vec::new(),
    };
    let hop = pose.hop;
    let flat = pose.droop;

    // Ground shadow: shrinks as the blob leaves the floor.
    let sh = 1. - (hop / 14.).clamp(0., 0.5);
    s.ellipse(50., 94., 31. * sh, 2.6 * sh, hsla(0., 0., 0.1, 0.14 * sh));

    // Squash and stretch about the base; sadness flattens it.
    let tf = Tf {
        pivot: P(50., 92.),
        sx: 1. + pose.squash * 0.8 + flat * 0.1,
        sy: 1. - pose.squash - flat * 0.16,
        rot: pose.tilt,
        dx: 0.,
        dy: -hop,
    };
    s.with(tf, |s| {
        s.fill(blob(), l.body);
        s.stroke(blob(), l.rim, st.outline);
        if !st.small {
            s.stroke(
                vec![
                    Seg::M(P(26., 56.)),
                    Seg::C(P(27., 40.), P(33., 28.), P(42., 22.)),
                ],
                l.shine,
                3.2,
            );
        }
        eyes(s, &l, &st, pose, who);
    });

    // Decorations ride the hop but not the squash.
    s.with(
        Tf {
            dy: -hop * 0.6,
            ..Tf::ID
        },
        |s| decorations(s, &st, pose, who),
    );
    s.out
}

fn eyes(s: &mut Scene, l: &Look, st: &Style, pose: &Pose, who: Character) {
    let (rx, ry) = st.eye;
    // Sad eyes sink; thinking eyes slide up and to the side.
    let y = 52. + pose.droop * 8.;
    for x in [38., 62.] {
        if pose.eye_happy > 0.5 {
            // ^ ^
            s.stroke(
                vec![
                    Seg::M(P(x - rx - 1.5, y + 3.)),
                    Seg::C(
                        P(x - rx * 0.5, y - 7.),
                        P(x + rx * 0.5, y - 7.),
                        P(x + rx + 1.5, y + 3.),
                    ),
                ],
                l.ink,
                st.line + 0.4,
            );
        } else if pose.eye_open < 0.16 {
            s.stroke(
                vec![
                    Seg::M(P(x - rx - 1.5, y + 1.)),
                    Seg::L(P(x + rx + 1.5, y + 1.)),
                ],
                l.ink,
                st.line,
            );
        } else {
            let o = pose.eye_open.clamp(0., 1.);
            let (lx, ly) = (pose.look_x * 4., pose.look_y * 5.);
            s.ellipse(x + lx, y + ly + 1. * (1. - o), rx, ry * o, l.ink);
            if !st.small && o > 0.5 {
                s.ellipse(
                    x + lx - 1.2,
                    y + ly - 3. * o,
                    1.5,
                    1.8,
                    hsla(0., 0., 1., 0.9),
                );
            }
        }
    }
    if who == Character::Fujoshi {
        // Her signature: one little round monocle over the right eye, with a chain-less glint.
        let frame = hsla(0.9, 0.5, 0.36, 1.);
        let r = if st.small { 11.5 } else { 11. };
        s.fill(ellipse(62., y, r, r), hsla(0.55, 0.3, 0.98, 0.2));
        s.stroke(
            ellipse(62., y, r, r),
            frame,
            if st.small { 3.6 } else { 2.2 },
        );
        if !st.small {
            let g = (pose.phase * 0.7).rem_euclid(1.);
            let gx = 62. - 5. + 10. * g;
            s.stroke(
                vec![Seg::M(P(gx - 1., y - 7.)), Seg::L(P(gx - 3., y - 2.))],
                hsla(0., 0., 1., 0.7 * (g * (1. - g) * 4.)),
                1.5,
            );
        }
    }
}

fn decorations(s: &mut Scene, st: &Style, pose: &Pose, who: Character) {
    let ph = pose.phase;
    let z = st.deco;
    // A tear running down from the sunken eye.
    if pose.tear > 0.01 {
        let t = (ph * 0.55).rem_euclid(1.);
        let (x, y) = (31., 66. + 14. * t);
        let c = hsla(0.56, 0.85, 0.7, (0.95 * pose.tear * (1. - t * t)).min(1.));
        s.fill(
            vec![
                Seg::M(P(x, y - 4. * z)),
                Seg::C(
                    P(x + 3.6 * z, y),
                    P(x + 3.4 * z, y + 4. * z),
                    P(x, y + 4. * z),
                ),
                Seg::C(
                    P(x - 3.4 * z, y + 4. * z),
                    P(x - 3.6 * z, y),
                    P(x, y - 4. * z),
                ),
                Seg::Z,
            ],
            c,
        );
    }
    // Thinking: a bubble with three bouncing dots, popping in with the dots weight (a springy channel).
    if pose.dots > 0.01 {
        let w = pose.dots;
        s.with(
            Tf {
                pivot: P(84., 14.),
                sx: w,
                sy: w,
                ..Tf::ID
            },
            |s| {
                let ink = hsla(0.65, 0.4, 0.14, 1.);
                let k = z.min(1.2);
                s.ellipse(84., 12., 14. * k, 8.6 * k, ink);
                s.ellipse(84., 12., 14. * k - 1.6, 8.6 * k - 1.6, hsla(0., 0., 1., 1.));
                s.ellipse(72., 24., 2.8 * k, 2.8 * k, ink);
                for i in 0..3 {
                    let up = ((ph * 3.2 - i as f32 * 0.55).sin()).max(0.) * 2.6;
                    s.ellipse(77. + i as f32 * 7., 12. - up, 2.2 * k, 2.2 * k, ink);
                }
            },
        );
    }
    if pose.sparkle > 0.01 {
        let gold = hsla(0.12, 0.95, 0.6, 1.);
        for (i, (x, y, r)) in [(10., 30., 7.), (91., 36., 6.), (86., 8., 5.), (14., 8., 4.)]
            .into_iter()
            .enumerate()
        {
            let tw = 0.6 + 0.4 * (ph * 5. + i as f32 * 2.1).sin();
            s.fill(star(x, y, r * z * tw * pose.sparkle), a(gold, pose.sparkle));
        }
    }
    if pose.hearts > 0.01 && who == Character::Fujoshi {
        for i in 0..3 {
            let t = (ph * 0.7 + i as f32 / 3.).rem_euclid(1.);
            let fade = (t * std::f32::consts::PI).sin();
            let x = 14. + i as f32 * 36. + (t * 7.).sin() * 3.;
            let y = 44. - 34. * t;
            s.fill(
                heart(x, y, (0.5 + 0.4 * fade) * z),
                hsla(0.97, 0.85, 0.62, fade * pose.hearts),
            );
        }
    }
    if pose.zzz > 0.01 {
        let c = hsla(0.6, 0.5, 0.42, 1.);
        for i in 0..3 {
            let t = (ph * 0.3 + i as f32 / 3.).rem_euclid(1.);
            let fade = (t * std::f32::consts::PI).sin() * pose.zzz;
            let (x, y, zz) = (68. + 14. * t, 28. - 20. * t, (2.8 + 3. * t) * z);
            s.stroke(
                vec![
                    Seg::M(P(x - zz, y - zz)),
                    Seg::L(P(x + zz, y - zz)),
                    Seg::L(P(x - zz, y + zz)),
                    Seg::L(P(x + zz, y + zz)),
                ],
                a(c, fade),
                if st.small { 3.4 } else { 1.8 },
            );
        }
    }
}
