//! `rune-kit`'s menu, which opens at once by design, with the plan's entrance: it grows from its trigger on the `mover` spring. With Reduce Motion `rune-motion` turns the same transition into a short fade.

use rune::{El, Vec2};
use rune_kit::{Kit, Menu, MenuItem};

use crate::motion::grow_last;

pub struct Choice {
    pub key: &'static str,
    pub label: String,
    pub on: bool,
}

/// A menu that picks one of `choices`. `pick` gets the index; both callbacks must close it.
pub fn pick_one<S: 'static>(
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    trigger: El,
    open: bool,
    choices: Vec<Choice>,
    pick: impl Fn(&mut S, usize) + Clone + 'static,
    close: impl Fn(&mut S) + 'static,
) -> El {
    let before = layer.len();
    let menu = Menu::new(key).trigger(trigger).open(open).on_close(close);
    let trigger = choices
        .into_iter()
        .enumerate()
        .fold(menu, |menu, (i, c)| {
            let pick = pick.clone();
            menu.item(
                MenuItem::new(c.label)
                    .key(c.key)
                    .radio(c.on)
                    .on_select(move |s: &mut S| pick(s, i)),
            )
        })
        .build(k, layer);
    grow_last(k, layer, before, Vec2::new(0.0, 0.0));
    trigger
}
