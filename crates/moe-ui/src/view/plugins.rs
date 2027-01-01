//! What the plugins draw around the conversation: each on the toolbar at the top with its own icon, with all of it that can be pressed, and over
//! the box what they want seen.

use moe_kit::button::{quiet_icon, small};
use moe_kit::floating::{on_glass, toolbar};
use moe_kit::menu::{Anchor, Choice, lead, pick_one};
use moe_kit::tree::project_mark;
use moe_kit::{IC_MD, MENU_MACHINE_W, SP_1, beside as look, icons};
use moe_proto::{PluginButton, PluginButtonStyle, PluginUi};
use rune::{El, Tx};
use rune_kit::{ButtonVariant, IconButton, Kit};

use crate::app::{State, Surface};
use crate::plugins::{self, Press, act, band, facts, press};

/// A button of a plugin. `key` is its place.
pub(super) fn button(k: &Kit, key: &str, plugin: &str, b: &PluginButton) -> El {
    let (of, action) = (plugin.to_string(), b.action.clone());
    let look = match b.style {
        PluginButtonStyle::Primary => ButtonVariant::Submit,
        PluginButtonStyle::Danger => ButtonVariant::Danger,
        PluginButtonStyle::Ghost | PluginButtonStyle::Secondary | PluginButtonStyle::Unknown => {
            ButtonVariant::default()
        }
    };
    small(k, key, b.label.clone(), |at| {
        at.variant(look)
            .disabled(b.disabled)
            .on_press(move |s: &mut State, tx: &mut Tx| act(s, tx.clock(), &of, &action))
    })
}

/// What a press on the button of one of them may do: whether it is a screen, and its name or its action.
type Does = (bool, String);

/// What one of them has to be pressed, each with what is said of it.
fn does(ui: &PluginUi, plugin: &str) -> Vec<(Choice, Does)> {
    let mut all = Vec::new();
    let bands = ui.bands.iter().filter(|b| b.plugin == plugin);
    for (part, b) in (0_u8..).zip(bands) {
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
            all.push((choice, (false, action.clone())));
        }
    }
    for v in ui.views.iter().filter(|v| v.plugin == plugin) {
        let choice = Choice {
            key: format!("plugin-does-{}", all.len()),
            label: v.title.clone(),
            about: v.badge.as_ref().map(|b| b.text.clone()),
            part: u8::MAX,
            ..Choice::default()
        };
        all.push((choice, (true, v.id.clone())));
    }
    all
}

/// The plugins of the conversation on a toolbar, each with its own icon. A press does the one thing it has, or shows all that it has. `None`
/// where there are none.
pub(super) fn tools(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let ui = plugins::ui(s)?;
    let bands = ui.bands.iter().map(|b| &b.plugin);
    let mut names: Vec<&String> = Vec::new();
    for name in bands.chain(ui.views.iter().map(|v| &v.plugin)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let all: Vec<El> = names.iter().map(|n| tool(s, k, layer, ui, n)).collect();
    (!all.is_empty()).then(|| toolbar(k, "bar-plugins", s.i18n.t("bar-plugins"), all))
}

fn tool(s: &State, k: &Kit, layer: &mut Vec<El>, ui: &PluginUi, plugin: &str) -> El {
    let (choices, acts): (Vec<_>, Vec<_>) = does(ui, plugin).into_iter().unzip();
    let bands: Vec<_> = ui.bands.iter().filter(|b| b.plugin == plugin).collect();
    let numbers = bands.iter().flat_map(|b| facts(std::slice::from_ref(*b)));
    let numbers = numbers.collect::<Vec<_>>().join(" · ");
    let help = if numbers.is_empty() {
        plugin.to_string()
    } else {
        format!("{plugin}: {numbers}")
    };
    let on = choices.iter().any(|c| c.on == Some(true)) || ui.busy.iter().any(|b| b == plugin);
    let ink = if on { k.c.text_accent } else { k.c.icon_muted };
    // One that says no icon has the first letter of its name, like a project.
    let own = ui.icons.get(plugin).and_then(|i| icons::named(i));
    let mark = own.map_or_else(
        || project_mark(k, plugin, None, IC_MD + SP_1),
        |i| rune::icon(i, IC_MD).color(ink),
    );
    let (of, one) = (
        plugin.to_string(),
        (acts.len() == 1).then(|| acts[0].clone()),
    );
    let press = {
        let of = of.clone();
        move |s: &mut State, tx: &mut Tx| match &one {
            Some(what) => go(s, tx, &of, what),
            None => {
                s.toggle(Surface::Plugins);
                s.inside.plugins.which.clone_from(&of);
            }
        }
    };
    let look = IconButton::from_el(mark)
        .label(help.clone())
        .disabled(acts.is_empty())
        .on_press(press);
    let trigger = quiet_icon(k, &format!("plugin-tool-{plugin}"), look).help(help);
    if acts.len() < 2 {
        return trigger;
    }
    let choices = choices.into_iter().map(|c| Choice {
        lead: Some(lead(k, own.unwrap_or(&icons::WRENCH))),
        ..c
    });
    let choices = choices.collect();
    let open = s.surface == Some(Surface::Plugins) && s.inside.plugins.which == plugin;
    pick_one(
        &on_glass(k),
        layer,
        &format!("plugins-{plugin}"),
        Anchor::Trigger(trigger),
        MENU_MACHINE_W,
        open,
        choices,
        move |s: &mut State, n, tx: &mut Tx| {
            s.surface = None;
            go(s, tx, &of, &acts[n]);
        },
        |s: &mut State| {
            s.surface.take_if(|open| *open == Surface::Plugins);
        },
    )
}

fn go(s: &mut State, tx: &mut Tx, plugin: &str, (is_screen, what): &Does) {
    if *is_screen {
        plugins::show(s, plugin.into(), what.clone());
    } else {
        act(s, tx.clock(), plugin, what);
    }
}

/// What they want seen, over the box: each notice with its buttons, and the band the agent draws, one line until it is opened.
pub(super) fn notices(s: &State, k: &Kit, of: &str) -> Vec<El> {
    let Some(ui) = s.model.beside.plugins(of) else {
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
        let said = band.lines.iter().map(|l| l.trim());
        let said: Vec<&str> = said.filter(|l| !l.is_empty()).collect();
        let words = moe_core::one_line(&said.join(" · "));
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
