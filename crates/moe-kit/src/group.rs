//! The members of a group chat and who is typing there (`moe-ui`: `group_view.rs`).

use rune::{Color, El, Icon, col, el, icon, row, text};
use rune_kit::Kit;

use crate::button::pressable;
use crate::containers::segment;
use crate::controls::Tone;
use crate::icons;
use crate::motion::moves;
use crate::talk::group::{Author, face, ink};
use crate::tree::{dot, working_dot};
use crate::values::*;

/// How large the round mark at the start of a line is.
const ROUND: f32 = ROW_LIST;
/// The most slots of a machine that are drawn one by one.
const SLOTS: u32 = 16;

/// The column at the right of a page: cards over the ground of the window. `rows` are [`member`]s, or [`people`] and [`machine`]s.
pub fn members(k: &Kit, title: String, rows: Vec<El>) -> El {
    col()
        .key("members")
        .w(MEMBERS_W)
        .h_full()
        .px(SP_2)
        .pb(SP_3)
        .gap(SP_2)
        .child(part(k, title))
        .children(rows)
}

/// What a card is made of over the ground of the window: lighter than it in both themes.
fn ground(k: &Kit) -> Color {
    if k.dark {
        roles(k).container_high
    } else {
        k.c.bg_base
    }
}

/// A mark in a round container, `lit` while what it is of goes on.
fn round(k: &Kit, mark: &'static Icon, lit: bool) -> El {
    let r = roles(k);
    let (fill, ink) = if lit {
        (r.secondary_container, r.on_secondary_container)
    } else {
        (r.container_highest, k.c.icon_muted)
    };
    row()
        .size(ROUND, ROUND)
        .radius(ROUND / 2.0)
        .items_center()
        .justify_center()
        .fill(fill)
        .child(icon(mark, GLYPH_MD).color(ink))
        .a11y_hidden()
}

/// One member: its mark with a dot (green free, amber at work), and its name. With `goes` add `on_press`: it opens that conversation.
pub fn member(k: &Kit, key: String, a: &Author, working: bool, state: String, goes: bool) -> El {
    let dot: Color = if working {
        k.c.warning.fg
    } else {
        k.c.success.fg
    };
    let dot = el()
        .size(SP_3, SP_3)
        .radius(SP_3 / 2.0)
        .fill(dot)
        .border(RULE, k.c.layer_01)
        .a11y_hidden()
        .pin(None, Some(-RULE), Some(-RULE), None);
    let mark = el()
        .size(GLYPH_LG, GLYPH_LG)
        .child(face(k, a, GLYPH_LG))
        .child(dot);
    let words = text(a.name.clone())
        .font(k.ty.ui_medium)
        .color(ink(k, a))
        .truncate()
        .grow(1.0)
        .min_w(0.0)
        .shrink();
    let line = row()
        .key(key.clone())
        .w_full()
        .h(ROW_MAIN)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_SM)
        .label(format!("{}, {state}", a.name))
        .child(mark)
        .child(words);
    if !goes {
        return line;
    }
    let line = line
        .role("button")
        .hover_fill(k.c.hover)
        .focusable(true)
        .press_on_return();
    pressable(&key, k.focus_ring(line, LINE, 0.0))
}

/// A line of words that is cut where the room ends.
fn line(words: String, font: rune::TextStyle, ink: Color) -> El {
    let words = text(words).font(font).color(ink);
    words.truncate().shrink().min_w(0.0)
}

/// The places a column goes to, in one card. `all` are [`tool`]s.
pub fn tools(k: &Kit, all: Vec<El>) -> El {
    let card = col().w_full().padding(SP_1).radius(RAD_BUBBLE);
    card.fill(ground(k)).children(all)
}

