//! The screen of a plugin (`moe-ui`, `plugin.rs`): its parts, drawn from what the Host says of them. A press goes back with the name of its
//! action, and what it may do is the Host's to say.

use moe_core::steps::fence;
use moe_kit::beside::{self as look, Thing, pick};
use moe_kit::feedback::skeleton;
use moe_proto::{PluginBlock, PluginButton, PluginChip, PluginColor, PluginRow, PluginStat};
use rune::{Color, El, Tx, col};
use rune_kit::Kit;

use crate::app::State;
use crate::beside::Ask;
use crate::model::{Patience, Read};
use crate::plugins::{self, act, screen};
use crate::view::plugins::button;
use crate::view::{failure, waiting};

fn ink(k: &Kit, c: PluginColor) -> Color {
    match c {
        PluginColor::Accent => k.c.text_accent,
        PluginColor::Red => k.c.danger.fg,
        PluginColor::Amber => k.c.warning.fg,
        PluginColor::Green => k.c.success.fg,
        PluginColor::Muted | PluginColor::Unknown => k.c.text_faint,
    }
}

pub(super) fn body(s: &State, k: &Kit, _: &mut Vec<El>, key: &str) -> El {
    let i = &s.i18n;
    let place = format!("plugin-{key}");
    if !s.model.local {
        return look::scrolls(&place, look::hint(k, i.t("act-only-here")));
    }
    let shown = screen(s);
    let ask = match shown {
        Some((plugin, id)) => Ask::Screen(plugin.into(), id.into()),
        None => Ask::Plugins(key.into()),
    };
    let fetch = s.model.beside.get(&ask);
    let read = Read::Beside(ask);
    let mut all = Vec::new();
    all.extend(tabs(s, k));
    let error = fetch.and_then(|f| f.load.error());
    all.extend(error.map(|e| failure(s, k, "plugin-failed", "plugin-failed", e, read.clone())));
    let known = shown.and_then(|(plugin, id)| s.model.beside.screen(plugin, id));
    match known {
        Some(v) => all.push(whole(s, k, v)),
        None if error.is_some() => {}
        None if shown.is_none() && fetch.is_some_and(|f| f.shown().is_some()) => {
            all.push(look::hint(k, i.t("panel-plugin-empty")));
        }
        None => all.push(match fetch.map_or(Patience::Quiet, |f| f.patience) {
            Patience::Quiet => col(),
            Patience::Waiting => skeleton(k, 3),
            Patience::Slow => waiting(s, k, "plugin-slow", "plugin-slow", read),
        }),
    }
    look::scrolls(&place, col().w_full().children(all))
}

/// The screens there are, when there is more than one.
fn tabs(s: &State, k: &Kit) -> Option<El> {
    let views = &plugins::ui(s)?.views;
    let now = screen(s);
    (views.len() > 1).then(|| {
        let one = views.iter().enumerate().map(|(n, v)| {
            let on = now == Some((&v.plugin, &v.id));
            let (plugin, id) = (v.plugin.clone(), v.id.clone());
            let look = pick(k, format!("plugin-tab-{n}"), v.title.clone(), on);
            look.on_press(move |s: &mut State| plugins::show(s, plugin.clone(), id.clone()))
        });
        look::bar(k, "plugin-tabs", one.collect())
    })
}

fn whole(s: &State, k: &Kit, v: &moe_proto::PluginView) -> El {
    let i = &s.i18n;
    let of = &v.info.plugin;
    let mut all = Vec::new();
    let busy = plugins::ui(s).is_some_and(|ui| ui.busy.contains(of));
    let badge = v.info.badge.as_ref();
    let badge = badge.map(|b| look::badge(k, b.text.clone(), ink(k, b.color)));
    all.push(look::part(k, v.info.title.clone(), badge));
    if let Some(under) = &v.subtitle {
        all.push(look::note(k, under.clone()));
    }
    if busy {
        all.push(look::note(k, i.t("panel-plugin-updating")));
    }
    let mut parts = Vec::new();
    if !v.header_actions.is_empty() {
        parts.push(buttons(k, "head", of, &v.header_actions));
    }
    all.push(look::parts(parts));
    for (n, section) in v.sections.iter().enumerate() {
        if section.title.is_some() || section.meta.is_some() {
            let meta = section.meta.clone().map(|m| look::about(k, m));
            all.push(look::part(
                k,
                section.title.clone().unwrap_or_default(),
                meta,
            ));
        }
        let blocks = section.blocks.iter().enumerate();
        let blocks = blocks.map(|(at, b)| block(k, &format!("{n}-{at}"), of, b));
        all.push(look::parts(blocks.collect()));
    }
    if v.truncated {
        all.push(look::hint(k, i.t("plugin-cut")));
    }
    col().w_full().children(all)
}

