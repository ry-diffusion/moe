//! The terminal beside a conversation: its tabs, and the screen of the one on show. What a key does is in [`crate::term`].

use moe_kit::button::{button, quiet_icon};
use moe_kit::containers::empty;
use moe_kit::floating::toolbar;
use moe_kit::terminal as look;
use moe_kit::{icons, panel};
use rune::{Drag, El, KeyEvent, Phase, Tx, col};
use rune_kit::{Button, IconButton, Kit};

use super::lacks;
use crate::actions;
use crate::app::{State, Surface};
use crate::commands::action_button;
use crate::model::Read;
use crate::panes::Ask;
use crate::term;
use crate::view::session::{Ask as Question, question};

/// Before a shell that still lives is closed.
pub(super) fn ask(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let of = s.term.closing.as_ref();
    let tabs = s.model.panes.tabs.shown().map(|t| &t.tabs);
    let tab = tabs.and_then(|all| all.iter().find(|t| Some(&t.tab) == of));
    let lost = match tab.and_then(|t| t.task.as_ref()) {
        Some(_) => "ask-close-tab-task",
        None => "ask-close-tab-lost",
    };
    let name = tab.map_or("", |t| t.title.as_str());
    let ask = Question {
        surface: Surface::CloseTab,
        key: "close-tab",
        title: s.i18n.ta("ask-close-tab", &[("name", name.into())]),
        lost: s.i18n.t(lost),
        yes: s.i18n.t("act-close"),
        act: term::close_running,
        danger: true,
    };
    question(s, k, layer, window, ask, tab.is_some(), "term-close".into());
}

pub(super) fn body(s: &State, k: &Kit, key: &str) -> El {
    let i = &s.i18n;
    let panes = s.model.of(key).panes();
    let read = Read::Panel(Ask::Tabs(key.to_string()));
    let words = ("term-failed", "term-wait");
    let all = col().w_full().h_full().min_h(0.0);
    let trouble = lacks(s, k, &panes.tabs, words, read);
    let Some(tabs) = panes.tabs.shown() else {
        return all.children(trouble);
    };
    let Some(on) = panes.tab() else {
        // One is on its way, unless the last one was closed or the Host refused it.
        let go = actions::find("term-new").filter(|_| !term::opening(s));
        let go = go.map(|a| {
            let b = Button::new(a.name(i)).on_press(|s: &mut State, tx: &mut Tx| a.press(s, tx));
            button(k, "term-new", b)
        });
        let none = go.map(|go| {
            let said = i.t("term-none");
            empty(k, "term-empty", &icons::TERMINAL_WINDOW, said, Some(go))
        });
        return all.children(trouble).children(none);
    };
    let tab = |t: &moe_proto::TermTabView| {
        let id = t.tab.clone();
        let look = look::tab(
            k,
            &format!("term-tab-{id}"),
            t.title.clone(),
            t.tab == on.tab,
            !t.running,
        );
        look.help(t.title.clone())
            .on_press(move |s: &mut State, tx: &mut Tx| term::go(s, tx, id.clone()))
    };
    let strip = panel::tabs(
        "term-tabs",
        i.t("term-tabs"),
        tabs.tabs.iter().map(tab).collect(),
    );
    let close = actions::find("term-close").map(|a| {
        let name = a.name(i);
        let b = IconButton::new(&icons::X)
            .label(name.clone())
            .on_press(|s: &mut State, tx: &mut Tx| a.press(s, tx));
        quiet_icon(k, "term-close", b).help(name)
    });
    let copy = action_button(s, k, "term-copy", &icons::COPY_SIMPLE);
    let new = action_button(s, k, "term-new", &icons::PLUS);
    let ends = [close, new, copy].into_iter().flatten().collect();
    let ends = toolbar(k, "term-tools", i.t("term-tabs"), ends);
    let words = ("term-failed", "term-wait");
    let ask = Read::Panel(Ask::Screen(on.tab.clone(), None));
    let trouble = trouble.or_else(|| lacks(s, k, &panes.screen, words, ask));
    all.child(look::strip(strip, ends))
        .children(trouble)
        .child(screen(s, k, key, on.running))
}

/// The rows of the shell, which has the keyboard while it is focused.
fn screen(s: &State, k: &Kit, key: &str, running: bool) -> El {
    let (i, name) = (&s.i18n, term::screen_of(s, key));
    let (taken, of) = (name.clone(), key.to_string());
    let cell = s.term.cell;
    let shown = s.model.of(key).panes().screen().filter(|_| cell > 0.0);
    let grid = shown.map(|t| {
        let wide = t.rows.iter().flatten().map(|r| {
            let cells = r.iter().map(|r| r.text.chars().count()).sum::<usize>();
            u16::try_from(cells).unwrap_or(u16::MAX)
        });
        let cols = look::room(s.term.room, cell).0;
        let cols = wide.max().unwrap_or(0).max(cols);
        let cursor = (t.cursor_visible && t.running).then_some((t.cursor.1, t.cursor.0));
        let rows = s.term.rows(t, cols);
        look::screen(cols, cell, rows, cursor)
            .key("term-rows")
            .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
                if d.phase == Phase::Down {
                    tx.focus(taken.as_str(), false);
                }
                term::pick(s, d.phase == Phase::Down, look::cell_at((d.x, d.y), cell));
                if d.phase == Phase::Up {
                    term::picked(s);
                }
            })
    });
    let ended = (!running).then(|| look::remark(k, i.t("term-exited")));
    // How wide a cell is depends on the font of the system, so it is measured.
    let ruler = look::ruler().on_layout(|s: &mut State, rect| {
        s.term.cell = look::cell(rect);
        term::fit(s);
    });
    let inside = grid.into_iter().chain(ended).chain([ruler]).collect();
    let frame = look::frame(k, &name, i.t("term-screen"), inside)
        .on_layout(move |s: &mut State, rect| {
            if s.model.open.as_ref() == Some(&of) {
                s.term.room = rect;
            }
            term::fit_in(s, &of, rect);
        })
        .on_focus_change(|s: &mut State, there, _: &mut Tx| s.term.focused = there)
        .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| term::typed(s, ev, tx));
    col().w_full().grow(1.0).shrink().min_h(0.0).child(frame)
}
