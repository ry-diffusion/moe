//! Switch, tabs, field, tag and tooltip.

use rune::{Color, El, Tx, Vec2, row};
use rune_kit::{
    Badge, ControlSize, Field, Kit, Placement, SegmentedControl, State, Switch, TextInput, Tooltip,
};

use crate::button::{is_down, pressable};
use crate::motion::{grow_last, shake};
use crate::values::{LINE, TAB_GAP, TAB_PAD};

/// The knob slides on the kit's spring and gets longer while it is held.
pub fn switch(k: &Kit, key: &str, s: Switch) -> El {
    let s = s.control_size(ControlSize::Regular);
    let s = if is_down(key) {
        s.state(State::Pressed)
    } else {
        s
    };
    pressable(key, s.build(k))
}

/// The mark slides to the tab picked and takes its width.
pub fn tabs<S: 'static>(
    k: &Kit,
    key: &str,
    labels: &[String],
    on: usize,
    pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
) -> El {
    tabs_in(k, key, labels, on, State::Rest, pick)
}

/// [`tabs`] with every tab in `state`, for the gallery; `Rest` leaves it to the pointer and the keyboard.
pub(crate) fn tabs_in<S: 'static>(
    k: &Kit,
    key: &str,
    labels: &[String],
    on: usize,
    state: State,
    pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
) -> El {
    // `rune-kit` draws a held tab only under a real pointer; forced, it is the hover with the colour of a press.
    let (held, k) = (state == State::Pressed, &mut k.clone());
    if held {
        k.c.hover = k.c.pressed;
    }
    let state = if held { State::Hover } else { state };
    (0..labels.len())
        .fold(SegmentedControl::new(labels, Some(on)), |t, i| {
            t.segment_state(i, state)
        })
        .as_tabs()
        .width(Some(tabs_width(k, labels)))
        .on_pick(pick)
        .build(k)
        .key(key.to_string())
}

/// The room for each tab to be as wide as its words, so that the mark stretches on its way (`rune-kit` makes them equal otherwise).
fn tabs_width(k: &Kit, labels: &[String]) -> f32 {
    let words = labels
        .iter()
        .map(|l| 2.0 * TAB_PAD + rune::text::measure(l, &[], k.ty.ui, None).0)
        .sum::<f32>();
    let gaps = TAB_GAP * labels.len().saturating_sub(1) as f32;
    (words + gaps + 2.0 * TAB_GAP).ceil() + LINE
}

/// A labelled line of text, as wide as its parent. The line shakes once when `error` shows up.
pub fn field(k: &Kit, label: &str, input: TextInput, error: Option<String>) -> El {
    let wrong = error.is_some();
    let line = input
        .label(label)
        .invalid(wrong)
        .width(None)
        .build(k)
        .w_full();
    let line = row().key("line").w_full().child(line);
    Field::new()
        .label(label)
        .error_opt(error)
        .control(if wrong { shake(k, line) } else { line })
        .build(k)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

pub fn tag(k: &Kit, label: &str, tone: Tone) -> El {
    let c = &k.c;
    let (fill, ink): (Color, Color) = match tone {
        Tone::Neutral => (c.layer_03, c.text_muted),
        Tone::Accent => (c.info.bg, c.info.fg),
        Tone::Success => (c.success.bg, c.success.fg),
        Tone::Warning => (c.warning.bg, c.warning.fg),
        Tone::Danger => (c.danger.bg, c.danger.fg),
    };
    Badge::new(label).colors(fill, ink, None).build(k)
}

/// Above its trigger, growing from it.
pub fn tooltip(k: &Kit, layer: &mut Vec<El>, t: Tooltip) -> El {
    let before = layer.len();
    let trigger = t.placement(Placement::Top).build(k, layer);
    grow_last(k, layer, before, Vec2::new(0.5, 1.0));
    trigger
}
