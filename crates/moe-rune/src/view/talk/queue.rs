//! What waits under the last item: the person's messages the agent did not get yet (`moe-ui`: `chat.rs`, `queued_bubble`).

use moe_kit::button::small;
use moe_kit::talk as look;
use moe_proto::{Command, QueuedAction, QueuedMessage};
use rune::{El, Tx};
use rune_kit::ButtonVariant;

use super::{Talk, words};
use crate::app::State;
use crate::model::Event;

pub(super) fn waiting(t: Talk<'_>) -> Vec<El> {
    let all = t.s.model.queue.shown().map_or(&[][..], Vec::as_slice);
    all.iter().map(|m| message(t, m)).collect()
}

fn message(t: Talk<'_>, m: &QueuedMessage) -> El {
    let (k, i) = (t.k, t.i());
    let id = m.id;
    // The Host says how many there are, not which.
    let with = |name: &str, n: usize| (n > 0).then(|| i.ta(name, &[("n", n.into())]));
    let said = [
        with("queue-images", m.images),
        with("queue-files", m.files),
        (!m.text.is_empty()).then(|| m.text.clone()),
    ];
    let said: Vec<String> = said.into_iter().flatten().collect();
    let bubble = look::bubble(k, words::typed(k, t.known, &said.join("\n")), false, None);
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
    // What the agent is reading already has nothing left to send. Taking one back to change it comes with the composer (MOE-1103).
    let now = (!m.steering).then(|| act("queue-now", QueuedAction::SendNow));
    let acts = now
        .into_iter()
        .chain([act("queue-remove", QueuedAction::Remove)])
        .collect();
    let label = i.t(if m.steering {
        "queue-joining"
    } else {
        "queue-label"
    });
    look::queued(k, format!("queued-{id}"), bubble, acts, label)
}
