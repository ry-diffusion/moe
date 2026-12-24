//! The sidebar: what can be done with the list, the tree of projects and sessions, and what stays when it is hidden.

use std::borrow::Cow;

use moe_core::code;
use moe_kit::button::quiet;
use moe_kit::containers::empty;
use moe_kit::controls::{Tone, tabs};
use moe_kit::feedback::skeleton;
use moe_kit::motion::still;
use moe_kit::tree::{Drop, Sign, TreeRow, tree_note, tree_row};
use moe_kit::{GLYPH, RAIL_W, ROW_TREE, SIDEBAR_W, SP_1, SP_2, SP_4, code_pill, icons};
use rune::{
    El, GrowthSpec, Key, KeyEvent, KeyPlatform, PayloadHover, ScrollSpec, Tx, col, el, icon, memo,
    row, text,
};
use rune_kit::{Button, Kit};

use super::{failure, mark_name, waiting};
use crate::actions;
use crate::app::{State, Surface};
use crate::commands::{action_button, action_menu, menu_button};
use crate::load::{Load, LoadError};
use crate::model::{Event, Patience, Read};
use crate::tree::{Filter, Mark, Row, Tab, drop_on};

const FILTER: &str = "filter";
const TREE: &str = "sessions";

pub(super) fn sidebar(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let head = col()
        .w_full()
        .px(SP_2)
        .py(SP_2)
        .gap(SP_2)
        .child(top(s, k, layer))
        .child(row().w_full().justify_center().child(lists(s, k)))
        .children(find(s, k));
    let foot = row()
        .w_full()
        .px(SP_2)
        .py(SP_1)
        .gap(SP_1)
        .children(help(s, k))
        .child(el().grow(1.0))
        .children(menu_button(s, k, layer, Surface::More, "more", "act-more"));
    col()
        .key("sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .fill(k.c.bg_deep)
        .child(head)
        .children(crate::connection::bar(s, k))
        .child(list(s, k))
        .child(foot)
}

/// What stays when the sidebar is hidden: the way back to it, the search and the help.
pub(super) fn rail(s: &State, k: &Kit) -> El {
    col()
        .key("rail")
        .w(RAIL_W)
        .h_full()
        .py(SP_2)
        .gap(SP_1)
        .items_center()
        .fill(k.c.bg_deep)
        .children(action_button(s, k, "sidebar", &icons::SIDEBAR_SIMPLE))
        .children(action_button(s, k, "search", &icons::MAGNIFYING_GLASS))
        .children(action_button(s, k, "nav-back", &icons::CARET_LEFT))
        .children(action_button(s, k, "nav-forward", &icons::CARET_RIGHT))
        .child(el().grow(1.0))
        .children(help(s, k))
}

fn top(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    // Shorter than the names in its menu: it shares the line with three buttons.
    let picked = match s.model.filter {
        Filter::All => "rune-only-all",
        Filter::Waiting => "rune-only-waiting",
        Filter::Running => "rune-only-running",
        Filter::Idle => "rune-only-idle",
        Filter::Archived => "rune-only-archived",
    };
    let look = Button::new(s.i18n.t(picked))
        .trailing_with(|ink| icon(&icons::CARET_DOWN, GLYPH).color(ink))
        .on_press(|s: &mut State| s.toggle(Surface::Filter));
    let trigger = quiet(k, FILTER, look).help(s.i18n.t("rune-filter"));
    row()
        .w_full()
        .gap(SP_1)
        .items_center()
        .children(action_button(s, k, "sidebar", &icons::SIDEBAR_SIMPLE))
        .children(action_button(s, k, "nav-back", &icons::CARET_LEFT))
        .children(action_button(s, k, "nav-forward", &icons::CARET_RIGHT))
        .child(el().grow(1.0))
        .child(action_menu(s, k, layer, Surface::Filter, FILTER, trigger))
}

/// The two lists. Each says how many of its sessions wait for the person, so the one that is not open is not forgotten.
fn lists(s: &State, k: &Kit) -> El {
    let named = |id: &str, waits: usize| {
        let name = s.i18n.t(id);
        if waits == 0 {
            return name;
        }
        let said = [("name", name.into()), ("n", waits.into())];
        s.i18n.ta("rune-tab-waiting", &said)
    };
    let [chats, code] = s.model.waiting;
    let labels = [named("rune-tab-chats", chats), named("rune-tab-code", code)];
    let on = usize::from(s.model.tab == Tab::Code);
    tabs(k, "tabs", &labels, on, |s: &mut State, i, tx: &mut Tx| {
        let to = if i == 0 { Tab::Chats } else { Tab::Code };
        s.send(tx.clock(), Event::Tab(to));
    })
}

/// The search, in words, so that nobody has to know that it exists.
fn find(s: &State, k: &Kit) -> Option<El> {
    let a = actions::find("search")?;
    let name = a.name(&s.i18n);
    let keys = a.keycaps(KeyPlatform::current()).concat();
    let label = name.clone();
    let look = Button::new(name)
        .label_with(move |font, ink| {
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(SP_2)
                .items_center()
                .child(icon(&icons::MAGNIFYING_GLASS, GLYPH).color(ink))
                .child(
                    text(label)
                        .font(font)
                        .color(ink)
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                )
                .child(text(keys).font(font).color(ink))
        })
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press(s, tx);
        });
    let line = quiet(k, a.path.last()?, look).w_full();
    Some(row().w_full().child(line.fill(k.c.layer_03)))
}

