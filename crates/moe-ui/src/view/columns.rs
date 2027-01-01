//! The conversations side by side: which ones show, the line between each two, and the head of the ones that are not active. The conversation in
//! each is drawn by `conversation.rs`, the same for all of them.

use moe_kit::button::{quiet, quiet_icon};
use moe_kit::columns as look;
use moe_kit::controls::Tone;
use moe_kit::floating::{edge, toolbar};
use moe_kit::menu::{Anchor, Choice, pick_one};
use moe_kit::nav::{Room, tight};
use moe_kit::tree::project_mark;
use moe_kit::{BAR_PROJECT_W, GLYPH_MD, SHEET_GAP, icons};
use rune::{El, PointerButton, PointerEvent, Tx, col, el, row, text};
use rune_kit::{Button, IconButton, Kit};

use super::conversation::{Float, one};
use super::session::{Ask, question};
use super::tab;
use crate::actions;
use crate::app::{State, Surface};
use crate::columns::{self, MOST};
use crate::commands::{action_button, menu_button, to_the_side};
use crate::panel;
use crate::tabs;
use crate::tree::{Mark, in_chats, mark, project_name, project_of};

/// The element a column is in, which is what the sizes of its parts are asked by.
pub(crate) fn key_of(key: &str) -> String {
    format!("column-{key}")
}

/// The keys of the ones that show in a window of this size, when they are more than one.
pub(super) fn shown(s: &State, window: (f32, f32)) -> Vec<String> {
    let room = look::fits(
        look::inside(super::alone(s), panel::area(s, window).0),
        MOST,
    );
    s.columns_fit.set(room);
    let all = &s.model.columns;
    let here = crate::tabs::has_tabs(s);
    let shown = all.all.get(all.shown(room)).filter(|c| here && c.len() > 1);
    let shown = shown.unwrap_or_default().iter();
    shown.map(|c| c.key.clone()).collect()
}

/// Each tab that shows with the room it has, in a window of this size.
pub(super) fn rooms(s: &State, window: (f32, f32)) -> Vec<(String, (f32, f32))> {
    // How many have room says whether there is a row over them.
    let keys = shown(s, window);
    let (wide, high) = panel::area(s, window);
    let wide = look::inside(super::alone(s), wide);
    let all = s.model.columns.all.iter();
    let all: Vec<_> = all.filter(|c| keys.contains(&c.key)).collect();
    let total: f32 = all.iter().map(|c| c.share).sum();
    let gaps = all.iter().skip(1).fold(0.0, |w, _| w + SHEET_GAP);
    let rooms = all.into_iter();
    let rooms = rooms.map(|c| (c.key.clone(), ((wide - gaps) * c.share / total, high)));
    rooms.collect()
}

/// Takes note of whether a pane has room beside this conversation, which has this width.
pub(super) fn pane_fits(s: &State, key: &str, room: f32) {
    if moe_kit::panel::fits(room, 2) {
        s.beside_fits.borrow_mut().insert(key.to_string());
    }
}

