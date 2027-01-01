//! What is inside the panes of card MOE-1221: the lines of the manager (`moe-ui`, `taskmgr.rs`), the frames of a design (`design.rs`), the
//! screen of a plugin (`plugin.rs`) and the bar of the browser (`browser.rs`). The caller brings the words and what a press does.

use rune::{
    Align, Color, El, Icon, Image, NativeView, ScrollSpec, SurfaceFit, col, el, icon, row, text,
};
use rune_kit::{Kit, State};

use crate::button::pressable;
use crate::check::CUT;
use crate::composer;
use crate::icons;
use crate::motion::moves;
use crate::talk::{code as talk_code, ink_icon, opened, scroll_box};
use crate::tree::{caret, off_hover, on_hover};
use crate::values::{
    ADDRESS_W, BAR, BAR_MIN, COMMENT_W, DOT, GLYPH_LG, GLYPH_MD, GUEST_INK, HOT_FILL, IC_CARET,
    IC_MD, IC_SM, INDENT, LEAD_HEAD, LEAD_TITLE, LINE, NOTICE_H, PIN_LINE, POINTER, RAD_LG, RAD_MD,
    RAD_ROW, RAD_SM, ROW_LIST, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, SP_5, STAGE_REST, STAGE_ROOM,
    STANDS_W, STAT_W, THUMB_H, THUMB_SHAPE, THUMB_W, TXT_HEAD, TXT_TITLE, USE_CPU_W, USE_DISK_W,
    USE_MEM_W, WHOLE_H, guest, roles,
};

/// What is inside a pane, which scrolls on its own.
pub fn scrolls(key: &str, inside: El) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(inside)
}

/// The lines of a list, off the edges of the pane.
pub fn lines(all: Vec<El>) -> El {
    col().w_full().padding(SP_2).children(all)
}

/// A short talk that stays at its end, and the box under it.
pub fn talk(key: String, said: El, under: El) -> El {
    let said = col()
        .key(key)
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .pt(SP_3)
        .scroll(ScrollSpec::stick_bottom())
        .child(said);
    let under = row().w_full().padding(SP_3).child(under);
    col().w_full().h_full().min_h(0.0).child(said).child(under)
}

/// A box to write in, with its button.
pub fn box_of(k: &Kit, key: &str, many: bool, field: El, send: El) -> El {
    composer::frame(k, false, None, many, None, None, field, vec![send]).key(key.to_string())
}

/// A small line that explains.
pub fn note(k: &Kit, said: String) -> El {
    let said = text(said).font(k.ty.text_small).color(k.c.text_faint);
    row().w_full().px(SP_4).pb(SP_2).child(said.wrap().w_full())
}

/// The name of a part of a pane, and what can be done to it.
pub fn part(k: &Kit, name: String, ends: impl IntoIterator<Item = El>) -> El {
    let name = text(name).font(k.ty.ui_medium).color(k.c.text_base);
    row()
        .w_full()
        .min_h(ROW_LIST)
        .px(SP_4)
        .pt(SP_3)
        .gap(SP_1)
        .items_center()
        .child(name.truncate().grow(1.0).shrink())
        .children(ends)
}

// ---- the manager ----

/// The columns of the manager, after the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Cpu,
    Mem,
    Disk,
}

impl Column {
    fn wide(self) -> f32 {
        match self {
            Column::Cpu => USE_CPU_W,
            Column::Mem => USE_MEM_W,
            Column::Disk => USE_DISK_W,
        }
    }
}

pub struct Cell {
    pub of: Column,
    pub said: String,
    /// Its part of the whole, drawn under it.
    pub share: Option<f32>,
}

/// A line of the manager.
#[derive(Default)]
pub struct UseRow {
    pub name: String,
    /// `Some`: a press opens it, and it is open.
    pub open: Option<bool>,
    /// How far in it is.
    pub depth: usize,
    /// It uses too much.
    pub hot: bool,
    /// The totals, and what a process is under.
    pub strong: bool,
    pub small: bool,
    pub cells: Vec<Cell>,
    /// All there is to say of it, under the pointer.
    pub help: Option<String>,
    /// What is done to it: it takes the place of the last column while the pointer or the keyboard is on the line.
    pub ends: Vec<El>,
}

