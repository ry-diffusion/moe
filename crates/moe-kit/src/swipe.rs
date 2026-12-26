//! How a page follows two fingers that go back, as Android's predictive back does it (`PredictiveBack`, androidx): it gets smaller and goes a
//! little to their side, and an arrow shows behind it. All of it is [`Live`]: no frame of it builds the view again.

use rune::{El, Live, col, icon, row};
use rune_kit::Kit;

use crate::icons;
use crate::motion::{colour_fast, moves};
use crate::values::{GLYPH_MD, RAD_BASE, SP_2, roles};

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
    shift: Live<[f32; 2]>,
    scale: Live<f32>,
    /// How much of the arrow is there: back, and forward.
    hint: [Live<f32>; 2],
}

impl Default for Page {
    fn default() -> Self {
        Self {
            shift: Live::new([0.0; 2]),
            scale: Live::new(1.0),
            hint: [Live::new(0.0), Live::new(0.0)],
        }
    }
}

impl Page {
    /// Puts it where the fingers are: fast at first and then slower. Whether letting go now goes there.
    pub fn follow(&self, dx: f32) -> bool {
        let far = (dx.abs() / REACH).min(1.0);
        let eased = 1.0 - (1.0 - far) * (1.0 - far);
        self.shift.snap([SHIFT * eased * dx.signum(), 0.0]);
        self.scale.snap(1.0 - (1.0 - SMALL) * eased);
        self.hint[usize::from(dx < 0.0)].snap(eased);
        self.hint[usize::from(dx >= 0.0)].snap(0.0);
        far >= GO
    }

    /// It springs back to its place.
    pub fn rest(&self) {
        self.shift.set([0.0; 2]);
        self.scale.set(1.0);
        self.hint.iter().for_each(|h| _ = h.set(0.0));
    }

    pub fn is_at_rest(&self) -> bool {
        self.shift.get() == [0.0; 2] && self.scale.get() >= 1.0
    }

    /// `page` with the arrows behind it. Add `on_wheel`. `armed`: letting go now goes there.
    pub fn draw(&self, k: &Kit, armed: bool, page: El) -> El {
        let base = moves(k).base();
        let page = row()
            .w_full()
            .h_full()
            .min_w(0.0)
            .live_offset(self.shift.smooth(base))
            .live_scale(self.scale.smooth(base))
            .child(page);
        let arrow = |back: bool| mark(k, back, armed, &self.hint[usize::from(!back)]);
        row()
            .key("swiped")
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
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
