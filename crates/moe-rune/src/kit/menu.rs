//! `rune-kit`'s menu, which opens at once by design, with the plan's entrance: it grows from its trigger on the `mover` spring. With Reduce Motion `rune-motion` turns the same transition into a short fade.

use rune::{El, SpringPair, Transition, Vec2};
use rune_kit::{Kit, Menu, MenuItem};

use super::motion;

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
    let grow = Transition::scale_anchor(0.96, Vec2::new(0.0, 0.0))
        .springs(SpringPair::new(motion::move_base(), motion::move_base()));
    // The surface is the last thing an open menu puts in the layer (a scrim may come before it).
    if layer.len() > before
        && let Some(surface) = layer.pop()
    {
        layer.push(surface.transition(grow));
    }
    trigger
}