pub fn use_row(k: &Kit, key: String, r: UseRow) -> El {
    let (font, ink) = match (r.strong, r.small) {
        (true, _) => (k.ty.ui_medium, k.c.text_base),
        (_, true) => (k.ty.small, k.c.text_faint),
        _ => (k.ty.ui, k.c.text_base),
    };
    let number = if r.hot { k.c.danger.fg } else { k.c.text_muted };
    let number = if r.strong || r.small { ink } else { number };
    let mark = r.open.map(|open| caret(k, !open));
    let mark = row().w(IC_CARET).children(mark);
    let name = text(r.name.clone()).font(font).color(ink).truncate();
    let name = row()
        .trace_name(CUT)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(name);
    let last = r.cells.len().saturating_sub(1);
    let acts = !r.ends.is_empty();
    let cells = r.cells.into_iter().enumerate().map(|(n, c)| {
        let said = text(c.said).font(font).color(number);
        let bar = c.share.map(|share| {
            let full = el()
                .h(BAR)
                .radius(BAR / 2.0)
                .fill(number)
                .w_frac(share.clamp(0.0, 1.0));
            let track = row()
                .w_full()
                .h(BAR)
                .radius(BAR / 2.0)
                .fill(k.c.border_muted);
            track.child(full)
        });
        let cell = col().w(c.of.wide()).items_end().child(said).children(bar);
        // The buttons are over it then.
        if n == last && acts {
            off_hover(cell)
        } else {
            cell
        }
    });
    let ends = acts.then(|| {
        let ends = row().gap(SP_1).items_center().children(r.ends);
        on_hover(ends.pin(None, Some(0.0), Some(SP_2), Some(0.0)))
    });
    let line = row()
        .w_full()
        .h(if r.small { GLYPH_LG } else { ROW_LIST })
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_ROW)
        .hover_group();
    let line = if r.hot {
        line.fill(k.c.danger.fg.alpha(HOT_FILL))
    } else {
        line
    };
    let line = match r.open {
        Some(open) => {
            let line = line
                .role("treeitem")
                .label(r.name)
                .expanded(open)
                .focusable(true)
                .press_on_return();
            k.overlay_state(
                k.focus_ring_state(line, 2.0, -2.0, false),
                State::Rest,
                false,
                true,
            )
        }
        None => line,
    };
    let line = match r.help {
        Some(help) => line.help(help),
        None => line,
    };
    let inset = el().w(INDENT * f32::from(u8::try_from(r.depth.min(4)).unwrap_or(4)));
    let line = line.child(inset).child(mark).child(name);
    pressable(&key, line.children(cells).children(ends))
}

/// The names of the columns. Each is a button that sorts, and `on` is the one that does, with the largest first when `Some(true)`.
pub fn sorts(k: &Kit, key: &str, name: String, of: Option<Column>, on: Option<bool>) -> El {
    let ink = if on.is_some() {
        k.c.text_base
    } else {
        k.c.text_muted
    };
    let mark = on.map(|down| {
        let is = if down {
            &crate::icons::CARET_DOWN
        } else {
            &crate::icons::CARET_UP
        };
        icon(is, IC_CARET).color(ink).a11y_hidden()
    });
    let words = text(name.clone()).font(k.ty.small).color(ink);
    let look = row()
        .h(SP_5)
        .gap(SP_1)
        .items_center()
        .role("button")
        .label(name)
        .a11y_selected(on.is_some())
        .focusable(true)
        .press_on_return()
        .child(words)
        .children(mark);
    let look = match of {
        Some(of) => look.w(of.wide()).justify_end(),
        None => look.grow(1.0).shrink().pl(IC_CARET + SP_2),
    };
    pressable(key, k.focus_ring_state(look, 2.0, -2.0, false))
}

pub fn heads(k: &Kit, all: Vec<El>) -> El {
    row()
        .w_full()
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .border_sides([0.0, 0.0, LINE, 0.0], k.c.border_muted)
        .children(all)
}

/// Bytes, to be put in order or drawn as a share.
#[expect(clippy::cast_precision_loss, reason = "only compared and drawn")]
pub fn size(bytes: u64) -> f64 {
    bytes as f64
}

/// A value as a share of the whole: at least a hairline when there is any.
pub fn share(value: f64, total: f64) -> f32 {
    if value <= 0.0 || total <= 0.0 {
        return 0.0;
    }
    #[expect(clippy::cast_possible_truncation, reason = "a share is small")]
    let share = (value / total) as f32;
    share.clamp(BAR_MIN, 1.0)
}

