//! What happened, day by day, along a line (MOE-1548).

use rune::{El, col, el, row, text};
use rune_kit::Kit;

use crate::beside::pick;
use crate::board::chip;
use crate::button::pressable;
use crate::containers::{ListRow, list_row};
use crate::controls::Tone;
use crate::nav::{Width, bar_h, width};
use crate::values::{DOT, HOUR_W, LEAD_SM, LINE, RAD_MD, SP_1, SP_2, SP_3, guest};

/// As high as the word for what kind of thing it is.
const HEAD_H: f32 = LEAD_SM + SP_1;

/// What the diary is narrowed to, one under the other with its name over it, or in a line that scrolls to the side where there is no room.
pub fn choices(k: &Kit, key: &str, name: String, all: Vec<El>) -> El {
    let group = |e: El| e.key(key.to_string()).role("group").label(name.clone());
    if width(k) == Width::Compact {
        let line = row().gap(SP_1).items_center().children(all);
        return group(row()).w_full().min_w(0.0).scroll_x().child(line);
    }
    let head = text(name.clone()).font(k.ty.small).color(k.c.text_faint);
    let head = row().px(SP_3).py(SP_1).child(head);
    group(col()).w_full().child(head).children(all)
}

/// One of them, with how many there are. `who`: it is somebody, of this colour. Add `on_press` to what this returns.
pub fn choice(k: &Kit, key: &str, name: String, n: usize, who: Option<u8>, on: bool) -> El {
    if width(k) == Width::Compact {
        return pick(k, key.to_string(), format!("{name} {n}"), on);
    }
    let look = ListRow {
        title: name,
        selected: on,
        dot: who.map(guest),
        ..ListRow::default()
    };
    let n = text(n.to_string()).font(k.ty.small);
    list_row(k, "diary", key, look).child(n.color(k.c.text_faint).nowrap())
}

/// One thing that happened.
pub struct Moment {
    /// `None`: only the day is known.
    pub hour: Option<String>,
    /// Who did it, and the number of their colour.
    pub who: Option<(String, u8)>,
    pub kind: (String, Tone),
    pub title: String,
    /// More about it. Empty: nothing was said.
    pub said: String,
}

/// The name of a day and how much happened on it. It stays on top while the day is read.
pub fn day(k: &Kit, key: &str, name: String, n: String) -> El {
    row()
        .key(key.to_string())
        .role("heading")
        .label(name.clone())
        .w_full()
        .px(SP_2)
        .py(SP_2)
        .gap(SP_2)
        .items_center()
        .fill(k.c.bg_base)
        .sticky_top(bar_h(k))
        .child(text(name).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(n).font(k.ty.small).color(k.c.text_faint))
}

/// One thing of a day. Add `on_press` to what this returns.
pub fn moment(k: &Kit, key: &str, m: Moment) -> El {
    let phone = width(k) == Width::Compact;
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink);
    let hour = small(m.hour.clone().unwrap_or_default(), k.c.text_faint).nowrap();
    let (beside, over) = if phone {
        (None, m.hour.map(|_| hour))
    } else {
        let hour = row().w(HOUR_W).h(HEAD_H).items_center().child(hour);
        (Some(hour), None)
    };
    let ink = m.who.as_ref().map_or(k.c.icon_muted, |w| guest(w.1));
    let dot = el().size(DOT, DOT).radius(DOT / 2.0).fill(ink);
    let dot = row().h(HEAD_H).items_center().child(dot);
    // The line goes from one dot to the next, so it is as high as what is beside it.
    let from = SP_2 + if phone { 0.0 } else { HOUR_W + SP_3 };
    let line = el()
        .pin(Some(from + (DOT - LINE) / 2.0), Some(0.0), None, Some(0.0))
        .w(LINE)
        .fill(k.c.border_muted);
    let who = m.who.map(|(name, _)| {
        let name = text(name).font(k.ty.small_medium).color(k.c.text_base);
        name.truncate().shrink()
    });
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .children(who)
        .child(chip(k, None, m.kind.0, m.kind.1))
        .children(over.map(|hour| row().grow(1.0).justify_end().child(hour)));
    let said = (!m.said.is_empty()).then(|| {
        let said = small(m.said, k.c.text_muted).wrap().wrap_anywhere();
        said.max_lines(3).w_full()
    });
    let title = text(m.title.clone()).font(k.ty.ui).color(k.c.text_base);
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(SP_1)
        .child(head)
        .child(title.wrap().w_full())
        .children(said);
    let look = row()
        .w_full()
        .px(SP_2)
        .py(SP_2)
        .gap(SP_3)
        .items_start()
        .radius(RAD_MD)
        .hover_fill(k.c.hover)
        .role("button")
        .label(m.title)
        .focusable(true)
        .press_on_return()
        .child(line.a11y_hidden())
        .children(beside)
        .child(dot.a11y_hidden())
        .child(words);
    pressable(key, k.focus_ring_state(look, 2.0, -2.0, false))
}
