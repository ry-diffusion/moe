//! Conversations side by side in a wide window: each on a sheet of its own, with the window's colour between them. The active one has a line
//! around it and its tools in its head; the others have their name, how they are, and the way to close them.

use rune::{El, col, el, row, text};
use rune_kit::{Kit, SplitAxis, SplitPane};

use crate::button::pressable;
use crate::controls::Tone;
use crate::floating::toolbar;
use crate::motion::fade;
use crate::nav::bar_h;
use crate::values::{
    COLUMN_MIN, DOT, LANDS_W, LANE_W, LINE, RAD_LG, ROW_LIST, SHEET_GAP, SP_1, SP_2, SP_3,
    SPLIT_HIT, roles,
};

/// What the row of the ones that wait for room takes of the height.
pub const WAITING_H: f32 = ROW_LIST + SHEET_GAP;

/// What a new one, and each of them when they are made equal, takes of the width.
pub const EVEN: f32 = 1.0;

/// The side of a column a row was carried to, from where it is over it, 0 at the left and 1 at the right. In the middle it is at no side.
pub fn side(at: f32) -> Option<bool> {
    match at {
        at if at <= 0.25 => Some(false),
        at if at >= 0.75 => Some(true),
        _ => None,
    }
}

/// How many columns are not too narrow to be read in this width, of `most`. One always is.
pub fn fits(wide: f32, most: usize) -> usize {
    let room = |n: &usize| (1..*n).fold(COLUMN_MIN, |w, _| w + SHEET_GAP + COLUMN_MIN) <= wide;
    (1..=most).take_while(room).count().max(1)
}

/// The width the columns share between them in a page of this width.
pub fn inside(alone: bool, wide: f32) -> f32 {
    wide - SHEET_GAP - if alone { SHEET_GAP } else { 0.0 }
}

/// The place of the page, for what has sheets of its own. `alone`: there is nothing at its left.
pub fn spread(alone: bool, columns: El) -> El {
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .py(SHEET_GAP)
        .pr(SHEET_GAP)
        .pl(if alone { SHEET_GAP } else { 0.0 })
        .child(
            row()
                .key("columns")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(columns),
        )
}

/// The ones that have no room, over the ones that do: `first` is what the window keeps at its corner, and `last` the way to one more.
pub fn waiting(first: Option<El>, tabs: Vec<El>, last: Option<El>) -> El {
    row()
        .key("tabs-waiting")
        .w_full()
        .h(ROW_LIST)
        .mb(SHEET_GAP)
        .gap(SP_2)
        .items_center()
        .children(first)
        .children(tabs)
        .children(last)
}

/// One of them: of which project it is, its name, and a yellow dot when somebody waits for the person in it. Add `on_press`.
pub fn waiting_tab(
    k: &Kit,
    key: &str,
    logo: Option<El>,
    name: String,
    waits: Option<String>,
) -> El {
    let said = match &waits {
        Some(why) => format!("{name}, {why}"),
        None => name.clone(),
    };
    let words = text(name).font(k.ty.small_medium).color(k.c.text_muted);
    let dot = waits.map(|_| {
        el().size(DOT, DOT)
            .radius(DOT / 2.0)
            .fill(k.c.warning.fg)
            .a11y_hidden()
    });
    let look = row()
        .h(ROW_LIST)
        .min_w(0.0)
        .max_w(LANE_W)
        .shrink()
        .px(SP_3)
        .gap(SP_2)
        .items_center()
        .radius(ROW_LIST / 2.0)
        .fill(k.c.bg_base)
        .hover_fill(k.c.layer_02)
        .role("button")
        .label(said)
        .focusable(true)
        .press_on_return()
        .children(logo)
        .child(words.truncate().shrink().min_w(0.0))
        .children(dot);
    pressable(key, k.focus_ring(look, LINE, 0.0))
}