// ---- a bar of buttons over what a pane shows ----

pub fn bar(key: &str, all: Vec<El>) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .min_h(ROW_MAIN)
        .px(SP_2)
        .py(SP_1)
        .gap(SP_2)
        .items_center()
        .flex_wrap()
        .children(all)
}

/// A field of that bar, over the room the buttons leave: a filled pill, as the search is.
pub fn typed(k: &Kit, key: String, field: El) -> El {
    row()
        .key(key)
        .min_w(ADDRESS_W)
        .h(ROW_MAIN)
        .grow(1.0)
        .shrink()
        .items_center()
        .radius(ROW_MAIN / 2.0)
        .fill(roles(k).container_highest)
        .child(field.w_full())
}

/// Pushes what comes after it to the end.
pub fn space() -> El {
    el().grow(1.0)
}

/// One of a few, side by side: a document, a page, a mode of a plugin. Add `on_press` to what this returns.
pub fn pick(k: &Kit, key: String, name: String, on: bool) -> El {
    let ink = if on {
        roles(k).on_secondary_container
    } else {
        k.c.text_muted
    };
    let look = row()
        .h(ROW_LIST)
        .px(SP_3)
        .items_center()
        .radius(ROW_LIST / 2.0)
        .role("button")
        .label(name.clone())
        .a11y_selected(on)
        .focusable(true)
        .press_on_return()
        .child(text(name).font(k.ty.ui).color(ink).truncate());
    let look = if on {
        look.fill(roles(k).secondary_container)
    } else {
        look.hover_fill(k.c.hover)
    };
    pressable(&key, k.focus_ring_state(look, 2.0, -2.0, false))
}

/// How much of a page on its way is here, in a line under the bar. Its room is always there, so the page never jumps.
pub fn goes(k: &Kit, name: String, done: Option<f32>) -> El {
    let line = done.map(|done| {
        el().key("web-line")
            .role("progressbar")
            .label(name)
            .h_full()
            .w_frac(done.clamp(GOES_LEAST, 1.0))
            .radius(SP_1 / 4.0)
            .fill(k.c.text_accent)
            .motion(moves(k).base())
    });
    row().w_full().h(SP_1 / 2.0).px(SP_2).children(line)
}

/// Of the line, so that a page that has just been asked for is seen on its way.
const GOES_LEAST: f32 = 0.06;

/// The page of a web view the program keeps, over all the room there is.
pub fn page(slot: &NativeView) -> El {
    framed_page(el().w_full().h_full().native_view(slot))
}

/// The place of a page under its bar, with `page` filling it.
pub fn framed_page(page: El) -> El {
    el().w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .px(SP_1)
        .pb(SP_1)
        .child(page)
}

/// A live view (ADR 0197): its last picture, whole, as large as its place.
pub fn live(image: Option<&Image>) -> El {
    let shown = el().w_full().h_full().min_h(0.0);
    match image {
        Some(i) => shown.pixels_fit(i.pixels(), SurfaceFit::Fit),
        None => shown,
    }
}

/// A view in the list of them: its last picture, small, at the start of its row.
pub fn small_view(k: &Kit, image: Option<&Image>, row_of: El) -> El {
    let picture = el()
        .w(THUMB_W)
        .h(THUMB_H)
        .radius(RAD_SM)
        .clip_rounded(RAD_SM)
        .fill(k.c.layer_02)
        .children(image.map(|i| {
            el().w(THUMB_W)
                .h(THUMB_H)
                .pixels_fit(i.pixels(), SurfaceFit::Fit)
                .a11y_hidden()
        }));
    row()
        .w_full()
        .items_center()
        .gap(SP_2)
        .px(SP_2)
        .child(picture)
        .child(row_of.grow(1.0).shrink())
}

/// Where a point of a room is in a page drawn whole in its middle, in the page's own points.
pub fn fitted(room: (u32, u32), page: (u16, u16), at: (f32, f32)) -> (f32, f32) {
    let (w, h) = (f32::from(page.0), f32::from(page.1));
    let (wide, high) = (room.0 as f32, room.1 as f32);
    let by = (wide / w).min(high / h);
    if !by.is_finite() || by <= 0.0 {
        return at;
    }
    (
        (at.0 - (wide - w * by) / 2.0) / by,
        (at.1 - (high - h * by) / 2.0) / by,
    )
}

