//! How a page follows two fingers that go back, as Android's predictive back does it (`PredictiveBack`, androidx): it gets smaller and goes a
//! little to their side, and an arrow shows behind it. All of it is [`Live`]: no frame of it builds the view again.

use rune::{El, Live, Spring, col, icon, row};
use rune_kit::{Kit, KitExt};

use crate::icons;
use crate::motion::{colour_fast, moves};
use crate::values::{GLYPH_MD, RAD_BASE, SP_2, roles};

/// The corners of a page a finger holds.
const RAD_HELD: f32 = 28.0;

/// How far the fingers go for all of it, and the part of that from which letting go goes there.
const REACH: f32 = 180.0;
const GO: f32 = 0.45;
/// How far the page follows, and how small it gets.
const SHIFT: f32 = 48.0;
const SMALL: f32 = 0.92;
/// How near the side of the screen a finger has to land.
pub const EDGE: f32 = 20.0;
const MARK: f32 = 44.0;
/// The fingers have to go this far before it is known where they go, and this many times more to the side than up.
const SURE: f32 = 8.0;
const ASIDE: f32 = 1.5;

/// A finger goes this part of the width, or this fast (points a second), for letting go to leave.
const LEAVES: f32 = 0.35;
const FLICK: f32 = 450.0;
/// Up to here the page only gets smaller, to say what would happen; from here on the one under it takes its place.
const HANDS_OVER: f32 = 0.4;
/// How far the page goes with the finger up or down, when that is at the end of the screen.
const ALONG: f32 = 28.0;
/// The place of the page under it before it comes, and how blurred each gets at the most.
const BEHIND: f32 = -30.0;
const BLUR_OVER: f32 = 2.0;
const BLUR_UNDER: f32 = 3.0;
/// Both go to their end in this long (seconds) once the finger is up.
pub const LANDS: f64 = 0.24;

/// Where a page is while a finger goes back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub at: [f32; 2],
    pub scale: f32,
    pub there: f32,
    pub blur: f32,
}

const HOME: Pose = Pose {
    at: [0.0; 2],
    scale: 1.0,
    there: 1.0,
    blur: 0.0,
};
const WAITS: Pose = Pose {
    at: [BEHIND, 0.0],
    scale: SMALL,
    there: 0.0,
    blur: BLUR_UNDER,
};

/// The page and the one under it with the finger `raw` of the width from where it began, and `y` from the middle of the screen (-1 at its top,
/// 1 at its foot). The two phases of Material's predictive back: first the page gets smaller, then it hands over to the other.
pub fn poses(raw: f32, y: f32) -> (Pose, Pose) {
    let (raw, y) = (raw.clamp(0.0, 1.0), y.clamp(-1.0, 1.0));
    let along = y * ALONG * (raw / HANDS_OVER).min(1.0);
    let from = 1.0 - HANDS_OVER;
    let blur = ((raw - 0.3) / 0.7).max(0.0) * BLUR_OVER;
    if raw <= HANDS_OVER {
        let p = 1.0 - (1.0 - raw / HANDS_OVER).powf(1.3);
        let over = Pose {
            at: [-12.0 * p, along],
            scale: 1.0 - (1.0 - SMALL) * p,
            there: 1.0 - 0.28 * p,
            blur,
        };
        let mut under = WAITS;
        under.at[1] = along * 0.25;
        return (over, under);
    }
    let p = (raw - HANDS_OVER) / from;
    let over = Pose {
        at: [-12.0 + 48.0 * p, along],
        scale: SMALL - 0.02 * p,
        there: (0.72 * (1.0 - 1.4 * p)).max(0.0),
        blur,
    };
    let under = Pose {
        at: [BEHIND * (1.0 - p), along * 0.25 * (1.0 - p)],
        scale: SMALL + (1.0 - SMALL) * p,
        there: p,
        blur: BLUR_UNDER * (1.0 - p),
    };
    (over, under)
}

