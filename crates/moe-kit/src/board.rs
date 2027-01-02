//! The board (`moe-ui`, `board_view.rs`): its lanes, its cards, what a card says of itself and the report of the consequences. The caller brings
//! the words and what a press does.

use rune::{Color, El, Icon, TextStyle, Transition, col, el, icon, row, text};
use rune_kit::{Kit, State};

use crate::button::pressable;
use crate::check::LINE_OF_LIST;
use crate::containers::segment;
use crate::controls::{Tone, ink};
use crate::floating::box_surface;
use crate::icons;
use crate::motion::{fade, moves};
use crate::talk::part_name;
use crate::tree::{caret, off_hover, on_hover};
use crate::values::{
    ASK_H, CARD_NOTE_INK, CODE_W, DOT, DRAG_W, DROP_LINE, FACE, GLYPH, GLYPH_LG, HEAD_FILL, Hue,
    IC_CARET, IC_SM, ISSUE_H, ISSUE_WORDS, LANE_W, LEAD_SM, LINE, PAUSED_W, PICKED_FILL, RAD_BASE,
    RAD_LG, RAD_MD, RAD_SM, RESET_ICON, ROW_MAIN, RULE, SP_1, SP_2, SP_3, SP_4, SP_5, TINT_LINE,
    TXT_HEAD, WHO_W, chat_look, hue, roles,
};

fn strong(font: TextStyle) -> TextStyle {
    TextStyle {
        weight: 600.0,
        ..font
    }
}

/// The name of the project over its board.
pub fn title(k: &Kit, said: String) -> El {
    text(said)
        .font(strong(TextStyle {
            size: TXT_HEAD,
            line_height: SP_5 + SP_1,
            ..k.ty.ui
        }))
        .color(k.c.text_base)
        .truncate()
        .shrink()
}

/// The title of the card keyed `key`, wherever it is drawn: from its line to its page and back it is one thing that moves, and not another.
pub fn same(k: &Kit, key: &str, title: El) -> El {
    title
        .matched(format!("title-{key}"))
        .matched_motion(moves(k).swift())
}

/// The surface of the card keyed `key`: its line grows into the ground of its page, and comes back from it.
fn surfaced(k: &Kit, key: &str, e: El) -> El {
    e.matched(format!("ground-{key}"))
        .matched_motion(moves(k).swift())
        .matched_crop()
}

/// The ground of the page of that card, under all that is on it.
pub fn page_ground(k: &Kit, key: &str) -> El {
    let ground = el().key("card-ground").fill(k.c.bg_base).a11y_hidden();
    let ground = ground.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    surfaced(k, key, ground)
        .matched_in_place()
        .transition(Transition::none())
}

/// A round chip of a card: what it says and in which tone. [`Tone::Neutral`] is the quiet one.
pub fn chip(k: &Kit, i: Option<&'static Icon>, said: String, tone: Tone) -> El {
    let (fill, ink) = match tone {
        Tone::Neutral => (k.c.layer_03, k.c.text_faint),
        tone => {
            let ink = ink(k, tone);
            (ink.alpha(if k.dark { 0.16 } else { 0.12 }), ink)
        }
    };
    let words = text(said).font(k.ty.small).color(ink).truncate().shrink();
    row()
        .min_w(0.0)
        .max_w(LANE_W - 2.0 * SP_4 - GLYPH_LG)
        .h(LEAD_SM + SP_1)
        .px(SP_2)
        .gap(SP_1)
        .items_center()
        .radius((LEAD_SM + SP_1) / 2.0)
        .fill(fill)
        .children(i.map(|i| icon(i, RESET_ICON).color(ink).a11y_hidden()))
        .child(words)
}

/// What tells one lane from another.
pub struct Lane {
    pub name: String,
    pub count: usize,
    pub tone: Tone,
    /// The colour of its mark; one that rests has none.
    pub hue: Option<Hue>,
    /// It waits for the person: the head and the edge are amber.
    pub calls: bool,
    /// Its count is in its tone, not faint.
    pub lit: bool,
    /// The mark is a check, not a dot.
    pub ended: bool,
    /// `Some`: it folds, and whether it is folded now.
    pub folded: Option<bool>,
    /// Something is dragged over it.
    pub over: bool,
    /// A line over the cards of a list, which stays one when it is folded.
    pub flat: bool,
}

