//! `rune-kit`'s menu, which opens at once by design, with the plan's entrance: it grows from its trigger on the `mover` spring. With Reduce Motion `rune-motion` turns the same transition into a short fade.

use rune::{El, Icon, Tx, Vec2, el, icon};
use rune_kit::{Keybind, Kit, Menu, MenuItem, Placement};

use crate::motion::grow_last;
use crate::values::{IC_MD, RAD_MD};
use crate::{Width, width};

#[derive(Default)]
pub struct Choice {
    pub key: String,
    pub label: String,
    /// What it does, in a second line.
    pub about: Option<String>,
    /// What is before the name.
    pub lead: Option<El>,
    /// The name of the part of the menu that starts here.
    pub head: Option<String>,
    /// For one of several of which one is in use: whether it is this one.
    pub on: Option<bool>,
    /// The shortcut, a label for each key.
    pub keys: Vec<String>,
    /// Why it cannot be picked now: it is dimmed and says so.
    pub off: Option<String>,
    /// The part of the menu it is in. There is a line between two parts.
    pub part: u8,
}

/// The icon before the name of an item. Every item that does something has one (card MOE-1365).
pub fn lead(k: &Kit, i: &'static Icon) -> El {
    icon(i, IC_MD).color(k.c.icon_muted).a11y_hidden()
}

/// Where a menu opens.
pub enum Anchor {
    /// Under what opens it.
    Trigger(El),
    /// Over what opens it, which is at the bottom of the window: from its start, or up to its `end`.
    Above { trigger: El, end: bool },
    /// At this point of the window, for the part with this key, which has the focus again when it closes.
    Point((f32, f32), String),
    /// Under the part keyed `<key>-trigger`, which is drawn elsewhere (in a long list, say). The part with this key has the focus again when it
    /// closes.
    Part(String),
}

/// A menu that picks one of `choices`, at least `wide`. `pick` gets the index; both callbacks must close it, and `close` runs after a pick too.
pub fn pick_one<S: 'static>(
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    from: Anchor,
    wide: f32,
    open: bool,
    choices: Vec<Choice>,
    pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    close: impl Fn(&mut S) + 'static,
) -> El {
    pick_under(k, layer, key, from, wide, open, None, choices, pick, close)
}

/// The same with a card over the items: whose they are.
#[expect(clippy::too_many_arguments, reason = "the one above, and its card")]
pub fn pick_under<S: 'static>(
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    from: Anchor,
    wide: f32,
    open: bool,
    card: Option<El>,
    choices: Vec<Choice>,
    pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    close: impl Fn(&mut S) + 'static,
) -> El {
    let before = layer.len();
    // Why an item is off is faint too, and the whole item is dimmed on top of that; the name of a part and what an item does are not dimmed.
    let explains = choices
        .iter()
        .any(|c| c.about.is_some() || c.head.is_some());
    let k = &mut k.clone();
    // Its corners go around the ones of its lines.
    k.radius.md = RAD_MD;
    k.c.text_faint = if explains {
        k.c.text_muted
    } else {
        k.c.text_base
    };
    let menu = Menu::new(key).open(open).on_close(close).min_width(wide);
    let mut grows = Vec2::new(0.0, 0.0);
    let (menu, trigger) = match from {
        Anchor::Above { trigger, end } => {
            grows = Vec2::new(if end { 1.0 } else { 0.0 }, 1.0);
            let place = if end {
                Placement::TopEnd
            } else {
                Placement::TopStart
            };
            (menu.trigger(trigger).placement(place), true)
        }
        Anchor::Trigger(trigger) => (menu.trigger(trigger), true),
        Anchor::Point((x, y), part) => (menu.at(x, y).focus_return(part), false),
        Anchor::Part(part) => (menu.focus_return(part), false),
    };
    let menu = match card {
        Some(card) => menu.custom(card).separator_keyed("card"),
        None => menu,
    };
    let mut part = choices.first().map_or(0, |c| c.part);
    let menu = choices
        .into_iter()
        .enumerate()
        .fold(menu, |mut menu, (i, c)| {
            if std::mem::replace(&mut part, c.part) != c.part {
                menu = menu.separator_keyed(format!("part-{part}"));
            }
            if let Some(head) = c.head {
                menu = menu.group_label(head);
            }
            let pick = pick.clone();
            let mut item = MenuItem::new(c.label).key(c.key);
            if let Some(lead) = c.lead {
                item = item.lead(lead);
            }
            if let Some(about) = c.about {
                item = item.description(about);
            }
            if let Some(on) = c.on {
                item = item.radio(on);
            }
            if !c.keys.is_empty() && width(k) != Width::Compact {
                item = item.shortcut_keybind(Keybind::new(&c.keys));
            }
            menu.item(match c.off {
                Some(why) => item.aria_disabled(true).description(why),
                None => item.on_select_tx(move |s: &mut S, tx| pick(s, i, tx)),
            })
        });
    let trigger = if trigger {
        menu.build(k, layer)
    } else {
        menu.build_overlay(k, layer);
        el()
    };
    grow_last(k, layer, before, grows);
    trigger
}
