//! What the screen says about the connection: why something did not load, whether the link is up, and which connection is in use.

use moe_kit::button::button;
use moe_kit::icons;
use moe_kit::settings::marked_segments;
use moe_kit::{SP_2, SP_4};
use moe_proto::client::{Link, Refusal};
use rune::{El, Icon, Tx, col, row, text};
use rune_kit::{Button, Kit};

use crate::actions;
use crate::app::State;
use crate::load::LoadError;
use crate::model::Event;

/// Why something did not load. What the Host wrote is shown as it came.
pub(crate) fn why(s: &State, error: &LoadError) -> String {
    match error {
        LoadError::Offline => s.i18n.t("set-connect-state-none"),
        LoadError::Refused(why) => why.clone(),
        LoadError::Unreadable(why) => s.i18n.ta("ui-unreadable", &[("why", why.as_str().into())]),
    }
}

/// Whether this one was on the line of the first connection and is not now: it cannot be opened.
pub(crate) fn away(s: &State, n: usize) -> bool {
    let peers = s.model.peers.shown();
    let peer = n.checked_sub(1).and_then(|n| peers?.get(n));
    peer.is_some_and(|p| p.away) && n != s.model.connection
}

/// The mark of what a computer runs on, by the code it said ([`moe_proto::Peer::kind`]).
pub(crate) fn mark_of(kind: &str) -> Option<&'static Icon> {
    Some(match kind {
        "mac" => &icons::APPLE_LOGO,
        "windows" => &icons::WINDOWS_LOGO,
        "linux" => &icons::LINUX_LOGO,
        "server" => &icons::HARD_DRIVES,
        _ => return None,
    })
}

/// The same by the list of the machines, of a Host that did not say it with the mesh.
fn runs_on(s: &State) -> Option<&'static str> {
    let all = &s.model.set.workers.shown()?.machines;
    let here = all.iter().find(|m| m.machine == crate::machines::HERE)?;
    (here.system.as_deref() == Some("macos")).then_some("mac")
}

/// What the computer this window opens first runs on, or another one, by the code it said.
fn kind(s: &State, n: usize) -> Option<&str> {
    let peers = s.model.peers.shown();
    let peer = n.checked_sub(1).and_then(|n| peers?.get(n));
    match n {
        0 => s.model.runs_on.as_deref().or_else(|| runs_on(s)),
        _ => peer.and_then(|p| p.kind.as_deref()),
    }
}

/// The mark of a computer this window opens. One that did not say what it is has the one of any computer, here or far.
pub(crate) fn mark(s: &State, n: usize) -> &'static Icon {
    let any = match s.connections[n].open_host {
        Some(_) => &icons::LAPTOP,
        None => &icons::GLOBE_SIMPLE,
    };
    kind(s, n).and_then(mark_of).unwrap_or(any)
}

/// The mark of another computer by its name, wherever this window knows it from.
pub(crate) fn mark_by_name(s: &State, name: &str) -> &'static Icon {
    let mut peers = s.model.peers.shown().into_iter().flatten();
    let kind = peers
        .find(|p| p.name == name)
        .and_then(|p| p.kind.as_deref());
    kind.and_then(mark_of).unwrap_or(&icons::HARD_DRIVES)
}

/// The mark of a paired device, by the name it gave: the one thing it says of itself.
pub(crate) fn mark_of_device(name: &str) -> &'static Icon {
    let name = name.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| name.contains(w));
    if has(&["iphone", "ipad", "ipod", "macbook", "mac ", "imac", "apple"]) {
        &icons::APPLE_LOGO
    } else if has(&["android", "pixel", "galaxy"]) {
        &icons::ANDROID_LOGO
    } else if has(&["windows"]) {
        &icons::WINDOWS_LOGO
    } else {
        &icons::DEVICE_MOBILE
    }
}

/// What the computer of this window is called.
pub(crate) fn own(s: &State) -> String {
    let mac = kind(s, 0) == Some("mac");
    s.i18n.t(if mac { "this-mac" } else { "this-computer" })
}