/// The other way: where a point of the page is in the room.
pub fn placed(room: (u32, u32), page: (u16, u16), at: (f32, f32)) -> (f32, f32) {
    let zero = fitted(room, page, (0.0, 0.0));
    let one = fitted(room, page, (1.0, 1.0));
    let by = 1.0 / (one.0 - zero.0);
    ((at.0 - zero.0) * by, (at.1 - zero.1) * by)
}

/// Where somebody else points in a view, with their name. `at` is in the room of the page.
pub fn pointer(k: &Kit, n: u8, name: String, at: (f32, f32)) -> El {
    let colour = guest(n);
    let name = text(name)
        .font(k.ty.small)
        .color(Color::srgb(GUEST_INK))
        .nowrap();
    let name = row()
        .absolute(POINTER * 0.7, POINTER * 0.8)
        .px(SP_2)
        .radius(RAD_MD)
        .fill(colour)
        .child(name);
    el().absolute(at.0, at.1)
        .size(POINTER, POINTER)
        .child(icon(&icons::CURSOR_FILL, POINTER).color(colour))
        .child(name)
        .key(format!("view-point-{n}"))
        .inert()
        .a11y_hidden()
}

/// A line for each who is in a view, in their colour.
pub fn guests(k: &Kit, all: impl IntoIterator<Item = (u8, String)>) -> El {
    let one = |(n, name): (u8, String)| {
        let dot = el().size(DOT, DOT).radius(DOT / 2.0).fill(guest(n));
        let name = text(name).font(k.ty.ui).color(k.c.text_base).truncate();
        row()
            .w_full()
            .items_center()
            .gap(SP_2)
            .child(dot)
            .child(name)
    };
    col().w_full().gap(SP_1).children(all.into_iter().map(one))
}

/// A link to be read and given to somebody, on lines of its own.
pub fn address(k: &Kit, link: String) -> El {
    let said = text(link)
        .font(k.ty.mono)
        .color(k.c.text_base)
        .wrap()
        .wrap_anywhere()
        .w_full();
    row()
        .w_full()
        .px(SP_3)
        .py(SP_3)
        .radius(RAD_MD)
        .fill(k.c.layer_03)
        .child(said)
}

// ---- a design ----

/// A frame in the grid, `high` tall and as wide as its shape asks. Add `on_press` to what this returns.
pub fn frame(
    k: &Kit,
    key: String,
    shot: Option<&Image>,
    (w, h): (f64, f64),
    high: f32,
    name: String,
    notes: usize,
) -> El {
    #[expect(clippy::cast_possible_truncation, reason = "a share is small")]
    let shape = if w > 0.0 && h > 0.0 {
        (w / h) as f32
    } else {
        1.0
    };
    let wide = high * shape.clamp(THUMB_SHAPE.0, THUMB_SHAPE.1);
    let count = (notes > 0).then(|| {
        let n = text(notes.to_string())
            .font(k.ty.small)
            .color(k.c.submit_fg);
        row()
            .pin(Some(SP_1), Some(SP_1), None, None)
            .min_w(GLYPH_MD)
            .h(GLYPH_MD)
            .px(SP_1)
            .justify_center()
            .items_center()
            .radius(GLYPH_MD / 2.0)
            .fill(k.c.bg_accent)
            .child(n)
    });
    let picture = el()
        .w(wide)
        .h(high)
        .radius(RAD_SM)
        .clip_rounded(RAD_SM)
        .fill(k.c.layer_02)
        .border(LINE, k.c.border_base)
        .children(shot.map(|i| {
            el().w(wide)
                .h(high)
                .pixels_fit(i.pixels(), SurfaceFit::Fit)
                .a11y_hidden()
        }))
        .children(count);
    let words = text(name.clone())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .truncate();
    let look = col()
        .w(wide)
        .gap(SP_1)
        .radius(RAD_SM)
        .role("button")
        .label(name)
        .focusable(true)
        .press_on_return()
        .child(picture)
        .child(words);
    pressable(&key, k.focus_ring_state(look, 2.0, 2.0, false))
}

/// The frames, as many beside each other as there is room for.
pub fn frames(all: Vec<El>) -> El {
    row()
        .w_full()
        .flex_wrap()
        .padding(SP_3)
        .gap(SP_3)
        .children(all)
}

