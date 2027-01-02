//! A conversation that goes to another computer (MOE-1610, design/mudar-maquina): the card over its box, and the parts of the question before it goes.

use rune::{El, Icon, ScrollSpec, col, el, icon, row, text};
use rune_kit::Kit;

use crate::button::pressable;
use crate::containers::segment;
use crate::controls::{Tone, ink};
use crate::feedback::progress;
use crate::floating::box_surface;
use crate::icons;
use crate::motion::{fade, moves};
use crate::values::*;
use crate::{Width, width};

/// How high the list of names may be before it scrolls.
const NAMES_H: f32 = 5.0 * ROW_LIST;

/// How far a step is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Done,
    Now,
    Next,
}

/// The way a conversation goes: what it does now, how much of that is done when it is measured, and all its steps.
pub struct Way {
    pub label: String,
    pub done: Option<f32>,
    pub steps: Vec<(String, Step)>,
}

/// What a move says over the box of its conversation.
pub struct Told {
    pub sign: Option<(&'static Icon, Tone)>,
    /// With a `way`, its label is over the bar and this is only read out.
    pub title: String,
    pub about: Option<String>,
    /// What the person must not miss.
    pub strong: Option<String>,
    pub way: Option<Way>,
    pub acts: Vec<El>,
    /// What can be done is beside the words, when there is room.
    pub beside: bool,
}

fn steps(k: &Kit, all: Vec<(String, Step)>) -> El {
    let one = |(said, is): (String, Step)| {
        let sign = match is {
            Step::Done => icon(&icons::CHECK, IC_XS).color(k.c.success.fg),
            Step::Now => el()
                .size(DOT_ROW, DOT_ROW)
                .radius(DOT_ROW / 2.0)
                .fill(k.c.text_accent),
            Step::Next => el()
                .size(DOT_ROW, DOT_ROW)
                .radius(DOT_ROW / 2.0)
                .fill(k.c.text_faint),
        };
        let (font, ink) = match is {
            Step::Now => (k.ty.small_medium, k.c.text_base),
            Step::Done => (k.ty.small, k.c.text_base),
            Step::Next => (k.ty.small, k.c.text_muted),
        };
        let slot = row().size(IC_SM, IC_SM).center().child(sign.a11y_hidden());
        let words = text(said).font(font).color(ink).nowrap();
        row().gap(SP_1).items_center().child(slot).child(words)
    };
    row()
        .w_full()
        .flex_wrap()
        .gap(SP_3)
        .children(all.into_iter().map(one))
}

/// The card over the box.
pub fn told(k: &Kit, key: &str, t: Told) -> El {
    let phone = width(k) == Width::Compact;
    let beside = t.beside && !phone;
    let heavy = k.ty.ui_medium;
    let has_way = t.way.is_some();
    let title = text(t.title.clone()).font(heavy).color(k.c.text_base);
    let title = (!has_way).then(|| title.wrap().w_full());
    let about = |said: String, font, ink| text(said).font(font).color(ink).wrap().w_full();
    let (mut under, mut bar) = (t.about.map(|s| about(s, k.ty.small, k.c.text_muted)), None);
    if let Some(way) = t.way {
        let steps = (!way.steps.is_empty()).then(|| steps(k, way.steps));
        let all = col().w_full().gap(SP_1);
        let all = all.child(progress(k, &way.label, way.done));
        bar = Some(all.children(under.take()).children(steps));
    }
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(SP_1)
        .children(title)
        .children(under)
        .children(bar)
        .children(t.strong.map(|s| about(s, k.ty.small_medium, k.c.text_base)));
    let sign = t.sign.map(|(drawn, tone)| {
        let sign = icon(drawn, GLYPH_MD).color(ink(k, tone));
        row().h(LEAD_BASE).items_center().child(sign.a11y_hidden())
    });
    let head = row().w_full().gap(SP_3).items_start();
    let head = head.children(sign).child(words);
    let acts = (!t.acts.is_empty()).then(|| {
        if phone {
            let all = t.acts.into_iter().map(El::w_full);
            col().w_full().gap(SP_2).children(all)
        } else {
            row().gap(SP_2).flex_wrap().items_center().children(t.acts)
        }
    });
    let card = col()
        .key(key.to_string())
        .role("group")
        .label(t.title)
        .w_full()
        .gap(SP_3)
        .padding(SP_4)
        .radius(RAD_LG)
        .border(LINE, k.c.border_base)
        .transition(fade());
    let card = if beside {
        let line = row().w_full().gap(SP_3).items_center();
        card.child(
            line.child(head.grow(1.0).shrink().min_w(0.0))
                .children(acts),
        )
    } else {
        card.child(head).children(acts)
    };
    box_surface(k, card)
}

/// One line of what goes, of what is waited for or of what is lost.
pub struct Item {
    pub sign: &'static Icon,
    pub tone: Tone,
    pub title: String,
    pub about: Option<String>,
}

/// Those lines, as one list.
pub fn items(k: &Kit, key: &str, all: Vec<Item>) -> El {
    let last = all.len().saturating_sub(1);
    let lines = all.into_iter().enumerate().map(|(n, item)| {
        let sign = icon(item.sign, IC_SM)
            .color(ink(k, item.tone))
            .a11y_hidden();
        let title = text(item.title).font(k.ty.ui).color(k.c.text_base);
        let about = item.about.map(|a| {
            let words = text(a).font(k.ty.small).color(k.c.text_muted);
            words.wrap().wrap_anywhere().w_full()
        });
        let words = col().grow(1.0).shrink().min_w(0.0);
        let words = words
            .child(title.wrap().wrap_anywhere().w_full())
            .children(about);
        row()
            .key(format!("item-{n}"))
            .role("listitem")
            .w_full()
            .min_h(ROW_MAIN)
            .gap(SP_3)
            .px(SP_4)
            .py(SP_2)
            .items_center()
            .corners(segment(n == 0, n == last))
            .fill(k.c.bg_base)
            .child(sign)
            .child(words)
    });
    col()
        .key(key.to_string())
        .role("list")
        .w_full()
        .gap(LINE * 2.0)
        .children(lines)
}

/// The name of a list, over it.
pub fn named(k: &Kit, name: String, list: El) -> El {
    let name = text(name).font(k.ty.small_medium).color(k.c.text_muted);
    col().w_full().gap(SP_2).child(name.w_full()).child(list)
}

/// A line that opens: how many things stay, and the names of the first ones while it is closed.
pub fn stays(k: &Kit, key: &str, title: String, first: Option<String>) -> El {
    let open = first.is_none();
    let caret = icon(&icons::CARET_RIGHT, IC_CARET)
        .color(k.c.text_muted)
        .rotate(if open {
            std::f32::consts::FRAC_PI_2
        } else {
            0.0
        })
        .motion(moves(k).fast())
        .a11y_hidden();
    let slot = row().size(IC_SM, IC_SM).center().child(caret);
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            text(title.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate(),
        )
        .children(first.map(|f| text(f).font(k.ty.small).color(k.c.text_muted).truncate()));
    let line = row()
        .w_full()
        .min_h(ROW_TWO)
        .gap(SP_3)
        .px(SP_4)
        .py(SP_2)
        .items_center()
        .radius(RAD_MD)
        .fill(k.c.bg_base)
        .role("button")
        .label(title)
        .expanded(open)
        .focusable(true)
        .press_on_return();
    let line = k.focus_ring(line, 2.0, -2.0);
    let line = k.overlay_state(line, rune_kit::State::default(), false, true);
    pressable(key, line.child(slot).child(words))
}

/// The box its names scroll in. `names` are virtual rows as high as a [`ROW_LIST`].
pub fn names(k: &Kit, key: &str, count: usize, names: El) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .h(NAMES_H.min(count as f32 * ROW_LIST + SP_2 * 2.0))
        .py(SP_2)
        .radius(RAD_MD)
        .fill(k.c.bg_base)
        .scroll(ScrollSpec::default())
        .child(names)
}

pub fn name(k: &Kit, said: String) -> El {
    let words = text(said).font(k.ty.small).color(k.c.text_base).truncate();
    row()
        .w_full()
        .h(ROW_LIST)
        .px(SP_4)
        .items_center()
        .child(words)
}

/// Words over the buttons, in their own line on a phone.
pub fn foot(k: &Kit, said: Option<String>, acts: Vec<El>) -> El {
    let said = said.map(|s| text(s).font(k.ty.small).color(k.c.text_muted).wrap());
    if width(k) == Width::Compact {
        let acts = acts.into_iter().map(El::w_full);
        return col().w_full().gap(SP_2).children(said).children(acts);
    }
    let said = said.map(|s| s.grow(1.0).shrink().min_w(0.0));
    row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .justify_end()
        .children(said)
        .children(acts)
}
