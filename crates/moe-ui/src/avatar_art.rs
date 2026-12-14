//! The chibis, drawn in code (card #626): Moe and Fujoshi as vector shapes in a 100 x 100 box. No art files, no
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
    /// Head tilt, radians (positive leans right).
    pub tilt: f32,
    /// 0 upright, 1 slumped.
    pub droop: f32,
    /// Vertical hop in box units (up is positive).
    pub hop: f32,
    /// Body squash from breathing, about +-0.03.
    pub squash: f32,
    /// 0 closed .. 1 wide open.
    pub eye_open: f32,
    /// 0 plain eyes .. 1 happy arcs.
    pub eye_happy: f32,
    pub look_x: f32,
    pub look_y: f32,
    /// -1 sad .. 1 raised.
    pub brow: f32,
    pub mouth_open: f32,
    /// -1 frown .. 1 smile.
    pub smile: f32,
    pub blush: f32,
    /// 0 down .. 1 both arms up.
    pub arms: f32,
    /// Ahoge sway in radians, and how much it stands up (1) or hangs (0).
    pub ahoge_sway: f32,
    pub ahoge_perk: f32,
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

const K: f32 = 0.552_284_75;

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

struct Look {
    skin: Hsla,
    hair: Hsla,
    hair_light: Hsla,
    iris: Hsla,
    outfit: Hsla,
    blush: Hsla,
    ink: Hsla,
}

fn look(who: Character, accent: Hsla) -> Look {
    let ink = hsla(0.65, 0.35, 0.16, 1.);
    let skin = hsla(0.075, 0.75, 0.92, 1.);
    let blush = hsla(0.99, 0.85, 0.72, 1.);
    match who {
        // Moe wears the app's accent; the hair is a deep blue-black so the accent reads against it.
        Character::Moe => Look { skin, hair: hsla(0.64, 0.38, 0.2, 1.), hair_light: hsla(0.62, 0.4, 0.32, 1.), iris: Hsla { l: (accent.l * 0.85).clamp(0.3, 0.6), s: accent.s.max(0.55), ..accent }, outfit: accent, blush, ink },
        Character::Fujoshi => Look { skin, hair: hsla(0.78, 0.42, 0.24, 1.), hair_light: hsla(0.78, 0.45, 0.38, 1.), iris: hsla(0.8, 0.55, 0.48, 1.), outfit: hsla(0.9, 0.55, 0.62, 1.), blush, ink },
    }
}

/// Every shape of one frame, back to front, in box units.
pub fn shapes(who: Character, pose: &Pose, accent: Hsla) -> Vec<Shape> {
    let l = look(who, accent);
    let mut s = Scene { out: Vec::with_capacity(64), tfs: Vec::new() };
    let hop = pose.hop;
    let slump = pose.droop;

    // Ground shadow: shrinks as the chibi leaves the floor.
    let sh = 1. - (hop / 14.).clamp(0., 0.5);
    s.ellipse(50., 98., 24. * sh, 2.6 * sh, hsla(0., 0., 0.1, 0.13 * sh));

    let body_tf = Tf { pivot: P(50., 98.), sx: 1. + pose.squash * 0.6, sy: 1. - pose.squash - slump * 0.07, rot: 0., dx: 0., dy: -hop };
    s.with(body_tf, |s| body(s, &l, pose, who));

    let head_tf = Tf { pivot: P(50., 74.), sx: 1., sy: 1. - pose.squash * 0.5, rot: pose.tilt + slump * 0.09, dx: slump * -1.2, dy: -hop + slump * 4.5 };
    s.with(head_tf, |s| head(s, &l, pose, who));

    // Decorations ride the hop but not the head tilt.
    s.with(Tf { dy: -hop * 0.6, ..Tf::ID }, |s| decorations(s, pose, who));
    s.out
}

