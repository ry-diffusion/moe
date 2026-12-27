//! The page the app starts on: a greeting, and a card for each project (`Card.kt` and the type scale of Material 3 Expressive).

use rune::{Align, El, Image, col, el, row, text};
use rune_kit::{Kit, State};

use crate::button::pressable;
use crate::check::LINE_OF_LIST;
use crate::motion::moves;
use crate::tree::{project_mark, working_dot};
use crate::values::{
    GLYPH_LG, HOME_CARD_H, HOME_CARD_W, HOME_W, LEAD_HEAD, LEAD_HELLO, MENU_SESSION_W, RAD_LG,
    RAD_MD, SP_1, SP_2, SP_3, SP_4, SP_5, SP_6, TXT_HEAD, TXT_HELLO, roles,
};

pub fn column() -> El {
    col().w_full().max_w(HOME_W).pt(SP_5).gap(SP_6)
}

/// `calls`: something waits, and the line under the greeting has its colour.
pub fn hello(k: &Kit, hello: String, said: String, calls: bool) -> El {
    let font = rune::TextStyle::new(TXT_HELLO, 500.0).lh(LEAD_HELLO);
    let ink = if calls {
        k.c.warning.fg
    } else {
        k.c.text_muted
    };
    col()
        .w_full()
        .gap(SP_1)
        .child(text(hello).font(font).color(k.c.text_base).wrap().w_full())
        .child(text(said).font(k.ty.ui).color(ink).wrap().w_full())
}

/// Whose the menu under it is: their face, a word to them, and what they can do there.
pub fn account(k: &Kit, face: El, hello: String, under: Option<String>, act: Option<El>) -> El {
    let big = rune::TextStyle::new(TXT_HEAD, 600.0).lh(LEAD_HEAD);
    let words = |said: String, font, ink| {
        text(said)
            .font(font)
            .color(ink)
            .align(Align::Center)
            .wrap()
            .w_full()
    };
    let card = col()
        .w_full()
        .max_w(MENU_SESSION_W)
        .items_center()
        .gap(SP_2)
        .px(SP_4)
        .pt(SP_4)
        .pb(SP_3)
        .child(face)
        .child(words(hello, big, k.c.text_base))
        .children(under.map(|under| words(under, k.ty.small, k.c.text_muted)))
        .children(act);
    // The menu is as wide as its longest line, and a sentence is not one of those.
    row().w_full().center().child(card)
}

pub struct Project<'a> {
    pub name: String,
    pub folder: &'a str,
    pub logo: Option<&'a Image>,
    pub said: String,
    pub calls: Option<String>,
    pub works: bool,
}

pub fn grid(all: Vec<El>) -> El {
    row().w_full().flex_wrap().gap(SP_2).children(all)
}

/// A large, round card; its corners get squarer under the pointer. Add `on_press`.
pub fn project(k: &Kit, key: &str, p: Project) -> El {
    let label = format!("{}, {}", p.name, p.said);
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink).truncate();
    let calls = p.calls.is_some();
    let head = row()
        .w_full()
        .items_center()
        .child(project_mark(k, p.folder, p.logo, GLYPH_LG))
        .child(el().grow(1.0))
        .children(p.works.then(|| working_dot(k)));
    let name = text(p.name).font(k.ty.ui_medium).color(k.c.text_base);
    let under = match p.calls {
        Some(calls) => small(calls, k.c.warning.fg),
        None => small(p.said, k.c.text_muted),
    };
    let fill = if calls {
        roles(k).container_high
    } else {
        roles(k).container_low
    };
    let base = col()
        .w(HOME_CARD_W)
        .grow(1.0)
        .h(HOME_CARD_H)
        .px(SP_4)
        .py(SP_4)
        .gap(SP_3)
        .radius(RAD_LG)
        .hover_radius(RAD_MD)
        .motion(moves(k).fast())
        .fill(fill)
        .role("button")
        .trace_name(LINE_OF_LIST)
        .label(label)
        .focusable(true)
        .press_on_return()
        .child(head)
        .child(el().grow(1.0))
        .child(col().w_full().child(name.truncate()).child(under));
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    pressable(key, k.overlay_state(base, State::Rest, false, true))
}
