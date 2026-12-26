//! What waits under the last item: the person's messages the agent did not get yet (`moe-ui`: `chat.rs`, `queued_bubble`).

use moe_core::group_chat::split_quote;
use moe_core::sleep;
use moe_kit::SP_2;
use moe_kit::button::small;
use moe_kit::talk as look;
use moe_proto::{Command, QueuedAction, QueuedMessage};
use rune::{El, Tx, col};
use rune_kit::ButtonVariant;

use super::{Talk, words};
use crate::app::State;
use crate::model::Event;

pub(super) fn waiting(t: Talk<'_>) -> Vec<El> {
    let all = t.s.model.queue.shown().map_or(&[][..], Vec::as_slice);
    let leaving = t.s.model.leaving(t.key).map(|(id, said)| {
        let said = if t.is_group() {
            split_quote(said).1
        } else {
            said
        };
        let bubble = look::bubble(t.k, words::typed(t.k, t.known, said), false, None);
        let label = t.i().t("queue-leaving");
        look::queued(t.k, format!("leaving-{id}"), bubble, vec![], label)
    });
    all.iter().map(|m| message(t, m)).chain(leaving).collect()
}

fn message(t: Talk<'_>, m: &QueuedMessage) -> El {
    let (k, i) = (t.k, t.i());
    let id = m.id;
    let shown = words::pictures(
        t,
        format!("queued-pictures-{id}"),
        &words::named(t, &m.pictures),
    );
    // An older Host says how many there are, not which.
    let with = |name: &str, n: usize| (n > 0).then(|| i.ta(name, &[("n", n.into())]));
    let said = [
        with("queue-images", m.images - m.pictures.len().min(m.images)),
        with("queue-files", m.files),
        (!m.text.is_empty()).then(|| m.text.clone()),
    ];
    let said: Vec<String> = said.into_iter().flatten().collect();
    let words = (!said.is_empty())
        .then(|| look::bubble(k, words::typed(k, t.known, &said.join("\n")), false, None));
    let bubble = col().items_end().gap(SP_2).children(shown).children(words);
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
    let now = (!m.steering && asleep.is_none()).then(|| act("queue-now", QueuedAction::SendNow));
    let edit = act("queue-edit", QueuedAction::Edit);
    let acts = now
        .into_iter()
        .chain([edit, act("queue-remove", QueuedAction::Remove)])
        .collect();
    let label = match asleep {
        _ if m.steering => i.t("queue-joining"),
        Some(until) => i.ta("queue-asleep", &[("at", sleep::clock(until, None).into())]),
        None => i.t("queue-label"),
    };
    look::queued(k, format!("queued-{id}"), bubble, acts, label)
}