fn body(s: &mut Scene, l: &Look, pose: &Pose, who: Character) {
    // Arms first, so the hoodie overlaps their roots. Left arm pivots at the left shoulder and swings out and up.
    for (side, sx) in [(-1., 31.), (1., 69.)] {
        let rot = -side * pose.arms * 2.5 + side * 0.12;
        let tf = Tf { pivot: P(sx, 78.), sx: 1., sy: 1., rot, dx: 0., dy: 0. };
        let (outfit, skin) = (l.outfit, l.skin);
        s.with(tf, |s| {
            s.ellipse(sx + side * 2., 86., 4.6, 9., Hsla { l: outfit.l * 0.9, ..outfit });
            s.ellipse(sx + side * 2.4, 95.2, 3.4, 3.2, skin);
        });
    }
    // Hoodie.
    s.fill(
        vec![Seg::M(P(30., 98.)), Seg::L(P(30., 86.)), Seg::C(P(30., 75.), P(39., 71.), P(50., 71.)), Seg::C(P(61., 71.), P(70., 75.), P(70., 86.)), Seg::L(P(70., 98.)), Seg::C(P(60., 100.), P(40., 100.), P(30., 98.)), Seg::Z],
        l.outfit,
    );
    // Pocket and strings.
    s.stroke(vec![Seg::M(P(40., 90.)), Seg::C(P(46., 94.), P(54., 94.), P(60., 90.))], a(l.ink, 0.25), 1.2);
    s.stroke(vec![Seg::M(P(45., 74.)), Seg::L(P(44., 82.))], hsla(0., 0., 1., 0.85), 1.2);
    s.stroke(vec![Seg::M(P(55., 74.)), Seg::L(P(56., 82.))], hsla(0., 0., 1., 0.85), 1.2);
    if who == Character::Fujoshi {
        // A little bow at the collar.
        s.fill(vec![Seg::M(P(50., 73.)), Seg::L(P(43., 69.)), Seg::L(P(43., 77.)), Seg::Z, Seg::M(P(50., 73.)), Seg::L(P(57., 69.)), Seg::L(P(57., 77.)), Seg::Z], hsla(0.97, 0.75, 0.6, 1.));
        s.ellipse(50., 73., 2.2, 2.2, hsla(0.97, 0.75, 0.5, 1.));
    }
}

fn head(s: &mut Scene, l: &Look, pose: &Pose, who: Character) {
    let hair = l.hair;
    // Behind the face.
    s.ellipse(50., 46., 32., 29., hair);
    if who == Character::Fujoshi {
        for (side, x) in [(-1., 16.), (1., 84.)] {
            s.with(Tf { pivot: P(x, 56.), rot: side * -0.25 + pose.ahoge_sway * 0.5, ..Tf::ID }, |s| {
                s.ellipse(x, 70., 8., 16., hair);
                s.ellipse(x, 58., 5., 4., hsla(0.97, 0.75, 0.6, 1.));
            });
        }
    }
    s.ellipse(50., 48., 28.5, 25., l.skin);
    // Cheeks.
    let b = 0.35 + 0.5 * pose.blush;
    s.ellipse(32., 58., 6.2, 3.3, a(l.blush, b));
    s.ellipse(68., 58., 6.2, 3.3, a(l.blush, b));

    eyes(s, l, pose, who);
    brows(s, l, pose);
    mouth(s, l, pose);
    front_hair(s, l, pose, who);
    if pose.tear > 0.01 {
        let t = (pose.phase * 0.55).rem_euclid(1.);
        let y = 56. + 13. * t;
        let al = pose.tear * (1. - t * t);
        let c = hsla(0.56, 0.85, 0.72, 0.9 * al);
        s.fill(vec![Seg::M(P(35., y - 3.5)), Seg::C(P(38., y), P(37.5, y + 3.6), P(35., y + 3.6)), Seg::C(P(32.5, y + 3.6), P(32., y), P(35., y - 3.5)), Seg::Z], c);
    }
}