/// A frame shown large: `over` is what is drawn on it, by the share of it each has.
pub fn stage(k: &Kit, shot: Option<&Image>, (w, h): (f32, f32), over: Vec<El>) -> El {
    el().w(w)
        .h(h)
        .fill(k.c.layer_02)
        .children(shot.map(|i| {
            el().w(w)
                .h(h)
                .pixels_fit(i.pixels(), SurfaceFit::Fit)
                .a11y_hidden()
        }))
        .children(over)
}

/// The room a frame has when it is large, in a window of this size.
pub fn stage_room(window: (f32, f32)) -> (f32, f32) {
    (
        window.0 * STAGE_ROOM.0 - 2.0 * SP_4,
        (window.1 * STAGE_ROOM.1).min(window.1 - STAGE_REST),
    )
}

/// If `x` is past the middle of something this wide.
pub fn past_middle(x: f32, wide: f32) -> bool {
    x > wide / 2.0
}

/// How wide the dialog with that room in it is.
pub fn stage_w(window: (f32, f32)) -> f32 {
    window.0 * STAGE_ROOM.0
}

/// The room, with the frame in its middle or, larger than it, moved by the wheel. What is said of a place of it is over one end: the left one
/// with `Some((_, true))`.
pub fn stage_view(k: &Kit, (w, h): (f32, f32), stage: El, said: Option<(El, bool)>) -> El {
    let inside = row()
        .min_w(w)
        .min_h(h)
        .justify_center()
        .items_center()
        .child(stage);
    let view = el()
        .key("frame-view")
        .w(w)
        .h(h)
        .radius(RAD_MD)
        .clip_rounded(RAD_MD)
        .fill(k.c.layer_01)
        .scroll_xy()
        .child(inside);
    let said = said.map(|(said, left)| {
        let (l, r) = if left {
            (Some(SP_2), None)
        } else {
            (None, Some(SP_2))
        };
        col()
            .key("frame-said")
            .pin(Some(SP_2), r, None, l)
            .w(COMMENT_W.min(w - 2.0 * SP_2))
            .max_h(h - 2.0 * SP_2)
            .scroll(ScrollSpec::default())
            .child(said)
    });
    el().w(w).h(h).child(view).children(said)
}

/// What can be done with it, in a line under it.
pub fn under(all: Vec<El>) -> El {
    buttons(all).justify_end().pt(SP_3)
}

/// The words at the start of that line, which has room for one.
pub fn said(k: &Kit, said: String) -> El {
    text(said)
        .font(k.ty.small)
        .color(k.c.text_muted)
        .truncate()
        .trace_name(CUT)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
}

/// A question and its options, kept together.
pub fn choice(all: Vec<El>) -> El {
    col()
        .w_full()
        .py(SP_2)
        .gap(SP_1)
        .role("radiogroup")
        .children(all)
}

/// One of them: in as many lines as it takes, with what is said of it under it. Add `on_press` to what this returns while it can be picked.
pub fn option(k: &Kit, key: &str, name: String, said: Option<String>, on: bool) -> El {
    let ring = if on { k.c.text_accent } else { k.c.icon_muted };
    let dot = on.then(|| el().size(DOT, DOT).radius(DOT / 2.0).fill(k.c.text_accent));
    let radio = row().size(IC_MD, IC_MD).radius(IC_MD / 2.0).center();
    let radio = radio.border(LINE * 2.0, ring).children(dot).a11y_hidden();
    let words = text(name.clone()).font(k.ty.ui).color(k.c.text_base).wrap();
    let said = said.map(|said| text(said).font(k.ty.small).color(k.c.text_muted));
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(words)
        .children(said);
    let look = row()
        .w_full()
        .min_h(ROW_MAIN)
        .px(SP_3)
        .py(SP_2)
        .gap(SP_3)
        .items_center()
        .radius(RAD_MD)
        .role("radio")
        .label(name)
        .a11y_selected(on)
        .focusable(true)
        .press_on_return()
        .child(radio)
        .child(words);
    let look = match on {
        true => look.fill(roles(k).container_high),
        false => look.hover_fill(k.c.hover),
    };
    pressable(key, k.focus_ring_state(look, 2.0, -2.0, false))
}

/// How a thing stands, in as many lines as it takes, and after it what can be done about it: under it where both do not fit.
pub fn stands(k: &Kit, said: String, acts: Vec<El>) -> El {
    let said = text(said).font(k.ty.small).color(k.c.text_muted).wrap();
    let acts = row().gap(SP_2).items_center().children(acts);
    row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .flex_wrap()
        .justify_end()
        .child(said.grow(1.0).shrink().min_w(STANDS_W))
        .child(acts)
}

