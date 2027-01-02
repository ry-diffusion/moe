//! The panes beside the conversation: the columns, the heads and the ones that float. What a pane shows is a file of its own, and one arm of
//! [`body`].

pub(super) mod design;
pub(super) mod manager;
mod plugin;
mod side;

use moe_core::tiles::{Layout, Node, Pane};
use moe_kit::button::{quiet_icon, small};
use moe_kit::feedback::loading;
use moe_kit::{BAR_H, bar_h, icons, panel as look};
use rune::{El, Key, KeyEvent, Tx, col, el};
use rune_kit::{ButtonVariant, IconButton, Kit};

use crate::actions;
use crate::app::{State, Surface};
use crate::commands::action_menu;
use crate::load::LoadError;
use crate::model::{Fetch, Patience, Read};
use crate::panel::{self, slug};

mod activity;
mod changes;
mod tasks;
mod terminal;

/// What the pane shows. `key` is the session's.
pub(super) fn body(s: &State, k: &Kit, layer: &mut Vec<El>, key: &str, pane: Pane) -> El {
    // What these read and what the person has in hand there is of the active tab only: in another they are drawn before the screen is, as if it
    // were that one. A shell and what was made there know of which conversation they are.
    if !s.model.of(key).is_active() && !matches!(pane, Pane::Terminal | Pane::Artifact) {
        return crate::view::tab::pane_beside(s, k, key, pane);
    }
    match pane {
        Pane::Terminal => terminal::body(s, k, key),
        Pane::Changes => changes::body(s, k, key),
        Pane::Tasks => tasks::body(s, k, key),
        Pane::Activity => activity::body(s, k, key),
        Pane::Side => side::body(s, k, layer, key),
        Pane::Artifact => crate::view::talk::artifact::pane(s, k, layer, key),
        Pane::Design => design::body(s, k, layer, key),
        Pane::Plugin => plugin::body(s, k, layer, key),
        Pane::Resources => manager::body(s, k, layer, key),
        _ => el(),
    }
}

/// The questions the panes ask.
pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    changes::ask(s, k, layer, window);
    tasks::ask(s, k, layer, window);
    terminal::ask(s, k, layer, window);
}

/// What is there instead of what a pane reads: it waits, it takes long, or it did not come. Over what is there already only the last one shows.
fn lacks<T>(
    s: &State,
    k: &Kit,
    f: &Fetch<T>,
    (failed, wait): (&str, &str),
    read: Read,
) -> Option<El> {
    let there = f.shown().is_some();
    let key = format!("lacks-{failed}");
    match f.load.error() {
        Some(LoadError::Offline) if there => None,
        // It comes with the connection, of which the window already tells.
        Some(LoadError::Offline) => Some(loading(k).key(key)),
        Some(error) => Some(super::failure(s, k, "pane-failed", failed, error, read).key(key)),
        None if there => None,
        None => match f.patience {
            Patience::Quiet => None,
            Patience::Waiting => Some(loading(k).key(key)),
            Patience::Slow => Some(super::waiting(s, k, "pane-waits", wait, read).key(key)),
        },
    }
}

/// An action of the registry with its name, in a pane. While it cannot be done it is there, off and with the reason.
fn act(s: &State, k: &Kit, id: &str, strong: bool) -> Option<El> {
    let a = actions::find(id)?;
    let off = a.blocked(s);
    let button = small(k, a.path.last()?, a.name(&s.i18n), |b| {
        let is = if strong {
            ButtonVariant::Submit
        } else {
            ButtonVariant::GhostMuted
        };
        b.variant(is)
            .disabled(off.is_some())
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.from_keys = false;
                a.press(s, tx);
            })
    });
    Some(button.help(off.unwrap_or_else(|| a.help(&s.i18n))))
}