fn eyes(s: &mut Scene, l: &Look, pose: &Pose, who: Character) {
    for (side, x) in [(-1., 37.), (1., 63.)] {
        let y = 51.;
        if pose.eye_happy > 0.5 {
            s.stroke(vec![Seg::M(P(x - 6., y + 2.)), Seg::C(P(x - 4., y - 6.), P(x + 4., y - 6.), P(x + 6., y + 2.))], l.ink, 2.2);
        } else if pose.eye_open < 0.16 {
            s.stroke(vec![Seg::M(P(x - 6., y)), Seg::C(P(x - 3.5, y + 3.2), P(x + 3.5, y + 3.2), P(x + 6., y))], l.ink, 2.0);
        } else {
            let o = pose.eye_open.clamp(0., 1.);
            let (lx, ly) = (pose.look_x * 2.2, pose.look_y * 2.4);
            s.ellipse(x, y + 1.0 * (1. - o), 6.4, 8.2 * o, l.ink);
            s.ellipse(x + lx, y + ly * o + 0.6, 5.2, 7.0 * o, l.iris);
            s.ellipse(x + lx, y + ly * o + 2.2 * o, 3.2, 3.6 * o, hsla(l.iris.h, l.iris.s, l.iris.l * 0.55, 1.));
            let h = hsla(0., 0., 1., 1.);
            s.ellipse(x + lx * 0.5 - 2.0 * side * 0. - 1.8, y - 3. * o + ly * 0.4, 2.3 * o.max(0.3), 2.5 * o.max(0.3), h);
            s.ellipse(x + lx * 0.5 + 2.2, y + 2.6 * o + ly * 0.4, 1.2, 1.1 * o.max(0.3), a(h, 0.9));
            // Upper lash line.
            s.stroke(vec![Seg::M(P(x - 6.6, y - 1.5 * o)), Seg::C(P(x - 4., y - 8.4 * o), P(x + 4., y - 8.4 * o), P(x + 6.6, y - 1.5 * o))], l.ink, 1.7);
        }
        if who == Character::Fujoshi {
            // Round glasses with a glint that sweeps across when she is thinking.
            let frame = hsla(0.9, 0.5, 0.42, 1.);
            s.fill(ellipse(x, y, 10.2, 10.2), hsla(0.55, 0.3, 0.98, 0.14));
            s.stroke(ellipse(x, y, 10.2, 10.2), frame, 1.7);
            let g = (pose.phase * 0.7).rem_euclid(1.);
            let gx = x - 6. + 12. * g;
            s.stroke(vec![Seg::M(P(gx - 1.2, y - 5.)), Seg::L(P(gx - 3.4, y + 1.))], hsla(0., 0., 1., 0.65 * (g * (1. - g) * 4.)), 1.5);
            if side > 0. {
                s.stroke(vec![Seg::M(P(37. + 10.2, y - 0.5)), Seg::C(P(47., y - 3.), P(53., y - 3.), P(63. - 10.2, y - 0.5))], frame, 1.5);
            }
        }
    }
}

fn brows(s: &mut Scene, l: &Look, pose: &Pose) {
    let r = pose.brow;
    let up = 3. * r.max(0.);
    let sad = (-r).max(0.);
    for (side, x) in [(-1., 37.), (1., 63.)] {
        // The inner end sits toward the nose; sad brows lift it and drop the outer end.
        let inner_x = x - side * 5.5;
        let outer_x = x + side * 6.5;
        let by = 40.5 - up;
        s.stroke(
            vec![Seg::M(P(outer_x, by + sad)), Seg::C(P(outer_x * 0.5 + inner_x * 0.5, by - 1.8 - 1.2 * sad), P(outer_x * 0.3 + inner_x * 0.7, by - 1.8 - 2. * sad), P(inner_x, by - 0.4 - 2.6 * sad))],
            a(l.hair, 0.9),
            1.5,
        );
    }
}

