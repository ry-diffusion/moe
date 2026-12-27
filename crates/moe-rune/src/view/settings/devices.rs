//! The devices of the person as one list (card MOE-1369): this computer, the others and the phones, with who opens whom. The ways to connect that
//! the mesh made rare, and what each computer takes at once, are closed until somebody looks.

use moe_kit::settings::{command, ends, group, marked, segments};
use moe_kit::{IC_MD, SP_2, SP_3, SP_4, Width, icons, width};
use moe_proto::{Command, DeviceInfo, MachineInfo, Machines, Peer, RemoteAccess, Through};
use rune::{El, Icon, Tx, col, icon, row};
use rune_kit::{Kit, Switch};

use super::{Ask, State, copies, faint, form, machines, press, remote, shown, stale, warns, write};
use crate::connection;
use crate::machines::HERE;
use crate::model::Event;
use crate::settings::{OTHER_MOES, Page};

/// The id of the hub among the peers (`moe_daemon::links::HUB`).
const HUB: &str = "hub";
/// The program there that shows a code, as `moe-daemon devbox` leaves it.
const PAIR: &str = "~/.local/share/moe/bin/moe-daemon pair";

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let set = &s.model.set;
    let remote = shown(s, k, &set.remote, Ask::Remote);
    let devices = shown(s, k, &set.devices, Ask::Devices);
    let machines = shown(s, k, &set.machines, Ask::Machines);
    let of = remote.as_ref().ok().copied();
    let all = machines.as_ref().ok().copied();
    // What came is shown with what did not: a list with a part missing is still of use.
    let (mut lines, mut lost) = (Vec::new(), Vec::new());
    match machines {
        Ok(all) => {
            lines.push(here(s, k, of, all));
            lines.extend(all.machines.iter().map(|m| computer(s, k, of, m)));
        }
        Err(until) => lost = until,
    }
    match devices {
        Ok(all) => {
            lines.extend(all.iter().map(|d| device(s, k, d)));
            lines.extend(remote::revoke_all(s, k, all));
        }
        // Nothing came yet: one skeleton is enough.
        Err(_) if !lost.is_empty() => {}
        Err(until) => lost = until,
    }
    let old = stale(s, k, &set.remote, Ask::Remote);
    let old = old.or_else(|| stale(s, k, &set.machines, Ask::Machines));
    let mut out: Vec<El> = old.into_iter().collect();
    if !lines.is_empty() {
        out.push(group(k, "set-mesh", s.i18n.t("mesh-title"), None, lines));
    }
    let nothing = out.is_empty();
    out.extend(lost);
    if of.is_some() || all.is_some() {
        out.push(add(s, k, of, all));
    }
    match remote {
        Ok(of) => out.extend(ways(s, k, of)),
        Err(_) if nothing => {}
        Err(until) => out.extend(until),
    }
    out
}

/// The machine whose Moe opens this one, or the one that could.
fn hub<'a>(of: Option<&'a RemoteAccess>, all: &'a [MachineInfo]) -> Option<&'a str> {
    let now = of?.through.as_ref().map(|t| t.machine.as_str());
    now.or_else(|| all.first().map(|m| m.name.as_str()))
}

fn mark(k: &Kit, i: &'static Icon) -> Option<El> {
    Some(icon(i, IC_MD).color(k.c.icon_muted).a11y_hidden())
}

/// The name of the computer this page is of: from far it has the name it is opened by.
fn this(s: &State) -> String {
    if s.model.local {
        machines::title_of(s, HERE)
    } else {
        s.connections[s.model.connection].name.clone()
    }
}

/// A computer: what it is and whether it is there, how busy it is, and its limits, closed.
fn block(s: &State, k: &Kit, name: &str, head: El, inside: impl Fn() -> Vec<El>) -> El {
    let load = machines::load_of(s, k, name);
    let (open, fold) =
        machines::folds(s, k, &format!("set-limits-{name}"), s.i18n.t("mesh-limits"));
    let inside = open.then(|| col().w_full().gap(SP_4).children(inside()));
    // Under the name, and not under its mark. A phone has no room to give away.
    let (words, button) = if width(k) == Width::Compact {
        (0.0, 0.0)
    } else {
        (IC_MD + SP_3, IC_MD)
    };
    col()
        .key(format!("set-computer-{name}"))
        .w_full()
        .gap(SP_2)
        .child(head)
        .children(load.map(|l| col().w_full().pl(words).child(l)))
        .child(col().w_full().pl(button).child(fold))
        .children(inside.map(|i| i.pl(words)))
}