fn buttons(k: &Kit, key: &str, of: &str, all: &[PluginButton]) -> El {
    let all = all.iter().enumerate();
    look::buttons(
        all.map(|(n, b)| button(k, &format!("plugin-press-{key}-{n}"), of, b))
            .collect(),
    )
}

fn chip(k: &Kit, key: String, of: &str, c: &PluginChip) -> El {
    let (of, action) = (of.to_string(), c.action.clone());
    pick(k, key, c.label.clone(), c.on)
        .on_press(move |s: &mut State, tx: &mut Tx| act(s, tx.clock(), &of, &action))
}

fn row(k: &Kit, key: &str, of: &str, r: &PluginRow) -> El {
    let ends = r.actions.iter().enumerate();
    let ends = ends.map(|(n, b)| button(k, &format!("plugin-press-{key}-{n}"), of, b));
    let line = Thing {
        title: r.title.clone(),
        under: r.subtitle.clone(),
        about: r.meta.clone(),
        dot: r.dot.map(|c| ink(k, c)),
        badge: r
            .badge
            .as_ref()
            .map(|b| look::badge(k, b.text.clone(), ink(k, b.color))),
        selected: r.selected,
        press: r.action.clone().map(|action| {
            let of = of.to_string();
            let press = move |s: &mut State, tx: &mut Tx| act(s, tx.clock(), &of, &action);
            Box::new(|e: El| e.on_press(press)) as Box<dyn FnOnce(El) -> El>
        }),
        ends: ends.collect(),
    };
    look::thing(k, &format!("plugin-row-{key}"), line)
}

fn block(k: &Kit, key: &str, of: &str, b: &PluginBlock) -> El {
    match b {
        PluginBlock::Chips(all) => {
            let all = all.iter().enumerate();
            let all = all.map(|(n, c)| chip(k, format!("plugin-press-{key}-{n}"), of, c));
            look::buttons(all.collect())
        }
        PluginBlock::Banner {
            title,
            detail,
            color,
            buttons,
        } => {
            let ends = buttons.iter().enumerate();
            let ends = ends.map(|(n, b)| button(k, &format!("plugin-press-{key}-{n}"), of, b));
            let ink = ink(k, *color);
            look::banner(k, title.clone(), detail.clone(), ink, ends.collect())
        }
        PluginBlock::Stats(all) => {
            let one = |x: &PluginStat| {
                let ink = x.color.map(|c| ink(k, c));
                look::stat(k, x.label.clone(), x.value.clone(), x.sub.clone(), ink)
            };
            look::buttons(all.iter().map(one).collect())
        }
        PluginBlock::Actions(all) => buttons(k, key, of, all),
        PluginBlock::Rows(all) => {
            let all = all.iter().enumerate();
            let all = all.map(|(n, r)| row(k, &format!("{key}-{n}"), of, r));
            col().w_full().children(all)
        }
        PluginBlock::Facts(all) => {
            let one = |f: &moe_proto::PluginFact| (f.key.clone(), f.value.clone(), f.mono);
            look::facts(k, all.iter().map(one).collect())
        }
        PluginBlock::Code { title, text } => {
            let title = title.clone().map(|t| look::about(k, t));
            col().w_full().children(title).child(look::code(
                k,
                format!("plugin-code-{key}"),
                &fence(text, ""),
            ))
        }
        PluginBlock::Text(said) => look::plain(k, said.clone()),
        PluginBlock::Empty {
            title,
            body,
            status,
            actions,
            ..
        } => {
            let words = [Some(title), body.as_ref(), status.as_ref()];
            let words = words
                .into_iter()
                .flatten()
                .map(|w| look::hint(k, w.clone()));
            let press = (!actions.is_empty()).then(|| buttons(k, key, of, actions));
            col().w_full().children(words).children(press)
        }
        // A piece this version does not know is left out: what is around it still serves.
        PluginBlock::Unknown => col(),
    }
}
