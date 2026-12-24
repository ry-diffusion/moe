//! `rune-kit`'s menu, which opens at once by design, with the plan's entrance: it grows from its trigger on the `mover` spring. With Reduce Motion `rune-motion` turns the same transition into a short fade.

use rune::{El, Tx, Vec2, el};
use rune_kit::{Keybind, Kit, Menu, MenuItem};

use crate::motion::grow_last;

#[derive(Default)]
pub struct Choice {
    pub key: &'static str,
    pub label: String,
    /// For one of several of which one is in use: whether it is this one.
    pub on: Option<bool>,
    /// The shortcut, a label for each key.
    pub keys: Vec<String>,
    /// Why it cannot be picked now: it is dimmed and says so.
    pub off: Option<String>,
    /// The part of the menu it is in. There is a line between two parts.
    pub part: u8,
}

/// Where a menu opens.
pub enum Anchor {
    /// Under what opens it.
    Trigger(El),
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
    let before = layer.len();
    // The only faint words in a menu are why an item is off, and the whole item is dimmed on top of that.
    let k = &mut k.clone();
    k.c.text_faint = k.c.text_base;
    let menu = Menu::new(key).open(open).on_close(close).min_width(wide);
    let (menu, trigger) = match from {
        Anchor::Trigger(trigger) => (menu.trigger(trigger), true),
        Anchor::Point((x, y), part) => (menu.at(x, y).focus_return(part), false),
        Anchor::Part(part) => (menu.focus_return(part), false),
    };
    let mut part = choices.first().map_or(0, |c| c.part);
    let menu = choices
        .into_iter()
        .enumerate()
        .fold(menu, |mut menu, (i, c)| {
            if std::mem::replace(&mut part, c.part) != c.part {
                menu = menu.separator_keyed(format!("part-{part}"));
            }
            let pick = pick.clone();
            let mut item = MenuItem::new(c.label).key(c.key);
            if let Some(on) = c.on {
                item = item.radio(on);
            }
            if !c.keys.is_empty() {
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
    grow_last(k, layer, before, Vec2::new(0.0, 0.0));
    trigger
}