fn here(s: &State, k: &Kit, of: Option<&RemoteAccess>, all: &Machines) -> El {
    let i = &s.i18n;
    let now = of.and_then(|of| of.through.as_ref());
    let by = hub(of, &all.machines).filter(|_| OTHER_MOES);
    let says = match by {
        None if !s.model.local => i.t("mesh-far"),
        None => i.t("mesh-alone"),
        Some(by) => in_mesh(s, by, now),
    };
    let control = by.map(|by| {
        let command = Command::OfferThrough {
            machine: now.is_none().then(|| by.to_string()),
        };
        let leaves = |c: &Command| matches!(c, Command::OfferThrough { .. });
        let there = s.model.local && of.is_some_and(|of| of.available);
        let off = !there || s.model.any_leaves(leaves);
        let look = Switch::new(now.is_some())
            .label(i.t("mesh-switch"))
            .hide_label()
            .disabled(off)
            .on_toggle_tx(move |s: &mut State, tx: &mut Tx| write(s, tx.clock(), command.clone()));
        moe_kit::controls::switch(k, &format!("set-through-{by}"), look)
    });
    let m = mark(k, connection::mark(s, s.model.connection));
    let head = marked(k, m, this(s), Some(says), control);
    let head = col()
        .w_full()
        .gap(SP_3)
        .child(head)
        .children(which(s, k, by, all));
    block(s, k, HERE, head, || {
        machines::of_here(s, k, all, s.model.set.workers.shown())
    })
}

/// Whether this computer is in the mesh, in words, and what turning it on lets others do.
fn in_mesh(s: &State, by: &str, now: Option<&Through>) -> String {
    let i = &s.i18n;
    let args = [("machine", by.into())];
    let asked = Command::OfferThrough {
        machine: Some(by.into()),
    };
    match now {
        None if s.model.any_leaves(|c| *c == asked) => i.t("set-remote-asking"),
        None => i.ta("mesh-off", &args),
        Some(t) if t.linked => i.ta("mesh-on", &args),
        Some(t) => match &t.problem {
            None => i.t("set-through-trying"),
            Some(why) => {
                let id = if t.stopped {
                    "set-through-stopped"
                } else {
                    "set-through-problem"
                };
                let args = [("why", why.as_str().into()), ("machine", by.into())];
                i.ta(id, &args)
            }
        },
    }
}

/// With more than one machine to go through, which.
fn which(s: &State, k: &Kit, by: Option<&str>, all: &Machines) -> Option<El> {
    let by = by.filter(|_| s.model.local && all.machines.len() > 1)?;
    let names: Vec<String> = all.machines.iter().map(|m| m.name.clone()).collect();
    let keys: Vec<String> = names.iter().map(|n| format!("set-by-{n}")).collect();
    let on = names.iter().position(|n| n == by)?;
    let of = names.clone();
    let title = s.i18n.t("mesh-by");
    let pick = move |s: &mut State, n: usize, tx: &mut Tx| {
        let machine = Some(of[n].clone());
        write(s, tx.clock(), Command::OfferThrough { machine });
    };
    let all = segments(k, "set-by", &title, (&names, &keys), on, false, pick);
    let line = row().w_full().gap(SP_3).items_center();
    Some(line.child(faint(k, title)).child(all))
}

/// Another computer: the one the mesh goes through, or one that only runs what this one sends.
fn computer(s: &State, k: &Kit, of: Option<&RemoteAccess>, m: &MachineInfo) -> El {
    let linked = of.and_then(|of| of.through.as_ref());
    let linked = linked.is_some_and(|t| t.linked && t.machine == m.name);
    let peers = s.model.peers.shown().into_iter().flatten();
    let kind = peers
        .filter(|p| p.name == m.name)
        .find_map(|p| p.kind.as_deref());
    let i = kind
        .and_then(connection::mark_of)
        .unwrap_or(&icons::HARD_DRIVES);
    let id = if linked { "mesh-hub" } else { "mesh-runs" };
    let says = s.i18n.ta(id, &[("address", m.address.as_str().into())]);
    // Phones enter by this one, and its own page has them.
    let at = s.model.peers.shown().into_iter().flatten().zip(1..);
    let at = at.filter(|(p, _)| p.id == HUB && !p.away).last();
    let opens = at.filter(|_| linked && s.model.local).map(|(_, n)| {
        let words = s.i18n.t("mesh-open");
        let open = press(s, k, "mesh-open-hub", words, false, move |s, tx| {
            s.send(tx.clock(), Event::Connect(n));
            form::open(s, tx.clock(), Some(Page::Devices));
        });
        open.help(s.i18n.t("mesh-open-about"))
    });
    let head = marked(k, mark(k, i), m.name.clone(), Some(says), opens);
    block(s, k, &m.name, head, || {
        machines::of_machine(s, k, m, s.model.set.workers.shown())
    })
}