pub(super) fn columns(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    floats: Vec<(String, Float)>,
    window: (f32, f32),
) -> El {
    let (wide, high) = panel::area(s, window);
    let wide = look::inside(super::alone(s), wide);
    let all = &s.model.columns;
    let share = |key: &str| {
        all.all
            .iter()
            .find(|c| c.key == key)
            .map_or(0.0, |c| c.share)
    };
    let total: f32 = floats.iter().map(|(key, _)| share(key)).sum();
    let gaps = floats.iter().skip(1).fold(0.0, |w, _| w + SHEET_GAP);
    let mut parts = Vec::new();
    let room_of = |share: f32| (wide - gaps) * share / total;
    for (n, (key, float)) in floats.iter().enumerate() {
        let room = room_of(share(key));
        pane_fits(s, key, room);
        let mut k = k.clone();
        k.set_ext(Room(room));
        let room = (room, high);
        let page = if s.model.of(key).is_active() {
            let page = tab::page_in(s, &k, layer, *float, (room, n == 0), window);
            page.unwrap_or_else(|| {
                let open = s.model.open.as_deref().unwrap_or(key);
                one(s, &k, layer, open, *float, room, n == 0)
            })
        } else if tabs::shows_page(s, key) {
            tab::beside(s, &k, key, room, *float)
        } else {
            one(s, &k, layer, key, *float, room, n == 0)
        };
        parts.push((key.clone(), share(key), column(s, &k, key, page)));
    }
    let (mut rest, mut after, mut many) = (None::<El>, 0.0, 0);
    for (key, share, part) in parts.into_iter().rev() {
        let both = share + after;
        rest = Some(match rest {
            None => part,
            Some(rest) => {
                let first = key.clone();
                // The line divides what is left without itself, and the gaps after it are of nobody.
                let held = room_of(both) + (1..many).fold(0.0, |w, _| w + SHEET_GAP);
                let of = held / room_of(both);
                look::line(
                    k,
                    format!("columns-{key}"),
                    room_of(share) / held,
                    (part, rest),
                    many,
                    s.i18n.t("columns-resize"),
                    move |s: &mut State, to: f32| s.model.share_column(&first, both, to * of),
                    |s: &mut State| s.model.even_columns(),
                )
            }
        });
        after = both;
        many += 1;
    }
    let rest = rest.unwrap_or_else(el);
    if !tabs::has_row(s) {
        return rest;
    }
    let shown = s.model.columns.shown(s.columns_fit.get());
    let all = s.model.columns.all.iter().enumerate();
    let waits = all.filter(|(at, _)| !shown.contains(at));
    let waits = waits.map(|(at, c)| waiting(s, k, at, &c.key)).collect();
    let corner = super::alone(s).then(|| super::sidebar::controls(s, k, layer));
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(look::waiting(corner, waits, Some(add(s, k))))
        .child(row().w_full().grow(1.0).min_h(0.0).child(rest))
}

/// One that has no room. A press shows it, in the place of one that has.
fn waiting(s: &State, k: &Kit, at: usize, key: &str) -> El {
    let of = s.model.columns.all.get(at).map(|c| s.tab_of(c.no));
    let project = match tabs::shows_page(s, key) {
        true => of.and_then(|h| h.of.map(String::from)),
        false => tabs::project_of_talk(s, key),
    };
    let logo = project.map(|of| logo(s, k, &of));
    let waits = mark_of(s, key).filter(|is| *is == Mark::Waiting);
    let waits = waits.map(|is| super::mark_name(s, is));
    let closes = key.to_string();
    look::waiting_tab(
        k,
        &format!("tab-waits-{key}"),
        logo,
        tabs::name(s, key),
        waits,
    )
    .on_middle_press(move |s: &mut State, tx: &mut Tx| {
        columns::shut(s, tx.clock(), closes.clone());
    })
    .on_press(move |s: &mut State, tx: &mut Tx| columns::go(s, tx, Some(at)))
}

/// Somebody waits for the person in this one.
pub(crate) fn waits_in(s: &State, key: &str) -> bool {
    mark_of(s, key) == Some(Mark::Waiting)
}

/// The question when there are as many tabs as there may be.
pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let oldest = s.full.as_ref().map(|f| tabs::name(s, &f.0));
    let named = oldest.clone().unwrap_or_default();
    let ask = Ask {
        surface: Surface::TabsFull,
        key: "tabs-full",
        title: i.ta("ask-tabs-full", &[("name", named.into())]),
        lost: i.t("ask-tabs-full-lost"),
        yes: i.t("ask-tabs-full-yes"),
        act: columns::make_room,
        danger: false,
    };
    question(s, k, layer, window, ask, oldest.is_some(), String::new());
}