fn mouth(s: &mut Scene, l: &Look, pose: &Pose) {
    let (cx, y) = (50., 62.);
    let o = pose.mouth_open;
    if o > 0.1 {
        let w = 3.2 + 2.6 * o;
        let hh = 1.6 + 8. * o;
        let dark = hsla(0.99, 0.6, 0.3, 1.);
        s.fill(vec![Seg::M(P(cx - w, y)), Seg::L(P(cx + w, y)), Seg::C(P(cx + w, y + hh), P(cx - w, y + hh), P(cx - w, y)), Seg::Z], dark);
        if o > 0.35 {
            s.ellipse(cx, y + hh * 0.72, w * 0.55, hh * 0.28, hsla(0.99, 0.75, 0.68, 1.));
        }
    } else {
        let sm = pose.smile;
        // A small cat-mouth: smile pulls the corners up, a frown pushes the middle up.
        s.stroke(vec![Seg::M(P(cx - 4.5, y - 0.6 * sm)), Seg::C(P(cx - 2., y + 3.2 * sm), P(cx + 2., y + 3.2 * sm), P(cx + 4.5, y - 0.6 * sm))], l.ink, 1.7);
    }
}

fn front_hair(s: &mut Scene, l: &Look, pose: &Pose, who: Character) {
    let hair = l.hair;
    // Side locks framing the cheeks.
    let (lock_y, lock_ry) = if who == Character::Fujoshi { (57., 17.) } else { (55., 11.) };
    s.ellipse(21.5, lock_y, 4.2, lock_ry, hair);
    s.ellipse(78.5, lock_y, 4.2, lock_ry, hair);
    match who {
        Character::Moe => {
            // Bangs with three pointed locks.
            s.fill(
                vec![
                    Seg::M(P(20., 48.)),
                    Seg::C(P(16., 22.), P(34., 11.), P(50., 11.)),
                    Seg::C(P(66., 11.), P(84., 22.), P(80., 48.)),
                    Seg::C(P(79., 40.), P(76., 34.), P(72., 31.)),
                    Seg::C(P(71., 37.), P(68., 41.), P(64., 43.)),
                    Seg::C(P(64., 37.), P(60., 32.), P(56., 30.)),
                    Seg::C(P(55., 36.), P(52., 40.), P(48., 41.)),
                    Seg::C(P(47., 36.), P(43., 32.), P(39., 30.)),
                    Seg::C(P(38., 36.), P(34., 40.), P(30., 41.)),
                    Seg::C(P(29., 38.), P(26., 33.), P(24., 31.)),
                    Seg::C(P(22., 36.), P(21., 42.), P(20., 48.)),
                    Seg::Z,
                ],
                hair,
            );
            s.stroke(vec![Seg::M(P(30., 17.)), Seg::C(P(36., 13.), P(44., 12.), P(52., 12.))], a(l.hair_light, 0.7), 2.0);
            // Hair clip in the app's accent.
            s.fill(star(68., 22., 7.), l.outfit);
            s.fill(ellipse(68., 22., 1.6, 1.6), hsla(0., 0., 1., 0.9));
            // The ahoge: a stray strand that perks up when she is curious and hangs when sad.
            let perk = pose.ahoge_perk;
            let rot = pose.ahoge_sway + (1. - perk) * 1.25;
            s.with(Tf { pivot: P(50., 13.), rot, sy: 0.7 + 0.3 * perk, ..Tf::ID }, |s| {
                s.stroke(vec![Seg::M(P(50., 14.)), Seg::C(P(44., 5.), P(52., -1.), P(57., 5.)), Seg::C(P(60., 9.), P(55., 11.), P(53., 8.))], hair, 2.3);
            });
        }
        Character::Fujoshi => {
            // Straight-cut fringe, a longer bob.
            s.fill(
                vec![
                    Seg::M(P(19., 50.)),
                    Seg::C(P(15., 22.), P(34., 10.), P(50., 10.)),
                    Seg::C(P(66., 10.), P(85., 22.), P(81., 50.)),
                    Seg::L(P(77., 40.)),
                    Seg::C(P(77., 37.), P(77., 35.), P(75., 34.)),
                    Seg::C(P(66., 40.), P(58., 34.), P(50., 38.)),
                    Seg::C(P(42., 41.), P(34., 34.), P(25., 35.)),
                    Seg::C(P(23., 36.), P(23., 38.), P(23., 40.)),
                    Seg::Z,
                ],
                hair,
            );
            s.stroke(vec![Seg::M(P(28., 16.)), Seg::C(P(36., 12.), P(44., 11.), P(54., 11.))], a(l.hair_light, 0.7), 2.0);
            // A hairpin and a short ahoge of her own.
            s.fill(vec![Seg::M(P(66., 19.)), Seg::L(P(74., 21.)), Seg::L(P(66., 23.)), Seg::Z], hsla(0.97, 0.75, 0.6, 1.));
            s.with(Tf { pivot: P(50., 12.), rot: pose.ahoge_sway * 0.7 + (1. - pose.ahoge_perk) * 1., ..Tf::ID }, |s| {
                s.stroke(vec![Seg::M(P(50., 12.)), Seg::C(P(49., 5.), P(54., 2.), P(56., 6.))], hair, 2.0);
            });
        }
    }
}