/// A device that enters this Moe. Another computer of the mesh is one too, and says whether it is there.
fn device(s: &State, k: &Kit, d: &DeviceInfo) -> El {
    let peers = s.model.peers.shown().into_iter().flatten();
    let peer: Option<&Peer> = peers.filter(|p| p.id == d.device_id).next_back();
    let name = peer.map_or_else(|| remote::called(d), |p| p.name.clone());
    let i = match peer {
        Some(p) => p.kind.as_deref().and_then(connection::mark_of),
        None => Some(connection::mark_of_device(&name)),
    };
    let i = i.unwrap_or(&icons::LAPTOP);
    let says = peer.map(|p| {
        let id = if p.away {
            "mesh-peer-away"
        } else {
            "mesh-peer"
        };
        s.i18n.t(id)
    });
    let (seen, controls) = remote::about(s, k, d);
    marked(
        k,
        mark(k, i),
        name,
        Some(says.unwrap_or(seen)),
        Some(controls),
    )
}

/// One place to add any of them.
fn add(s: &State, k: &Kit, of: Option<&RemoteAccess>, all: Option<&Machines>) -> El {
    let i = &s.i18n;
    let by = of.and_then(|of| of.through.as_ref()).map(|t| &t.machine);
    let known = all.into_iter().flat_map(|all| &all.machines);
    let by = by.and_then(|by| known.clone().find(|m| m.name == *by));
    let mut lines = match by {
        // Phones enter by the hub, so the code is of the hub.
        Some(m) => {
            let does = format!("ssh {} '{PAIR}'", m.address);
            let args = [("machine", m.name.as_str().into())];
            let copy = copies(k, "mesh-pair-copy", i.t("set-copy-cmd"), does.clone());
            let both = row().w_full().gap(SP_2).items_center();
            let both = both.child(command(k, does)).child(copy);
            let about = i.ta("mesh-add-phone-hub", &args);
            let head = marked(
                k,
                mark(k, &icons::DEVICE_MOBILE),
                i.t("mesh-add-phone"),
                Some(about),
                None,
            );
            vec![col().w_full().gap(SP_2).child(head).child(both)]
        }
        None => of.map(|of| remote::pairing(s, k, of)).unwrap_or_default(),
    };
    if let Some(all) = all {
        let about = i.t("mesh-add-computer-about");
        let (problem, add) = machines::adds(s, k, all);
        let m = mark(k, &icons::HARD_DRIVES);
        let head = marked(
            k,
            m,
            i.t("mesh-add-computer"),
            Some(about),
            Some(ends([add])),
        );
        lines.push(col().w_full().gap(SP_2).child(head).children(problem));
    }
    group(k, "set-add", i.t("mesh-add"), None, lines)
}

/// The rare ways, closed. The risk of each is said beside it.
fn ways(s: &State, k: &Kit, of: &RemoteAccess) -> Vec<El> {
    let (open, head) = machines::folds(s, k, "set-ways", s.i18n.t("mesh-ways"));
    let mut out = vec![head];
    if open {
        // In the mesh the code at the top is of the hub: the one of this computer alone is here.
        if of.through.is_some() {
            let title = s.i18n.t("mesh-pair-here");
            out.push(group(k, "set-pair", title, None, remote::pairing(s, k, of)));
        }
        out.extend(remote::ways(s, k, of));
        if OTHER_MOES {
            out.extend(super::connections::moes(s, k));
        }
        out.extend(remote::history(s, k));
    } else if of.address.is_some() {
        // What is open says so with the rest closed.
        out.push(warns(k, s.i18n.t("mesh-ways-open")));
    }
    out
}
