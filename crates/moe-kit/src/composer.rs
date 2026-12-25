//! The box where a message is written, with the look of the current interface (`moe-ui`: `composer.rs`, `file_chip.rs`): what is over the box, the
//! box and the row under it. The caller brings the words and what each part does.

use rune::{El, Icon, TextStyle, col, row};
use rune_kit::{IconButton, IconButtonVariant, Kit, TextArea, TextAreaMetrics};

use crate::button::springy;
use crate::motion::moves;
use crate::values::*;

/// How many lines the box shows before it scrolls.
const LINES: usize = 12;

/// How a button of the box is dressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dress {
    /// Only its icon until the pointer is on it.
    Quiet,
    /// With a line around it.
    Outlined,
    /// Filled with the colour of the words: what is pressed most.
    Solid,
}

/// A button inside the box. `off` is why it does nothing now.
pub fn tool(
    k: &Kit,
    key: &str,
    drawn: &'static Icon,
    name: String,
    dress: Dress,
    off: bool,
    act: impl FnOnce(IconButton) -> IconButton,
) -> El {
    let mut own = k.clone();
    if let Some(m) = &mut own.metrics.icon_button {
        let icon = if dress == Dress::Quiet { IC_MD } else { IC_SM };
        for m in [
            &mut m.mini,
            &mut m.small,
            &mut m.regular,
            &mut m.large,
            &mut m.extra_large,
        ] {
            m.icon = icon;
        }
    }
    let c = &k.c;
    let (words, page, hover, faint) = (c.text_base, c.bg_base, c.hover, c.text_faint);
    let (fill, line) = (c.layer_03, c.border_base);
    let b = IconButton::new(drawn).label(name);
    let b = match dress {
        Dress::Quiet => b.variant(IconButtonVariant::GhostMuted),
        Dress::Outlined => b.variant(IconButtonVariant::Ghost).skin_with(move |mut s| {
            (s.fill, s.hover, s.icon) = (hover, fill, words);
            s.ring = Some((LINE, line));
            s
        }),
        Dress::Solid => b.variant(IconButtonVariant::Ghost).skin_with(move |mut s| {
            (s.fill, s.icon) = if off {
                (hover.alpha(hover.a * OFF_FILL), faint.alpha(OFF_INK))
            } else {
                (words, page)
            };
            s.hover = page.alpha(SOLID_HOVER);
            s
        }),
    };
    let b = if off { b.aria_disabled(true) } else { act(b) };
    springy(k, key, b.build(&own), RAD_MD, RAD_SM)
}

/// The field itself: no box of its own, and as tall as its words up to [`LINES`].
pub fn words(k: &Kit, area: TextArea) -> El {
    let mut own = k.clone();
    let style = TextStyle {
        line_height: LEAD_MD,
        ..k.ty.ui
    };
    own.metrics.text_area = Some(TextAreaMetrics {
        padding: 0.0,
        style,
        ..TextAreaMetrics::kit(k)
    });
    let area = area.plain().auto_grow(1, LINES).width(None);
    area.scroll_bar(true).build(&own)
}

/// The box: what is attached, and under it the row with the field between its buttons. With `many` lines the buttons stay beside the last one.
/// `over`: files are being dragged over it.
pub fn frame(
    k: &Kit,
    over: bool,
    many: bool,
    attached: Option<El>,
    before: Option<El>,
    field: El,
    after: Vec<El>,
) -> El {
    let c = &k.c;
    let line = row()
        .w_full()
        .min_w(0.0)
        .gap(SP_3)
        .padding(SP_3)
        .children(before)
        .child(row().grow(1.0).min_w(0.0).child(field.w_full()))
        .child(row().gap(SP_1).items_center().children(after));
    let line = if many {
        line.items_end()
    } else {
        line.items_center()
    };
    let (ink, fill) = if over {
        (
            c.text_accent,
            rune_kit::over(c.text_accent.alpha(OVER_FILL), c.layer_01),
        )
    } else {
        (c.border_base, c.layer_01)
    };
    let drop = k.elevation.raised.first().copied();
    let frame = col()
        .w_full()
        .radius(RAD_LG)
        .border(LINE, ink)
        .fill(fill)
        .motion(moves(k).fast())
        .children(attached.map(|a| a.px(SP_3).pt(SP_3).pb(SP_1)))
        .child(line);
    match drop {
        Some(s) => frame.shadow(s.y, s.blur, s.color),
        None => frame,
    }
}

/// What is pinned over the box.
pub fn above(e: El) -> El {
    col().w_full().pb(SP_2).child(e)
}

/// The whole of it, under the conversation: as wide as the column of the words, or as the window for a `wide` chat.
pub fn place(wide: bool, parts: Vec<El>) -> El {
    let inner = col().w_full().children(parts);
    let inner = if wide { inner } else { inner.max_w(TALK_W) };
    row()
        .w_full()
        .justify_center()
        .px(SP_4)
        .pt(SP_2)
        .pb(SP_3)
        .child(inner)
}
