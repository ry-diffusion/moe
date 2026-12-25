//! Whether other devices reach this Moe, the devices that may, what they did, and pairing a new one.

use moe_kit::controls::{Tone, switch, tag};
use moe_kit::settings::{code, ends, group, line, qr};
use moe_kit::{SP_2, SP_3};
use moe_proto::{Command, DeviceAction, DeviceInfo, RemoteAccess, WebAccess};
use rune::{El, Tx, col};
use rune_kit::{Kit, Switch};

use super::{
    Ask, State, To, copies, doubts, faint, flag, form, input, press, save, sends, shown, stale,
    warns, write,
};
use crate::settings::{Code, Paired};
use crate::tree::unix_now;

const CONTROL: &str = "control";
const READ: &str = "read";
const ORIGINS: &str = "web/origins";
const HOSTS: &str = "web/hosts";

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let set = &s.model.set;
    let of = match shown(s, k, &set.remote, Ask::Remote) {
        Ok(of) => of,
        Err(until) => return until,
    };
    let devices = match shown(s, k, &set.devices, Ask::Devices) {
        Ok(all) => all,
        Err(until) => return until,
    };
    let stale =
        stale(s, k, &set.remote, Ask::Remote).or_else(|| stale(s, k, &set.devices, Ask::Devices));
    let mut out: Vec<El> = stale.into_iter().collect();
    out.push(access(s, k, of));
    out.push(pairing(s, k));
    out.push(paired(s, k, of, devices));
    out.push(web(s, k, of));
    out.extend(history(s, k));
    out
}

fn access(s: &State, k: &Kit, of: &RemoteAccess) -> El {
    let i = &s.i18n;
    let on = of.address.is_some();
    let leaves = s
        .model
        .any_leaves(|c| matches!(c, Command::SetRemoteAccess { .. }));
    let state = match &of.address {
        // The person answers the system, which may take a while.
        _ if leaves && !on => i.t("set-remote-asking"),
        Some(a) => i.ta("set-remote-state-on", &[("addr", a.as_str().into())]),
        None if !of.available => i.t("why-remote"),
        None => i.t("set-remote-state-off"),
    };
    // A Moe with no window can only turn it off.
    let off = !s.model.local || leaves || !(on || of.available);
    let title = i.t("set-remote-accept");
    let look = Switch::new(on)
        .label(title.clone())
        .hide_label()
        .disabled(off)
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| {
            let command = Command::SetRemoteAccess { on: !on };
            if on {
                form::doubt(s, command);
            } else {
                write(s, tx.clock(), command);
            }
        });
    let control = switch(k, "set-remote-accept", look);
    let lines = vec![
        line(k, title, Some(state), Some(control)),
        warns(k, i.t("set-remote-warning")),
    ];
    let hint = Some(i.t("set-remote-hint"));
    group(k, "set-remote", i.t("set-remote-conn"), hint, lines)
}

/// The start: one click pairs a device, with what it may do. The other scope makes another code.
fn pairing(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let set = &s.model.set;
    let busy = s
        .model
        .any_leaves(|c| matches!(c, Command::PairDevice { .. }));
    let now = set.code.as_ref().map(|c| c.it.scope.as_str());
    let scopes = [CONTROL, READ].map(|scope| {
        let title = i.t(&format!("set-pair-{scope}"));
        let about = i.t(&format!("set-pair-{scope}-d"));
        let words = i.t(if now == Some(scope) {
            "set-pair-again"
        } else {
            "set-remote-pair"
        });
        let command = Command::PairDevice {
            scope: scope.into(),
        };
        let pair = press(
            s,
            k,
            &format!("set-pair-{scope}"),
            words,
            busy,
            move |s, tx| write(s, tx.clock(), command.clone()),
        );
        line(k, title, Some(about), Some(pair))
    });
    let mut lines: Vec<El> = scopes.into();
    if let Some(code) = &set.code {
        lines.push(waits(s, k, code));
    }
    let end = set.paired.as_ref().map(|end| match end {
        Paired::Done(d) => {
            let (name, scope) = (called(d), scope(s, &d.scope));
            let args = [("name", name.into()), ("scope", scope.into())];
            let done = i.ta("set-pair-done", &args);
            faint(k, format!("{done} {}", i.t("set-pair-later")))
        }
        Paired::Expired => warns(k, i.t("set-pair-expired")),
    });
    lines.extend(end.map(|e| e.key("set-pair-end").role("status")));
    let hint = Some(i.t("set-pair-hint"));
    group(k, "set-pair", i.t("set-pair-title"), hint, lines)
}