/// How much of the width a finger went to the right, and how far it is from the middle of the screen: -1 at its top, 1 at its foot.
pub fn reach(dx: f32, y: f32, (w, h): (f32, f32)) -> (f32, f32) {
    (dx.max(0.0) / w.max(1.0), 2.0 * y / h.max(1.0) - 1.0)
}

/// Whether letting go here leaves.
pub fn leaves(raw: f32, speed: f32) -> bool {
    raw > LEAVES || speed > FLICK
}

/// A page that is put somewhere.
struct Placed {
    at: Live<[f32; 2]>,
    scale: Live<f32>,
    there: Live<f32>,
    blur: Live<f32>,
}

impl Placed {
    fn new(p: Pose) -> Self {
        Self {
            at: Live::new(p.at),
            scale: Live::new(p.scale),
            there: Live::new(p.there),
            blur: Live::new(p.blur),
        }
    }

    fn snap(&self, p: Pose) {
        self.at.snap(p.at);
        self.scale.snap(p.scale);
        self.there.snap(p.there);
        self.blur.snap(p.blur);
    }

    fn go(&self, p: Pose) {
        self.at.set(p.at);
        self.scale.set(p.scale);
        self.there.set(p.there);
        self.blur.set(p.blur);
    }

    fn is(&self, p: Pose) -> bool {
        self.at.get() == p.at && self.scale.get() >= p.scale && self.there.get() >= p.there
    }

    fn draw(&self, moves: Spring, e: El) -> El {
        row()
            .w_full()
            .h_full()
            .min_w(0.0)
            .live_offset(self.at.smooth(moves))
            .live_scale(self.scale.smooth(moves))
            .live_opacity(self.there.smooth(moves))
            .live_blur(self.blur.smooth(moves))
            .child(e)
    }
}

/// Whether what is drawn is the page under the one a finger holds: it is already where it will be, so it has no arrow to leave it.
#[derive(Clone, Copy, Default)]
struct Beneath(bool);

impl KitExt for Beneath {
    fn derive(_: &Kit) -> Self {
        Self::default()
    }
}

pub fn beneath(k: &Kit) -> Kit {
    let mut k = k.clone();
    k.set_ext(Beneath(true));
    k
}

pub fn is_beneath(k: &Kit) -> bool {
    k.ext::<Beneath>().0
}

/// Where fingers that went this far are going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Unknown,
    Aside,
    /// Up or down: that is to scroll.
    Along,
}

pub fn way(dx: f32, dy: f32) -> Way {
    if dx.abs().max(dy.abs()) < SURE {
        Way::Unknown
    } else if dx.abs() < ASIDE * dy.abs() {
        Way::Along
    } else {
        Way::Aside
    }
}

/// The page while the fingers move it.
pub struct Page {
    over: Placed,
    under: Placed,
    /// How much of the arrow is there: back, and forward.
    hint: [Live<f32>; 2],
}

impl Default for Page {
    fn default() -> Self {
        Self {
            over: Placed::new(HOME),
            under: Placed::new(WAITS),
            hint: [Live::new(0.0), Live::new(0.0)],
        }
    }
}

impl Page {
    /// Puts it where the fingers are: fast at first and then slower. Whether letting go now goes there.
    pub fn follow(&self, dx: f32) -> bool {
        let far = (dx.abs() / REACH).min(1.0);
        let eased = 1.0 - (1.0 - far) * (1.0 - far);
        self.over.snap(Pose {
            at: [SHIFT * eased * dx.signum(), 0.0],
            scale: 1.0 - (1.0 - SMALL) * eased,
            ..HOME
        });
        self.hint[usize::from(dx < 0.0)].snap(eased);
        self.hint[usize::from(dx >= 0.0)].snap(0.0);
        far >= GO
    }

    /// Puts it and the one under it where a finger is.
    pub fn follow_finger(&self, raw: f32, y: f32) {
        let (over, under) = poses(raw, y);
        self.over.snap(over);
        self.under.snap(under);
    }

