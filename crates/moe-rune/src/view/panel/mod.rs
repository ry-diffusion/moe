//! The panes beside the conversation: the columns, the heads and the ones that float. What a pane shows is a file of its own, and one arm of
//! [`body`].

mod browser;
pub(super) mod design;
pub(super) mod manager;
mod plugin;
mod side;

use moe_core::tiles::{Layout, Node, Pane};
use moe_kit::button::quiet_icon;
use moe_kit::{BAR_H, icons, panel as look};
use rune::{El, Key, KeyEvent, Tx, el};
use rune_kit::{IconButton, Kit};

use crate::actions;
use crate::app::{State, Surface};
use crate::commands::action_menu;
use crate::panel::{self, slug};

/// What the pane shows. `key` is the session's.
fn body(s: &State, k: &Kit, layer: &mut Vec<El>, key: &str, pane: Pane) -> El {
    match pane {
        Pane::Side => side::body(s, k, layer, key),
        Pane::Artifact => crate::view::talk::artifact::pane(s, k, layer, key),
        Pane::Browser => browser::body(s, k, layer, key),
        Pane::Design => design::body(s, k, layer, key),
        Pane::Plugin => plugin::body(s, k, layer, key),
        Pane::Resources => manager::body(s, k, layer, key),
        _ => el(),
    }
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
    let Some(l) = panel::layout(s) else {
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
            Node::Stack { id, children, .. } => Some(column(s, k, layer, key, l, *id, children)),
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
        let head = look::head(k, title(s, k, pane), ends(s, k, layer, pane));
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
        let key = format!("panel-tab-{}", slug(pane));
        let tab = look::tab(k, &key, Some(icon), a.name(&s.i18n), pane == on);
        Some(tab.on_press(move |s: &mut State| panel::show(s, pane)))
    });
    let tabs = look::tabs("panel-tabs", s.i18n.t("panels-open"), tabs.collect());
    let head = look::head(k, tabs, ends(s, k, layer, on));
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

fn title(s: &State, k: &Kit, pane: Pane) -> El {
    panel::about_pane(pane).map_or_else(el, |(a, icon)| look::title(k, icon, a.name(&s.i18n)))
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

/// The panes that float over the conversation, the last touched on top.
pub(super) fn floating(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    room: (f32, f32),
) -> Vec<El> {
    let popups = panel::layout(s).map(|l| l.popups.clone());
    let one = |p: moe_core::tiles::Popup| {
        let (pane, (x, y, w, h)) = (p.pane, p.frame.clamped(room));
        let head = look::head(k, title(s, k, pane), ends(s, k, layer, pane));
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
