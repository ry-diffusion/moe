//! The messages of a group chat (`group_view.rs`): all of them on the left, with who wrote each one beside it and no bubble.

use rune::{Color, El, Image, PillStyle, TextStyle, col, el, icon, row, text};
use rune_kit::Kit;

use super::{on_hover, small_icon};
use crate::button::pressable;
use crate::icons;
use crate::values::*;
use crate::{Width, width};

/// Who wrote a message, as far as it changes how the name and the letter look.
#[derive(Clone, Debug, PartialEq)]
pub enum Voice {
    You,
    Fujoshi,
    /// The folder of the project.
    Project(String),
    Other,
}

#[derive(Clone, Debug)]
pub struct Author {
    pub name: String,
    pub voice: Voice,
    /// The hue that is always theirs. You and the Fujoshi have a colour of their own.
    pub hue: f32,
    /// The project's own icon, where it has one.
    pub logo: Option<Image>,
    /// The photo of the person's account.
    pub photo: Option<Image>,
}

pub(crate) fn ink(k: &Kit, a: &Author) -> Color {
    match a.voice {
        Voice::You => k.c.text_accent,
        Voice::Fujoshi => hsl(0.93, 0.62, if k.dark { 0.72 } else { 0.45 }),
        _ => hsl(a.hue, 0.55, if k.dark { 0.70 } else { 0.40 }),
    }
}

/// The photo of the person, where there is one; else the initial of the author: on a square for a project, as in the sidebar, and in a circle for a
/// person.
pub(crate) fn face(k: &Kit, a: &Author, size: f32) -> El {
    if let Some(photo) = a.photo.as_ref().filter(|p| p.is_ready()) {
        return crate::tree::face(k, None, Some(photo), size);
    }
    if let Voice::Project(folder) = &a.voice {
        return crate::tree::project_mark(k, folder, a.logo.as_ref(), size);
    }
    let first = a.name.chars().next();
    let first = first.map(|c| c.to_uppercase().to_string());
    row()
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .fill(k.c.layer_01)
        .border(LINE, k.c.border_base)
        .child(
            text(first.unwrap_or_default())
                .font(TextStyle::new(size * 0.4, 600.0).lh(size))
                .color(ink(k, a))
                .nowrap(),
        )
        .a11y_hidden()
}

/// How they are named in the words of somebody else: a chip in their colour.
pub fn mention(k: &Kit, a: &Author) -> PillStyle {
    pill(ink(k, a), k.dark)
}

fn name(k: &Kit, a: &Author, font: TextStyle, weight: f32) -> El {
    text(a.name.clone())
        .font(TextStyle { weight, ..font })
        .color(ink(k, a))
        .nowrap()
}

/// The thin line over a reply: who is answered, and how what they said begins.
pub fn quote(k: &Kit, a: &Author, begins: String) -> El {
    let elbow = el()
        .size(SP_4, SP_3)
        .border_sides([RULE, 0.0, 0.0, RULE], k.c.border_muted)
        .a11y_hidden();
    row()
        .w_full()
        .min_w(0.0)
        .gap(SP_2)
        .items_center()
        .child(elbow)
        .child(face(k, a, QUOTE_FACE))
        .child(name(k, a, k.ty.text_small, 600.0))
        .child(
            text(begins)
                .font(k.ty.text_small)
                .color(k.c.text_faint)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
}

/// The bar over the box while a message is answered: who, and how what they said begins. `out` drops it.
pub fn replying(k: &Kit, label: String, a: &Author, begins: String, out: El) -> El {
    let quiet = |said: String| text(said).font(k.ty.text_small).color(k.c.text_faint);
    row()
        .key("reply-bar")
        .w_full()
        .min_w(0.0)
        .px(SP_3)
        .py(SP_2)
        .gap(SP_2)
        .items_center()
        .child(quiet(label).nowrap())
        .child(name(k, a, k.ty.text_small, 600.0))
        .child(quiet(begins).truncate().grow(1.0).min_w(0.0).shrink())
        .child(out)
}

/// How many tools an answer used. With `goes` it is a way to somewhere: add `on_press`.
pub fn used(k: &Kit, key: String, said: String, goes: bool) -> El {
    let words = text(said).font(k.ty.text_small).color(k.c.text_faint);
    if !goes {
        return row().child(words);
    }
    let link = row()
        .key(key)
        .role("button")
        .hover_group()
        .focusable(true)
        .press_on_return()
        .gap(SP_1)
        .items_center()
        .child(words.group_color(k.c.text_base))
        .child(small_icon(k, &icons::CARET_RIGHT));
    k.focus_ring(link.self_start(), LINE, 0.0)
}

/// A message. One that continues the author's run repeats neither the face nor the name, and its hour shows under the pointer. `bar` is what
/// can be done with it.
pub fn message(
    k: &Kit,
    key: String,
    a: &Author,
    hour: Option<String>,
    // What the message is about, on the line of the name; a message that has one is never a continuation.
    about: Option<El>,
    continues: bool,
    parts: Vec<El>,
    bar: Vec<El>,
) -> El {
    let hour = |font| {
        let hour = hour.clone().unwrap_or_default();
        text(hour).font(font).color(k.c.text_faint).nowrap()
    };
    let gutter = if continues {
        on_hover(
            row()
                .w(ROW_MAIN)
                .pt(SP_1)
                .justify_end()
                .child(hour(k.ty.small)),
        )
    } else {
        face(k, a, ROW_MAIN)
    };
    let head = (!continues).then(|| {
        row()
            .gap(SP_2)
            .items_center()
            .child(name(k, a, k.ty.ui, 700.0))
            .child(hour(k.ty.small))
            .children(about)
    });
    let bar = row()
        .padding(SP_1)
        .gap(SP_1)
        .radius(RAD_MD)
        .fill(k.c.layer_01)
        .border(LINE, k.c.border_base)
        .children(bar);
    row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .hover_group()
        .px(SP_4)
        .py(SP_1)
        .gap(SP_3)
        .items_start()
        .radius(RAD_SM)
        .hover_fill(k.c.hover)
        .child(gutter)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .gap(SP_1)
                .children(head)
                .children(parts),
        )
        .child(on_hover(bar.pin(None, Some(-SP_4), Some(SP_4), None)))
}