/// The conversation with the panes that have room beside it; or, in a window with no room for both, only the pane in use.
pub(super) fn beside(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    room: (f32, f32),
    talk: El,
) -> El {
    let Some(l) = panel::layout_of(s, key) else {
        return talk;
    };
    let Node::Stack { id, children, .. } = &l.root else {
        return talk;
    };
    let shown = panel::columns(l, panel::at(s), room.0);
    let mut talk = Some(talk);
    let mut parts = Vec::new();
    for n in &shown {
        let part = match &children[*n] {
            Node::Tile { .. } => talk.take(),
            Node::Stack { id, children, .. } => {
                let panes = column(s, k, layer, key, l, *id, children);
                // The bar of the window is over the conversation only.
                Some(look::beside(bar_h(k), panes))
            }
        };
        parts.extend(part.map(|e| (children[*n].flex(), e)));
    }
    // With a column left out the others have no neighbour to give room to.
    let whole = shown.len() == children.len();
    in_a_line(s, k, whole.then_some(*id), "columns", false, parts)
}

/// The dock with its tabs or with all its panes one over the other, or the column of a pane alone.
fn column(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    l: &Layout,
    id: u64,
    children: &[Node],
) -> El {
    let panes = children.iter().filter_map(|c| match c {
        Node::Tile { pane, flex } => Some((*pane, *flex)),
        Node::Stack { .. } => None,
    });
    let panes: Vec<_> = panes.collect();
    let alone = |s: &State, layer: &mut Vec<El>, pane| {
        let head = look::head(title(s, k, key, pane), ends(s, k, layer, pane));
        framed(s, k, layer, key, pane, head)
    };
    if l.side_split || panes.iter().any(|(p, _)| l.is_tiled(*p)) {
        let parts = panes
            .iter()
            .map(|(p, flex)| (*flex, alone(s, layer, *p)))
            .collect();
        return in_a_line(s, k, Some(id), &format!("column-{id}"), true, parts);
    }
    let Some(on) = l.active_side_pane() else {
        return el();
    };
    let tabs = panes.iter().filter_map(|(p, _)| {
        let (pane, (a, icon)) = (*p, panel::about_pane(*p)?);
        let name = name_of(s, key, pane, a);
        let key = format!("panel-tab-{}", slug(pane));
        let tab = look::tab(k, &key, Some(icon), name, pane == on);
        Some(tab.on_press(move |s: &mut State| panel::show(s, pane)))
    });
    let tabs = look::tabs("panel-tabs", s.i18n.t("panels-open"), tabs.collect());
    let head = look::head(tabs, ends(s, k, layer, on));
    framed(s, k, layer, key, on, head)
}

/// Parts beside or over each other with a line to drag between each two. `stack` is where the tree keeps their sizes; without it they stay.
fn in_a_line(
    s: &State,
    k: &Kit,
    stack: Option<u64>,
    key: &str,
    stacked: bool,
    parts: Vec<(f32, El)>,
) -> El {
    let total: f32 = parts.iter().map(|p| p.0).sum();
    let (mut rest, mut after, mut many) = (None::<El>, 0.0, 0);
    for (n, (flex, part)) in parts.into_iter().enumerate().rev() {
        let all = flex + after;
        rest = Some(match rest {
            None => part,
            Some(rest) => {
                let before = total - all;
                let moved = stack.map(|stack| {
                    let moved = move |s: &mut State, share: f32| {
                        if let Some(l) = panel::layout_mut(s) {
                            l.drag(stack, n, (before + share * all) / total);
                        }
                    };
                    Box::new(moved) as Box<dyn Fn(&mut State, f32)>
                });
                look::split(
                    k,
                    format!("{key}-{n}"),
                    stacked,
                    flex / all,
                    part,
                    rest,
                    [1, many],
                    s.i18n.t("panels-resize"),
                    moved,
                )
            }
        });
        after = all;
        many += 1;
    }
    rest.unwrap_or_else(el)
}

