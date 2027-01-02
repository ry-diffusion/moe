//! `rune-kit`'s buttons with the plan's press: they shrink a little, their corners get straighter, a ripple leaves the point of the click, and
//! all of it springs back on release.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Beat, El, LoopSpec, Sequence, Transition, el, icon, row, runtime_slot, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use crate::icons;
use crate::motion::moves;
use crate::nav::{Width, width};
use crate::values::{
    IC_XS, LINE, RAD_MD, RAD_SM, ROW_LIST, ROW_MAIN, SMALL_H, SP_1, SP_3, TOUCH_H, roles,
};

const SHRINK: f32 = 0.96;
/// How much of the ink the ripple is at its start.
const RIPPLE_INK: f32 = 0.14;
const RIPPLE: &[Beat] = &[
    Beat::new(0.0).scale(0.1),
    Beat::new(0.45).scale(1.0).opacity(0.0),
];

/// What the pointer does to the parts of this window. There is one pointer, so there is one of these and no part asks its caller to remember it.
#[derive(Default)]
pub(crate) struct Pointer {
    /// The last part pressed, and whether it still is.
    key: String,
    down: bool,
    presses: u32,
    ripple: Option<Ripple>,
    /// Where the pointer last was: the part under it, and the ripple a press there would start.
    over: Option<(String, Ripple)>,
}

#[derive(Clone, Copy)]
struct Ripple {
    /// The centre, in the part.
    at: [f32; 2],
    /// Far enough to reach the farthest corner.
    radius: f32,
    window: [f32; 2],
}

fn pointer() -> Rc<RefCell<Pointer>> {
    runtime_slot(Pointer::default, None)
}

/// Whether the part keyed `key` is held down now.
pub(crate) fn is_down(key: &str) -> bool {
    let p = pointer();
    let p = p.borrow();
    p.down && p.key == key
}

/// Where in the window the last press was; `None` when the pointer was not on the part pressed.
pub(crate) fn last_press() -> Option<[f32; 2]> {
    pointer().borrow().ripple.map(|r| r.window)
}

pub(crate) fn forget_press() {
    pointer().borrow_mut().ripple = None;
}

/// Keys `e` and tells [`is_down`] about its presses.
pub(crate) fn pressable(key: &str, e: El) -> El {
    let (moving, pressing) = (pointer(), pointer());
    let (over, held) = (key.to_string(), key.to_string());
    e.key(key.to_string())
        .on_pointer_move_any(move |at, tx| {
            let far = |v: f32, size: f32| v.max(size - v);
            let ripple = Ripple {
                at: [at.x, at.y],
                radius: far(at.x, at.w).hypot(far(at.y, at.h)),
                window: [at.window_x, at.window_y],
            };
            moving.borrow_mut().over = Some((over.clone(), ripple));
            // Nothing on screen reads it until the press.
            tx.live_only();
        })
        .on_pressing_change_any(move |down, _| {
            let mut p = pressing.borrow_mut();
            if down {
                p.key.clone_from(&held);
                p.presses = p.presses.wrapping_add(1);
                // A key press on a part the pointer never was over has no point to leave from.
                p.ripple = p.over.as_ref().filter(|(k, _)| *k == held).map(|(_, r)| *r);
            }
            p.down = down;
        })
}

/// Half of the largest of these buttons: all of them are circles, also the ones a phone makes larger.
pub(crate) const ROUND: f32 = ROW_MAIN / 2.0;

/// Its corners are `rest`, and `held` while it is pressed.
pub(crate) fn springy(k: &Kit, key: &str, e: El, rest: f32, held: f32) -> El {
    let fast = moves(k).fast();
    let radius = if is_down(key) { held } else { rest };
    pressable(key, e)
        .radius(radius)
        .motion(fast)
        .press_scale(SHRINK)
        // `rune-kit`'s button does not read the kit's press curves; without this it moves on Rune's own.
        // shortcut: the press colour follows the same curve and may pass its value a little, until Rune has a curve for each.
        .press_motion(fast, fast)
        .children(ripple(k, key, radius))
}

fn ripple(k: &Kit, key: &str, radius: f32) -> Option<El> {
    let p = pointer();
    let p = p.borrow();
    let r = p.ripple.filter(|_| p.key == key && !moves(k).reduced)?;
    let wave = el()
        .key(format!("wave-{}", p.presses))
        .absolute(r.at[0] - r.radius, r.at[1] - r.radius)
        .size(2.0 * r.radius, 2.0 * r.radius)
        .radius(r.radius)
        .fill(k.c.text_base.alpha(RIPPLE_INK))
        .transition(Transition::none())
        .looping(LoopSpec::sequence(Sequence::new(RIPPLE)));
    let window = el()
        .key("ripple")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_rounded(radius)
        .motion(moves(k).fast())
        .transition(Transition::none())
        .a11y_hidden();
    Some(window.child(wave))
}

pub fn button(k: &Kit, key: &str, b: Button) -> El {
    let look = b.control_size(ControlSize::Regular).build(k);
    springy(k, key, look, ROW_LIST / 2.0, RAD_SM)
}

