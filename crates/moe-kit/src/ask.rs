//! What the agent asks, over the box where the answer would be written (`moe-ui`: `ask.rs`): a permission and a form of questions.

use rune::{
    Beat, El, Icon, LoopSpec, ScrollFade, ScrollSpec, Sequence, TextStyle, col, el, icon, row, text,
};
use rune_kit::Kit;

use crate::check::CUT;
use crate::floating::box_surface;
use crate::icons;
use crate::motion::moves;
use crate::values::*;

/// The border of a permission that waits: it comes and goes, and stays put with Reduce Motion.
const WAITS: &[Beat] = &[
    Beat::new(0.0).opacity(0.35),
    Beat::new(0.75).opacity(0.90),
    Beat::new(1.5).opacity(0.35),
];

fn waits(k: &Kit) -> El {
    let ring = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RAD_LG)
        .border(LINE, k.c.warning.fg)
        .a11y_hidden();
    if moves(k).reduced {
        ring.opacity(ASK_RING)
    } else {
        ring.looping(LoopSpec::sequence(Sequence::new(WAITS).repeating()).fps(8.0))
    }
}

/// `subject` is what it is about, `body` the command or the change, which scrolls when it is long.
pub fn permission(
    k: &Kit,
    key: String,
    drawn: &'static Icon,
    heading: String,
    subject: String,
    body: Option<String>,
    buttons: Vec<El>,
) -> El {
    let c = &k.c;
    let heavy = TextStyle {
        weight: 600.0,
        ..k.ty.ui
    };
    let subject = text(subject)
        .font(k.ty.ui)
        .color(c.text_muted)
        .truncate()
        .min_w(0.0)
        .shrink();
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(icon(drawn, GLYPH).color(c.warning.fg).a11y_hidden())
        .child(text(heading.clone()).font(heavy).color(c.text_base))
        .child(row().min_w(0.0).shrink().trace_name(CUT).child(subject));
    let body = body.map(|words| {
        let words = text(words)
            .font(k.ty.mono)
            .color(c.text_base)
            .wrap()
            .wrap_anywhere()
            .w_full()
            .selectable(true)
            .selection_color(k.selection());
        col()
            .key("ask-body")
            .w_full()
            .max_h(ASK_BODY_H)
            .radius(RAD_MD)
            .fill(c.hover)
            .scroll(ScrollSpec::default())
            .scroll_fade(ScrollFade::strength(ASK_FADE))
            .child(col().w_full().px(SP_3).py(SP_2).child(words))
    });
    let card = col()
        .key(key)
        .role("group")
        .label(heading)
        .w_full()
        .gap(SP_2)
        .padding(SP_4)
        .radius(RAD_LG)
        .child(head)
        .children(body)
        .child(row().w_full().flex_wrap().gap(SP_2).children(buttons))
        .child(waits(k));
    box_surface(k, card)
}

/// A row of a question: its key, its name and what it means, or the field when it is "Other" and picked.
pub struct Choice {
    pub name: String,
    pub about: String,
    pub on: bool,
    /// The keyboard is on it.
    pub lit: bool,
    pub other: bool,
    pub field: Option<El>,
}

/// The caller adds `on_press`.
pub fn choice(k: &Kit, key: String, n: usize, of: Choice) -> El {
    let c = &k.c;
    let (fill, ink) = if of.on {
        (c.text_base, c.bg_base)
    } else {
        (c.layer_03, c.text_faint)
    };
    let number = (n < 9).then(|| {
        text((n + 1).to_string())
            .font(k.ty.small)
            .color(ink)
            .a11y_hidden()
    });
    let badge = row()
        .size(GLYPH_MD, GLYPH_MD)
        .radius(chat_look(k).ask_key_radius)
        .center()
        .fill(fill)
        .children(number);
    let field = of.field.is_some();
    let ink = if of.other { c.text_faint } else { c.text_base };
    let name = text(of.name.clone()).font(k.ty.ui).color(ink).truncate();
    let about = (!of.about.is_empty()).then(|| {
        let about = text(of.about.clone()).font(k.ty.text_small);
        let about = about.color(c.text_faint).truncate();
        row().grow(1.0).min_w(0.0).shrink().child(about)
    });
    let check =
        (of.on && !of.other).then(|| icon(&icons::CHECK, IC_SM).color(c.text_base).a11y_hidden());
    let name = match of.field {
        Some(field) => row().grow(1.0).min_w(0.0).child(field.w_full()),
        None => row().min_w(0.0).shrink().max_w_frac(ASK_NAME).child(name),
    };
    let gap = (about.is_none() && !field).then(|| el().grow(1.0));
    let line = row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .h(ROW_LIST)
        .gap(SP_3)
        .px(SP_2)
        .items_center()
        .radius(chat_look(k).ask_option_radius)
        .hover_fill(c.hover)
        .role("option")
        .a11y_selected(of.on)
        .label(of.name)
        // All of it is in the help of the row.
        .trace_name(CUT)
        .child(badge)
        .child(name)
        .children(about)
        .children(gap)
        .children(check);
    let line = if of.other {
        line.border(LINE, c.border_muted)
    } else {
        line
    };
    if of.on || of.lit {
        line.fill(c.layer_03)
    } else {
        line
    }
}

/// `place` is which question it is, when there are several. The caller makes it take the keyboard.
pub fn form(
    k: &Kit,
    key: String,
    place: Option<String>,
    question: String,
    corner: Vec<El>,
    rows: Vec<El>,
    hint: String,
    buttons: Vec<El>,
) -> El {
    let c = &k.c;
    let heavy = TextStyle {
        weight: 600.0,
        ..k.ty.ui
    };
    let asked = text(question.clone())
        .font(heavy)
        .color(c.text_base)
        .wrap()
        .grow(1.0)
        .min_w(0.0);
    let corner = row().gap(SP_1).items_center().children(corner);
    let head = match place {
        Some(place) => {
            let place = text(place).font(k.ty.text_small).color(c.text_faint);
            let line = row().w_full().items_center();
            let line = line.child(place.grow(1.0).min_w(0.0)).child(corner);
            col()
                .w_full()
                .gap(SP_1)
                .child(line)
                .child(row().w_full().child(asked))
        }
        None => row()
            .w_full()
            .gap(SP_2)
            .items_start()
            .child(asked)
            .child(corner),
    };
    let rows = col()
        .w_full()
        .gap(chat_look(k).ask_option_gap)
        .children(rows);
    let hint = text(hint).font(k.ty.small).color(c.text_faint).truncate();
    let foot = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .px(chat_look(k).ask_pad)
        .pt(SP_2)
        .pb(SP_3)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .trace_name(CUT)
                .child(hint),
        )
        .children(buttons);
    let card = col()
        .key(key)
        .role("group")
        .label(question)
        .w_full()
        .radius(chat_look(k).ask_radius)
        .border(LINE, c.border_base)
        .child(head.px(chat_look(k).ask_pad).pt(SP_3).pb(SP_2))
        .child(
            col()
                .key("ask-rows")
                .w_full()
                .px(chat_look(k).ask_pad - SP_2)
                .max_h(ASK_ROWS_H)
                .scroll(ScrollSpec::default())
                .child(rows),
        )
        .child(foot);
    k.focus_ring(box_surface(k, card).focusable(true), LINE, 0.0)
}

/// What an option would look like, under it.
pub fn preview(words: El) -> El {
    col()
        .key("ask-preview")
        .w_full()
        .px(SP_3)
        .py(SP_2)
        .max_h(ASK_BODY_H)
        .scroll(ScrollSpec::default())
        .child(words)
}
