//! Switch, tabs, field, tag and tooltip.

use rune::{Color, El, Icon, Tx, Vec2, el, icon, row};
use rune_kit::{
    Badge, ControlSize, Field, Kit, Placement, SegmentedControl, State, Switch, TextInput, Tooltip,
};

use crate::button::{is_down, pressable};
use crate::icons;
use crate::motion::{grow_last, shake};
use crate::values::{
    DOT_ROW, GLYPH_MD, IC_MD, LINE, ROW_MAIN, SEG_H, SEG_ICON_W, SEG_RADIUS, TAB_GAP, TAB_PAD,
    roles,
};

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

/// [`tabs`] that say what is picked and cannot be changed now. Whoever draws them says why.
pub fn tabs_off(k: &Kit, key: &str, labels: &[String], on: usize) -> El {
    SegmentedControl::new(labels, Some(on))
        .aria_disabled(true)
        .as_tabs()
        .width(Some(tabs_width(k, labels)))
        .build(k)
        .key(key.to_string())
}

/// The switch of icons in the bar (`sidebar_tabs.rs`): the picked one is on a pill as large as its place. An icon with `true` has a dot, for
/// something that waits there; its label says it in words.
pub fn icon_tabs<S: 'static>(
    k: &Kit,
    key: &str,
    all: &[(String, &'static Icon, bool)],
    on: usize,
    pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
) -> El {
    let k = &mut k.clone();
    if let Some(m) = &mut k.metrics.segmented {
        (m.height, m.radius) = (SEG_H, SEG_RADIUS);
        (m.inset, m.gap) = (0.0, 0.0);
    }
    let named: Vec<(&str, &'static Icon)> = all.iter().map(|(l, i, _)| (&**l, *i)).collect();
    let mark = k.c.warning.fg;
    let tabs = SegmentedControl::icons_only(&named, Some(on))
        .segment_size(SEG_ICON_W, SEG_H)
        .icon_size(IC_MD);
    all.iter()
        .enumerate()
        .filter(|(_, tab)| tab.2)
        .fold(tabs, |tabs, (i, tab)| {
            let drawn: &'static Icon = tab.1;
            tabs.icon_with(i, move |ink| {
                let dot = el()
                    .pin(None, Some(0.0), Some(0.0), None)
                    .size(DOT_ROW, DOT_ROW)
                    .radius(DOT_ROW / 2.0)
                    .fill(mark);
                el().size(IC_MD, IC_MD)
                    .child(icon(drawn, IC_MD).color(ink))
                    .child(dot)
            })
        })
        .as_tabs()
        .on_pick(pick)
        .build(k)
        .key(key.to_string())
}

/// The room for each tab to be as wide as its words, so that the mark stretches on its way (`rune-kit` makes them equal otherwise).
pub(crate) fn tabs_width(k: &Kit, labels: &[String]) -> f32 {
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

/// The search bar of Material, over the list it looks in: a filled pill with its lens.
pub fn search(k: &Kit, key: &str, words: String, input: TextInput) -> El {
    let input = input.label(words.clone()).placeholder(words).width(None);
    let input = input
        .plain()
        .leading_icon(&icons::MAGNIFYING_GLASS)
        .leading_icon_size(GLYPH_MD);
    row()
        .w_full()
        .h(ROW_MAIN)
        .items_center()
        .radius(ROW_MAIN / 2.0)
        .fill(roles(k).container_highest)
        .child(input.build(k).key(key.to_string()).w_full())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

/// The colour of a mark or a word in this tone.
pub(crate) fn ink(k: &Kit, tone: Tone) -> Color {
    match tone {
        Tone::Neutral => k.c.text_faint,
        Tone::Accent => k.c.text_accent,
        Tone::Success => k.c.success.fg,
        Tone::Warning => k.c.warning.fg,
        Tone::Danger => k.c.danger.fg,
    }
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