fn help(s: &State, k: &Kit) -> Option<El> {
    let a = actions::find("help")?;
    let name = a.name(&s.i18n);
    let look = Button::new(name.clone())
        .label_with(|font, ink| text("?").font(font).color(ink))
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press(s, tx);
        });
    let button = quiet(k, a.path.last()?, look).help(name);
    Some(button.help_keys(a.keycaps(KeyPlatform::current())))
}

/// The tree, or why there is none yet. What is already shown stays under any trouble with a newer answer.
fn list(s: &State, k: &Kit) -> El {
    let (sessions, projects) = (&s.model.sessions, &s.model.projects);
    let area = col().w_full().grow(1.0).min_h(0.0);
    let wait = |area: El, read: Read| {
        let words = match read {
            Read::Projects => ("projects-waiting", "rune-wait-projects"),
            _ => ("sessions-waiting", "rune-wait-sessions"),
        };
        area.child(waiting(s, k, words.0, words.1, read))
    };
    if sessions.load.shown().is_none() {
        return match &sessions.load {
            Load::Failed {
                error: LoadError::Offline,
                ..
            } => area.child(skeleton_list(&still(k))),
            Load::Failed { error, .. } => area.child(failure(
                s,
                k,
                "sessions-failed",
                "rune-failed-sessions",
                error,
                Read::Sessions,
            )),
            _ if sessions.patience == Patience::Slow => wait(area, Read::Sessions),
            _ => area.child(skeleton_list(k)),
        };
    }
    // The sessions without their projects would be drawn twice, each time in another place.
    if matches!(projects.load, Load::Idle | Load::Loading { .. })
        && projects.patience != Patience::Slow
    {
        return area.child(skeleton_list(k));
    }
    let slow = |waits: bool, patience| waits && patience == Patience::Slow;
    let area = if slow(sessions.load.waiting_for().is_some(), sessions.patience) {
        wait(area, Read::Sessions)
    } else if slow(projects.load.waiting_for().is_some(), projects.patience) {
        wait(area, Read::Projects)
    } else {
        area
    };
    let trouble = |load: Option<&LoadError>, key, words, read| {
        let error = load.filter(|e| **e != LoadError::Offline)?;
        Some(failure(s, k, key, words, error, read))
    };
    area.children(trouble(
        sessions.load.error(),
        "sessions-failed",
        "rune-failed-sessions",
        Read::Sessions,
    ))
    .children(trouble(
        projects.load.error(),
        "projects-failed",
        "rune-failed-projects",
        Read::Projects,
    ))
    .child(rows(s, k))
}

fn rows(s: &State, k: &Kit) -> El {
    let rows = s.model.rows.clone();
    if rows.is_empty() {
        let id = match (s.model.filter, s.model.tab) {
            (Filter::All, Tab::Chats) => "rune-chats-none",
            (Filter::All, Tab::Code) => "set-connect-sessions-none",
            (Filter::Waiting, _) => "rune-waiting-none",
            _ => "rune-filter-none",
        };
        return empty(k, "sessions-empty", &icons::CHAT_CIRCLE, s.i18n.t(id), None);
    }
    let open = s.model.open.as_deref().map(crate::tree::session_key);
    let kit = k.clone();
    let count = rows.len();
    let keys = rows.clone();
    let list = col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_TREE,
            move |_: &State, i| Cow::Owned(keys[i].key()),
            move |s: &State, i| tree_line(s, &kit, &rows[i]),
        )
        .virtual_rows_version(s.model.rows_rev)
        .virtual_selected_row(open.as_deref());
    col()
        .key(TREE)
        .role("tree")
        .label(s.i18n.t("rune-sessions"))
        .focus_group()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_1)
        .scroll(ScrollSpec::default())
        .child(list)
}