/// The edge of a conversation where what is carried would open beside it, the right one with `true`.
pub fn lands(k: &Kit, right: bool) -> El {
    let (left, right) = if right {
        (None, Some(0.0))
    } else {
        (Some(0.0), None)
    };
    el().key("lands")
        .pin(left, Some(0.0), right, Some(0.0))
        .w(LANDS_W)
        .fill(roles(k).primary_container)
        .border(LINE, k.c.text_accent)
        .a11y_hidden()
}

/// One of them. `waits`: for the person. `lands`: what is carried would open at this edge of it, the right one with `true`.
pub fn column(
    k: &Kit,
    (key, name): (String, String),
    (active, waits): (bool, bool),
    lands: Option<bool>,
    page: El,
) -> El {
    let round = || {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(RAD_LG)
            .a11y_hidden()
    };
    // The colour of the app is of what runs inside, and yellow is of what waits for the person: the active one is told by a line with neither.
    let waits = waits.then(|| round().key("waits").border(LINE, k.c.warning.fg));
    let line = active.then(|| round().key("active").border(LINE + LINE, k.c.text_muted));
    let lands = lands.map(|right| self::lands(k, right));
    row()
        .key(key)
        .role("group")
        .label(name)
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .radius(RAD_LG)
        .clip_rounded(RAD_LG)
        .fill(k.c.bg_base)
        .transition(fade())
        .child(page)
        .children(lands)
        .children(waits.filter(|_| !active))
        .children(line)
}

/// Two with a line between them that is dragged, or moved with the arrows; a double press on it, or Return, makes all of them equal. `first` is
/// the share of the first, and `after` how many there are after it.
pub fn line<S: 'static>(
    k: &Kit,
    key: String,
    share: f32,
    (first, rest): (El, El),
    after: usize,
    label: String,
    moved: impl Fn(&mut S, f32) + 'static,
    even: impl Fn(&mut S) + 'static,
) -> El {
    let least = (1..after).fold(COLUMN_MIN, |w, _| w + SHEET_GAP + COLUMN_MIN);
    SplitPane::new(SplitAxis::Horizontal, share, first, rest)
        .key(key)
        .min_sizes(COLUMN_MIN, least)
        .divider_width(SHEET_GAP)
        .handle_size(SPLIT_HIT)
        // The sheets say where one ends; the line comes with the pointer.
        .divider_color(k.c.border_muted.alpha(0.0))
        .label(label)
        .tab_stop(true)
        .on_change(moved)
        .on_double_press(even)
        .build(k)
}

/// The top of one that is not active, in the place and with the pieces of the bar of the active one.
pub fn head(k: &Kit, named: String, said: Vec<El>, ends: Option<El>) -> El {
    let said = row()
        .min_w(0.0)
        .shrink()
        .px(SP_3)
        .gap(SP_2)
        .items_center()
        .children(said);
    let said = toolbar(k, "column-name", named, vec![said])
        .min_w(0.0)
        .shrink();
    row()
        .key("column-head")
        .w_full()
        .h(bar_h(k))
        .gap(SP_2)
        .px(SP_2)
        .items_center()
        .child(row().grow(1.0).min_w(0.0).child(said))
        .children(ends)
}

/// How one is, in words on the colour of it: what waits for the person is the one that is found without reading.
pub fn state(k: &Kit, tone: Tone, words: String) -> El {
    let (ground, ink) = match tone {
        Tone::Warning => (k.c.warning.bg, k.c.warning.fg),
        Tone::Success => (k.c.success.bg, k.c.success.fg),
        Tone::Danger => (k.c.danger.bg, k.c.danger.fg),
        _ => (
            roles(k).secondary_container,
            roles(k).on_secondary_container,
        ),
    };
    let words = text(words).font(k.ty.small).color(ink).nowrap();
    row()
        .key("column-state")
        .role("status")
        .px(SP_2)
        .py(SP_1 / 2.0)
        .radius(RAD_LG)
        .fill(ground)
        .child(words)
}
