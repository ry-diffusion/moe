//! What the screen says about the connection: why something did not load, whether the link is up, and which connection is in use.

use moe_kit::button::button;
use moe_kit::containers::{ListRow, list_row};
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

/// Under the head of the sidebar: the other connections, when there are any, and the trouble with this one. While it connects the skeletons
/// already say that something is on its way.
pub(crate) fn bar(s: &State, k: &Kit) -> Option<El> {
    let i = &s.i18n;
    let why = |id: &str, why: &str| i.ta(id, &[("why", why.into())]);
    let trouble = match &s.model.link {
        None | Some(Link::Connecting | Link::Connected { .. } | Link::Stopped) => None,
        Some(Link::Reconnecting { attempt, .. }) => Some(i.ta(
            "set-connect-state-retry",
            &[("n", i64::from(*attempt).into())],
        )),
        Some(Link::Absent) => Some(i.t("rune-absent")),
        Some(Link::Refused(Refusal::Token)) => Some(i.t("set-connect-refused-token")),
        Some(Link::Refused(Refusal::Protocol(w))) => Some(why("set-connect-refused-protocol", w)),
        Some(Link::Refused(Refusal::Other(w))) => Some(why("set-connect-refused-other", w)),
    };
    if trouble.is_none() && s.connections.len() < 2 {
        return None;
    }
    let mut bar = col()
        .key("connection-bar")
        .w_full()
        .px(SP_4)
        .pb(SP_2)
        .gap(SP_2);
    if s.connections.len() > 1 {
        let all = (0..s.connections.len()).map(|at| pick(s, k, at));
        let list = col().key("connections").role("list").w_full().gap(SP_2);
        bar = bar.child(list.label(i.t("act-group-connection")).children(all));
    }
    if let Some(trouble) = trouble {
        let said = text(trouble)
            .font(k.ty.small)
            .color(k.c.danger.fg)
            .wrap()
            .w_full();
        bar = bar.child(row().key("connection-trouble").w_full().child(said));
    }
    // A broken link comes back by itself; a refused one only when the person asks.
    if matches!(s.model.link, Some(Link::Refused(_))) {
        let at = s.model.connection;
        let again = Button::new(i.t("u-retry")).on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Connect(at));
        });
        bar = bar.child(row().child(button(k, "connection-retry", again)));
    }
    let can_open = s.connections[s.model.connection].open_host.is_some();
    if s.model.link == Some(Link::Absent)
        && can_open
        && let Some(a) = actions::find("host-open")
    {
        // While it opens, the reason it cannot be asked again says so.
        let why = a.blocked(s);
        let open = Button::new(why.clone().unwrap_or_else(|| a.name(i)))
            .disabled(why.is_some())
            .on_press(|s: &mut State, tx: &mut Tx| a.press(s, tx));
        bar = bar.child(row().child(button(k, "connection-open", open)));
    }
    Some(bar)
}

fn pick(s: &State, k: &Kit, at: usize) -> El {
    let look = ListRow {
        title: s.connections[at].name.clone(),
        selected: s.model.connection == at,
        ..ListRow::default()
    };
    list_row(k, "connections", &format!("connection-{at}"), look).on_press(
        move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Connect(at));
        },
    )
}