/// On a phone one shows at a time: a button says how many there are, and has their list.
fn many(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let all = &s.model.columns.all;
    let n = (all.len() > 1).then_some(all.len())?;
    let words = s.i18n.ta("tab-many", &[("n", (n as u64).into())]);
    let button = Button::new(n.to_string()).on_press(|s: &mut State| s.toggle(Surface::Columns));
    let button = quiet(k, "tabs", button).label(words.clone()).help(words);
    let choice = |key: String, label: String, on: Option<bool>, part: u8| Choice {
        key,
        label,
        on,
        part,
        ..Choice::default()
    };
    let now = s.model.columns.now;
    let one = |(at, c): (usize, &columns::Column)| {
        let name = match mark_of(s, &c.key).filter(|is| *is == Mark::Waiting) {
            Some(is) => format!("{} · {}", tabs::name(s, &c.key), super::mark_name(s, is)),
            None => tabs::name(s, &c.key),
        };
        choice(format!("tab-go-{at}"), name, Some(c.no == now), 0)
    };
    let mut choices: Vec<_> = all.iter().enumerate().map(one).collect();
    for id in ["tab-new", "column-close"] {
        let name = actions::find(id).map(|a| a.name(&s.i18n));
        choices.push(choice(
            format!("tabs-{id}"),
            name.unwrap_or_default(),
            None,
            1,
        ));
    }
    let menu = pick_one(
        k,
        layer,
        "tabs-menu",
        Anchor::Trigger(button),
        0.0,
        s.surface == Some(Surface::Columns),
        choices,
        move |s: &mut State, i, tx: &mut Tx| {
            s.surface = None;
            match i {
                i if i < n => columns::go(s, tx, Some(i)),
                i if i == n => columns::ask_new(s, tx),
                _ => columns::close(s, tx),
            }
        },
        |s: &mut State| {
            s.surface.take_if(|open| *open == Surface::Columns);
        },
    );
    Some(menu)
}

/// The way to one more tab, at the end of them.
fn add(s: &State, k: &Kit) -> El {
    let name = s.i18n.t("tab-new");
    let look = IconButton::new(&icons::PLUS)
        .label(name.clone())
        .on_press(columns::ask_new);
    quiet_icon(k, "tab-add", look).help(name)
}

/// This one is at the right of all of them, and its bar has the way to one more.
fn is_last(s: &State, key: Option<&str>) -> bool {
    let last = s.model.columns.all.last().map(|c| c.key.as_str());
    columns::hidden(s) == 0 && last == key
}

/// The conversation that has the window for itself. A row carried to its edge makes the first two columns.
pub(super) fn lone(s: &State, k: &Kit, page: El) -> El {
    let Some(key) = s
        .model
        .open
        .as_ref()
        .filter(|_| !s.phone.get() && panel::page(s).is_none())
    else {
        return page;
    };
    let lands = s
        .lands
        .as_ref()
        .filter(|l| l.0 == *key)
        .map(|l| look::lands(k, l.1));
    super::sidebar::takes_rows(page, key).children(lands)
}

/// One of them. A press anywhere in it, or the keyboard that enters it, makes it the active one before it does what it was for.
fn column(s: &State, k: &Kit, key: &str, page: El) -> El {
    let of = s.model.of(key);
    let name = tabs::name(s, key);
    let lands = s.lands.as_ref().filter(|l| l.0 == key).map(|l| l.1);
    let how = (of.is_active(), mark_of(s, key) == Some(Mark::Waiting));
    let look = look::column(k, (key_of(key), name), how, lands, page);
    let look = super::sidebar::takes_rows(look, key).on_key_preview(to_the_side);
    if of.is_active() {
        return look;
    }
    let (pressed, entered) = (key.to_string(), key.to_string());
    look.on_any_press(
        move |s: &mut State, _: PointerButton, at: PointerEvent, tx: &mut Tx| {
            // Its X is only there while it is not the active one: the press has to find it when it ends.
            let closes = std::mem::take(&mut s.on_close);
            // What is open over the window takes the press, and closes with it.
            if is_inside(at) && !closes && s.surface.is_none() {
                columns::enter(s, tx.clock(), &pressed);
                // Without this the next letter would go to the box of the column that was left. What the press is on has the last word.
                super::composer::focus_now(s, tx);
            }
        },
    )
    .on_focus_within_change(move |s: &mut State, there, tx: &mut Tx| {
        // What had the keyboard may have gone with a page, and the next part of another tab has it then: nobody went there.
        if there && tx.focus_visible() {
            columns::enter(s, tx.clock(), &entered);
        }
    })
}

fn is_inside(at: PointerEvent) -> bool {
    (0.0..=at.w).contains(&at.x) && (0.0..=at.h).contains(&at.y)
}

/// How the one of a column is. A plan that has no answer waits for the person too.
fn mark_of(s: &State, key: &str) -> Option<Mark> {
    let info = s.model.session(key)?;
    Some(match crate::artifacts::plan_waits(s, key) {
        true => Mark::Waiting,
        false => mark(info, s.model.cards.shown(), &s.model.finished),
    })
}

