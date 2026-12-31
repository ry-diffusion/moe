//! What waits under the last item: the person's messages the agent did not get yet (`moe-ui`: `chat.rs`, `queued_bubble`).

use moe_core::group_chat::split_quote;
use moe_core::sleep;
use moe_kit::SP_2;
use moe_kit::button::small;
use moe_kit::talk as look;
use moe_proto::{Command, ImageRef, QueuedAction, QueuedMessage, SessionStatus};
use rune::{El, Tx, col};
use rune_kit::ButtonVariant;

use super::{Talk, words};
use crate::app::State;
use crate::model::Event;
use crate::talk::Picture;

pub(super) fn waiting(t: Talk<'_>) -> Vec<El> {
    let all = t.s.model.queue.shown().map_or(&[][..], Vec::as_slice);
    let leaving = t.s.model.leaving(t.key).map(|(id, said, images, files)| {
        let said = if t.is_group() {
            split_quote(said).1
        } else {
            said
        };
        let named = |(n, i): (usize, &ImageRef)| {
            let name = t.i().ta("rune-picture", &[("n", (n + 1).into())]);
            (Picture::Content(i.sha256.clone()), name)
        };
        let images: Vec<_> = images.iter().enumerate().map(named).collect();
        let shown = words::sent_pictures(t, format!("leaving-pictures-{id}"), &images);
        let bubble = bubble(t, shown, [with(t, "queue-files", files)], said);
        let label = t.i().t("queue-leaving");
        look::queued(t.k, format!("leaving-{id}"), bubble, vec![], label)
    });
    all.iter().map(|m| message(t, m)).chain(leaving).collect()
}

fn with(t: Talk<'_>, name: &str, n: usize) -> Option<String> {
    (n > 0).then(|| t.i().ta(name, &[("n", n.into())]))
}

/// The pictures, and under them what cannot be shown and what was written.
fn bubble<const N: usize>(
    t: Talk<'_>,
    pictures: Option<El>,
    more: [Option<String>; N],
    said: &str,
) -> El {
    let said = (!said.is_empty()).then(|| said.to_string());
    let said: Vec<String> = more.into_iter().flatten().chain(said).collect();
    let words = (!said.is_empty()).then(|| {
        let words = words::typed(t.k, t.known, &said.join("\n"));
        look::bubble(t.k, words, false, None)
    });
    col()
        .items_end()
        .gap(SP_2)
        .children(pictures)
        .children(words)
}

fn message(t: Talk<'_>, m: &QueuedMessage) -> El {
    let (k, i) = (t.k, t.i());
    let id = m.id;
    let shown = words::sent_pictures(
        t,
        format!("queued-pictures-{id}"),
        &words::named(t, &m.pictures),
    );
    // An older Host says how many there are, not which.
    let unseen = m.images - m.pictures.len().min(m.images);
    let more = [
        with(t, "queue-images", unseen),
        with(t, "queue-files", m.files),
    ];
    let bubble = bubble(t, shown, more, &m.text);
    let busy = m.changing || t.s.model.acting_on(id);
    let act = |name: &str, action: QueuedAction| {
        let session_id = t.key.to_string();
        let button = small(k, &format!("{name}-{id}"), i.t(name), |b| {
            b.variant(ButtonVariant::GhostMuted)
                .disabled(busy)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    let command = Command::ActOnQueued {
                        session_id: session_id.clone(),
                        message: id,
                        action,
                    };
                    s.send(tx.clock(), Event::Write(command));
                })
        });
        button.help(i.t(&format!("{name}-tip")))
    };
    // What the agent is reading already has nothing left to send. The other two are the same there.
    // Nothing is sent into a sleeping agent.
    let asleep = t.s.model.about.as_ref().and_then(|a| a.asleep_until);
    // Nor into one that is not there yet: it gets the message as soon as it starts.
    let starts = (t.info).is_some_and(|i| i.status == SessionStatus::Connecting);
    let now = !m.steering && asleep.is_none() && !starts;
    let now = now.then(|| act("queue-now", QueuedAction::SendNow));
    let edit = act("queue-edit", QueuedAction::Edit);
    let acts = now
        .into_iter()
        .chain([edit, act("queue-remove", QueuedAction::Remove)])
        .collect();
    let label = match asleep {
        _ if m.steering => i.t("queue-joining"),
        Some(until) => i.ta("queue-asleep", &[("at", sleep::clock(until, None).into())]),
        None if starts => i.t("queue-starting"),
        None => i.t("queue-label"),
    };
    look::queued(k, format!("queued-{id}"), bubble, acts, label)
}