/// What says the state of a card before its words.
pub fn lane_mark(k: &Kit, h: Option<Hue>, ended: bool) -> El {
    let ink = h.map_or(k.c.text_faint, |h| hue(k.dark, h));
    if ended {
        icon(&icons::CHECK, IC_SM).color(ink)
    } else {
        el().size(DOT, DOT).radius(DOT / 2.0).fill(ink)
    }
}

/// The head of a lane. One that folds is pressed: add `on_press`.
pub fn lane_head(k: &Kit, key: &str, l: &Lane) -> El {
    let folded = l.folded == Some(true);
    let strip = folded && !l.flat;
    let mark = lane_mark(k, l.hue, l.ended);
    let named = if l.count > 0 {
        k.c.text_base
    } else {
        k.c.text_muted
    };
    let font = if strip { k.ty.small } else { k.ty.text_small };
    let name = text(l.name.clone())
        .font(strong(font))
        .color(named)
        .truncate()
        .shrink();
    let count = chip(
        k,
        None,
        l.count.to_string(),
        if l.lit { l.tone } else { Tone::Neutral },
    );
    let base = if strip {
        col().w_full().h_full().py(SP_3).px(SP_1).child(mark)
    } else {
        row().w_full().h(ROW_MAIN).px(SP_3).child(mark)
    };
    let base = base
        .key(key.to_string())
        .gap(SP_2)
        .items_center()
        .children(l.folded.map(|f| caret(k, f)));
    let base = if l.calls {
        base.fill(k.c.warning.fg.alpha(HEAD_FILL)).radius(RAD_MD)
    } else {
        base
    };
    let base = if strip {
        base.child(name).child(count)
    } else {
        base.child(name.grow(1.0))
            .child(count.min_w(ROW_MAIN / 1.5).justify_center())
    };
    if l.folded.is_none() {
        return base;
    }
    let base = base
        .role("button")
        .label(format!("{} ({})", l.name, l.count))
        .expanded(!folded)
        .focusable(true)
        .press_on_return();
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    pressable(key, k.overlay_state(base, State::Rest, false, true))
}

/// The whole lane: `head` and what is under it. A folded one is a strip that is only its head.
pub fn lane(k: &Kit, key: &str, l: &Lane, head: El, body: Option<El>) -> El {
    // A surface told apart by its tone, with no line around it.
    let ground = roles(k).container_low;
    let fill = if l.over {
        rune_kit::over(k.c.pressed, ground)
    } else {
        ground
    };
    let base = col()
        .key(key.to_string())
        .h_full()
        .min_h(0.0)
        .radius(RAD_LG)
        .clip_rounded(RAD_LG)
        .fill(fill)
        .motion(moves(k).base())
        .child(head)
        .children(body);
    if l.folded == Some(true) {
        base.w(PAUSED_W).min_w(PAUSED_W)
    } else {
        base.w(LANE_W).min_w(LANE_W).grow(1.0)
    }
}

/// Said in a lane that has no card.
pub fn lane_empty(k: &Kit, said: String) -> El {
    let words = text(said)
        .font(k.ty.small)
        .color(k.c.text_faint)
        .wrap()
        .align(rune::Align::Center);
    row()
        .w_full()
        .px(SP_3)
        .py(SP_4)
        .justify_center()
        .child(words.shrink())
}

/// Under the last card of a lane that does not show all it has.
pub fn lane_more(k: &Kit, said: String) -> El {
    let words = text(said).font(k.ty.small).color(k.c.text_faint).wrap();
    row().w_full().py(SP_2).justify_center().child(words)
}

/// Who is on a card: a mark and a few words that are never cut, and the rest said on request.
pub struct Who {
    pub icon: Option<&'static Icon>,
    /// How long it has been at work, or why it is not.
    pub short: String,
    /// All of it: the help of the mark.
    pub help: String,
    /// The agent's name, when there is one at work.
    pub name: Option<String>,
    pub at_work: bool,
    pub asleep: bool,
    /// How many steps of its plan are done, of how many.
    pub plan: Option<(usize, usize)>,
    /// The last thing it said, and whether that is a failure.
    pub last: Option<(String, bool)>,
}

