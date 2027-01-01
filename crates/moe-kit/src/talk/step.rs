//! The parts of the style that has every step in sight (`ChatLook::apart`, `ChatLook::named`): the line that says who speaks, and the box of a
//! step with its line, its code and the last lines of its command.

use rune::{Color, El, Icon, TextStyle, col, el, icon, row, text};
use rune_kit::Kit;

use super::{caret, shimmer};
use crate::check::CUT;
use crate::icons;
use crate::nav::{Width, width};
use crate::values::*;

/// How a step is. Only [`How::Live`] moves, and each has words of its own beside its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum How {
    Live,
    /// It stops until the person answers.
    Waits,
    Done,
    Failed,
    /// It was running when what ran it went away: nobody knows how it ended.
    Lost,
}

/// What came of a step, at the end of its line.
pub enum Came {
    Said(String),
    /// Lines that came and lines that left.
    Changed(usize, usize),
}

/// The line of a step.
pub struct Head {
    pub key: String,
    pub icon: &'static Icon,
    pub how: How,
    /// "Read", "Running"; none when `what` says it all.
    pub verb: Option<String>,
    pub what: String,
    /// It is a place: a narrow line cuts its start, because its end tells it from another.
    pub place: bool,
    pub came: Option<Came>,
    /// Small pictures, and other things between what it is and what came of it.
    pub more: Option<El>,
    /// Whether what is under it is open; `None` when a press has nothing more to show.
    pub open: Option<bool>,
    /// All of it in one sentence, for who does not see it.
    pub said: String,
}

fn edge(k: &Kit, how: How) -> Color {
    match how {
        How::Live => k.c.text_accent,
        How::Waits => k.c.warning.fg,
        How::Failed => k.c.danger.fg,
        How::Done | How::Lost => k.c.border_muted,
    }
}

/// The box of one step: its line and, under it, what it shows. The edge says how it goes only beside the words that do.
pub fn framed(k: &Kit, how: How, is_command: bool, head: El, body: Option<El>) -> El {
    // What only reads is over in a blink: its edge stays quiet, so that a light goes on only for what is worth looking at.
    let quiet = how == How::Live && !is_command;
    let line = if quiet {
        k.c.border_muted
    } else {
        edge(k, how)
    };
    // Each part has the corners it touches: a clip would cut a hair of the ring and of what is pressed.
    let under = if body.is_some() { 0.0 } else { INSIDE };
    let body = body.map(|body| {
        let ground = col().w_full().min_w(0.0).fill(k.c.bg_base);
        ground.corners([0.0, 0.0, INSIDE, INSIDE]).child(body)
    });
    col()
        .w_full()
        .min_w(0.0)
        .radius(RAD_BASE)
        .border(LINE, line)
        // What is in it would be drawn over the edge, which says how the step goes.
        .padding(LINE)
        .child(head.corners([INSIDE, INSIDE, under, under]))
        .children(body)
}

fn about(k: &Kit, what: String, place: bool) -> El {
    let what = text(what).font(super::mono_small(k));
    let what = what.color(k.c.text_muted);
    if place {
        what.truncate_head()
    } else {
        what.truncate()
    }
}

/// The caller adds `on_press` when it opens.
pub fn head(k: &Kit, h: Head) -> El {
    let strong = TextStyle {
        weight: 600.0,
        ..k.ty.small
    };
    let (mark, ink) = match h.how {
        How::Failed => (&icons::WARNING_CIRCLE, k.c.danger.fg),
        How::Waits => (&icons::CLOCK, k.c.warning.fg),
        How::Lost => (&icons::SLASH_CIRCLE, k.c.text_muted),
        How::Live | How::Done => (h.icon, k.c.icon_muted),
    };
    let verb = h.verb.map(|verb| match h.how {
        How::Live => row().child(shimmer(k, verb, strong, k.c.text_muted)),
        How::Failed => text(verb).font(strong).color(k.c.danger.fg).nowrap(),
        _ => text(verb).font(strong).color(k.c.text_base).nowrap(),
    });
    let what = about(k, h.what, h.place);
    let came = h.came.map(|came| match came {
        Came::Said(said) => text(said)
            .font(k.ty.small)
            .color(match h.how {
                How::Waits => k.c.warning.fg,
                _ => k.c.text_faint,
            })
            .nowrap(),
        Came::Changed(come, gone) => crate::diff::counts(k, come as u64, gone as u64),
    });
    let line = row()
        .key(h.key)
        .w_full()
        .min_w(0.0)
        .min_h(GLYPH_LG)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .fill(roles(k).container)
        .label(h.said)
        .child(icon(mark, IC_SM).color(ink).a11y_hidden())
        .children(verb)
        .child(what.grow(1.0).shrink().min_w(0.0))
        .children(h.more)
        .children(came)
        .children(h.open.map(|open| caret(k, open)));
    let Some(open) = h.open else {
        return line.role("group");
    };
    let line = line
        .hover_fill(roles(k).container_high)
        .hover_group()
        .role("button")
        .expanded(open)
        .focusable(true)
        .press_on_return();
    // Inside the line: the box cuts what is outside of it.
    k.focus_ring(line, FOCUS_IN, -FOCUS_IN)
}

