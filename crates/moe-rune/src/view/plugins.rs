//! What the plugins draw around the box where a message is written (`moe-ui`, `bands.rs`): their numbers and modes in the row under it, whose
//! menu has all that can be pressed, and over it what they want seen.

use moe_kit::button::small;
use moe_kit::floating::on_glass;
use moe_kit::menu::{Anchor, Choice, pick_one};
use moe_kit::{IC_SM, MENU_MACHINE_W, beside as look, composer, icons};
use moe_proto::{PluginButton, PluginButtonStyle};
use rune::{El, Tx};
use rune_kit::{ButtonVariant, Kit};

use crate::app::{State, Surface};
use crate::plugins::{self, Press, act, band, facts, press};

/// A button of a plugin. `key` is its place.
pub(super) fn button(k: &Kit, key: &str, plugin: &str, b: &PluginButton) -> El {
    let (of, action) = (plugin.to_string(), b.action.clone());
    let look = match b.style {
        PluginButtonStyle::Primary => ButtonVariant::Submit,
        PluginButtonStyle::Danger => ButtonVariant::Danger,
        PluginButtonStyle::Ghost => ButtonVariant::GhostMuted,
        PluginButtonStyle::Secondary | PluginButtonStyle::Unknown => ButtonVariant::default(),
    };
    small(k, key, b.label.clone(), |at| {
        at.variant(look)
            .disabled(b.disabled)
            .on_press(move |s: &mut State, tx: &mut Tx| act(s, tx.clock(), &of, &action))
    })
}

/// The button in the row under the box: what is on and the numbers. `None` where no plugin has any.
pub(super) fn chin(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let ui = plugins::ui(s)?;
    let mut all = Vec::new();
    for (part, b) in (0_u8..).zip(&ui.bands) {
        let modes = b
            .chips
            .iter()
            .map(|c| (&c.label, Some(c.on), false, &c.action));
        let buttons = b.buttons.iter();
        let buttons = buttons.map(|x| (&x.label, None, x.disabled, &x.action));
        for (label, on, off, action) in modes.chain(buttons) {
            let choice = Choice {
                key: format!("plugin-does-{}", all.len()),
                label: label.clone(),
                on,
                off: off.then(String::new),
                part,
                ..Choice::default()
            };
            all.push((choice, (false, b.plugin.clone(), action.clone())));
        }
    }
    for v in &ui.views {
        let choice = Choice {
            key: format!("plugin-does-{}", all.len()),
            label: v.title.clone(),
            about: v.badge.as_ref().map(|b| b.text.clone()),
            part: u8::MAX,
            ..Choice::default()
        };
        all.push((choice, (true, v.plugin.clone(), v.id.clone())));
    }
    let words = facts(&ui.bands).join(" · ");
    if all.is_empty() && words.is_empty() {
        return None;
    }
    let title = s.i18n.t("tb-status-actions");
    let (name, words) = if words.is_empty() {
        (title, s.i18n.t("set-plugins"))
    } else {
        (format!("{title}: {words}"), words)
    };
    let lead = Some((&icons::LIGHTNING, IC_SM));
    let look = (true, false);
    let trigger = composer::picker(k, "composer-plugins", name, lead, words, look, |b| {
        b.disabled(all.is_empty())
            .on_press(|s: &mut State| s.toggle(Surface::Plugins))
    });
    let (choices, acts): (Vec<_>, Vec<_>) = all.into_iter().unzip();
    let menu = pick_one(
        &on_glass(k),
        layer,
        "plugins",
        Anchor::Above {
            trigger,
            end: false,
        },
        MENU_MACHINE_W,
        s.surface == Some(Surface::Plugins),
        choices,
        move |s: &mut State, n, tx: &mut Tx| {
            s.surface = None;
            let (is_screen, plugin, what) = acts[n].clone();
            if is_screen {
                plugins::show(s, plugin, what);
            } else {
                act(s, tx.clock(), &plugin, &what);
            }
        },
        |s: &mut State| {
            s.surface.take_if(|open| *open == Surface::Plugins);
        },
    );
    // With no room for all of the row its words are cut.
    Some(menu.min_w(0.0).shrink())
}

/// What they want seen, over the box: each notice with its buttons, and the band the agent draws, one line until it is opened.
pub(super) fn notices(s: &State, k: &Kit) -> Vec<El> {
    let Some(ui) = plugins::ui(s) else {
        return Vec::new();
    };
    let bands = ui.bands.iter().enumerate();
    let told = bands.filter_map(|(n, b)| {
        let notice = b.notice.as_ref()?;
        let buttons = notice.buttons.iter().enumerate();
        let ends = buttons.map(|(at, x)| button(k, &format!("plugin-told-{n}-{at}"), &b.plugin, x));
        let key = format!("plugin-notice-{n}");
        Some(look::notice(k, key, notice.text.clone(), ends.collect()))
    });
    let mut all: Vec<El> = told.collect();
    if let Some(band) = ui.agent_band.as_deref().and_then(band) {
        let open = s.inside.plugins.open;
        let words = moe_core::one_line(&band.lines.join(" · "));
        let head = look::notice_line(k, "agent-band-line", words, open)
            .on_press(|s: &mut State| s.inside.plugins.open = !s.inside.plugins.open);
        let ends = band.presses.into_iter().enumerate().map(|(n, p)| {
            let Press {
                name,
                plugin,
                handle,
            } = p;
            small(k, &format!("agent-band-{n}"), name, |b| {
                b.on_press(move |s: &mut State, tx: &mut Tx| press(s, tx.clock(), &plugin, handle))
            })
        });
        let whole = open.then(|| look::notice_whole(k, band.lines, ends.collect()));
        all.push(head);
        all.extend(whole);
    }
    all
}
