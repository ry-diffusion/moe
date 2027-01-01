//! Where the person is reading in the open conversation: kept for the next run, and gone back to after a restart, as in the current
//! interface (`moe-ui`: `last_view.rs`). A conversation that grew meanwhile, or that was at its end, opens at its end.

use moe_core::last_view::ScrollMark;
use moe_kit::{END_SLACK, READ_SETTLE};
use rune::{ScrollAnchor, ScrollPos, Tx, WakeKey};

use crate::app::State;
use crate::load::Load;
use crate::view::rows_key;

const SETTLED: WakeKey = WakeKey::new(2);

#[derive(Default)]
pub struct Reading {
    /// What the last run left, until the conversation is there to go to it.
    back: Option<(String, ScrollMark)>,
    /// The last thing the viewport said, and when it counts.
    moved: Option<(String, ScrollMark, f64)>,
    kept: Option<(String, ScrollMark)>,
}

impl Reading {
    /// The mark of this conversation; [`ScrollMark::items`] is filled by who asks.
    pub(crate) fn of(&self, key: &str) -> Option<ScrollMark> {
        let held = self.back.iter().chain(&self.kept);
        held.into_iter().find(|(k, _)| k == key).map(|(_, m)| *m)
    }

    /// The last run left this conversation read here.
    pub fn back_at(&mut self, key: String, mark: ScrollMark) {
        self.back = Some((key, mark));
    }

    pub(crate) fn waits_for(&self, key: &str) -> bool {
        self.back.as_ref().is_some_and(|(k, _)| k == key)
    }
}

pub(crate) fn at_end(pos: &ScrollPos) -> bool {
    pos.max[1] - pos.offset[1] <= END_SLACK
}

/// The viewport of the conversation `key` moved, or what is in it did.
pub(crate) fn scrolled(s: &mut State, key: &str, pos: ScrollPos, tx: &mut Tx) {
    // Where it opens says nothing of where the person was: that is still to be gone back to.
    if s.reading.waits_for(key) || s.model.open.as_deref() != Some(key) {
        return;
    }
    let follow = at_end(&pos);
    let key = key.to_string();
    tx.read_anchors(rows_key(&key), 1, move |s: &mut State, anchors, tx| {
        let Some(anchor) = anchors.first() else {
            return;
        };
        let Some(item) = anchor
            .key
            .strip_prefix("item-")
            .and_then(|n| n.parse().ok())
        else {
            return;
        };
        let mark = ScrollMark::at(item, anchor.local_offset, follow);
        let due = tx.clock() + READ_SETTLE;
        s.reading.moved = Some((key, mark, due));
        tx.wake_at_key(SETTLED, due);
    });
}

/// Before each frame: keeps what settled, and goes back to where the last run was once its rows are there.
pub(crate) fn follow(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if let Some((key, mark, _)) = s.reading.moved.take_if(|(_, _, due)| now >= *due) {
        s.reading.kept = Some((key, mark));
    }
    let Some((key, mark)) = s.reading.back.clone() else {
        return false;
    };
    let Some(open) = s.model.open.as_deref() else {
        return false;
    };
    // The person went elsewhere first.
    if open != key {
        s.reading.back = None;
        s.model.back_to_item = None;
        return false;
    }
    let Some(c) = s.model.conversation().and_then(|(_, f)| f.load.shown()) else {
        return false;
    };
    let gave_up = matches!(s.model.older.get(&key), Some(Load::Failed { .. }));
    let above = c.rows().first().is_some_and(|(from, _)| mark.item < *from);
    let row = c
        .rows()
        .iter()
        .rfind(|(from, _)| *from <= mark.item)
        .map(|r| r.0);
    let lost = mark.items != c.end() || mark.item >= c.end() || gave_up;
    let over = mark.follow || lost;
    if !over && above && c.has_older() {
        // True once: the tick after this one asks for the page.
        return s.model.back_to_item.replace(mark.item).is_none();
    }
    // The rows have to be on the screen for one of them to be gone to.
    if !over && s.model.seen.is_empty() {
        return false;
    }
    s.reading.back = None;
    s.model.back_to_item = None;
    let Some(from) = row.filter(|_| !over) else {
        return false;
    };
    let offset = if from == mark.item { mark.offset } else { 0.0 };
    // A row that is not on the screen is known only by the list it is in, not by what scrolls.
    tx.scroll_to_anchor(ScrollAnchor::new(
        format!("{}/item-{from}", rows_key(&key)),
        offset.into(),
    ));
    s.reading.kept = Some((key, mark));
    true
}