/// The place of a layer on it.
pub fn outline(k: &Kit, [x, y, w, h]: [f32; 4], picked: bool, name: Option<String>) -> El {
    let said = name.map(|n| {
        let n = text(n).font(k.ty.small).color(k.c.submit_fg);
        row().px(SP_1).fill(k.c.bg_accent).child(n)
    });
    el().absolute(x, y)
        .size(w, h)
        .border(if picked { PIN_LINE } else { LINE }, k.c.bg_accent)
        .a11y_hidden()
        .children(said)
}

/// A comment on it, by its number. Add `on_press` to what this returns.
pub fn pin(k: &Kit, key: String, (x, y): (f32, f32), n: usize, said: String, solved: bool) -> El {
    let fill = if solved {
        k.c.text_faint
    } else {
        k.c.bg_accent
    };
    let n = text(n.to_string()).font(k.ty.small).color(k.c.submit_fg);
    let look = row()
        .absolute(x - GLYPH_MD / 2.0, y - GLYPH_MD / 2.0)
        .size(GLYPH_MD, GLYPH_MD)
        .justify_center()
        .items_center()
        .radius(GLYPH_MD / 2.0)
        .fill(fill)
        .border(LINE, k.c.submit_fg)
        .role("button")
        .label(said)
        .focusable(true)
        .press_on_return()
        .child(n);
    pressable(&key, k.focus_ring_state(look, 2.0, 2.0, false))
}

/// Where the new comment goes.
pub fn mark(k: &Kit, (x, y): (f32, f32)) -> El {
    el().absolute(x - DOT, y - DOT)
        .size(2.0 * DOT, 2.0 * DOT)
        .radius(DOT)
        .fill(k.c.bg_accent)
        .border(PIN_LINE, k.c.submit_fg)
        .a11y_hidden()
}

/// What was said in one place of a design, or is about to be.
pub fn thread(k: &Kit, key: String, inside: Vec<El>) -> El {
    col()
        .key(key)
        .w_full()
        .max_w(COMMENT_W)
        .padding(SP_3)
        .gap(SP_2)
        .radius(RAD_MD)
        .fill(k.c.layer_01)
        .border(LINE, k.c.border_base)
        .children(inside)
}