/// One row. It is built again only when something in it changes: `memo` compares what it is made of.
fn tree_line(s: &State, k: &Kit, line: &Row) -> El {
    let key = line.key();
    let (saving, drop) = (
        s.model
            .saving(&key)
            .is_some_and(|p| p.patience != Patience::Quiet),
        s.drop.as_ref().filter(|d| d.0 == key).map(|d| d.1),
    );
    let look = (
        line,
        matches!(line, Row::Session { id, .. } if s.model.open.as_ref() == Some(id)),
        saving,
        drop,
    );
    let theme = (k.dark, s.feel, s.reduce_motion, s.i18n.lang.code());
    memo(format!("memo-{key}"), (look, theme), || {
        built();
        draw(s, k, line, look.1, saving, drop)
    })
}

fn sign_of(mark: Mark) -> Option<Sign> {
    match mark {
        Mark::Quiet => None,
        Mark::Finished => Some(Sign::Check),
        Mark::Working => Some(Sign::Dot(Tone::Accent)),
        Mark::Waiting => Some(Sign::Dot(Tone::Warning)),
    }
}

fn draw(s: &State, k: &Kit, line: &Row, selected: bool, saving: bool, drop: Option<Drop>) -> El {
    let i = &s.i18n;
    let key = line.key();
    let mut look = TreeRow {
        folded: line.folded(),
        selected,
        saving,
        drop,
        ..TreeRow::default()
    };
    // An open row leaves its sign to the ones under it.
    let shut = |folded: &bool, mark: &Mark| sign_of(*mark).filter(|_| *folded);
    let in_words = |mark: Mark| (mark != Mark::Quiet).then(|| mark_name(s, mark));
    let mut end = None;
    let mut said = Vec::new();
    match line {
        Row::Section {
            slot,
            name,
            folded,
            mark,
        } => {
            look.heading = true;
            look.title = name.clone().unwrap_or_else(|| {
                i.t(match slot {
                    Some(moe_proto::Slot::Pinned) => "rune-pinned",
                    Some(_) => "rune-ungrouped",
                    None => "rune-elsewhere",
                })
            });
            look.sign = shut(folded, mark);
            said.extend(in_words(*mark));
        }
        Row::Project {
            name,
            code,
            folded,
            mark,
            ..
        } => {
            look.title.clone_from(name);
            look.note.clone_from(code);
            look.sign = shut(folded, mark);
            said.extend(in_words(*mark));
            said.extend(code.clone());
        }
        Row::Workers {
            count,
            folded,
            mark,
            ..
        } => {
            look.depth = 1;
            look.title = i.ta("rune-workers", &[("n", (*count).into())]);
            look.sign = shut(folded, mark);
            said.extend(in_words(*mark));
        }
        Row::Session {
            title,
            project,
            card,
            worker,
            mark,
            archived,
            ..
        } => {
            look.depth = u8::from(project.is_some()) + u8::from(*worker);
            look.title.clone_from(title);
            look.sign = sign_of(*mark);
            if *mark == Mark::Waiting {
                look.calls = in_words(*mark);
            }
            said.push(mark_name(s, *mark));
            if let Some((code, of)) = card {
                let ink = code::colour_of(of, moe_kit::PROJECT_INKS);
                let pill = text(code.clone())
                    .font(k.ty.small)
                    .pill(0..code.len(), code_pill(k.dark, ink));
                end = Some(pill);
                said.push(code.clone());
            }
            if *archived {
                said.push(i.t("rune-archived"));
            }
        }
        Row::Nothing { of } => {
            let group = of.starts_with("section-");
            let words = if group {
                "rune-group-empty"
            } else {
                "set-connect-sessions-none"
            };
            return tree_note(k, 1, i.t(words)).key(key);
        }
    }
    if saving {
        said.push(i.t("rune-saving"));
    }
    said.insert(0, look.title.clone());
    look.said = said.join(", ");
    wired(tree_row(k, TREE, &key, &look, end), line, key)
}

/// What is carried while a row is dragged: its key.
struct Dragged(String);

