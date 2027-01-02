//! What goes on in a project, at a glance (MOE-1584): the line that is always in sight, and the parts of its page. The caller brings the words
//! and what a press does.

use rune::{El, TextStyle, col, el, icon, row, text};
use rune_kit::{Kit, State};

use crate::button::pressable;
use crate::check::LINE_OF_LIST;
use crate::icons;
use crate::motion::{fade, moves};
use crate::tree::working_dot;
use crate::values::{
    DOT, GLYPH_LG, IC_SM, LINE, RAD_LG, RAD_MD, RAD_SM, SP_1, SP_2, SP_3, SP_4, TOUCH_H, roles,
};

fn strong(font: TextStyle) -> TextStyle {
    TextStyle {
        weight: 600.0,
        ..font
    }
}

/// Where the line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// On a toolbar over the conversation.
    Bar,
    /// Under the name of the project, in the list.
    List,
    /// On a pill of its own under the bar of a phone.
    Phone,
}

/// What the line says, in this order. What waits for the person is never cut.
#[derive(Default)]
pub struct Line {
    pub works: Option<String>,
    pub waits: Option<String>,
    /// That nothing goes on, or how old all of it is.
    pub rest: Option<String>,
}

/// The line. `label` is what is read out. Add `on_press`.
pub fn line(k: &Kit, key: &str, label: String, at: At, l: Line) -> El {
    let said = |said: String, ink| text(said).font(k.ty.small).color(ink);
    let dot = l.works.is_some().then(|| working_dot(k).a11y_hidden());
    // In the list what does not fit goes to another line, and elsewhere it gives way.
    let gives = |words: El| match at {
        At::List => words.nowrap(),
        At::Bar | At::Phone => words.truncate().shrink(),
    };
    let works = l.works.map(|n| gives(said(n, k.c.text_muted)));
    let waits = l.waits.map(|n| {
        let words = said(n, k.c.warning.fg).font(strong(k.ty.small));
        words.nowrap()
    });
    let rest = l.rest.map(|n| gives(said(n, k.c.text_faint)));
    // In the list the last one may be on a line of its own, which does not start after a dot.
    let own_line = at == At::List && rest.is_some();
    let parts: Vec<El> = [works, waits, rest].into_iter().flatten().collect();
    let last = parts.len().saturating_sub(1);
    let parts = parts.into_iter().enumerate().flat_map(|(n, part)| {
        let between =
            (n > 0 && !(own_line && n == last)).then(|| said("·".into(), k.c.text_faint).nowrap());
        between.into_iter().chain([part])
    });
    let base = row()
        .min_w(0.0)
        .gap(SP_1 + SP_1 / 2.0)
        .items_center()
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .children(dot)
        .children(parts);
    let base = match at {
        At::Bar => base.h(GLYPH_LG).shrink().px(SP_3).radius(GLYPH_LG / 2.0),
        At::List => base
            .min_h(GLYPH_LG)
            .px(SP_1)
            .radius(RAD_SM)
            .flex_wrap()
            .shrink(),
        At::Phone => base
            .h(TOUCH_H)
            .shrink()
            .px(SP_4)
            .radius(TOUCH_H / 2.0)
            .fill(roles(k).container_high),
    };
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    pressable(key, k.overlay_state(base, State::Rest, false, true))
}

/// A part of the page: its name and what is in it.
pub fn part(k: &Kit, key: &str, name: String, body: impl IntoIterator<Item = El>) -> El {
    let name = text(name)
        .font(strong(k.ty.small))
        .color(k.c.text_accent)
        .role("heading");
    col()
        .key(key.to_string())
        .w_full()
        .gap(SP_2)
        .child(name)
        .children(body)
        .transition(fade())
}

/// Something that waits for the person: what it is, what is known of it and the ways to answer, at its end.
pub fn asks(k: &Kit, key: &str, title: String, about: String, acts: Vec<El>) -> El {
    let title = text(title)
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
        .max_lines(3)
        .w_full();
    let about = (!about.is_empty()).then(|| {
        let words = text(about).font(k.ty.small).color(k.c.text_muted);
        words.wrap().max_lines(4).w_full()
    });
    let acts = row()
        .w_full()
        .flex_wrap()
        .gap(SP_2)
        .justify_end()
        .children(acts);
    col()
        .key(key.to_string())
        .w_full()
        .padding(SP_4)
        .gap(SP_2)
        .radius(RAD_LG)
        .fill(roles(k).container_high)
        .border(LINE, k.c.warning.fg)
        .child(title)
        .children(about)
        .child(acts)
}