/// One of them, `on` while it is on screen. Add `on_press`.
pub fn tool(k: &Kit, key: &str, i: &'static Icon, name: String, on: bool) -> El {
    let r = roles(k);
    let ink = if on {
        r.on_secondary_container
    } else {
        k.c.text_base
    };
    let words = line(name.clone(), k.ty.ui, ink).grow(1.0);
    let row = row()
        .w_full()
        .h(ROW_MAIN)
        .px(SP_3)
        .gap(SP_3)
        .items_center()
        .radius(ROW_MAIN / 2.0)
        .label(name)
        .role("button")
        .a11y_selected(on)
        .focusable(true)
        .press_on_return()
        .child(icon(i, GLYPH_MD).color(k.c.text_accent).a11y_hidden())
        .child(words);
    let row = if on {
        row.fill(r.secondary_container)
    } else {
        row.hover_fill(k.c.hover)
    };
    pressable(key, k.focus_ring(row, LINE, 0.0))
}

/// One of who works on a project.
pub struct Mate {
    pub key: String,
    pub mark: &'static Icon,
    pub name: String,
    /// What it does now.
    pub does: String,
    pub works: bool,
    pub waits: bool,
}

/// Who works on a project, as one list whose lines are pieces of the same card. `press` is what each one does.
pub fn people(k: &Kit, all: Vec<Mate>, press: impl Fn(usize, El) -> El) -> El {
    let last = all.len().saturating_sub(1);
    let lines = all.into_iter().enumerate().map(|(n, m)| {
        let said = format!("{}, {}", m.name, m.does);
        let ink = if m.waits {
            k.c.warning.fg
        } else {
            k.c.text_faint
        };
        let words = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .child(line(m.name, k.ty.ui, k.c.text_base).w_full())
            .child(line(m.does, k.ty.small, ink).w_full());
        let mark = round(k, m.mark, m.works);
        let sign = if m.waits {
            Some(dot(k, Tone::Warning))
        } else {
            m.works.then(|| working_dot(k))
        };
        let line = row()
            .w_full()
            .px(SP_3)
            .py(SP_2)
            .gap(SP_3)
            .items_center()
            .corners(segment(n == 0, n == last))
            .fill(ground(k))
            .label(said)
            .role("button")
            .hover_fill(k.c.hover)
            .focusable(true)
            .press_on_return()
            .child(mark)
            .child(words)
            .children(sign);
        press(n, pressable(&m.key, k.focus_ring(line, LINE, 0.0)))
    });
    col().w_full().gap(RULE).children(lines)
}

/// A computer that works, and what it does.
pub struct Machine {
    pub key: String,
    pub name: String,
    /// How it is, in words.
    pub does: String,
    pub works: bool,
    /// The agents on it now, and how many it takes; 0 is no limit.
    pub agents: (u32, u32),
}

/// A machine in its own card: `head` is what the press of its name does, and `jobs` are [`job`]s and [`queued`].
pub fn machine(k: &Kit, m: Machine, head: impl FnOnce(El) -> El, jobs: Vec<El>) -> El {
    let r = roles(k);
    let said = format!("{}, {}", m.name, m.does);
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(line(m.name, k.ty.ui_medium, k.c.text_base).w_full())
        .child(line(m.does, k.ty.small, k.c.text_faint).w_full());
    let name = row()
        .w_full()
        .padding(SP_1)
        .pr(SP_2)
        .gap(SP_3)
        .items_center()
        .radius(ROUND / 2.0 + SP_1)
        .label(said)
        .role("button")
        .hover_fill(k.c.hover)
        .focusable(true)
        .press_on_return()
        .child(round(k, &icons::LAPTOP, m.works))
        .child(words);
    let name = head(pressable(&m.key, k.focus_ring(name, LINE, 0.0)));
    let (now, limit) = m.agents;
    let slots = (limit > 0).then(|| {
        let slot = |n| {
            let taken = n < now;
            let fill = if taken {
                k.c.text_accent
            } else {
                r.container_highest
            };
            let slot = el().grow(1.0).h(SP_1).radius(SP_1 / 2.0).fill(fill);
            slot.motion(moves(k).base())
        };
        let bar = row()
            .w_full()
            .gap(SP_1)
            .children((0..limit.min(SLOTS)).map(slot));
        bar.px(SP_1).a11y_hidden()
    });
    col()
        .w_full()
        .padding(SP_2)
        .gap(SP_2)
        .radius(RAD_BUBBLE)
        .fill(ground(k))
        .motion(moves(k).base())
        .child(name)
        .children(slots)
        .children(jobs)
}