/// A participant failed, or nobody has that name: a quiet line, not a message.
pub fn failed(k: &Kit, said: String) -> El {
    let ink = k.c.danger.fg;
    let mark = row()
        .w(ROW_MAIN)
        .justify_end()
        .child(icon(&icons::WARNING_CIRCLE, IC_SM).color(ink).a11y_hidden());
    row()
        .w_full()
        .min_w(0.0)
        .px(SP_4)
        .gap(SP_2)
        .items_center()
        .child(mark)
        .child(
            text(said)
                .font(k.ty.text_small)
                .color(ink)
                .wrap()
                .wrap_anywhere()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
}

/// What stands under a posted message: how it stands, in the warning colour while it calls for the person, and what can be pressed.
pub fn post(k: &Kit, state: Option<(String, bool)>, ways: Vec<El>) -> El {
    let state = state.map(|(said, calls)| {
        let ink = if calls {
            k.c.warning.fg
        } else {
            k.c.text_faint
        };
        let font = if calls { k.ty.small_medium } else { k.ty.small };
        text(said).font(font).color(ink).wrap().w_full()
    });
    let ways = (!ways.is_empty()).then(|| row().w_full().flex_wrap().gap(SP_2).children(ways));
    col()
        .w_full()
        .gap(SP_2)
        .py(SP_1)
        .children(state)
        .children(ways)
}

/// The line where the person stopped reading: what is under it is new.
pub fn unread(k: &Kit, said: String) -> El {
    let line = || el().grow(1.0).h(LINE).fill(k.c.warning.fg).a11y_hidden();
    row()
        .key("hub-new")
        .w_full()
        .px(SP_4)
        .py(SP_1)
        .gap(SP_2)
        .items_center()
        .child(line())
        .child(text(said).font(k.ty.small_medium).color(k.c.warning.fg))
        .child(line())
}

/// Who a message of an agent to another is for, over its words.
pub fn addressed(k: &Kit, a: &Author) -> El {
    text(format!("@{}", a.name))
        .font(k.ty.small_medium)
        .color(ink(k, a))
        .truncate()
        .w_full()
}

/// The code of a card as the list of conversations writes it, to be pressed: add `on_press`. It is as high as a finger needs on a phone and
/// takes no more of the line than its words.
pub fn card_chip(k: &Kit, key: &str, code: String, ink: usize) -> El {
    let high = if width(k) == Width::Compact {
        ROW_MAIN
    } else {
        GLYPH_MD
    };
    let words = text(code.clone())
        .font(k.ty.small)
        .pill(0..code.len(), code_pill(k.dark, ink))
        .nowrap();
    let chip = row()
        .key(key.to_string())
        .role("button")
        .label(code)
        .focusable(true)
        .press_on_return()
        .h(high)
        .min_w(high)
        .mt(-SP_2)
        .mb(-SP_2)
        .center()
        .child(words);
    pressable(key, k.focus_ring(chip, LINE, 0.0))
}