/// The code, while it is worth something.
fn waits(s: &State, k: &Kit, of: &Code) -> El {
    let i = &s.i18n;
    let left = format!("{}:{:02}", of.left / 60, of.left % 60);
    let left = i.ta("set-pair-expires", &[("left", left.into())]);
    let copy = copies(k, "set-pair-copy", i.t("set-pair-copy"), of.it.code.clone());
    let stop = sends(
        s,
        k,
        "set-pair-cancel",
        i.t("set-pair-cancel"),
        Command::StopPairing,
    );
    let waiting = format!("{} · {left}", i.t("set-pair-waiting"));
    col()
        .key("set-pair-code")
        .w_full()
        .gap(SP_3)
        .items_center()
        .child(faint(k, i.t("set-pair-point")))
        .children(qr(i.t("set-pair-qr"), &of.it.uri))
        .child(code(k, &of.it.code).key("set-pair-text"))
        .child(faint(k, of.it.address.clone()))
        .child(faint(k, waiting).key("set-pair-left"))
        .child(ends([copy, stop]))
}

fn called(d: &DeviceInfo) -> String {
    d.name.clone().unwrap_or_else(|| d.device_id.clone())
}

fn scope(s: &State, scope: &str) -> String {
    match scope {
        CONTROL => s.i18n.t("set-remote-scope-control"),
        READ => s.i18n.t("set-remote-scope-read"),
        other => other.to_string(),
    }
}

/// How long ago, in words.
fn ago(s: &State, at: i64) -> String {
    const MINUTE: i64 = 60;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    let past = (unix_now() - at).max(0);
    let said = |id: &str, n: i64| s.i18n.ta(id, &[("n", n.into())]);
    match past {
        0..120 => s.i18n.t("set-remote-ago-now"),
        120..HOUR => said("set-remote-ago-min", past / MINUTE),
        HOUR..DAY => said("set-remote-ago-h", past / HOUR),
        DAY..172_800 => s.i18n.t("set-remote-ago-yesterday"),
        _ => said("set-remote-ago-days", past / DAY),
    }
}

fn paired(s: &State, k: &Kit, of: &RemoteAccess, devices: &[DeviceInfo]) -> El {
    let i = &s.i18n;
    let mut lines: Vec<El> = devices.iter().map(|d| device(s, k, d)).collect();
    if lines.is_empty() {
        lines.push(faint(k, i.t("set-remote-devices-none")).key("set-devices-none"));
    }
    if devices.len() > 1 {
        let words = i.t("set-revoke-all");
        let all = doubts(s, k, "set-revoke-all", words, Command::RevokeAllDevices);
        lines.push(ends([all]));
    }
    let idle = i.ta("set-remote-idle", &[("days", of.idle_days.into())]);
    group(
        k,
        "set-devices",
        i.t("set-remote-devices"),
        Some(idle),
        lines,
    )
}