/// One card inside a bundle's.
pub struct Member {
    /// The key of its line.
    pub key: String,
    pub code: String,
    pub title: String,
    pub state: String,
    pub tone: Tone,
    /// The ⋯, at its end.
    pub more: Option<El>,
}

#[derive(Default)]
pub struct Card {
    pub code: String,
    pub title: String,
    pub note: Option<String>,
    /// After the code, in the order they are drawn.
    pub chips: Vec<El>,
    pub who: Option<Who>,
    /// The name of a bundle's kind, its progress and whether all of it is done.
    pub bundle: Option<(String, String, bool)>,
    pub members: Vec<El>,
    pub urgent: bool,
    pub picked: bool,
    pub saving: bool,
    /// What is dragged would go before this card, or into this bundle.
    pub drop: Option<bool>,
    /// The name that is read out.
    pub said: String,
    /// What can be done at once, under everything.
    pub acts: Vec<El>,
    /// The ⋯, at the end of the first line.
    pub more: Option<El>,
}

/// A card in its lane. `tone` is the lane's. Add `on_press`.
pub fn card(k: &Kit, key: &str, tone: Tone, c: Card) -> El {
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink);
    let code = code_of(k, c.code);
    let bundle = c.bundle.map(|(name, done, whole)| {
        let mark = icon(&icons::PACKAGE, GLYPH).color(k.c.text_accent);
        let tone = if whole { Tone::Success } else { Tone::Accent };
        row()
            .w_full()
            .gap(SP_2)
            .items_center()
            .child(mark.a11y_hidden())
            .child(small(name, k.c.text_accent).font(strong(k.ty.small)))
            .child(chip(k, None, done, tone))
    });
    let meta = row()
        .grow(1.0)
        .min_w(0.0)
        .flex_wrap()
        .gap(SP_1)
        .items_center()
        .child(code.nowrap())
        .children(c.chips);
    let head = row()
        .w_full()
        .gap(SP_1)
        .items_start()
        .child(meta)
        .children(c.more);
    let title = text(c.title)
        .font(TextStyle {
            line_height: LEAD_SM,
            ..k.ty.ui_medium
        })
        .color(k.c.text_base)
        .wrap()
        .max_lines(3)
        .w_full();
    let title = same(k, key, title);
    let note = c.note.map(|n| {
        let words = small(n, k.c.text_muted).wrap().max_lines(2).w_full();
        row()
            .w_full()
            .pl(SP_2)
            .border_sides([0.0, 0.0, 0.0, RULE], ink(k, tone).alpha(CARD_NOTE_INK))
            .child(words)
    });
    let over = c.drop.map(|into| {
        let line = el().key("drop").a11y_hidden();
        if into {
            line.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RAD_MD)
                .border(DROP_LINE, k.c.text_accent)
        } else {
            line.pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(DROP_LINE)
                .fill(k.c.text_accent)
        }
    });
    let members = (!c.members.is_empty()).then(|| col().w_full().gap(SP_1).children(c.members));
    let acts = (!c.acts.is_empty()).then(|| row().w_full().flex_wrap().gap(SP_1).children(c.acts));
    let inside = col()
        .w_full()
        .gap(SP_2)
        .children(bundle)
        .child(head)
        .child(title)
        .children(note)
        .children(members)
        .children(c.who.map(|w| worker(k, w)))
        .children(acts);
    let surface = roles(k).container_high;
    let fill = if c.picked {
        rune_kit::over(k.c.text_accent.alpha(PICKED_FILL), surface)
    } else if c.urgent {
        rune_kit::over(k.c.danger.fg.alpha(HEAD_FILL), surface)
    } else {
        surface
    };
    let base = col()
        .w_full()
        .padding(SP_3)
        .radius(RAD_MD)
        .clip_rounded(RAD_MD)
        .fill(fill)
        .role("button")
        .trace_name(LINE_OF_LIST)
        .label(c.said)
        .a11y_selected(c.picked)
        .busy(c.saving)
        .focusable(true)
        .press_on_return()
        .hover_group();
    // The one line there is: it says which were picked.
    let base = if c.picked {
        base.border(LINE, k.c.text_accent)
    } else {
        base
    };
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    let base = k.overlay_state(base, State::Rest, false, true);
    let base = base.child(k.disabled_dim(inside, c.saving)).children(over);
    pressable(key, surfaced(k, key, base))
}

