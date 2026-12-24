//! What draws the registry of [`actions`](crate::actions): its buttons, its menus, the search and the help.

use moe_kit::button::icon_button;
use moe_kit::commands::{Command, command_list, described, section};
use moe_kit::dialog::{dialog, from_the_middle};
use moe_kit::menu::{Choice, pick_one};
use moe_kit::{PALETTE_H, PALETTE_W, SP_2, SP_3, icons};
use rune::{El, Icon, Key, KeyEvent, KeyPlatform, Tx, col, row};
use rune_kit::{IconButton, Kit, TextInput};

use crate::actions::{self, ACTIONS, Action, Group};
use crate::app::{State, Surface};

/// The button of an action that is always on screen, keyed as its path says. The name and the shortcut show when the pointer rests on it.
pub(crate) fn action_button(s: &State, k: &Kit, id: &str, i: &'static Icon) -> Option<El> {
    let a = actions::find(id)?;
    let name = a.name(&s.i18n);
    let look = IconButton::new(i)
        .label(name.clone())
        .disabled(a.blocked(s).is_some())
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press(s, tx);
        });
    let button = icon_button(k, a.path.last()?, look).help(name);
    Some(button.help_keys(a.keycaps(KeyPlatform::current())))
}

/// The menu of the actions that say `trigger` in their path, opened by `button`.
pub(crate) fn action_menu(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    surface: Surface,
    trigger: &str,
    button: El,
) -> El {
    let entries = actions::menu(trigger);
    let choices = entries
        .iter()
        .map(|a| Choice {
            key: a.path[1],
            label: a.name(&s.i18n),
            on: a.on.map(|on| on(s)),
            keys: a.keycaps(KeyPlatform::current()),
            off: a.blocked(s),
        })
        .collect();
    pick_one(
        k,
        layer,
        &format!("{trigger}-menu"),
        button,
        s.surface == Some(surface),
        choices,
        move |s: &mut State, i, tx: &mut Tx| {
            s.from_keys = false;
            entries[i].press(s, tx);
        },
        // What was picked may have opened something else.
        move |s: &mut State| {
            s.surface.take_if(|open| *open == surface);
        },
    )
}

/// What has no button of its own.
pub(crate) fn more(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let look = IconButton::new(&icons::DOTS_THREE)
        .label(s.i18n.t("act-more"))
        .on_press(|s: &mut State| s.toggle(Surface::More));
    let button = icon_button(k, "more", look).help(s.i18n.t("act-more"));
    action_menu(s, k, layer, Surface::More, "more", button)
}

pub(crate) fn dialogs(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let (searching, helping) = (
        s.surface == Some(Surface::Search),
        s.surface == Some(Surface::Help),
    );
    if s.from_keys && (searching || helping) {
        from_the_middle();
    }
    let title = |id: &str| actions::find(id).map_or_else(String::new, |a| a.name(&s.i18n));
    let search = title("search");
    dialog(k, layer, window, "search", &search, searching, |d| {
        d.header(false)
            .width(PALETTE_W)
            .height(PALETTE_H)
            .child(palette(s, k, &search))
            .on_close(|s: &mut State| s.surface = None)
    });
    dialog(k, layer, window, "help", &title("help"), helping, |d| {
        let groups = Group::ALL.map(|g| {
            let rows = ACTIONS.iter().filter(|a| a.group == g).map(|a| {
                let keys = a.keycaps(KeyPlatform::current());
                let key = format!("help-{}", a.id);
                described(k, &key, a.name(&s.i18n), a.help(&s.i18n), &keys)
            });
            section(k, g.name(&s.i18n), rows)
        });
        d.width(PALETTE_W)
            .body_padded(true)
            .body_scrollable(true)
            .close_label(s.i18n.t("act-close"))
            .child(col().w_full().gap(SP_3).children(groups))
            .on_close(|s: &mut State| s.surface = None)
    });
}

/// The actions that match what was typed, and which one Return does: the one pointed at, or else the first that can be done.
fn found(s: &State) -> (Vec<&'static Action>, Option<usize>) {
    let found = actions::search(&s.i18n, &s.query.text);
    let free = |a: &&&Action| a.blocked(s).is_none();
    let pointed = found
        .iter()
        .filter(free)
        .find(|a| Some(a.id) == s.pointed)
        .or_else(|| found.iter().find(free))
        .map(|a| a.id);
    let at = found.iter().position(|a| Some(a.id) == pointed);
    (found, at)
}

fn palette(s: &State, k: &Kit, label: &str) -> El {
    let (found, at) = found(s);
    let commands = found
        .iter()
        .map(|a| {
            let off = a.blocked(s);
            Command {
                key: a.id,
                title: a.name(&s.i18n),
                off: off.is_some(),
                detail: off.unwrap_or_else(|| a.help(&s.i18n)),
                keys: a.keycaps(KeyPlatform::current()),
            }
        })
        .collect();
    let line = TextInput::new(&s.query)
        .label(label)
        .placeholder(s.i18n.t("act-search-placeholder"))
        .width(None)
        .autofocus()
        .active_descendant(at.map(|at| format!("commands-option-{}", found[at].id)))
        .on_edit(|s: &mut State| &mut s.query)
        .on_change(|s: &mut State, _: &mut Tx| s.pointed = None)
        .on_key_preview(typed)
        .build(k)
        .w_full();
    let list = command_list(
        k,
        "commands",
        s.i18n.t("act-search-none"),
        commands,
        at,
        |s: &mut State, id| s.pointed = actions::find(id).map(|a| a.id),
        |s: &mut State, id, tx| choose(s, id, tx),
    );
    col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(SP_3)
        .gap(SP_2)
        .child(row().key("query").w_full().child(line))
        .child(list)
}

fn choose(s: &mut State, id: &str, tx: &mut Tx) {
    // The search is over the whole window: what it opens does not come from the button pressed before it.
    s.from_keys = true;
    if let Some(a) = actions::find(id) {
        a.press(s, tx);
    }
}

/// The keys of the list, while the words stay in the line above it.
fn typed(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let (found, at) = found(s);
    let Some(at) = at else {
        return matches!(ev.key, Key::Up | Key::Down | Key::Enter);
    };
    let n = found.len();
    let mut around: Box<dyn Iterator<Item = usize>> = match ev.key {
        Key::Down => Box::new((1..=n).map(|d| (at + d) % n)),
        Key::Up => Box::new((1..=n).map(|d| (at + n - d) % n)),
        Key::Enter => {
            choose(s, found[at].id, tx);
            return true;
        }
        _ => return false,
    };
    let next = around.find(|i| found[*i].blocked(s).is_none());
    drop(around);
    s.pointed = next.map(|i| found[i].id);
    true
}

/// The shortcuts, for the keys nothing in focus wanted.
pub(crate) fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(a) = ACTIONS.iter().find(|a| a.keybind().matches_tx(ev, tx)) else {
        return false;
    };
    s.from_keys = true;
    a.press(s, tx);
    true
}