/// What each computer this window opens is called.
pub(crate) fn names(s: &State) -> Vec<String> {
    let names = s.connections.iter().map(|c| match c.open_host {
        Some(_) => own(s),
        None => c.name.clone(),
    });
    names.collect()
}

/// The computers this window opens, side by side: at the start of a phone.
pub(crate) fn computers(s: &State, k: &Kit) -> Option<El> {
    if s.connections.len() < 2 {
        return None;
    }
    let names = names(s);
    // What is missing is said under them, with what to do about it.
    let missing = names.iter().enumerate().filter(|(n, _)| away(s, *n));
    let missing = missing.map(|(n, name)| {
        let said = s
            .i18n
            .ta("computer-away", &[("name", name.as_str().into())]);
        moe_kit::settings::said(k, said, k.c.text_muted).key(format!("away-{n}"))
    });
    let missing: Vec<El> = missing.collect();
    let keys: Vec<String> = (0..names.len()).map(|n| format!("computer-{n}")).collect();
    let on = s.model.connection;
    let pick = |s: &mut State, to: usize, tx: &mut Tx| {
        if !away(s, to) {
            s.send(tx.clock(), Event::Connect(to));
        }
    };
    let called = s.i18n.t("act-group-connection");
    let marks: Vec<_> = (0..names.len()).map(|n| mark(s, n)).collect();
    let words = (&names[..], &keys[..]);
    let all = marked_segments(k, "connections", &called, words, &marks, on, pick);
    let all = row().w_full().child(all);
    Some(col().w_full().gap(SP_2).child(all).children(missing))
}

/// The line about the connection.
pub(crate) const BAR: &str = "connection-bar";

/// What is wrong with the connection. While it connects the loaders already say that something is on its way.
pub(crate) fn trouble(s: &State, k: &Kit) -> Option<El> {
    let i = &s.i18n;
    let why = |id: &str, why: &str| i.ta(id, &[("why", why.into())]);
    let trouble = match &s.model.link {
        None | Some(Link::Connecting | Link::Connected { .. } | Link::Stopped) => return None,
        Some(Link::Reconnecting { .. }) => i.t("ui-offline"),
        Some(Link::Absent) => i.t("ui-absent"),
        Some(Link::Refused(Refusal::Token)) => i.t("set-connect-refused-token"),
        Some(Link::Refused(Refusal::Protocol(w))) => why("set-connect-refused-protocol", w),
        Some(Link::Refused(Refusal::Other(w))) => why("set-connect-refused-other", w),
    };
    // What comes back by itself is said calmly; red is for what needs the person.
    let refused = matches!(s.model.link, Some(Link::Refused(_)));
    let ink = if refused {
        k.c.danger.fg
    } else {
        k.c.text_muted
    };
    let said = text(trouble).font(k.ty.small).color(ink).wrap().w_full();
    let mut bar = col()
        .key(BAR)
        .w_full()
        .px(SP_4)
        .pb(SP_2)
        .gap(SP_2)
        .child(row().key("connection-trouble").w_full().child(said));
    if refused {
        bar = bar.children(way_out(s, k, "connection-retry", "connection-retry"));
    }
    let can_open = s.connections[s.model.connection].open_host.is_some();
    if s.model.link == Some(Link::Absent) && can_open {
        bar = bar.children(way_out(s, k, "host-open", "connection-open"));
    }
    Some(bar)
}

/// The button of an action that gets out of the trouble. While it cannot be pressed, it says why.
fn way_out(s: &State, k: &Kit, id: &str, key: &str) -> Option<El> {
    let a = actions::find(id)?;
    let why = a.blocked(s);
    let look = Button::new(why.clone().unwrap_or_else(|| a.name(&s.i18n)))
        .disabled(why.is_some())
        .on_press(|s: &mut State, tx: &mut Tx| a.press(s, tx));
    Some(row().child(button(k, key, look)))
}