/// What a column that is not active says of itself, and its closing.
pub(super) fn head(s: &State, k: &Kit, layer: &mut Vec<El>, key: &str, first: bool) -> El {
    let info = s.model.session(key);
    let of = s.model.grouped();
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let project = info.filter(|i| !in_chats(i));
    let project = project.map(|i| project_name(&project_of(i, of), of));
    let project = project.map(|name| {
        [
            words(name, k.c.text_muted).max_w(BAR_PROJECT_W),
            words("/".into(), k.c.text_faint),
        ]
    });
    let logo = tabs::project_of_talk(s, key).map(|of| logo(s, k, &of));
    let project = project.filter(|_| !tight(k));
    let title = info.map(|i| words(i.title.clone(), k.c.text_base).key("title").shrink());
    let state = mark_of(s, key).filter(|is| *is != Mark::Quiet).map(|is| {
        let tone = match is {
            Mark::Waiting => Tone::Warning,
            Mark::Finished => Tone::Success,
            Mark::Working | Mark::Quiet => Tone::Neutral,
        };
        look::state(k, tone, super::mark_name(s, is))
    });
    let said = logo.into_iter().chain(project.into_iter().flatten());
    let said = said.chain(title).chain(state);
    let name = s.i18n.t("column-close");
    let more = is_last(s, Some(key)).then(|| add(s, k));
    let ends = more.into_iter().chain([closing(s, k, key)]).collect();
    let close = toolbar(k, "column-tools", name, ends);
    let named = s.i18n.t("bar-name");
    let head = look::head(k, named, said.collect(), Some(close));
    let first = first && !tabs::has_row(s);
    let controls = (first && super::alone(s)).then(|| super::sidebar::controls(s, k, layer));
    let head = rune::row()
        .w_full()
        .items_center()
        .children(controls)
        .child(head);
    edge(tab::ground(s, k), head)
}

/// The mark of the project of what is in a tab, before its name.
pub(super) fn logo(s: &State, k: &Kit, project: &str) -> El {
    let name = crate::project::name(s, project);
    let logo = super::sidebar::logo_of(s, project);
    project_mark(k, &name, logo, GLYPH_MD)
}

/// The X of a tab that is not the active one.
fn closing(s: &State, k: &Kit, key: &str) -> El {
    let name = s.i18n.t("column-close");
    let closes = key.to_string();
    let close = IconButton::new(&icons::X).label(name.clone()).on_press(
        move |s: &mut State, tx: &mut Tx| {
            columns::shut(s, tx.clock(), closes.clone());
            super::composer::focus_now(s, tx);
        },
    );
    let close = quiet_icon(k, &format!("column-close-{key}"), close).help(name);
    // What is further inside hears of a press first, so its column knows that this one is not for it. The keyboard has Cmd+W: if it stopped here
    // the column would be the active one, and this would be gone from under it.
    close.focusable(false).on_any_press(
        |s: &mut State, _: PointerButton, at: PointerEvent, _: &mut Tx| {
            s.on_close = is_inside(at);
        },
    )
}

/// At the end of the bar of the active one: the way to the ones that had no room, what is done to all of them, and its closing.
pub(super) fn tools(s: &State, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    if s.phone.get() {
        return many(s, k, layer).into_iter().collect();
    }
    if !tabs::has_tabs(s) {
        return Vec::new();
    }
    if s.model.parked {
        let key = s.model.tab_key().unwrap_or_default();
        return vec![closing(s, k, key)];
    }
    let hidden = columns::hidden(s);
    let counts = hidden > 0 && !tabs::has_row(s);
    let waits = actions::find("column-hidden").filter(|_| counts);
    let waits = waits.map(|a| {
        let words = s
            .i18n
            .ta("columns-hidden", &[("n", (hidden as u64).into())]);
        let button = Button::new(format!("+{hidden}")).on_press(|s: &mut State, tx: &mut Tx| {
            a.press(s, tx);
        });
        quiet(k, "columns-hidden", button)
            .label(words.clone())
            .help(words)
    });
    let (of, icon) = (Surface::Columns, &icons::ARROWS_LEFT_RIGHT);
    let menu = menu_button(s, k, layer, of, "columns-menu", "bar-columns", icon);
    let close = action_button(s, k, "column-close", &icons::X);
    let more = is_last(s, s.model.tab_key()).then(|| add(s, k));
    let all = waits.into_iter().chain(more);
    all.chain(menu).chain(close).collect()
}