fn title(s: &State, k: &Kit, key: &str, pane: Pane) -> El {
    let name = |(a, icon): (&actions::Action, _)| look::title(k, icon, name_of(s, key, pane, a));
    panel::about_pane(pane).map_or_else(el, name)
}

/// What a pane is called: the one of an issue that waits for the person is that issue.
pub(super) fn name_of(s: &State, key: &str, pane: Pane, a: &actions::Action) -> String {
    let shown = (pane == Pane::Artifact).then(|| crate::artifacts::shown_in(s, key));
    let issue = shown.flatten();
    let issue = issue.and_then(|(at, _)| crate::artifacts::issue_in(s, key, at));
    match issue {
        Some((_, code)) => s.i18n.ta("art-plan-issue", &[("code", code.into())]),
        None => a.name(&s.i18n),
    }
}

/// Where it goes, and closing it.
fn ends(s: &State, k: &Kit, layer: &mut Vec<El>, pane: Pane) -> Vec<El> {
    let open = Surface::PanelPlace(pane);
    let name = s.i18n.t("panel-place");
    let place = IconButton::new(&icons::ARROW_SQUARE_OUT)
        .label(name.clone())
        .on_press(move |s: &mut State| s.toggle(open));
    let place = quiet_icon(k, &format!("panel-place-{}", slug(pane)), place).help(name);
    let place = action_menu(s, k, layer, open, "panel-place", place);
    let close = actions::find("panel-close").map(|a| {
        let name = a.name(&s.i18n);
        let close = IconButton::new(&icons::X).label(name.clone()).on_press(
            move |s: &mut State, tx: &mut Tx| {
                panel::touch(s, pane);
                a.press(s, tx);
            },
        );
        quiet_icon(k, &format!("panel-close-{}", slug(pane)), close).help(name)
    });
    [Some(place), close].into_iter().flatten().collect()
}

fn framed(s: &State, k: &Kit, layer: &mut Vec<El>, key: &str, pane: Pane, head: El) -> El {
    let inside = body(s, k, layer, key, pane);
    look::pane(k, format!("panel-{}-{key}", slug(pane)), head, inside)
}

/// A pane in the place of the conversation, with the name of its action over it.
pub(super) fn page(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    (pane, wide): (Pane, f32),
) -> El {
    let inside = match pane {
        Pane::Changes => changes::page(s, k, key, wide),
        // What scrolls passes under the bar; what does not starts below it.
        _ => body(s, k, layer, key, pane).pt(bar_h(k)),
    };
    col()
        .key(format!("page-{}-{key}", slug(pane)))
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(inside)
}

/// What closes the page, at the end of the bar.
pub(super) fn page_close(s: &State, k: &Kit, pane: Pane) -> El {
    let name = s.i18n.t("page-close");
    let close = IconButton::new(&icons::X)
        .label(name.clone())
        .on_press(move |s: &mut State| panel::close(s, pane));
    quiet_icon(k, "page-close", close).help(name)
}

/// The panes that float over the conversation, the last touched on top.
pub(super) fn floating(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    room: (f32, f32),
) -> Vec<El> {
    let popups = panel::layout_of(s, key).map(|l| l.popups.clone());
    let one = |p: moe_core::tiles::Popup| {
        let (pane, (x, y, w, h)) = (p.pane, p.frame.clamped(room));
        let head = look::head(title(s, k, key, pane), ends(s, k, layer, pane));
        let inside = body(s, k, layer, key, pane);
        look::floating(
            k,
            format!("panel-{}-{key}", slug(pane)),
            BAR_H,
            [x, y, w, h],
            head,
            inside,
            move |s: &mut State, corner, from, far, _: &mut Tx| {
                panel::dragged(s, pane, corner, from, far, room);
            },
        )
        // Escape is the shell's in a terminal.
        .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let closes = ev.key == Key::Escape && pane != Pane::Terminal;
            if closes {
                panel::close(s, pane);
            }
            closes
        })
    };
    popups.unwrap_or_default().into_iter().map(one).collect()
}