/// Where work is asked for: a pill with the words and the button that sends them (`SearchBarTokens.kt`, androidx).
pub fn ask(k: &Kit, key: &str, field: El, send: Option<El>) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .h(ASK_H)
        .pl(SP_2)
        .pr((ASK_H - GLYPH_LG) / 2.0)
        .gap(SP_2)
        .items_center()
        .radius(ASK_H / 2.0)
        .fill(roles(k).container_high)
        .child(field.grow(1.0).min_w(0.0))
        .children(send)
}

/// What floats over the foot of a page, as the box of a conversation does over its words.
pub fn afloat(k: &Kit, line: El) -> El {
    let look = chat_look(k);
    let line = box_surface(k, line.border(LINE, k.c.border_base));
    match k.elevation.raised.first() {
        Some(s) => {
            let (y, blur, color) = match look.composer_shadow {
                Some((y, blur, alpha)) => (y, blur, Color::srgb(0x000000).alpha(alpha)),
                None => (s.y, s.blur, s.color),
            };
            line.shadow(y, blur, color)
        }
        None => line,
    }
}

/// The code of a card: quiet, and in letters of one width so that they line up.
fn code_of(k: &Kit, said: String) -> El {
    let font = TextStyle {
        size: k.ty.small.size,
        line_height: k.ty.small.line_height,
        ..k.ty.mono
    };
    text(said).font(font).color(k.c.text_faint)
}

/// The mark of who is on a card.
fn mark_of(k: &Kit, w: &Who) -> El {
    let ink = if w.asleep {
        k.c.warning.fg
    } else if w.at_work {
        k.c.text_base
    } else {
        k.c.text_faint
    };
    let drawn = w
        .icon
        .map(|i| icon(i, SP_3).color(k.c.icon_muted).a11y_hidden());
    let short = (!w.short.is_empty()).then(|| {
        let words = text(w.short.clone()).font(k.ty.small).color(ink);
        words.truncate().shrink()
    });
    row()
        .min_w(0.0)
        .gap(SP_1)
        .items_center()
        .justify_end()
        .help(w.help.clone())
        .children(drawn)
        .children(short)
}