fn decorations(s: &mut Scene, pose: &Pose, who: Character) {
    let ph = pose.phase;
    // Thinking: a bubble with three bouncing dots, popping in with the dots weight (a springy channel).
    if pose.dots > 0.01 {
        let w = pose.dots;
        let sc = Tf { pivot: P(80., 14.), sx: w, sy: w, ..Tf::ID };
        s.with(sc, |s| {
            let bubble = hsla(0., 0., 1., 0.96);
            s.ellipse(80., 13., 14., 8.2, a(hsla(0.6, 0.2, 0.5, 1.), 0.35));
            s.ellipse(80., 12.6, 13.4, 7.8, bubble);
            s.ellipse(70., 23., 2.2, 2.2, bubble);
            s.ellipse(66., 28., 1.3, 1.3, bubble);
            for i in 0..3 {
                let up = ((ph * 3.2 - i as f32 * 0.55).sin()).max(0.) * 2.6;
                s.ellipse(73. + i as f32 * 7., 12.6 - up, 1.9, 1.9, hsla(0.62, 0.25, 0.4, 1.));
            }
        });
    }
    if pose.sparkle > 0.01 {
        let gold = hsla(0.12, 0.95, 0.62, 1.);
        for (i, (x, y, r)) in [(13., 28., 6.), (88., 34., 5.), (80., 8., 4.5), (20., 8., 3.5)].into_iter().enumerate() {
            let tw = 0.55 + 0.45 * (ph * 5. + i as f32 * 2.1).sin();
            s.fill(star(x, y, r * tw * pose.sparkle), a(gold, pose.sparkle));
        }
    }
    if pose.hearts > 0.01 && who == Character::Fujoshi {
        for i in 0..3 {
            let t = (ph * 0.7 + i as f32 / 3.).rem_euclid(1.);
            let fade = (t * std::f32::consts::PI).sin();
            let x = 14. + i as f32 * 36. + (t * 7.).sin() * 3.;
            let y = 44. - 34. * t;
            s.fill(heart(x, y, 0.5 + 0.4 * fade), hsla(0.97, 0.85, 0.62, fade * pose.hearts));
        }
    }
    if pose.zzz > 0.01 {
        let c = hsla(0.6, 0.45, 0.45, 1.);
        for i in 0..3 {
            let t = (ph * 0.3 + i as f32 / 3.).rem_euclid(1.);
            let fade = (t * std::f32::consts::PI).sin() * pose.zzz;
            let (x, y, z) = (66. + 14. * t, 30. - 24. * t, 2.6 + 3. * t);
            s.stroke(vec![Seg::M(P(x - z, y - z)), Seg::L(P(x + z, y - z)), Seg::L(P(x - z, y + z)), Seg::L(P(x + z, y + z))], a(c, fade), 1.3);
        }
    }
}
