//! What the screen says about the connection: why something did not load, whether the link is up, and which connection is in use.

use moe_kit::button::button;
use moe_kit::settings::segments;
use moe_kit::{SP_2, SP_4};
use moe_proto::client::{Link, Refusal};
use rune::{El, Tx, col, row, text};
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
        LoadError::Unreadable(why) => s
            .i18n
            .ta("rune-unreadable", &[("why", why.as_str().into())]),
    }
}

/// Above the list: the computers, when there is more than one, and the trouble with the one in use.
pub(crate) fn bar(s: &State, k: &Kit) -> Option<El> {
    let all = [computers(s, k).map(|c| c.px(SP_4)), trouble(s, k)];
    let mut all = all.into_iter().flatten().peekable();
    all.peek()?;
    Some(col().w_full().gap(SP_2).children(all))
}

/// The computers this window opens, side by side.
pub(crate) fn computers(s: &State, k: &Kit) -> Option<El> {
    if s.connections.len() < 2 {
        return None;
    }
    let names = s.connections.iter().map(|c| match c.open_host {
        Some(_) => s.i18n.t("this-computer"),
        None => c.name.clone(),
    });
    let names: Vec<String> = names.collect();
    let keys: Vec<String> = (0..names.len())
        .map(|n| format!("connection-{n}"))
        .collect();
    let on = s.model.connection;
    let pick = |s: &mut State, to: usize, tx: &mut Tx| {
        s.send(tx.clock(), Event::Connect(to));
    };
    let called = s.i18n.t("act-group-connection");
    let all = segments(k, "connections", &called, (&names, &keys), on, false, pick);
    Some(row().w_full().child(all))
}

/// What is wrong with the connection. While it connects the skeletons already say that something is on its way.
pub(crate) fn trouble(s: &State, k: &Kit) -> Option<El> {
    let i = &s.i18n;
    let why = |id: &str, why: &str| i.ta(id, &[("why", why.into())]);
    let trouble = match &s.model.link {
        None | Some(Link::Connecting | Link::Connected { .. } | Link::Stopped) => return None,
        Some(Link::Reconnecting { .. }) => i.t("rune-offline"),
        Some(Link::Absent) => i.t("rune-absent"),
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
        .key("connection-bar")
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
