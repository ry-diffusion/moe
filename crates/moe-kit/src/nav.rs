//! How wide the window is (the size classes of Material 3), and the bar at the foot of a narrow one (`ShortNavigationBar.kt` and
//! `NavigationBarTokens.kt`, androidx).

use rune::{Align, El, Icon, col, el, icon, row, text};
use rune_kit::{Kit, KitExt};

use crate::button::pressable;
use crate::motion::moves;
use crate::values::{
    BAR_H, GLYPH_MD, LEAD_NAV, NAV_BAR_H, NAV_DOT, NAV_PILL, SP_1, TIGHT_W, TXT_NAV, WINDOW_MIN,
    roles,
};

/// It travels in the [`Kit`], so a part that changes with it takes no argument for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Width {
    /// A phone: one thing at a time, and the places at the foot.
    Compact,
    /// A tablet upright: the column of the projects, and the list only when it is asked for.
    Medium,
    #[default]
    Expanded,
}

/// The end of the first class.
const COMPACT: f32 = 600.0;

impl Width {
    pub fn of(w: f32) -> Self {
        if w < COMPACT {
            Width::Compact
        } else if w < WINDOW_MIN.0 {
            Width::Medium
        } else {
            Width::Expanded
        }
    }
}

impl KitExt for Width {
    fn derive(_: &Kit) -> Self {
        Self::default()
    }
}

pub fn width(k: &Kit) -> Width {
    *k.ext::<Width>()
}

/// What the system keeps at the top of a phone, for its clock. A page goes all the way up: what it shows starts under the clock and passes
/// behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Above(pub f32);

impl KitExt for Above {
    fn derive(_: &Kit) -> Self {
        Self::default()
    }
}

pub fn above(k: &Kit) -> f32 {
    k.ext::<Above>().0
}

/// The room of the bar over a page, with what is above it.
pub fn bar_h(k: &Kit) -> f32 {
    BAR_H + above(k)
}

/// How wide the conversation is: a wide window with a list and a column beside it may leave it less than a tablet has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room(pub f32);

impl KitExt for Room {
    fn derive(_: &Kit) -> Self {
        Self(f32::MAX)
    }
}

/// Whether what is over and under a conversation has to do with its signs only.
pub fn tight(k: &Kit) -> bool {
    k.ext::<Room>().0 < TIGHT_W
}

/// One place the bar goes to.
pub struct Place {
    pub key: &'static str,
    pub name: String,
    pub icon: &'static Icon,
    pub on: bool,
    /// Something there waits for the person.
    pub waits: bool,
}

/// `under` is what the system keeps at the foot of the screen. `press` gives each place what it does.
pub fn nav_bar(k: &Kit, places: Vec<Place>, under: f32, press: impl Fn(usize, El) -> El) -> El {
    let c = roles(k);
    let one = |(n, p): (usize, Place)| {
        let ink = if p.on {
            c.on_secondary_container
        } else {
            k.c.text_muted
        };
        let mark = p.on.then(|| {
            el().key("mark")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(NAV_PILL.1 / 2.0)
                .fill(c.secondary_container)
                .matched("nav-mark".to_string())
                .matched_in_place()
                .matched_motion(moves(k).fast())
                .a11y_hidden()
        });
        let dot = p.waits.then(|| {
            el().pin(None, Some(SP_1), Some(NAV_PILL.0 / 2.0 - GLYPH_MD), None)
                .size(NAV_DOT, NAV_DOT)
                .radius(NAV_DOT / 2.0)
                .fill(k.c.warning.fg)
                .a11y_hidden()
        });
        let glyph = row()
            .size(NAV_PILL.0, NAV_PILL.1)
            .center()
            .children(mark)
            .child(icon(p.icon, GLYPH_MD).color(ink).a11y_hidden())
            .children(dot);
        let font = rune::TextStyle::new(TXT_NAV, if p.on { 700.0 } else { 500.0 }).lh(LEAD_NAV);
        let ink = if p.on { k.c.text_base } else { k.c.text_muted };
        let name = text(p.name.clone())
            .font(font)
            .color(ink)
            .align(Align::Center);
        let place = col()
            .grow(1.0)
            .w(0.0)
            .h_full()
            .gap(SP_1)
            .items_center()
            .justify_center()
            .role("tab")
            .label(p.name)
            .a11y_selected(p.on)
            .focusable(true)
            .press_on_return()
            .child(glyph)
            .child(name.nowrap());
        let place = k.focus_ring_state(place, 2.0, -2.0, false);
        press(n, pressable(p.key, place))
    };
    row()
        .key("nav-bar")
        .role("tablist")
        .w_full()
        .h(NAV_BAR_H + under)
        .pb(under)
        .fill(c.container)
        .children(places.into_iter().enumerate().map(one))
}