/// The corners of what is inside the edge.
const INSIDE: f32 = RAD_BASE - LINE;

/// How wide the ring of the keyboard is inside a box.
const FOCUS_IN: f32 = 2.0;

/// The last lines of a command, the newest at the end. `rows` of them have room whether they came or not, so nothing under it moves while they
/// come. It does not scroll by itself: the wheel over it goes on through the conversation. `waits` is said while there is nothing.
pub fn terminal(k: &Kit, lines: &[String], rows: usize, waits: Option<String>, hidden: bool) -> El {
    let mono = super::mono_small(k);
    let line = |l: &String| {
        // An empty line is as high as the others.
        let l = if l.is_empty() { " " } else { l };
        text(l.to_string())
            .font(mono)
            .color(k.c.text_base)
            .truncate()
            .w_full()
    };
    let waits = waits.filter(|_| lines.is_empty());
    let waits = waits.map(|w| text(w).font(k.ty.small).color(k.c.text_faint).truncate());
    let body = col()
        .w_full()
        .min_w(0.0)
        .min_h(rows as f32 * LEAD_SM + 2.0 * SP_2)
        .px(SP_3)
        .py(SP_2)
        // The open step has each line whole.
        .trace_name(CUT)
        .children(waits)
        .children(lines.iter().map(line));
    // A reader would say each line as it comes, over everything else: the line over it says that it runs.
    if hidden { body.a11y_hidden() } else { body }
}

/// The code a step wrote or changed, one place under the other.
pub fn code_places(places: Vec<El>) -> El {
    col().w_full().min_w(0.0).pb(SP_1).children(places)
}

/// What a press on the line of a step opens.
pub fn inside(body: El) -> El {
    col().w_full().min_w(0.0).px(SP_3).pb(SP_3).child(body)
}

/// The way to the rest of the code. The caller adds `on_press`.
pub fn rest(k: &Kit, key: String, said: String) -> El {
    let link = row()
        .key(key)
        .w_full()
        .min_h(SMALL_H)
        .px(SP_3)
        .items_center()
        .corners([0.0, 0.0, INSIDE, INSIDE])
        .hover_fill(roles(k).container)
        .role("button")
        .focusable(true)
        .press_on_return()
        .child(text(said).font(k.ty.small).color(k.c.text_muted));
    k.focus_ring(link, FOCUS_IN, -FOCUS_IN)
}

/// A step that failed, told again where the conversation ends. The caller adds `on_press`.
/// `what` says too whether it is a place, as in [`Head`].
pub fn failed(
    k: &Kit,
    key: String,
    verb: Option<String>,
    what: (String, bool),
    said: String,
) -> El {
    let ink = k.c.danger.fg;
    let what = about(k, what.0, what.1);
    let line = row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .min_h(SMALL_H)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_BASE)
        .hover_fill(k.c.hover)
        .role("button")
        .label(said)
        .focusable(true)
        .press_on_return()
        .child(icon(&icons::WARNING_CIRCLE, IC_SM).color(ink).a11y_hidden())
        .children(verb.map(|v| text(v).font(k.ty.small_medium).color(ink).nowrap()))
        .child(what.min_w(0.0).shrink())
        .child(
            icon(&icons::ARROW_UP, IC_XS)
                .color(k.c.icon_muted)
                .a11y_hidden(),
        );
    k.focus_ring(line, LINE, 0.0)
}

/// How wide the mark of who speaks is.
pub const MARK: f32 = SP_5;

/// Where the words under a name start. On a phone they have the whole width.
pub fn indent(k: &Kit) -> f32 {
    match width(k) {
        Width::Compact => 0.0,
        _ => MARK + SP_2,
    }
}

/// Who speaks from here on: the mark, the name, when, and what can be done to what they said. Without `who` it is the same one as before, and
/// only the rest is there.
pub fn speaker(k: &Kit, who: Option<(El, String)>, when: Option<String>, acts: Vec<El>) -> El {
    let strong = TextStyle {
        weight: 600.0,
        ..k.ty.ui
    };
    let (mark, name) = who.unzip();
    row()
        .w_full()
        .min_w(0.0)
        .min_h(MARK)
        .gap(SP_2)
        .items_center()
        .children(mark)
        .children(name.map(|n| {
            let name = text(n).font(strong).color(k.c.text_base);
            name.truncate().min_w(0.0).shrink()
        }))
        .children(when.map(|w| text(w).font(k.ty.small).color(k.c.text_faint).nowrap()))
        .child(el().grow(1.0))
        .children(acts)
}
