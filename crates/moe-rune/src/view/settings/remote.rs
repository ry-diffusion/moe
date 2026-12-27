//! Whether other devices reach this Moe, the devices that may, what they did, and pairing a new one.

use moe_kit::controls::{Tone, switch, tag};
use moe_kit::settings::{code, command, ends, group, line, marked, qr, segments};
use moe_kit::{IC_MD, SP_2, SP_3, icons};
use moe_proto::{Command, DeviceAction, DeviceInfo, RemoteAccess, WebAccess};
use rune::{El, Tx, col, icon, row};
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
const PHONE: &str = "web/phone";
/// What brings a phone here through the person's own network. The ports are the server's and, after it, the pairing's (`service.rs`, `remote.rs`
/// of moe-daemon).
///
/// With no HTTPS: a network of Headscale gives no certificates, and Tailscale encrypts the way there by itself (ADR 0191).
const TUNNEL: &str = "tailscale serve --bg --http=47420 47421 && tailscale serve --bg --http=47420 --set-path /pair http://127.0.0.1:47422/pair";
/// The port of the address that command makes.
const AT: &str = ":47420";

/// The ways to reach this Moe that are not the mesh.
pub(super) fn ways(s: &State, k: &Kit, of: &RemoteAccess) -> Vec<El> {
    vec![access(s, k, of), phone(s, k, of), web(s, k, of)]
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

/// The address a phone opens, once the person said it.
fn at(of: &RemoteAccess) -> Option<&str> {
    let mut all = of.web.origins.iter().filter(|_| of.web.enabled);
    all.find(|o| o.starts_with("https://")).map(String::as_str)
}

/// `https://name` of what was typed: with or without the start, or with what comes after the name.
fn origin(typed: &str) -> Option<(String, String)> {
    let typed = typed.trim().to_lowercase();
    // With only a name, it is the address of the command above.
    let (scheme, name) = typed.split_once("://").unwrap_or(("", &typed));
    let mut name = name.split('/').next()?.to_string();
    let good = name.contains('.') && !name.contains([' ', ',', '@']);
    let scheme = match scheme {
        "https" => scheme,
        "http" => scheme,
        "" => {
            if !name.contains(':') {
                name.push_str(AT);
            }
            "http"
        }
        _ => return None,
    };
    good.then(|| (format!("{scheme}://{name}"), name))
}

/// The three steps that bring Moe to a phone. One address there is an origin and a host here.
fn phone(s: &State, k: &Kit, of: &RemoteAccess) -> El {
    let i = &s.i18n;
    let had = at(of).unwrap_or_default().to_string();
    let to = origin(&s.settings.now(PHONE, &had));
    let off = to.as_ref().is_none_or(|(origin, _)| *origin == had);
    let web = of.web.clone();
    let keep = press(
        s,
        k,
        "set-phone-save",
        i.t("set-phone-use"),
        off,
        move |s, tx| {
            let Some((origin, host)) = to.clone() else {
                return;
            };
            let mut access = web.clone();
            access.enabled = true;
            access.origins.retain(|o| *o != origin);
            access.origins.insert(0, origin);
            if !access.hosts.contains(&host) {
                access.hosts.push(host);
            }
            save(s, tx.clock(), "web/", Command::SetWebAccess { access });
        },
    );
    let step = |id: &str| faint(k, i.t(id));
    let copy = copies(k, "set-phone-copy", i.t("set-copy-cmd"), TUNNEL.into());
    let line = row().w_full().gap(SP_2).items_center();
    let line = line.child(command(k, TUNNEL.into())).child(copy);
    let field = input(
        s,
        k,
        PHONE,
        &i.t("set-phone-at"),
        at(of).unwrap_or_default(),
        |t| t.placeholder("http://mac.example.ts.net:47420"),
    );
    let steps = [
        col().child(step("set-phone-1")).child(line),
        col()
            .child(step("set-phone-2"))
            .child(field)
            .child(ends([keep])),
        col().child(step("set-phone-3")),
    ];
    let steps = steps.map(|e| e.w_full().gap(SP_2)).into();
    let hint = Some(i.t("set-phone-hint"));
    group(k, "set-phone", i.t("set-phone-title"), hint, steps)
}

/// The start: one click pairs a device, with what it may do. `by`: the machine it enters by, whose code it is; with none it is of this Moe.
pub(super) fn pairing(s: &State, k: &Kit, of: &RemoteAccess, by: Option<&str>) -> Vec<El> {
    let i = &s.i18n;
    let set = &s.model.set;
    let busy = s
        .model
        .any_leaves(|c| matches!(c, Command::PairDevice { .. }));
    // The code of one is not shown under the other.
    let ours = set.at_machine.as_deref() == by;
    let code = set.code.as_ref().filter(|_| ours);
    let key = |what: &str| format!("set-pair{}{what}", if by.is_some() { "" } else { "-here" });
    // What the device may do is chosen first, and there is one button. Another choice with a code on screen makes the code of that one.
    let read = s.settings.pairs_to_read;
    let machine = by.map(String::from);
    let ask = move |read: bool| Command::PairDevice {
        scope: if read { READ } else { CONTROL }.into(),
        machine: machine.clone(),
    };
    let labels = [CONTROL, READ].map(|s| i.t(&format!("mesh-pair-{s}")));
    let keys = [CONTROL, READ].map(|s| key(&format!("-as-{s}")));
    let shows = code.is_some();
    let again = ask.clone();
    let pick = move |s: &mut State, n: usize, tx: &mut Tx| {
        s.settings.pairs_to_read = n == 1;
        if shows {
            write(s, tx.clock(), again(n == 1));
        }
    };
    let title = i.t("mesh-pair-as");
    let choice = segments(
        k,
        &key("-as"),
        &title,
        (&labels, &keys),
        usize::from(read),
        busy || !s.model.local,
        pick,
    );
    let words = i.t(if shows { "set-pair-again" } else { "mesh-pair" });
    let pair = press(s, k, &key(""), words, busy, move |s, tx| {
        write(s, tx.clock(), ask(read));
    });
    let mark = icon(&icons::DEVICE_MOBILE, IC_MD).color(k.c.icon_muted);
    let mark = Some(mark.a11y_hidden());
    let about = i.t(if read {
        "mesh-pair-read-about"
    } else {
        "mesh-pair-control-about"
    });
    let about = match by {
        Some(by) => {
            let enters = i.ta("mesh-pair-by", &[("machine", by.into())]);
            format!("{enters} {about}")
        }
        None => about,
    };
    let title = i.t("mesh-add-phone");
    let mut lines = vec![marked(
        k,
        mark,
        title,
        Some(about),
        Some(ends([choice, pair])),
    )];
    if let Some(code) = code {
        lines.push(waits(s, k, code, at(of), by));
    }
    let end = set.paired.as_ref().filter(|_| ours).map(|end| match end {
        Paired::There(name) => {
            let args = [
                ("name", name.as_str().into()),
                ("machine", by.unwrap_or_default().into()),
            ];
            faint(k, i.ta("mesh-pair-done", &args))
        }
        Paired::Done(d) => {
            let (name, scope) = (called(d), scope(s, &d.scope));
            let args = [("name", name.into()), ("scope", scope.into())];
            let done = i.ta("set-pair-done", &args);
            faint(k, format!("{done} {}", i.t("set-pair-later")))
        }
        Paired::Expired => warns(k, i.t("set-pair-expired")),
    });
    lines.extend(end.map(|e| e.key("set-pair-end").role("status")));
    lines
}

/// The code, while it is worth something.
fn waits(s: &State, k: &Kit, of: &Code, at: Option<&str>, by: Option<&str>) -> El {
    let i = &s.i18n;
    // The camera of a phone opens a page; what has no page has an address of ours, for a program.
    let page = at.map(|at| format!("{at}/pair"));
    let (uri, address) = match &page {
        Some(page) => (page, page),
        None => (&of.it.uri, &of.it.address),
    };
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
    // The page of another machine asks for the code by itself, and its address is known to who made it.
    let (first, picture, address) = match by {
        Some(by) => {
            let args = [("machine", by.into())];
            (i.ta("mesh-pair-open", &args), None, None)
        }
        None => {
            let id = if at.is_some() {
                "set-pair-open"
            } else {
                "set-pair-point"
            };
            (i.t(id), qr(i.t("set-pair-qr"), uri), Some(address.clone()))
        }
    };
    col()
        .key("set-pair-code")
        .w_full()
        .gap(SP_3)
        .items_center()
        .child(faint(k, first))
        .children(picture)
        .child(code(k, &of.it.code).key("set-pair-text"))
        .children(address.map(|a| faint(k, a)))
        .child(faint(k, waiting).key("set-pair-left"))
        .child(ends([copy, stop]))
}

pub(super) fn called(d: &DeviceInfo) -> String {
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

/// The way to take all of them off, when there is more than one.
pub(super) fn revoke_all(s: &State, k: &Kit, devices: &[DeviceInfo]) -> Option<El> {
    let words = s.i18n.t("set-revoke-all");
    let all = || doubts(s, k, "set-revoke-all", words, Command::RevokeAllDevices);
    (devices.len() > 1).then(|| ends([all()]))
}

/// When a device was here for the last time and from where, and what is done to it.
pub(super) fn about(s: &State, k: &Kit, d: &DeviceInfo) -> (String, El) {
    let i = &s.i18n;
    let seen = match d.last_seen {
        Some(at) => i.ta("set-remote-seen", &[("when", ago(s, at).into())]),
        None => i.t("set-remote-seen-never"),
    };
    let address = d.last_address.iter().cloned();
    let about: Vec<String> = [seen].into_iter().chain(address).collect();
    // What it may do is one choice, as when it was paired.
    let labels = [CONTROL, READ].map(|s| i.t(&format!("mesh-pair-{s}")));
    let keys = [CONTROL, READ].map(|s| format!("set-scope-{}-{s}", d.device_id));
    let id = d.device_id.clone();
    let grant = move |s: &mut State, n: usize, tx: &mut Tx| {
        let scope = if n == 1 { READ } else { CONTROL };
        let (device_id, scope) = (id.clone(), scope.into());
        write(s, tx.clock(), Command::GrantScope { device_id, scope });
    };
    let key = format!("set-scope-{}", d.device_id);
    let title = i.t("mesh-pair-as");
    let on = usize::from(d.scope != CONTROL);
    let leaves = s.model.any_leaves(
        |c| matches!(c, Command::GrantScope { device_id, .. } if *device_id == d.device_id),
    );
    let off = leaves || !s.model.local;
    let change = segments(k, &key, &title, (&labels, &keys), on, off, grant);
    let revoke = Command::RevokeDevice {
        device_id: d.device_id.clone(),
    };
    let key = format!("set-revoke-{}", d.device_id);
    let revoke = doubts(s, k, &key, i.t("set-remote-revoke"), revoke);
    (about.join(" · "), ends([change, revoke]))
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

pub(super) fn history(s: &State, k: &Kit) -> Vec<El> {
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

#[cfg(test)]
mod tests {
    use super::origin;

    #[test]
    fn an_address_is_read_as_a_person_writes_it() {
        let good = |origin: &str, host: &str| Some((origin.to_string(), host.to_string()));
        let plain = good(
            "http://mac.example.ts.net:47420",
            "mac.example.ts.net:47420",
        );
        for typed in [
            "mac.example.ts.net",
            " http://Mac.example.ts.net:47420/ ",
            "http://mac.example.ts.net:47420/pair",
        ] {
            assert_eq!(origin(typed), plain, "{typed}");
        }
        let secure = good("https://mac.example.ts.net", "mac.example.ts.net");
        assert_eq!(origin("https://mac.example.ts.net/pair"), secure);
        for typed in ["", "mac", "ftp://mac.example.ts.net", "a.b, c.d", "eu@a.b"] {
            assert_eq!(origin(typed), None, "{typed}");
        }
    }
}
