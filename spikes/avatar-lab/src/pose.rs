//! Maps the five bot states to the parameters of the Arch-chan CC0 sample puppet. The names are
//! that rig's; a real character needs its own table (or a convention for rigs).
use glam::Vec2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Idle, Thinking, Speaking, Happy, Sad }

impl State {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s { "idle" => Self::Idle, "thinking" => Self::Thinking, "speaking" => Self::Speaking, "happy" => Self::Happy, "sad" => Self::Sad, _ => return None })
    }
}

pub const PARAMS: [&str; 11] = [
    "Breathe", "HeadXY", "Head Tilt", "Eye:: Left:: XY", "Eye:: Right:: XY", "Eye:: Left:: Open",
    "Eye:: Right:: Open ", "Eyebrow:: Left", "Eyebrow:: Right ", "Mouth:: Jaw Open", "Mouth:: Open / Emotion",
];

#[derive(Default)]
pub struct Pose { v: Vec<(&'static str, Vec2)> }

fn v1(x: f32) -> Vec2 { Vec2::new(x, 0.0) }

impl Pose {
    pub fn params(&self) -> impl Iterator<Item = (&'static str, Vec2)> + '_ { self.v.iter().copied() }

    /// `t` = seconds since start, `ts` = seconds since the state began.
    pub fn update(&mut self, s: State, t: f32, ts: f32) {
        let breathe = 0.5 + 0.5 * (t * 1.6).sin();
        // a blink every ~3.5 s, 0.15 s long
        let blink = if (t % 3.5) < 0.15 { 0.0 } else { 1.0 };
        let mut eyes = blink;
        let (mut head, mut gaze, mut brow, mut jaw, mut emo, mut tilt) = (Vec2::ZERO, Vec2::ZERO, 0.0f32, 0.0f32, Vec2::ZERO, 0.0f32);
        match s {
            State::Idle => {}
            State::Thinking => {
                // slow glance up and to the side, brows raised, small head sway
                head = Vec2::new(0.35 + 0.1 * (t * 0.8).sin(), 0.25);
                gaze = Vec2::new(0.6, 0.7);
                brow = 0.4;
            }
            State::Speaking => {
                jaw = (0.5 + 0.5 * (t * 14.0).sin()) * (0.5 + 0.5 * (t * 5.3).sin()).max(0.2);
                head = Vec2::new(0.08 * (t * 2.0).sin(), 0.05 * (t * 3.1).sin());
            }
            State::Happy => {
                eyes = 0.35; // happy arcs
                brow = 0.5;
                emo = Vec2::new(0.0, 0.8);
                jaw = 0.25;
                tilt = (t * 6.0).sin() * 0.4;
                head = Vec2::new(0.0, 0.1 * (t * 6.0).sin().abs());
            }
            State::Sad => {
                head = Vec2::new(0.0, -0.45);
                gaze = Vec2::new(0.0, -0.6);
                brow = -0.7;
                emo = Vec2::new(0.0, -0.6);
                eyes = 0.8 * blink;
            }
        }
        // ease into the state over 0.25 s so the switch is not a pop
        let k = (ts / 0.25).clamp(0.0, 1.0);
        let e = |x: f32| x * k;
        self.v = vec![
            ("Breathe", v1(breathe)),
            ("HeadXY", head * k),
            ("Head Tilt", v1(e(tilt))),
            ("Eye:: Left:: XY", gaze * k),
            ("Eye:: Right:: XY", gaze * k),
            ("Eye:: Left:: Open", v1(eyes)),
            ("Eye:: Right:: Open ", v1(eyes)),
            ("Eyebrow:: Left", v1(e(brow))),
            ("Eyebrow:: Right ", v1(e(brow))),
            ("Mouth:: Jaw Open", v1(e(jaw))),
            ("Mouth:: Open / Emotion", emo * k),
        ];
    }
}
