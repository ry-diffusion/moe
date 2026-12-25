//! The chat beside a conversation, as the current interface draws it (`moe-ui`, `side.rs`): only what was said, the names of the steps and the
//! errors.

use moe_kit::talk::{self as look, thinking_mark};
use moe_kit::{SP_2, SP_3};
use moe_proto::Item;
use rune::{El, col, row, text};
use rune_kit::Kit;

use super::words::{Known, markdown, typed};
use super::{Talk, text_of_verb};
use crate::app::State;

/// `None` while it is not here yet. `works`: its agent is answering.
pub(in crate::view) fn brief(
    s: &State,
    k: &Kit,
    known: &Known,
    key: &str,
    works: bool,
) -> Option<El> {
    let t = Talk::beside(s, k, known, key)?;
    let last = t.c.window().len().checked_sub(1);
    let said = t.c.window().iter().enumerate();
    let said = said.filter_map(|(n, item)| {
        Some(match item {
            Item::User { text, .. } => {
                let words = look::bubble(k, typed(k, known, text), false, None);
                row().w_full().justify_end().child(words)
            }
            Item::Agent { text, .. } => {
                let live = works && Some(n) == last;
                markdown(t, k, format!("side-md-{n}"), text, live)
            }
            Item::Tool(step) => text(step.title.clone())
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap()
                .w_full(),
            Item::Error { text: said } => text(said.clone())
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
                .w_full(),
            _ => return None,
        })
    });
    let said: Vec<El> = said.collect();
    let works = works.then(|| {
        row()
            .key("side-thinking")
            .role("status")
            .gap(SP_2)
            .items_center()
            .child(thinking_mark(k))
            .child(look::shimmer(k, text_of_verb(t), k.ty.ui, k.c.text_faint))
    });
    Some(col().w_full().gap(SP_3).children(said).children(works))
}