/// One thing a machine does.
pub struct Job {
    pub key: String,
    /// The logo of the project it is of.
    pub mark: Option<El>,
    pub name: String,
    pub what: String,
    /// How long it has run.
    pub time: Option<String>,
    /// How far it is in hundredths, when it says so.
    pub done: Option<u8>,
}

/// One thing a machine does, with how far it is under it. Add `on_press`.
pub fn job(k: &Kit, j: Job) -> El {
    let said = [Some(j.name.clone()), Some(j.what.clone()), j.time.clone()];
    let said: Vec<String> = said.into_iter().flatten().collect();
    let going = match &j.time {
        Some(time) => text(time.clone()).font(k.ty.small).color(k.c.text_faint),
        None => working_dot(k),
    };
    let name = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(line(j.name, k.ty.ui, k.c.text_base).grow(1.0))
        .child(going);
    let bar = j.done.map(|v| {
        let v = f32::from(v.min(100)) / 100.0;
        let full = el().h_full().radius(SP_1 / 2.0).fill(k.c.text_accent);
        let full = full.w_frac(v).motion(moves(k).base());
        let track = row()
            .w_full()
            .h(SP_1)
            .radius(SP_1 / 2.0)
            .fill(roles(k).container_highest)
            .role("progressbar")
            .label(said[0].clone())
            .range_value(f64::from(v), 0.0, 1.0)
            .child(full);
        row().w_full().pt(SP_1).child(track)
    });
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(name)
        .child(line(j.what, k.ty.small, k.c.text_faint).w_full())
        .children(bar);
    let line = row()
        .w_full()
        .px(SP_2)
        .py(SP_1)
        .gap(SP_3)
        .items_center()
        .radius(RAD_BASE)
        .label(said.join(", "))
        .role("button")
        .hover_fill(k.c.hover)
        .focusable(true)
        .press_on_return()
        .children(j.mark)
        .child(words);
    pressable(&j.key, k.focus_ring(line, LINE, 0.0))
}

/// What waits for a machine, in one line: how many, and which. Add `on_press`.
pub fn queued(k: &Kit, key: &str, many: String, which: String) -> El {
    let said = format!("{many}: {which}");
    let ink = roles(k).on_secondary_container;
    let line = row()
        .w_full()
        .h(ROW_LIST)
        .px(SP_3)
        .gap(SP_2)
        .items_center()
        .radius(ROW_LIST / 2.0)
        .fill(roles(k).secondary_container)
        .label(said)
        .role("button")
        .hover_fill(k.c.hover)
        .focusable(true)
        .press_on_return()
        .child(icon(&icons::CLOCK, GLYPH).color(ink).a11y_hidden())
        .child(text(many).font(k.ty.small).color(ink))
        .child(
            line(which, k.ty.small, ink)
                .grow(1.0)
                .align(rune::Align::End),
        );
    pressable(key, k.focus_ring(line, LINE, 0.0))
}

/// The name of a part of the column.
pub fn part(k: &Kit, title: String) -> El {
    let words = text(title).font(k.ty.ui_medium).color(k.c.text_base);
    row().w_full().px(SP_3).pt(SP_4).pb(SP_1).child(words)
}

/// "Name is typing…" with three dots that breathe, under the box.
pub fn typing(k: &Kit, words: String) -> El {
    let dots = row()
        .gap(SP_1)
        .items_center()
        .children((0..3).map(|_| working_dot(k)));
    row()
        .key("typing")
        .w_full()
        .min_w(0.0)
        .h(GLYPH_MD)
        .px(SP_4)
        .gap(SP_2)
        .items_center()
        .child(dots)
        .child(
            text(words)
                .font(k.ty.text_small)
                .color(k.c.text_faint)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
}
