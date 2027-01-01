//! The conversations side by side: which ones show, the line between each two, and the head of the ones that are not active. The conversation in
//! each is drawn by `conversation.rs`, the same for all of them.

use moe_kit::button::{quiet, quiet_icon};
use moe_kit::columns as look;
use moe_kit::controls::Tone;
use moe_kit::floating::{edge, toolbar};
use moe_kit::nav::Room;
use moe_kit::{BAR_PROJECT_W, SHEET_GAP, chat_kit, icons};
use rune::{El, PointerButton, PointerEvent, Tx, el, text};
use rune_kit::{Button, IconButton, Kit};

use super::conversation::{Float, one};
use crate::actions;
use crate::app::{State, Surface};
use crate::columns::{self, MOST};
use crate::commands::{action_button, menu_button};
use crate::model::Event;
use crate::panel;
use crate::tree::{Mark, in_chats, mark, project_name, project_of};

/// The element a column is in, which is what the sizes of its parts are asked by.
pub(super) fn key_of(key: &str) -> String {
    format!("column-{key}")
}

/// The keys of the ones that show in a window of this size, when they are more than one.
pub(super) fn shown(s: &State, k: &Kit, window: (f32, f32)) -> Vec<String> {
    let room = look::fits(
        look::inside(super::alone(s, k), panel::area(s, window).0),
        MOST,
    );
    s.columns_fit.set(room);
    let all = &s.model.columns;
    let here = s.model.conversation().is_some() && panel::page(s).is_none();
    let shown = all.all.get(all.shown(room)).filter(|c| here && c.len() > 1);
    let shown = shown.unwrap_or_default().iter();
    shown.map(|c| c.key.clone()).collect()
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
    let wide = look::inside(super::alone(s, k), wide);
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
        let page = one(s, &k, layer, key, *float, (room, high), n == 0);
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
    rest.unwrap_or_else(el)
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
    let name = of.info().map_or_else(String::new, |i| i.title.clone());
    let lands = s.lands.as_ref().filter(|l| l.0 == key).map(|l| l.1);
    let how = (of.is_active(), mark_of(s, key) == Some(Mark::Waiting));
    let look = look::column(k, (key_of(key), name), how, lands, page);
    let look = super::sidebar::takes_rows(look, key);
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
        if there {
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
    let title = info.map(|i| words(i.title.clone(), k.c.text_base).key("title").shrink());
    let state = mark_of(s, key).filter(|is| *is != Mark::Quiet).map(|is| {
        let tone = match is {
            Mark::Waiting => Tone::Warning,
            Mark::Finished => Tone::Success,
            Mark::Working | Mark::Quiet => Tone::Neutral,
        };
        look::state(k, tone, super::mark_name(s, is))
    });
    let said = project.into_iter().flatten().chain(title).chain(state);
    let name = s.i18n.t("column-close");
    let closes = key.to_string();
    let close = IconButton::new(&icons::X).label(name.clone()).on_press(
        move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::CloseColumn(closes.clone()));
            super::composer::focus_now(s, tx);
        },
    );
    let close = quiet_icon(k, &format!("column-close-{key}"), close).help(name.clone());
    // What is further inside hears of a press first, so its column knows that this one is not for it. The keyboard has Cmd+W: if it stopped here
    // the column would be the active one, and this would be gone from under it.
    let close = close.focusable(false).on_any_press(
        |s: &mut State, _: PointerButton, at: PointerEvent, _: &mut Tx| {
            s.on_close = is_inside(at);
        },
    );
    let close = toolbar(k, "column-tools", name, vec![close]);
    let named = s.i18n.t("bar-name");
    let head = look::head(k, named, said.collect(), Some(close));
    let controls = (first && super::alone(s, k)).then(|| super::sidebar::controls(s, k, layer));
    let head = rune::row()
        .w_full()
        .items_center()
        .children(controls)
        .child(head);
    edge(chat_kit(k, &s.model.chat_style()).c.bg_base, head)
}

/// At the end of the bar of the active one: the way to the ones that had no room, what is done to all of them, and its closing.
pub(super) fn tools(s: &State, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    if s.model.columns.all.is_empty() || s.phone.get() {
        return Vec::new();
    }
    let hidden = columns::hidden(s);
    let waits = actions::find("column-hidden").filter(|_| hidden > 0);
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
    waits.into_iter().chain(menu).chain(close).collect()
}
