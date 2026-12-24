//! What the screen says about the connection: why something did not load, whether the link is up, and which connection is in use.

use moe_proto::client::{Link, Refusal};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, Kit};

use crate::app::State;
use crate::kit::{GAP, PAD};
use crate::load::LoadError;
use crate::model::Event;
use crate::view::press;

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
    let mut bar = col().key("connections").w_full().px(PAD).gap(GAP);
    if s.connections.len() > 1 {
        bar = bar.children((0..s.connections.len()).map(|at| pick(s, k, at)));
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
        bar = bar.child(row().child(press(s, k, "connection-retry", again)));
    }
    if s.model.link == Some(Link::Absent) && s.connections[s.model.connection].open_host.is_some() {
        let opening = s.model.opening.is_some();
        let label = i.t(if opening { "rune-opening-moe" } else { "rune-open-moe" });
        let open = Button::new(label)
            .disabled(opening)
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.send(tx.clock(), Event::OpenHost);
            });
        bar = bar.child(row().child(press(s, k, "connection-open", open)));
    }
    Some(bar)
}

fn pick(s: &State, k: &Kit, at: usize) -> El {
    let (name, on) = (s.connections[at].name.clone(), s.model.connection == at);
    row()
        .key(format!("connection-{at}"))
        .w_full()
        .padding(GAP)
        .radius(GAP)
        .role("button")
        .label(name.clone())
        .a11y_selected(on)
        .fill(if on { k.c.layer_02 } else { k.c.bg_deep })
        .hover_fill(k.c.layer_01)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Connect(at));
        })
        .child(text(name).font(k.ty.ui).color(k.c.text_base).truncate())
}