    /// The finger let go of it far enough: it goes, and the one under it comes. [`Self::land`] after [`LANDS`].
    pub fn leave(&self) {
        let y = self.over.at.get()[1];
        self.over.go(Pose {
            at: [36.0, y],
            scale: 0.9,
            there: 0.0,
            blur: BLUR_OVER,
        });
        self.under.go(HOME);
    }

    /// What was under it is the page now, where it already is.
    pub fn land(&self) {
        self.over.snap(HOME);
        self.under.snap(WAITS);
    }

    /// It springs back to its place.
    pub fn rest(&self) {
        self.over.go(HOME);
        self.under.go(WAITS);
        self.hint.iter().for_each(|h| _ = h.set(0.0));
    }

    pub fn is_at_rest(&self) -> bool {
        self.over.is(HOME)
    }

    /// `page` with the arrows behind it, and with `under`, the one that comes when a finger takes this one away. Add `on_wheel`. `armed`: letting
    /// go now goes there.
    pub fn draw(&self, k: &Kit, armed: bool, page: El, under: Option<El>) -> El {
        let base = moves(k).base();
        // Taken from the screen by a finger it is a card, over what comes.
        let held = under.is_some();
        let page = self.over.draw(base, page);
        let page = if held {
            page.clip_rounded(RAD_HELD).fill(k.c.bg_base)
        } else {
            page
        };
        let under = under.map(|e| {
            let e = self.under.draw(base, e).inert().a11y_hidden();
            e.key("beneath")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        });
        let arrow = |back: bool| mark(k, back, armed, &self.hint[usize::from(!back)]);
        row()
            .key("swiped")
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .children(under)
            .children([arrow(true), arrow(false)])
            .child(page)
    }
}

/// An arrow in a circle, which is a squarer shape of the main colour once letting go goes there.
fn mark(k: &Kit, back: bool, armed: bool, there: &Live<f32>) -> El {
    let c = roles(k);
    let (fill, ink, radius) = if armed {
        (c.primary_container, c.on_primary_container, RAD_BASE)
    } else {
        (c.secondary_container, c.on_secondary_container, MARK / 2.0)
    };
    let (drawn, left, right) = if back {
        (&icons::CARET_LEFT, Some(SP_2), None)
    } else {
        (&icons::CARET_RIGHT, None, Some(SP_2))
    };
    let fast = moves(k).fast();
    let mark = row()
        .size(MARK, MARK)
        .center()
        .radius(radius)
        .fill(fill)
        .motion(fast)
        .live_scale(there.smooth(fast))
        .live_opacity(there.smooth(colour_fast()))
        .child(icon(drawn, GLYPH_MD).color(ink));
    col()
        .key(if back { "way-back" } else { "way-forward" })
        .pin(left, Some(0.0), right, Some(0.0))
        .justify_center()
        .a11y_hidden()
        .child(mark)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_gets_smaller_and_then_hands_over_to_the_one_under_it() {
        assert_eq!(poses(0.0, 0.0), (HOME, WAITS));
        let (over, under) = poses(HANDS_OVER, 0.0);
        assert!((over.scale - 0.92).abs() < 0.001 && (over.there - 0.72).abs() < 0.001);
        assert!(under.there <= 0.0, "it only comes in the second phase");
        // The two halves meet: nothing jumps under the finger.
        let (next, _) = poses(HANDS_OVER + 0.001, 0.0);
        assert!((next.at[0] - over.at[0]).abs() < 0.2 && (next.there - over.there).abs() < 0.01);
        let (over, under) = poses(1.0, 0.0);
        assert!(over.there <= 0.0 && under == HOME);
        // It goes with the finger, up or down, and no further than the screen.
        assert!(poses(0.5, 1.0).0.at[1] > 27.0 && poses(0.5, -9.0).0.at[1] >= -ALONG);
    }

    #[test]
    fn it_leaves_when_far_enough_or_fast_enough() {
        assert!(!leaves(0.3, 100.0) && leaves(0.36, 0.0) && leaves(0.1, 500.0));
    }
}