/// A card in one line of a list; the ones of a bundle go under it. What the line has no room for is in the open card. `ends_of`: it is the
/// first of its list, and the last. Add `on_press`.
pub fn issue(
    k: &Kit,
    key: &str,
    (mark, ended): (Option<Hue>, bool),
    ends_of: (bool, bool),
    c: Card,
) -> El {
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink);
    let state = row()
        .w(IC_SM)
        .justify_center()
        .child(lane_mark(k, mark, ended).a11y_hidden());
    let title = text(c.title)
        .font(k.ty.ui)
        .color(k.c.text_base)
        .truncate()
        .min_w(ISSUE_WORDS / 2.0)
        .shrink();
    let title = same(k, key, title);
    // It has only what the others leave.
    let note = c.note.map(|n| {
        small(n, k.c.text_faint)
            .truncate()
            .w(0.0)
            .grow(1.0)
            .shrink()
    });
    // Its place is there with nobody on it, so that all of them line up.
    let who = row()
        .w(WHO_W)
        .justify_end()
        .children(c.who.as_ref().map(|w| mark_of(k, w)));
    let phone = crate::nav::width(k) == crate::nav::Width::Compact;
    let code = code_of(k, c.code);
    // One under the other, the codes line up.
    let code = if phone {
        code
    } else {
        code.w(CODE_W).truncate()
    };
    let fill = if c.picked {
        roles(k).secondary_container
    } else {
        roles(k).container_low
    };
    let over = c.drop.map(|into| {
        let line = el().key("drop").a11y_hidden();
        let line = line.pin(Some(0.0), Some(0.0), Some(0.0), into.then_some(0.0));
        if into {
            line.radius(RAD_SM).border(DROP_LINE, k.c.text_accent)
        } else {
            line.h(DROP_LINE).fill(k.c.text_accent)
        }
    });
    if phone {
        // A finger has nothing to rest on a line, and there is room for two: what it is, and what is said of it.
        let title = title.max_lines(2);
        let about = row()
            .w_full()
            .min_w(0.0)
            .gap(SP_2)
            .items_center()
            .child(code)
            .children(c.chips)
            .child(row().grow(1.0).min_w(0.0).children(note))
            .child(who);
        let words = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(SP_1)
            .child(title.w_full())
            .child(about);
        let inside = row()
            .w_full()
            .py(SP_3)
            .gap(SP_3)
            .items_center()
            .child(state)
            .child(words)
            .children(c.more);
        return line_of(
            k,
            key,
            inside,
            fill,
            over,
            ends_of,
            (c.said, c.picked, c.saving),
        );
    }
    // Where the words are short of room, what can be done is in the menu.
    let wide = crate::nav::width(k) == crate::nav::Width::Expanded;
    let acts = if wide { c.acts } else { Vec::new() };
    // The same words on every line are noise: they come with the pointer or the keyboard, in the place of who is on it, and over nothing.
    let who = if acts.is_empty() {
        who
    } else {
        let who = who.pin(None, Some(0.0), Some(0.0), Some(0.0));
        row()
            .min_w(WHO_W)
            .justify_end()
            .items_center()
            .gap(SP_1)
            .child(off_hover(who.items_center()))
            .children(acts.into_iter().map(on_hover))
    };
    let words = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(SP_2)
        .items_center()
        .child(title)
        .children(c.chips)
        .child(row().grow(1.0).shrink().min_w(0.0).children(note));
    let inside = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(state)
        .child(code)
        .child(words)
        .child(who)
        .children(c.more);
    line_of(
        k,
        key,
        inside,
        fill,
        over,
        ends_of,
        (c.said, c.picked, c.saving),
    )
}

/// The piece of the list `inside` is on.
fn line_of(
    k: &Kit,
    key: &str,
    inside: El,
    fill: Color,
    over: Option<El>,
    ends_of: (bool, bool),
    (said, picked, saving): (String, bool, bool),
) -> El {
    let base = row()
        .w_full()
        .min_h(ISSUE_H)
        .px(SP_4)
        .items_center()
        .corners(segment(ends_of.0, ends_of.1))
        .hover_radius(RAD_BASE)
        .motion(moves(k).fast())
        .fill(fill)
        .role("button")
        .trace_name(LINE_OF_LIST)
        .label(said)
        .a11y_selected(picked)
        .busy(saving)
        .focusable(true)
        .hover_group()
        .press_on_return();
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    let base = k.overlay_state(base, State::Rest, false, true);
    let line = base.child(k.disabled_dim(inside, saving)).children(over);
    pressable(key, surfaced(k, key, line))
}

/// The cards of a bundle, on the piece of the list under its line. `last`: nothing comes after it.
pub fn issue_members(k: &Kit, last: bool, members: Vec<El>) -> El {
    col()
        .w_full()
        .pl(SP_5 + SP_1)
        .pr(SP_2)
        .py(SP_1)
        .corners(segment(false, last))
        .fill(roles(k).container_low)
        .children(members)
}