/// What a row does.
fn wired(e: El, line: &Row, key: String) -> El {
    let (at, keyed, hovered, dropped) = (key.clone(), key.clone(), key.clone(), key.clone());
    let e = e
        .on_focus_change(move |s: &mut State, there, _: &mut Tx| {
            if there {
                s.at_row = Some(at.clone());
            }
        })
        .on_key(move |s: &mut State, ev, tx: &mut Tx| arrows(s, &keyed, ev, tx))
        .on_payload_hover(move |s: &mut State, h: &PayloadHover, _: &mut Tx| {
            let place = h.point().filter(|_| !h.left()).and_then(|p| {
                let from = &h.downcast_ref::<Dragged>()?.0;
                place(s, from, &hovered, p.y + p.y > p.h)
            });
            if place.is_some() || s.drop.as_ref().is_some_and(|d| d.0 == hovered) {
                s.drop = place.map(|p| (hovered.clone(), p));
            }
        })
        .on_payload_drop_as(move |s: &mut State, from: &Dragged, p, tx: &mut Tx| {
            s.drop = None;
            let (rows, all) = (&s.model.rows, s.model.listed());
            if let Some(cmd) = drop_on(rows, all, &from.0, &dropped, p.y + p.y > p.h) {
                s.send(tx.clock(), Event::Write(cmd));
            }
        });
    // Only the computer that has the order can change it, and there a session of the board stays where its card is.
    let moves = matches!(
        line,
        Row::Project { slot: Some(_), .. } | Row::Session { worker: false, .. }
    );
    let e = if moves {
        let from = key.clone();
        e.on_drag_payload(move |s: &State| {
            let dragged = || rune::DragPayload::new(Dragged(from.clone()));
            s.model.local.then(dragged)
        })
        .on_payload_drag_end(|s: &mut State, _, _: &mut Tx| s.drop = None)
    } else {
        e
    };
    let Row::Session { id, .. } = line else {
        return e.on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Fold(key.clone()));
        });
    };
    let (id, rested) = (id.clone(), id.clone());
    e.on_press(move |s: &mut State, tx: &mut Tx| {
        s.peek = None;
        s.send(tx.clock(), Event::Open(id.clone()));
    })
    .on_hover_change(move |s: &mut State, over, tx: &mut Tx| {
        if over {
            s.look_at(tx.clock(), &rested, key.clone());
        } else if s.peek.as_ref().is_some_and(|p| p.1 == key) {
            s.peek = None;
        }
    })
}

fn place(s: &State, from: &str, onto: &str, after: bool) -> Option<Drop> {
    drop_on(&s.model.rows, s.model.listed(), from, onto, after)?;
    Some(match (onto.starts_with("section-"), after) {
        (true, _) => Drop::Into,
        (false, true) => Drop::After,
        (false, false) => Drop::Before,
    })
}

/// Left closes a row, or goes to the one it is under; right opens it. Up and down are the list's own.
fn arrows(s: &mut State, key: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.cmd || ev.mods.alt || ev.mods.shift || ev.mods.ctrl {
        return false;
    }
    let rows = s.model.rows.clone();
    let Some(at) = rows.iter().position(|r| r.key() == key) else {
        return false;
    };
    match (&ev.key, rows[at].folded()) {
        (Key::Left, Some(false)) | (Key::Right, Some(true)) => {
            s.send(tx.clock(), Event::Fold(key.to_string()));
        }
        (Key::Left, _) => {
            let up = rows[..at].iter().rev().find(|r| match (r, &rows[at]) {
                (Row::Workers { .. }, Row::Session { worker, .. }) => *worker,
                (Row::Workers { .. }, _) => false,
                (Row::Project { .. }, line) => !matches!(line, Row::Project { .. }),
                (Row::Section { .. }, _) => true,
                _ => false,
            });
            if let Some(up) = up {
                tx.scroll_into_view(up.key());
                tx.focus(up.key(), true);
            }
        }
        (Key::Right, _) => {}
        _ => return false,
    }
    true
}

fn skeleton_list(k: &Kit) -> El {
    col()
        .key("sessions-skeleton")
        .busy(true)
        .w_full()
        .padding(SP_4)
        .gap(SP_4)
        .children((0..8).map(|_| skeleton(k, 2)))
}

#[cfg(not(test))]
fn built() {}

#[cfg(test)]
fn built() {
    tests::BUILT.with(|b| b.set(b.get() + 1));
}

#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod tests;
