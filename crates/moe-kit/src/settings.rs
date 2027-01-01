//! The parts of the settings: the page, a group of lines, a line with its control, and what a pairing shows. The measures are the ones of the
//! current interface (`moe-ui`: `settings/view.rs`).

use rune::{Align, Color, El, Icon, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, Kit, SegmentedControl};

use crate::button::button;
use crate::containers::{ListRow, list_row, segment};
use crate::controls::tabs_width;
use crate::icons;
use crate::nav::{Width, above, bar_h, width};
use crate::values::{
    BAR_H, BAR_LEFT, GLYPH_MD, IC_CARET, IC_SM, QR_MODULE, QR_QUIET, RAD_SM, ROW_MAIN, SEGMENT_GAP,
    SET_LINE_H, SET_NAV_W, SET_PAGE_W, SET_WORDS_MIN, SP_1, SP_2, SP_3, SP_4, SP_5, roles,
};

/// The menu of the pages: `head` stays, and the rest scrolls when the window is low.
pub fn nav(k: &Kit, label: String, head: El, body: Vec<El>) -> El {
    let list = col()
        .key("set-nav-list")
        .role("navigation")
        .label(label)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_2)
        .pb(SP_3)
        .gap(SP_1)
        .scroll(ScrollSpec::default())
        .children(body);
    let whole = if width(k) == Width::Compact {
        // It is a page there, of the colour of the others and of the strip under it.
        col().w_full().fill(k.c.bg_base)
    } else {
        col().w(SET_NAV_W)
    };
    let whole = whole.key("set-nav").h_full();
    whole.child(head).child(list)
}

/// The room over the menu for the window's own buttons, which a phone has not. `beside`: the column of the projects is there and has them.
pub fn nav_top(k: &Kit, beside: bool) -> El {
    let phone = width(k) == Width::Compact;
    let high = match (phone, beside) {
        (true, _) => above(k) + SP_2,
        (_, true) => SP_2,
        _ => BAR_H,
    };
    row().w_full().h(high).pl(BAR_LEFT).window_drag()
}

/// The name of a part of the menu.
pub fn nav_head(k: &Kit, words: String) -> El {
    let words = text(words)
        .font(k.ty.small_medium)
        .color(crate::values::hue(k.dark, crate::values::Hue::Orange));
    row().w_full().px(SP_2).pt(SP_3).child(words.truncate())
}

pub fn nav_row(k: &Kit, key: &str, drawn: &'static rune::Icon, name: String, on: bool) -> El {
    let look = ListRow {
        title: name,
        icon: Some(drawn),
        selected: on,
        ..ListRow::default()
    };
    // A page that loads is beside it, and it is not one of the lines that load.
    list_row(k, "set-nav", key, look).trace_name("nav")
}

/// A page: what is on it, in one column that scrolls, with room on top for the bar that floats over it. Another page starts from its top.
pub fn column(k: &Kit, key: &str, body: Vec<El>) -> El {
    let column = col().w_full().max_w(SET_PAGE_W).gap(SP_5).children(body);
    col()
        .key(format!("{key}-body"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_5)
        .pt(bar_h(k) + SP_3)
        .pb(SP_4)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(column)
}

/// Lines under one title, each a piece of one segmented list.
pub fn group(k: &Kit, key: &str, title: String, hint: Option<String>, lines: Vec<El>) -> El {
    let head = text(title).font(k.ty.ui_medium).color(k.c.text_base);
    let head = head.wrap().wrap_anywhere().w_full();
    let hint = hint.map(|h| said(k, h, k.c.text_muted));
    let last = lines.len().saturating_sub(1);
    let lines = lines.into_iter().enumerate().map(|(n, line)| {
        row()
            .key(format!("line-{n}-of-{key}"))
            .w_full()
            .min_h(SET_LINE_H)
            .items_center()
            .px(SP_4)
            .py(SP_3)
            .corners(segment(n == 0, n == last))
            .fill(k.c.layer_01)
            .child(line.w_full())
    });
    let of = col().w_full().gap(SEGMENT_GAP).children(lines);
    col()
        .key(key.to_string())
        .w_full()
        .gap(SP_2)
        .child(head)
        .children(hint)
        .child(of)
}

/// Words that say more about something, in a smaller type.
pub fn said(k: &Kit, words: String, ink: Color) -> El {
    // A path or an address has no place to break.
    let words = text(words).font(k.ty.small).color(ink);
    words.wrap().wrap_anywhere().w_full()
}

/// What a line is, under it what it does, and at its end what changes it, which goes under both on a phone or with no room.
pub fn line(k: &Kit, title: String, hint: Option<String>, control: Option<El>) -> El {
    marked(k, None, title, hint, control)
}

/// A [`line`] that starts with a [`mark`].
pub fn marked(
    k: &Kit,
    mark: Option<El>,
    title: String,
    hint: Option<String>,
    control: Option<El>,
) -> El {
    let title = text(title).font(k.ty.ui).color(k.c.text_base);
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(SP_1)
        .child(title.wrap().wrap_anywhere().w_full())
        .children(hint.map(|h| said(k, h, k.c.text_muted)));
    let start = row().gap(SP_3).items_center().children(mark).child(words);
    if width(k) == Width::Compact {
        // One under the other, each as high as what is in it: nothing here grows, for in a column that is its height. A control wider than
        // the screen scrolls inside of its own line.
        let control = control.map(|c| row().w_full().min_w(0.0).child(c));
        return col()
            .w_full()
            .gap(SP_2)
            .child(start.w_full())
            .children(control);
    }
    let start = start.grow(1.0).shrink().min_w(SET_WORDS_MIN);
    row()
        .w_full()
        .flex_wrap()
        .gap(SP_4)
        .items_center()
        .child(start)
        .children(control)
}

/// The round mark of a line. The engines keep their own colours.
pub fn mark(k: &Kit, drawn: &'static Icon) -> El {
    let r = roles(k);
    let look = icon(drawn, GLYPH_MD);
    let look = if icons::is_engine(drawn) {
        look
    } else {
        look.color(r.on_secondary_container)
    };
    row()
        .size(ROW_MAIN, ROW_MAIN)
        .radius(ROW_MAIN / 2.0)
        .items_center()
        .justify_center()
        .fill(r.secondary_container)
        .a11y_hidden()
        .child(look)
}

/// A choice with all it can be side by side, which scrolls when there is no room. Each one has its own key. The arrows only move: what
/// is picked here is saved at once.
pub fn segments<S: 'static>(
    k: &Kit,
    key: &str,
    name: &str,
    (labels, keys): (&[String], &[String]),
    on: usize,
    off: bool,
    pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
) -> El {
    // Out of range: none of them is on.
    let all = SegmentedControl::new(labels, Some(on).filter(|n| *n < labels.len()));
    let all = keys
        .iter()
        .enumerate()
        .fold(all, |all, (n, key)| all.segment_key(n, key.clone()));
    let all = all.width(Some(tabs_width(k, labels)));
    let all = all.label(name).no_focus_follows().as_tabs();
    let all = if off {
        all.aria_disabled(true)
    } else {
        all.on_pick(pick)
    };
    let all = all.build(k).key(key.to_string());
    // Wider than its line, it scrolls inside of it.
    row().min_w(0.0).shrink().scroll_x().child(all)
}