fn worker(k: &Kit, w: Who) -> El {
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink);
    let engine = w
        .icon
        .map(|i| icon(i, SP_3).color(k.c.icon_muted).a11y_hidden());
    let dot = w
        .at_work
        .then(|| el().size(DOT, DOT).radius(DOT / 2.0).fill(k.c.text_accent));
    let clock = w.asleep.then(|| {
        icon(&icons::CLOCK, SP_3)
            .color(k.c.warning.fg)
            .a11y_hidden()
    });
    let state = if w.at_work {
        k.c.text_base
    } else {
        k.c.text_faint
    };
    let plan = w.plan.filter(|(_, all)| *all > 0).map(|(done, all)| {
        let ink = if done == all {
            k.c.success.fg
        } else {
            k.c.text_accent
        };
        let fill = el()
            .h_full()
            .w_frac(done.min(all) as f32 / all as f32)
            .radius(SP_1 / 2.0)
            .fill(ink)
            .motion(moves(k).base());
        let bar = row()
            .w(ROW_MAIN)
            .h(SP_1)
            .radius(SP_1 / 2.0)
            .fill(k.c.layer_03)
            .child(fill);
        row()
            .gap(SP_1)
            .items_center()
            .child(bar)
            .child(small(format!("{done}/{all}"), k.c.text_faint).nowrap())
    });
    let name = w.name.unwrap_or_default();
    let line = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .help(w.help)
        .children(engine)
        .children(dot)
        .children(clock)
        .child(small(name, state).truncate().grow(1.0).shrink())
        .children(plan)
        .child(small(w.short, state).nowrap());
    let last = w.last.map(|(said, failed)| {
        let ink = if failed {
            k.c.danger.fg
        } else {
            k.c.text_faint
        };
        small(said, ink).truncate().w_full()
    });
    col().w_full().pt(SP_2).gap(SP_1).child(line).children(last)
}

/// A line of a bundle's card. Add `on_press`.
pub fn member(k: &Kit, m: Member) -> El {
    let ink = ink(k, m.tone);
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink);
    let mark = match m.tone {
        Tone::Success => icon(&icons::CHECK, IC_CARET).color(ink),
        Tone::Warning => icon(&icons::WARNING_CIRCLE, IC_CARET).color(ink),
        _ => el().size(DOT, DOT).radius(DOT / 2.0).border(LINE, ink),
    };
    let base = row()
        .w_full()
        .min_w(0.0)
        .h(LEAD_SM + SP_2)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_SM)
        .role("button")
        .label(format!("{} {}, {}", m.code, m.title, m.state))
        .focusable(true)
        .press_on_return()
        .child(mark.a11y_hidden())
        .child(small(m.code, k.c.text_faint).nowrap())
        .child(small(m.title, k.c.text_base).truncate().grow(1.0).shrink())
        .children(m.more);
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    pressable(&m.key, k.overlay_state(base, State::Rest, false, true))
}

/// What a change may cause, in one sentence under the title of its issue. Its mark says how much it weighs.
pub fn impact(k: &Kit, key: &str, said: String, tone: Tone) -> El {
    let mark = match tone {
        Tone::Success => &icons::CHECK_CIRCLE,
        _ => &icons::WARNING_CIRCLE,
    };
    let words = text(said)
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .wrap()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    row()
        .key(key.to_string())
        .w_full()
        .gap(SP_2)
        .child(icon(mark, IC_SM).color(ink(k, tone)).mt(SP_1).a11y_hidden())
        .child(words)
}

/// A part of an issue, on the page of the one it is of: its name in as many lines as it takes, and under it its code, how it stands and who does
/// it. `more` is the button of its menu. Add `on_press`.
#[expect(
    clippy::too_many_arguments,
    reason = "the line of one part, drawn in one place"
)]
pub fn piece(
    k: &Kit,
    key: &str,
    code: String,
    title: String,
    stands: String,
    tone: Tone,
    more: Option<El>,
) -> El {
    let ink = ink(k, tone);
    let mark = match tone {
        Tone::Success => icon(&icons::CHECK, IC_CARET).color(ink),
        _ => el().size(DOT, DOT).radius(DOT / 2.0).border(LINE, ink),
    };
    let name = text(title.clone())
        .font(k.ty.ui)
        .color(k.c.text_base)
        .wrap();
    let under = text(format!("{code} · {stands}")).font(k.ty.small);
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(name.w_full())
        .child(under.color(k.c.text_muted).wrap().w_full());
    let base = row()
        .w_full()
        .min_h(ROW_MAIN)
        .px(SP_2)
        .py(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_SM)
        .role("button")
        .label(format!("{code} {title}, {stands}"))
        .focusable(true)
        .press_on_return()
        .child(mark.a11y_hidden())
        .child(words)
        .children(more);
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    pressable(key, k.overlay_state(base, State::Rest, false, true))
}

