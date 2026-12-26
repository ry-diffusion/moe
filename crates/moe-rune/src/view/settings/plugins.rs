//! The plugins: what each one may do, turning it on and off, and starting a new one. The buttons a plugin puts elsewhere are not here.

use moe_kit::containers::empty;
use moe_kit::controls::{Tone, switch, tag};
use moe_kit::settings::{ends, group, line};
use moe_kit::{SP_2, icons};
use moe_proto::{Command, PluginInfo};
use rune::{El, Tx, col};
use rune_kit::{Kit, Switch};

use super::main_press;
use super::{Ask, Sheet, State, faint, input, press, save, sends, shown, stale, warns, write};
use crate::settings::permission_kinds;

const NEW: &str = "plugin/name";

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let of = match shown(s, k, &s.model.set.plugins, Ask::Plugins) {
        Ok(all) => all,
        Err(until) => return until,
    };
    let mut out: Vec<El> = stale(s, k, &s.model.set.plugins, Ask::Plugins)
        .into_iter()
        .collect();
    if of.plugins.is_empty() {
        let words = i.t("set-plugins-none");
        out.push(empty(k, "set-plugins-none", &icons::WRENCH, words, None));
    } else {
        let lines = of.plugins.iter().map(|p| plugin(s, k, p)).collect();
        let hint = Some(i.t("set-plugins-hint"));
        out.push(group(k, "set-plugins", i.t("set-plugins"), hint, lines));
    }
    out.push(new(s, k, &of.folder));
    out
}

fn plugin(s: &State, k: &Kit, p: &PluginInfo) -> El {
    let i = &s.i18n;
    let leaves =
        |c: &Command| matches!(c, Command::SetPluginEnabled { name, .. } if *name == p.name);
    let (name, on) = (p.name.clone(), p.enabled);
    let look = Switch::new(on)
        .label(p.name.clone())
        .hide_label()
        .disabled(!s.model.local || s.model.any_leaves(leaves))
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| {
            let name = name.clone();
            write(s, tx.clock(), Command::SetPluginEnabled { name, on: !on });
        });
    let control = switch(k, &format!("set-of-plugin-{}", p.name), look);
    let title = format!("{} {}", p.name, p.version);
    let about = Some(p.description.clone()).filter(|d| !d.is_empty());
    let builtin = p
        .builtin
        .then(|| tag(k, &i.t("set-builtin"), Tone::Neutral));
    // On, it was approved with these; off, turning it on approves them.
    let kinds = permission_kinds(&p.permissions).into_iter();
    let kinds = kinds.map(|(kind, of)| {
        let known = ["ui", "board", "copy", "read", "mcp", "open", "exec"];
        let name = if known.contains(&kind) {
            i.t(&format!("set-perm-{kind}"))
        } else {
            kind.to_string()
        };
        let words = match of[..] {
            [] => name,
            [one] => format!("{name}: {one}"),
            _ => format!("{name}: {}", of.join(", ")),
        };
        let tone = if kind == "exec" {
            Tone::Warning
        } else {
            Tone::Neutral
        };
        tag(k, &words, tone)
    });
    let tags: Vec<El> = builtin.into_iter().chain(kinds).collect();
    let error = p.error.as_ref();
    let error = error.map(|e| warns(k, format!("{}: {e}", i.t("set-plugin-error"))));
    let asks = (!on && !p.permissions.is_empty()).then(|| faint(k, i.t("set-plugin-approves")));
    col()
        .w_full()
        .gap(SP_2)
        .child(line(k, title, about, Some(control)))
        .children((!tags.is_empty()).then(|| ends(tags)))
        .children(asks)
        .children(error)
}

/// The name of a plugin, as the Host takes it.
fn fits(name: &str) -> bool {
    let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (1..=64).contains(&name.len()) && !name.starts_with('-') && name.chars().all(good)
}

/// The name of a new plugin.
pub(super) fn sheet(s: &State, k: &Kit) -> Option<Sheet> {
    let i = &s.i18n;
    s.settings.open.as_ref().filter(|open| *open == NEW)?;
    let name = s.settings.now(NEW, "").trim().to_string();
    let bad = (!name.is_empty() && !fits(&name)).then(|| warns(k, i.t("set-plugin-name-bad")));
    let command = Command::CreatePlugin { name: name.clone() };
    let off = !fits(&name) || s.model.is_sending(&command);
    let make = main_press(
        s,
        k,
        "set-plugin-create",
        i.t("set-plugin-create"),
        off,
        move |s, tx| save(s, tx.clock(), NEW, command.clone()),
    );
    let words = i.t("set-permissions-cancel");
    let leave = press(s, k, "set-leave-plugin", words, false, |s, _| {
        s.settings.give_up(NEW);
    });
    let name = input(s, k, NEW, &i.t("set-plugin-name"), "", |t| t);
    let hint = faint(k, i.t("set-plugin-new-hint"));
    Some(Sheet {
        start: NEW.into(),
        title: i.t("set-plugin-new"),
        back: "set-plugin-add".into(),
        lines: [name].into_iter().chain(bad).chain([hint]).collect(),
        ends: ends([leave, make]),
    })
}

fn new(s: &State, k: &Kit, folder: &str) -> El {
    let i = &s.i18n;
    let add = press(
        s,
        k,
        "set-plugin-add",
        i.t("set-plugin-new"),
        false,
        |s, _| s.settings.open = Some(NEW.into()),
    );
    let open = sends(
        s,
        k,
        "set-open-plugins",
        i.t("set-open-plugins"),
        Command::OpenPluginsFolder,
    );
    let place = line(
        k,
        i.t("set-plugins-folder"),
        Some(folder.to_string()),
        Some(ends([open, add])),
    );
    group(
        k,
        "set-plugin-new",
        i.t("set-plugin-new"),
        None,
        vec![place],
    )
}