/// Who said it, when, and what. An answer is further in.
pub fn remark(k: &Kit, who: String, when: String, said: String, answer: bool) -> El {
    let head = row()
        .w_full()
        .gap(SP_2)
        .child(
            text(who)
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(text(when).font(k.ty.small).color(k.c.text_faint));
    let said = text(said)
        .font(k.ty.ui)
        .color(k.c.text_base)
        .wrap()
        .w_full();
    let all = col().w_full().gap(SP_1).child(head).child(said);
    if answer { opened(all) } else { all }
}

// ---- the screen of a plugin ----

/// A number with its name.
pub fn stat(k: &Kit, name: String, value: String, sub: Option<String>, ink: Option<Color>) -> El {
    let line = |s: String, font, ink| text(s).font(font).color(ink).wrap().w_full();
    let big = rune::TextStyle::new(TXT_HEAD, 600.0).lh(LEAD_HEAD);
    col()
        .w(STAT_W)
        .grow(1.0)
        .padding(SP_4)
        .gap(SP_1)
        .radius(RAD_LG)
        .fill(roles(k).container_high)
        .child(line(name, k.ty.small, k.c.text_muted))
        .child(line(value, big, ink.unwrap_or(k.c.text_base)))
        .children(sub.map(|s| line(s, k.ty.small, k.c.text_muted)))
}

/// Those numbers beside each other, all as tall as the tallest.
pub fn stats(all: Vec<El>) -> El {
    row().w_full().flex_wrap().gap(SP_2).children(all)
}

/// Something the plugin wants seen, in the colour it gave.
pub fn banner(k: &Kit, title: String, detail: Option<String>, ink: Color, ends: Vec<El>) -> El {
    let line = |s: String, font, ink| text(s).font(font).color(ink).wrap().w_full();
    col()
        .w_full()
        .padding(SP_4)
        .gap(SP_2)
        .radius(RAD_LG)
        .fill(ink.alpha(HOT_FILL))
        .child(line(title, k.ty.ui_medium, ink))
        .children(detail.map(|d| line(d, k.ty.small, k.c.text_base)))
        .children((!ends.is_empty()).then(|| row().flex_wrap().gap(SP_2).children(ends)))
}

/// A few words in the colour the plugin gave.
pub fn badge(k: &Kit, said: String, ink: Color) -> El {
    let said = text(said).font(k.ty.small_medium).color(ink);
    row()
        .px(SP_2)
        .py(SP_1)
        .radius(RAD_MD)
        .fill(ink.alpha(HOT_FILL))
        .child(said)
}

/// Something small beside a name.
pub fn about(k: &Kit, said: String) -> El {
    text(said).font(k.ty.small).color(k.c.text_faint).wrap()
}

pub fn plain(k: &Kit, said: String) -> El {
    let said = text(said).font(k.ty.ui).color(k.c.text_base);
    said.selectable(true)
        .selection_color(k.selection())
        .wrap()
        .w_full()
}

pub fn code(k: &Kit, key: String, fenced: &str) -> El {
    scroll_box(k, key, WHOLE_H, talk_code(k, fenced))
}

/// What a plugin wants seen over the box of the conversation, with its buttons.
pub fn notice(k: &Kit, key: String, said: String, ends: Vec<El>) -> El {
    let said = text(said).font(k.ty.text_small).color(k.c.text_muted);
    row()
        .key(key)
        .w_full()
        .flex_wrap()
        .gap(SP_2)
        .px(SP_3)
        .py(SP_1)
        .items_center()
        .child(ink_icon(&crate::icons::LIGHTNING, k.c.text_faint))
        .child(said.wrap().grow(1.0).shrink().min_w(0.0))
        .children(ends)
}

/// The same for the band of an agent: one line, that a press opens. Add `on_press` to what this returns.
pub fn notice_line(k: &Kit, key: &str, said: String, open: bool) -> El {
    let look = row()
        .w_full()
        .min_h(SP_5)
        .gap(SP_2)
        .px(SP_3)
        .items_center()
        .role("button")
        .label(said.clone())
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .child(ink_icon(&crate::icons::WARNING_CIRCLE, k.c.text_faint))
        .child(
            text(said)
                .font(k.ty.text_small)
                .color(k.c.text_muted)
                .truncate()
                .trace_name(CUT)
                .min_w(0.0)
                .shrink(),
        )
        .child(caret(k, !open));
    pressable(key, k.focus_ring_state(look, 2.0, -2.0, false))
}

/// All it says, under that line.
pub fn notice_whole(k: &Kit, lines: Vec<String>, ends: Vec<El>) -> El {
    let line = |s: String| {
        let said = text(s).font(k.ty.text_small).color(k.c.text_muted);
        said.wrap().w_full()
    };
    let inside = col()
        .w_full()
        .gap(SP_1)
        .children(lines.into_iter().map(line))
        .children((!ends.is_empty()).then(|| buttons(ends)));
    let inside = col()
        .key("agent-band-whole")
        .w_full()
        .max_h(NOTICE_H)
        .scroll(ScrollSpec::default())
        .child(opened(inside));
    col().w_full().px(SP_3).pb(SP_1).child(inside)
}

/// What a press on a line does to it.
pub type Pressed = Box<dyn FnOnce(El) -> El>;

/// A line of a list of a plugin.
#[derive(Default)]
pub struct Thing {
    pub title: String,
    pub under: Option<String>,
    pub about: Option<String>,
    pub dot: Option<Color>,
    pub badge: Option<El>,
    pub selected: bool,
    pub press: Option<Pressed>,
    pub ends: Vec<El>,
}

pub fn thing(k: &Kit, key: &str, t: Thing) -> El {
    let faint = |s: String| text(s).font(k.ty.small).color(k.c.text_muted).wrap();
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            text(t.title.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .w_full(),
        )
        .children(t.under.map(|u| faint(u).w_full()));
    let dot = t
        .dot
        .map(|c| el().size(DOT, DOT).radius(DOT / 2.0).fill(c).a11y_hidden());
    let look = row()
        .w_full()
        .min_h(ROW_MAIN)
        .px(SP_3)
        .py(SP_2)
        .gap(SP_3)
        .items_center()
        .radius(RAD_MD);
    let look = look.fill(if t.selected {
        roles(k).secondary_container
    } else {
        roles(k).container_high
    });
    let look = look
        .children(dot)
        .child(words)
        .children(t.badge)
        .children(t.about.map(faint));
    let look = if let Some(press) = t.press {
        let look = look
            .role("button")
            .label(t.title)
            .focusable(true)
            .press_on_return()
            .hover_fill(k.c.hover);
        press(pressable(key, k.focus_ring_state(look, 2.0, -2.0, false)))
    } else {
        look.key(key.to_string())
    };
    row()
        .w_full()
        .gap(SP_1)
        .items_center()
        .child(look.grow(1.0).shrink())
        .children(t.ends)
}

/// Names and values, one under the other.
pub fn facts(k: &Kit, all: Vec<(String, String, bool)>) -> El {
    let one = |(name, value, mono): (String, String, bool)| {
        let font = if mono { k.ty.mono } else { k.ty.ui };
        row()
            .w_full()
            .gap(SP_3)
            .child(
                text(name)
                    .font(k.ty.ui)
                    .color(k.c.text_faint)
                    .w(STAT_W)
                    .wrap(),
            )
            .child(
                text(value)
                    .font(font)
                    .color(k.c.text_base)
                    .selectable(true)
                    .selection_color(k.selection())
                    .wrap()
                    .grow(1.0)
                    .shrink(),
            )
    };
    col().w_full().gap(SP_1).children(all.into_iter().map(one))
}

/// The lines of a list, close to each other: they are one thing.
pub fn things(all: Vec<El>) -> El {
    col().w_full().gap(SP_1 / 2.0).children(all)
}

/// The name of what a pane shows, with what is said of it, its state and what is done to it.
pub fn top(k: &Kit, name: String, under: Vec<String>, badge: Option<El>, acts: Vec<El>) -> El {
    let name = text(name)
        .font(rune::TextStyle::new(TXT_TITLE, 600.0).lh(LEAD_TITLE))
        .color(k.c.text_base);
    let under = under.into_iter().map(|said| {
        let said = text(said).font(k.ty.ui).color(k.c.text_muted);
        said.wrap().w_full()
    });
    let words = col().grow(1.0).shrink().min_w(0.0);
    let words = words.child(name.wrap().w_full()).children(under);
    let head = row().w_full().gap(SP_3).items_center();
    let head = head.child(words).children(badge);
    let acts = (!acts.is_empty()).then(|| buttons(acts));
    col()
        .w_full()
        .px(SP_4)
        .pt(SP_4)
        .pb(SP_3)
        .gap(SP_3)
        .child(head)
        .children(acts)
}

/// The parts of a screen, one under the other.
pub fn parts(all: Vec<El>) -> El {
    col().w_full().px(SP_4).pb(SP_3).gap(SP_3).children(all)
}

/// A file and what can be done with it.
pub fn file(k: &Kit, name: String, ends: Vec<El>) -> El {
    let name = text(name).font(k.ty.ui).color(k.c.text_base);
    col()
        .w_full()
        .gap(SP_1)
        .child(name.wrap())
        .child(buttons(ends))
}

/// Buttons in a line, on more than one when they do not fit.
pub fn buttons(all: Vec<El>) -> El {
    row()
        .w_full()
        .flex_wrap()
        .gap(SP_2)
        .items_center()
        .children(all)
}

/// What a pane cannot do here, and why. It stays in sight.
pub fn off(k: &Kit, key: &str, i: &'static Icon, name: String, why: String) -> El {
    let words = col()
        .grow(1.0)
        .shrink()
        .child(
            text(name)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        )
        .child(
            text(why)
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap()
                .w_full(),
        );
    row()
        .key(key.to_string())
        .w_full()
        .padding(SP_3)
        .gap(SP_2)
        .child(ink_icon(i, k.c.text_faint).size(IC_SM, IC_SM))
        .child(words)
}

/// What is on its way to the middle of a pane, in words under the loading indicator.
pub fn waits(k: &Kit, said: String) -> El {
    let said = text(said).font(k.ty.ui).color(k.c.text_faint);
    let said = said.wrap().align(Align::Center);
    crate::feedback::loading_with(k, vec![said])
        .role("status")
        .busy(true)
}

/// Words in the middle of a pane that has nothing yet.
pub fn hint(k: &Kit, said: String) -> El {
    let said = text(said).font(k.ty.ui).color(k.c.text_faint);
    col()
        .w_full()
        .padding(SP_4)
        .items_center()
        .child(said.wrap().align(Align::Center))
}