/// What follows the pointer while a card is dragged.
pub fn carried(k: &Kit, code: String, title: String) -> El {
    let code = text(code).font(k.ty.small).color(k.c.text_faint);
    let title = text(title)
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
        .max_lines(2)
        .w_full();
    let card = col()
        .w(DRAG_W)
        .padding(SP_3)
        .gap(SP_1)
        .radius(RAD_MD)
        .fill(k.c.layer_01)
        .border(LINE, k.c.text_accent.alpha(TINT_LINE))
        .child(code)
        .child(title);
    k.elevate(card, &k.elevation.raised)
}

/// A part of the open card: its name and what is in it.
pub fn part(k: &Kit, key: &str, name: String, body: impl IntoIterator<Item = El>) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .gap(SP_2)
        .child(part_name(k, name))
        .children(body)
        .transition(fade())
}

/// A line of the report of the consequences: what it is about, how much, and why.
pub fn axis(k: &Kit, name: String, level: u8, why: String) -> El {
    let tone = match level {
        0..=2 => Tone::Neutral,
        3 => Tone::Warning,
        _ => Tone::Danger,
    };
    let name = text(name).font(k.ty.small_medium).color(k.c.text_base);
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(name.grow(1.0))
        .child(chip(k, None, format!("{level}/5"), tone));
    let why = text(why)
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
        .w_full();
    col().w_full().child(head).child(why)
}

/// Something that waits for the person: what it is, the last words of it and why it waits. Add `on_press`.
pub fn notice(k: &Kit, key: &str, title: String, last: String, why: El) -> El {
    let label = format!("{title}, {last}");
    let title = text(title).font(k.ty.ui_medium).color(k.c.text_base);
    let last = (!last.is_empty()).then(|| {
        let words = text(last).font(k.ty.small).color(k.c.text_muted);
        words.wrap().max_lines(2).w_full()
    });
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(SP_1)
        .child(title.truncate().w_full())
        .children(last);
    let line = row()
        .w_full()
        .px(SP_3)
        .py(SP_2)
        .gap(SP_3)
        .items_center()
        .radius(RAD_MD)
        .fill(k.c.layer_01)
        .role("button")
        .trace_name(LINE_OF_LIST)
        .label(label)
        .focusable(true)
        .press_on_return()
        .child(words)
        .child(why);
    let line = k.focus_ring_state(line, 2.0, -2.0, false);
    pressable(key, k.overlay_state(line, State::Rest, false, true))
}

/// The round mark of one who has no name of their own on a card, only a part in it.
pub fn seat(k: &Kit, i: &'static Icon) -> El {
    row()
        .size(FACE, FACE)
        .center()
        .radius(FACE / 2.0)
        .fill(k.c.layer_03)
        .child(icon(i, IC_SM).color(k.c.icon_base))
        .a11y_hidden()
}

/// Something that was said of a card, whole, under the face and the name of who said it.
pub fn remark(k: &Kit, face: El, who: String, when: String, words: El) -> El {
    let name = text(who).font(k.ty.ui_medium).color(k.c.text_base);
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(face)
        .child(name.truncate().min_w(0.0).shrink())
        .child(text(when).font(k.ty.small).color(k.c.text_faint).nowrap());
    crate::containers::card(k, col().w_full().gap(SP_2).child(head).child(words))
}

/// A line of the card's log: when, what kind of thing and the words.
pub fn logged(k: &Kit, when: String, kind: String, said: String, failed: bool) -> El {
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink);
    let ink_said = if failed {
        k.c.danger.fg
    } else {
        k.c.text_muted
    };
    let head = row()
        .w_full()
        .gap(SP_2)
        .child(small(kind, k.c.text_base).font(k.ty.small_medium))
        .child(small(when, k.c.text_faint));
    col()
        .w_full()
        .child(head)
        .child(small(said, ink_said).wrap().w_full())
}
