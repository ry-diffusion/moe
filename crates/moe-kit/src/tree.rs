//! The row of a tree that is one line high, and the summary that shows beside it.

use rune::{Color, El, col, el, icon, row, text};
use rune_kit::{HoverCard, Kit, Placement, State};

use crate::button::pressable;
use crate::icons;
use crate::motion::{grow_last, moves};
use crate::values::{
    DOT, DROP_LINE, GLYPH, INDENT, RAD_ROW, REST, REST_AWAY, ROW_TREE, SP_1, SP_2, SP_3, SUMMARY_W,
};

/// What a row says at a glance. It is never moving: a still window asks for no frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    Dot(crate::controls::Tone),
    Check,
}

/// Where what is dragged over a row would go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drop {
    Before,
    After,
    Into,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TreeRow {
    pub title: String,
    /// How many rows it is under.
    pub depth: u8,
    /// For a row that opens: whether it is closed.
    pub folded: Option<bool>,
    pub sign: Option<Sign>,
    /// A few words at the end, in the colour of what waits for the person.
    pub calls: Option<String>,
    /// Quiet words at the end.
    pub note: Option<String>,
    /// The name of a part of the list, not of a thing in it.
    pub heading: bool,
    pub selected: bool,
    /// It changed here and the Host was not heard yet.
    pub saving: bool,
    pub drop: Option<Drop>,
    /// All of it in words, for who does not see it.
    pub said: String,
}

fn colour(k: &Kit, tone: crate::controls::Tone) -> Color {
    use crate::controls::Tone;
    match tone {
        Tone::Neutral => k.c.icon_muted,
        Tone::Accent => k.c.text_accent,
        Tone::Success => k.c.success.fg,
        Tone::Warning => k.c.warning.fg,
        Tone::Danger => k.c.danger.fg,
    }
}

fn sign(k: &Kit, s: Sign) -> El {
    let drawn = match s {
        Sign::Dot(tone) => el().size(DOT, DOT).radius(DOT / 2.0).fill(colour(k, tone)),
        Sign::Check => icon(&icons::CHECK, GLYPH).color(k.c.success.fg),
    };
    drawn.key("sign").a11y_hidden()
}

/// `list` names the tree, for the mark of the open row to slide. `end` goes after the words, a card's code for one. Add `on_press` to what
/// this returns.
pub fn tree_row(k: &Kit, list: &str, key: &str, r: &TreeRow, end: Option<El>) -> El {
    let mark = r.selected.then(|| {
        el().key("mark")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(RAD_ROW)
            .fill(k.c.pressed)
            .matched(format!("{list}-mark"))
            .matched_in_place()
            .matched_motion(moves(k).fast())
            .a11y_hidden()
    });
    let (font, ink) = if r.heading {
        (k.ty.small_medium, k.c.text_muted)
    } else if r.folded.is_some() {
        (k.ty.ui_medium, k.c.text_base)
    } else {
        (k.ty.ui, k.c.text_base)
    };
    // The first place is as wide in every row, so no title moves when a sign comes or goes.
    let first = row().w(GLYPH).h(GLYPH).justify_center().items_center();
    let (first, last) = match r.folded {
        Some(folded) => {
            let turn = if folded {
                0.0
            } else {
                std::f32::consts::FRAC_PI_2
            };
            let caret = icon(&icons::CARET_RIGHT, GLYPH - SP_1)
                .color(k.c.icon_muted)
                .rotate(turn)
                .motion(moves(k).fast())
                .a11y_hidden();
            (first.child(caret), r.sign.map(|s| sign(k, s)))
        }
        None => (first.children(r.sign.map(|s| sign(k, s))), None),
    };
    let words = |s: &String, color| text(s.clone()).font(k.ty.small).color(color).nowrap();
    let line = r.drop.map(|d| {
        let line = el().key("drop").a11y_hidden();
        match d {
            Drop::Before => line
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(DROP_LINE)
                .fill(k.c.text_accent),
            Drop::After => line
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(DROP_LINE)
                .fill(k.c.text_accent),
            Drop::Into => line
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RAD_ROW)
                .border(DROP_LINE, k.c.text_accent),
        }
    });
    let base = row()
        .w_full()
        .h(ROW_TREE)
        .px(SP_2)
        .pl(SP_1 + INDENT * f32::from(r.depth))
        .gap(SP_1)
        .items_center()
        .radius(RAD_ROW)
        .role("treeitem")
        .level(u32::from(r.depth) + 1)
        .label(r.said.clone())
        .a11y_selected(r.selected)
        .busy(r.saving)
        .focusable(true)
        .press_on_return();
    let base = match r.folded {
        Some(folded) => base.expanded(!folded),
        None => base,
    };
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    let base = k.overlay_state(base, State::Rest, false, true);
    let inside = row()
        .w_full()
        .min_w(0.0)
        .gap(SP_1)
        .items_center()
        .child(first)
        .child(
            text(r.title.clone())
                .font(font)
                .color(ink)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .children(r.calls.as_ref().map(|s| words(s, k.c.warning.fg)))
        .children(r.note.as_ref().map(|s| words(s, k.c.text_muted)))
        .children(end)
        .children(last);
    let inside = k.disabled_dim(inside, r.saving);
    let base = base
        .children(mark)
        .child(inside)
        .children(line)
        .hover_delays(REST, REST_AWAY);
    pressable(key, base)
}

/// A line under an open row with nothing in it.
pub fn tree_note(k: &Kit, depth: u8, words: String) -> El {
    let words = text(words)
        .font(k.ty.small)
        .color(k.c.text_muted)
        .truncate();
    row()
        .w_full()
        .h(ROW_TREE)
        .px(SP_2)
        .pl(SP_1 + INDENT * f32::from(depth) + GLYPH + SP_1)
        .items_center()
        .child(words)
}

/// The summary of the part keyed `anchor`, beside it: a name and lines about it.
pub fn summary<S: 'static>(
    k: &Kit,
    layer: &mut Vec<El>,
    anchor: &str,
    title: String,
    lines: Vec<String>,
    close: impl Fn(&mut S) + 'static,
) {
    let before = layer.len();
    let name = text(title.clone())
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
        .w_full();
    let lines = lines.into_iter().map(|l| {
        text(l)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .max_lines(4)
            .w_full()
    });
    HoverCard::new("summary")
        .anchor_key(anchor)
        .placement(Placement::Right)
        .width(SUMMARY_W)
        .open(true)
        .label(title)
        .on_escape(move |s: &mut S, _| close(s))
        .child(
            col()
                .w_full()
                .padding(SP_3)
                .gap(SP_1)
                .child(name)
                .children(lines),
        )
        .build_overlay(k, layer);
    grow_last(k, layer, before, rune::Vec2::new(0.0, 0.0));
}