fn device(s: &State, k: &Kit, d: &DeviceInfo) -> El {
    let i = &s.i18n;
    let seen = match d.last_seen {
        Some(at) => i.ta("set-remote-seen", &[("when", ago(s, at).into())]),
        None => i.t("set-remote-seen-never"),
    };
    let address = d.last_address.iter().cloned();
    let about: Vec<String> = [seen].into_iter().chain(address).collect();
    let controls = d.scope == CONTROL;
    let tone = if controls {
        Tone::Accent
    } else {
        Tone::Neutral
    };
    let badge = tag(k, &scope(s, &d.scope), tone);
    let other = if controls { READ } else { CONTROL };
    let grant = Command::GrantScope {
        device_id: d.device_id.clone(),
        scope: other.into(),
    };
    let words = i.t(&format!("set-remote-make-{other}"));
    let change = sends(
        s,
        k,
        &format!("set-scope-{}", d.device_id),
        i.t(&format!("set-scope-{other}")),
        grant,
    );
    let revoke = Command::RevokeDevice {
        device_id: d.device_id.clone(),
    };
    let key = format!("set-revoke-{}", d.device_id);
    let revoke = doubts(s, k, &key, i.t("set-remote-revoke"), revoke);
    let all = ends([badge, change.help(words), revoke]);
    line(k, called(d), Some(about.join(" · ")), Some(all))
}

/// The addresses in a field: one after the other, with commas or spaces.
fn list(typed: &str) -> Vec<String> {
    let all = typed.split([',', ' ', '\n']).filter(|p| !p.is_empty());
    all.map(str::to_string).collect()
}

fn web(s: &State, k: &Kit, of: &RemoteAccess) -> El {
    let i = &s.i18n;
    let web = of.web.clone();
    let (origins, hosts) = (web.origins.join(", "), web.hosts.join(", "));
    let whole = web.clone();
    let enabled = flag(
        s,
        k,
        "set-web",
        (i.t("set-web"), Some(i.t("set-remote-origins-d"))),
        web.enabled,
        move |enabled| {
            To::Write(Command::SetWebAccess {
                access: WebAccess {
                    enabled,
                    ..whole.clone()
                },
            })
        },
    );
    let new = WebAccess {
        enabled: web.enabled,
        origins: list(&s.settings.now(ORIGINS, &origins)),
        hosts: list(&s.settings.now(HOSTS, &hosts)),
    };
    let off = new == web;
    let keep = press(
        s,
        k,
        "set-web-save",
        i.t("set-permissions-save"),
        off,
        move |s, tx| {
            let access = new.clone();
            save(s, tx.clock(), "web/", Command::SetWebAccess { access });
        },
    );
    // These come with the program and are not changed here.
    let fixed = of.fixed_origins.iter().chain(&of.fixed_hosts);
    let fixed: Vec<String> = fixed.cloned().collect();
    let fixed = (!fixed.is_empty()).then(|| {
        let args = [("all", fixed.join(", ").into())];
        faint(k, i.ta("set-web-fixed", &args))
    });
    let fields = col()
        .w_full()
        .gap(SP_2)
        .child(input(
            s,
            k,
            ORIGINS,
            &i.t("set-remote-origins"),
            &origins,
            |t| t.placeholder("https://example.com"),
        ))
        .child(input(s, k, HOSTS, &i.t("set-web-hosts"), &hosts, |t| {
            t.placeholder("example.com")
        }))
        .children(fixed)
        .child(ends([keep]));
    group(
        k,
        "set-web-access",
        i.t("set-web-title"),
        None,
        vec![enabled, fields],
    )
}

fn history(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let of = &s.model.set.history;
    let all = match shown(s, k, of, Ask::History) {
        Ok(all) => &all.actions,
        Err(until) => return until,
    };
    let said = |a: &DeviceAction| {
        let who = a.device.clone().or_else(|| a.device_id.clone());
        let about = [who, a.target.clone(), Some(a.result.clone())];
        let about: Vec<String> = about.into_iter().flatten().collect();
        let about = format!("{} · {}", ago(s, a.at), about.join(" · "));
        line(k, a.action.clone(), Some(about), None)
    };
    let mut lines: Vec<El> = all.iter().map(said).collect();
    if lines.is_empty() {
        lines.push(faint(k, i.t("set-history-none")));
    }
    let title = i.t("set-history");
    let of = group(
        k,
        "set-history",
        title,
        Some(i.t("set-history-hint")),
        lines,
    );
    let stale = stale(s, k, &s.model.set.history, Ask::History);
    stale.into_iter().chain([of]).collect()
}