/// The same, each with a mark before its name.
pub fn marked_segments<S: 'static>(
    k: &Kit,
    key: &str,
    name: &str,
    (labels, keys): (&[String], &[String]),
    marks: &[&'static Icon],
    on: usize,
    pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
) -> El {
    let all = SegmentedControl::new(labels, Some(on)).icon_size(IC_SM);
    let all = keys
        .iter()
        .zip(marks)
        .enumerate()
        .fold(all, |all, (n, (key, mark))| {
            all.segment_key(n, key.clone()).icon(n, mark)
        });
    let room = (IC_SM + SP_2) * marks.len() as f32;
    let all = all.width(Some(tabs_width(k, labels) + room));
    let all = all.label(name).no_focus_follows().as_tabs().on_pick(pick);
    let all = all.build(k).key(key.to_string());
    row().min_w(0.0).shrink().scroll_x().child(all)
}

/// Buttons one beside the other, that go to another line when there is no room.
pub fn ends(all: impl IntoIterator<Item = El>) -> El {
    // No wider than its line, or it would not know where to wrap.
    row()
        .min_w(0.0)
        .max_w_full()
        .flex_wrap()
        .gap(SP_2)
        .items_center()
        .children(all)
}

/// What opens the menu of a field: the choice in use and a caret. `name` says which field it is as well.
pub fn picker(
    k: &Kit,
    key: &str,
    name: String,
    now: String,
    b: impl FnOnce(Button) -> Button,
) -> El {
    let ink = k.c.icon_muted;
    let look = Button::new(name).label_with(move |font, color| {
        row()
            .min_w(0.0)
            .gap(SP_2)
            .items_center()
            .child(text(now.clone()).font(font).color(color).truncate())
            .child(icon(&icons::CARET_DOWN, IC_CARET).color(ink))
    });
    button(k, key, b(look)).min_w(0.0).max_w_full()
}

/// `text` as a QR, dark on white in both themes: a camera reads no other. `None` when it does not fit one.
pub fn qr(label: String, words: &str) -> Option<El> {
    let code = qrcode::QrCode::new(words.as_bytes()).ok()?;
    let wide = code.width();
    let dark = code.to_colors();
    let rows = dark.chunks(wide).map(|line| {
        // A run of squares of one colour is one part.
        let mut runs: Vec<(bool, u16)> = Vec::new();
        for is in line.iter().map(|c| *c == qrcode::Color::Dark) {
            match runs.last_mut() {
                Some((was, n)) if *was == is => *n += 1,
                _ => runs.push((is, 1)),
            }
        }
        row().children(runs.into_iter().map(|(is, n)| {
            let ink = if is { Color::BLACK } else { Color::WHITE };
            el().size(f32::from(n) * QR_MODULE, QR_MODULE).fill(ink)
        }))
    });
    let whole = col()
        .role("img")
        .label(label)
        .padding(QR_QUIET * QR_MODULE)
        .radius(RAD_SM)
        .fill(Color::WHITE);
    Some(whole.child(col().a11y_hidden().children(rows)))
}

/// The code to be typed, in groups that are read one at a time.
pub fn code(k: &Kit, code: &str) -> El {
    text(code.to_string())
        .font(k.ty.mono)
        .color(k.c.text_base)
        .align(Align::Center)
        .wrap()
}

/// A command the person copies to run somewhere else.
pub fn command(k: &Kit, words: String) -> El {
    let words = text(words).font(k.ty.mono).color(k.c.text_base);
    row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(ROW_MAIN)
        .px(SP_2)
        .py(SP_1)
        .items_center()
        .radius(RAD_SM)
        .fill(k.c.layer_03)
        .child(words.wrap().wrap_anywhere().w_full())
}