/// The one that cannot be undone: in the container of the errors, not in the one of every other button.
pub fn danger(k: &Kit, key: &str, b: Button) -> El {
    button(k, key, b.variant(ButtonVariant::Danger)).fill(k.c.danger.bg)
}

/// A small button at the end of a line or under a message: `rune-kit` has one size of button here, so its words and its height are its own.
pub fn small(k: &Kit, key: &str, name: String, dress: impl FnOnce(Button) -> Button) -> El {
    let font = k.ty.small_medium;
    let words = name.clone();
    let b = Button::new(name).label_with(move |_, ink| text(words.clone()).font(font).color(ink));
    let b = dress(b).control_size(ControlSize::Regular).build(k);
    springy(k, key, b.h(SMALL_H).px(SP_3), SMALL_H / 2.0, RAD_SM)
}

/// The same in the main container: what is done most in its place, where there are several of them and none is over the others.
pub fn small_tonal(k: &Kit, key: &str, name: String, dress: impl FnOnce(Button) -> Button) -> El {
    let (c, font) = (roles(k), k.ty.small_medium);
    let (words, ink) = (name.clone(), c.on_primary_container);
    let b = Button::new(name).label_with(move |_, _| text(words.clone()).font(font).color(ink));
    let b = dress(b).control_size(ControlSize::Regular).build(k);
    let high = match width(k) {
        Width::Compact => TOUCH_H,
        _ => SMALL_H,
    };
    let look = b.h(high).px(SP_3).fill(c.primary_container);
    springy(k, key, look, high / 2.0, RAD_SM)
}

/// One of a few that are turned on together: an outline while it is off, and with a ground and a check when it is on, so neither is told by
/// its colour alone.
pub fn toggle(
    k: &Kit,
    key: &str,
    name: String,
    on: bool,
    dress: impl FnOnce(Button) -> Button,
) -> El {
    let (c, font, words) = (roles(k), k.ty.small_medium, name.clone());
    let ink = if on {
        c.on_secondary_container
    } else {
        k.c.text_muted
    };
    let b = Button::new(name).label_with(move |_, _| {
        let check = on.then(|| icon(&icons::CHECK, IC_XS).color(ink));
        let said = text(words.clone()).font(font).color(ink);
        row().gap(SP_1).items_center().children(check).child(said)
    });
    let b = b.variant(ButtonVariant::GhostMuted);
    let high = match width(k) {
        Width::Compact => TOUCH_H,
        _ => SMALL_H,
    };
    let look = dress(b).control_size(ControlSize::Regular).build(k);
    let look = look.h(high).px(SP_3).a11y_selected(on);
    let look = if on {
        look.fill(c.secondary_container)
    } else {
        look.border(LINE, k.c.border_strong)
    };
    springy(k, key, look, high / 2.0, RAD_SM)
}

/// Its corners are the ones of the current interface's quiet buttons (`kit.rs`, `cds_icon_btn`).
fn quiet_corners(k: &Kit, key: &str, e: El) -> El {
    springy(k, key, e, ROUND, RAD_SM)
}

/// A button that is only its words until the pointer or the keyboard is on it.
pub fn quiet(k: &Kit, key: &str, b: Button) -> El {
    let b = b.variant(ButtonVariant::GhostMuted);
    let look = b.control_size(ControlSize::Regular).build(k);
    quiet_corners(k, key, look.px(SP_3))
}

/// The same for an icon.
pub fn quiet_icon(k: &Kit, key: &str, b: IconButton) -> El {
    icon_button(k, key, b.variant(IconButtonVariant::GhostMuted))
}

/// One that turns something of the page on and off: on, it has the ground of what is chosen.
pub fn turn_icon(k: &Kit, key: &str, b: IconButton, on: bool) -> El {
    let look = quiet_icon(k, key, b).a11y_selected(on);
    if on {
        look.fill(roles(k).secondary_container)
    } else {
        look
    }
}

/// The one main action of a place, no larger than the search beside it: a circle of the main container, squarer while it is held.
pub fn fab(k: &Kit, key: &str, b: IconButton) -> El {
    let c = roles(k);
    let mut on = k.clone();
    (on.c.icon_base, on.c.icon_muted) = (c.on_primary_container, c.on_primary_container);
    let look = b.variant(IconButtonVariant::GhostMuted);
    let look = look.control_size(ControlSize::Regular).build(&on);
    let look = look.size(ROW_MAIN, ROW_MAIN).fill(c.primary_container);
    springy(k, key, look, ROUND, RAD_MD)
}

/// The one that sends: a circle of the main colour, square while it is held.
pub fn send(k: &Kit, key: &str, b: IconButton) -> El {
    let b = b.variant(IconButtonVariant::Submit);
    let look = b.control_size(ControlSize::Regular).build(k);
    springy(k, key, look, ROUND, RAD_SM)
}

/// Give it a `label`: it is the only name a screen reader has for it.
pub fn icon_button(k: &Kit, key: &str, b: IconButton) -> El {
    quiet_corners(k, key, b.control_size(ControlSize::Regular).build(k))
}