/// One agent and what it does.
pub struct Agent {
    pub name: String,
    /// What it is, how strong, and the issue it has.
    pub about: String,
    /// Since when, or since when there is no news.
    pub when: String,
    /// It said nothing new for a while. A fact, and no fault.
    pub late: bool,
    pub works: bool,
    /// Its own sentence.
    pub said: String,
}

/// The line of an agent. Add `on_press`.
pub fn agent(k: &Kit, key: &str, a: Agent) -> El {
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink);
    let label = [&a.name, &a.about, &a.said, &a.when]
        .into_iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let ink = if a.late {
        k.c.warning.fg
    } else if a.works {
        k.c.text_accent
    } else {
        k.c.text_faint
    };
    let dot = el().size(DOT, DOT).radius(DOT / 2.0).fill(ink);
    let when = if a.late {
        k.c.warning.fg
    } else {
        k.c.text_faint
    };
    let name = text(a.name)
        .font(strong(k.ty.ui))
        .color(k.c.text_base)
        .truncate()
        .shrink();
    let head = row()
        .w_full()
        .min_w(0.0)
        .gap(SP_2)
        .items_center()
        .child(dot.a11y_hidden())
        .child(name)
        .child(
            small(a.about, k.c.text_faint)
                .truncate()
                .w(0.0)
                .grow(1.0)
                .shrink(),
        )
        .child(small(a.when, when).nowrap());
    let said = small(a.said, k.c.text_muted).wrap().max_lines(2).w_full();
    let inside = col().child(head).child(said);
    pressed(k, key, label, inside.fill(roles(k).container_high))
}

/// A plan at work: how many of its issues ended, and the ones that are left. Add `on_press`.
pub fn plan(
    k: &Kit,
    key: &str,
    name: String,
    (done, of): (usize, usize),
    count: String,
    left: Option<String>,
) -> El {
    let label = [Some(name.clone()), Some(count.clone()), left.clone()];
    let label = label.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let name = text(name)
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
        .max_lines(2)
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let count = text(count).font(k.ty.small).color(k.c.text_muted).nowrap();
    let fill = el()
        .h_full()
        .w_frac(done.min(of) as f32 / of.max(1) as f32)
        .radius(SP_1 / 2.0)
        .fill(k.c.text_accent)
        .motion(moves(k).base());
    let bar = row()
        .w_full()
        .h(SP_1)
        .radius(SP_1 / 2.0)
        .fill(k.c.layer_03)
        .child(fill);
    let left = left.map(|said| {
        let words = text(said).font(k.ty.small).color(k.c.text_faint);
        words.wrap().max_lines(3).w_full()
    });
    let head = row().w_full().gap(SP_3).child(name).child(count);
    let inside = col().gap(SP_2).child(head).child(bar.a11y_hidden());
    let inside = inside.fill(roles(k).container_high);
    pressed(k, key, label, inside.children(left))
}

/// Something that was delivered, and when. Add `on_press`.
pub fn done(k: &Kit, key: &str, title: String, when: String) -> El {
    let label = format!("{title}, {when}");
    let words = text(title)
        .font(k.ty.ui)
        .color(k.c.text_base)
        .wrap()
        .max_lines(2)
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let mark = icon(&icons::CHECK, IC_SM).color(k.c.success.fg);
    let when = text(when).font(k.ty.small).color(k.c.text_faint).nowrap();
    let line = row()
        .gap(SP_2)
        .items_center()
        .child(mark.a11y_hidden())
        .child(words)
        .child(when);
    pressed(k, key, label, line)
}

fn pressed(k: &Kit, key: &str, label: String, inside: El) -> El {
    let base = inside
        .w_full()
        .min_h(TOUCH_H)
        .px(SP_3)
        .py(SP_2)
        .radius(RAD_MD)
        .role("button")
        .trace_name(LINE_OF_LIST)
        .label(label)
        .focusable(true)
        .press_on_return();
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    pressable(key, k.overlay_state(base, State::Rest, false, true))
}
