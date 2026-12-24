//! The rows a transcript is drawn as, and what one row reads from the items around it. Moved from `moe-ui` by MOE-1102, so that the two
//! interfaces cut the same conversation in the same rows.

use moe_core::tasks::card::run_of;
use moe_core::tasks::record::{self, Note};
use moe_core::{Decision, Item};

use crate::client::ItemWindow;

/// Transcript rows as item ranges: a run of tool calls is one row ("Worked for …"), turn ends have none. `own_card` says whether a tool
/// call is one of Moe's own cards (its own row, and it ends the group of other tools before it).
pub fn rows_in(items: ItemWindow<'_>, own_card: impl Fn(&Item) -> bool) -> Vec<(usize, usize)> {
    let mut rows = vec![];
    let mut i = items.base();
    while i < items.len() {
        let start = i;
        let plain = |it: &Item| matches!(it, Item::Tool(_)) && !own_card(it);
        if matches!(items[i], Item::Tool(_)) {
            if plain(&items[i]) {
                while i < items.len() && plain(&items[i]) {
                    i += 1;
                }
            } else {
                i += 1;
            }
            rows.push((start, i));
            continue;
        }
        if matches!(items[i], Item::Agent { .. }) {
            i = agent_run_end(items, i);
            rows.push((start, i));
            continue;
        }
        if !matches!(items[i], Item::TurnEnd { .. }) {
            rows.push((start, i + 1));
        }
        i += 1;
    }
    rows
}

/// Where the answer that starts at `from` (an `Item::Agent`) ends. One answer can be stored as two or more
/// `Item::Agent`s (a late chunk after the turn's end opens a new one); only items that draw nothing sit
/// between them, so the pieces are one markdown, not two (card #574). Old, already split transcripts qualify too.
fn agent_run_end(items: ItemWindow<'_>, from: usize) -> usize {
    let invisible = |it: &Item| matches!(it, Item::TurnEnd { .. } | Item::Orchestrator { decision: Decision::Done, .. });
    let mut end = from + 1;
    let mut j = end;
    while j < items.len() && invisible(&items[j]) {
        j += 1;
    }
    while j < items.len() && matches!(items[j], Item::Agent { .. }) {
        end = j + 1;
        j = end;
        while j < items.len() && invisible(&items[j]) {
            j += 1;
        }
    }
    end
}

/// The text and images of the `Item::Agent`s of one row, as one item (a row of a single item is that item).
pub fn joined_in(items: ItemWindow<'_>, start: usize, end: usize) -> Item {
    let (mut text, mut images) = (String::new(), vec![]);
    for it in items.range(start..end) {
        if let Item::Agent { text: t, images: im } = it {
            text.push_str(t);
            images.extend(im.iter().cloned());
        }
    }
    Item::Agent { text, images }
}

/// The seed of the thinking verbs: the session and its latest user message (by absolute index, so paging does not change it).
pub fn thinking_seed(items: ItemWindow<'_>, sid: u64) -> u64 {
    let turn = items.iter().enumerate().filter(|(_, it)| matches!(it, Item::User { .. })).map(|(n, _)| n + items.base()).last().unwrap_or(0);
    (sid << 32) ^ turn as u64
}

/// How far after a call its end note is looked for (items): a run's note lands in the same turn or opens the next one.
const NOTE_SCAN: usize = 600;

/// The note that told the end of run `id`, among the items after `idx`.
pub fn end_note(items: ItemWindow<'_>, idx: usize, id: &str) -> Option<Note> {
    items.range(idx + 1..(idx + 1).saturating_add(NOTE_SCAN)).find_map(|it| match it {
        Item::User { text, system: Some(kind), .. } if kind == "note" && text.contains(id) => record::each_note(text).flatten().find(|n| n.id == id && n.state.ended()),
        _ => None,
    })
}

/// The index of the `run_task` call that started run `id`, among the items before `idx` (a note's line leads there).
pub fn call_of(items: ItemWindow<'_>, idx: usize, id: &str) -> Option<usize> {
    items.rposition_in(0..idx, |it| matches!(it, Item::Tool(t) if run_of(t).is_some_and(|r| r.id == id)))
}
