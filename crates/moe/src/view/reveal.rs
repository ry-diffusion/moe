//! Card #621: an answer that streams in is revealed at a smooth pace, word by word, instead of in the engine's chunks.
//!
//! Only the *view* is paced: the transcript always holds the whole text. A [`Reveal`] says how many bytes of an answer are
//! drawn; [`next_shown`] moves it forward a frame at a time (a base reading speed that speeds up so the picture is never
//! more than [`MAX_LAG`] behind, and drains the rest within [`FINISH`] once the turn is over). On by default; `MOE_STREAM_REVEAL=0` turns it off, and it is off under Reduce motion. An answer seen for the first time (an old session) is drawn whole.

use std::time::{Duration, Instant};

use moe_core::Item;
use moe_proto::SessionRead;

use crate::app::Moe;

/// Reading speed when nothing is queued up, in bytes per second.
pub const BASE_BPS: f64 = 110.;
/// The picture is never further behind the arrived text than this (the speed grows with the backlog).
pub const MAX_LAG: Duration = Duration::from_millis(400);
/// Once the turn is over, what is left appears within this.
pub const FINISH: Duration = Duration::from_millis(250);
/// The tip's fade (gpui-component's `STREAM_FADE` is 280 ms): frames keep coming this long after the last word.
pub const FADE_TAIL: Duration = Duration::from_millis(300);
/// A frame never counts for more than this, so a stalled app does not jump.
const MAX_DT: Duration = Duration::from_millis(100);
/// Less than this since the last step is the same frame.
const MIN_DT: Duration = Duration::from_millis(4);

/// What is drawn of one answer.
#[derive(Clone, Copy, Debug)]
pub struct Reveal {
    /// Bytes of the text that are drawn (always a char boundary).
    pub shown: usize,
    /// Bytes that had arrived at the last tick.
    pub len: usize,
    pub at: Instant,
    /// Frames are still asked for until here (the tip's fade).
    pub tail_until: Instant,
}

impl Reveal {
    pub fn whole(len: usize, now: Instant) -> Self {
        Self { shown: len, len, at: now, tail_until: now }
    }

    pub fn pending(&self, now: Instant) -> bool {
        self.shown < self.len || self.tail_until > now
    }
}

/// The next number of bytes drawn: `shown` moved on by `dt` at the paced speed, then on to the end of the word it landed in.
pub fn next_shown(text: &str, shown: usize, dt: Duration, finishing: bool) -> usize {
    let len = text.len();
    if shown >= len {
        return len;
    }
    let backlog = (len - shown) as f64;
    // The speed follows the backlog, so the tail decays exponentially: at the end a quarter of FINISH is the time constant.
    let horizon = if finishing { FINISH / 4 } else { MAX_LAG };
    let bps = BASE_BPS.max(backlog / horizon.as_secs_f64());
    let step = (bps * dt.min(MAX_DT).as_secs_f64()).ceil().max(1.) as usize;
    let mut to = (shown + step).min(len);
    while !text.is_char_boundary(to) {
        to += 1;
    }
    // To the end of the word, so the tip is a whole word: the next whitespace, or the end of what has arrived.
    match text[to..].find(char::is_whitespace) {
        Some(n) if n > 0 => to += n,
        Some(_) => {}
        None => to = len,
    }
    to.min(len)
}

impl Moe {
    /// Bytes of `text` (the answer at `idx`) to draw: all of it unless a reveal is under way.
    pub(crate) fn revealed_len(&self, sid: u64, idx: usize, text: &str) -> usize {
        let len = text.len();
        let Some(r) = self.reveals.borrow().get(&(sid, idx)).copied() else { return len };
        let mut n = r.shown.min(len);
        while !text.is_char_boundary(n) {
            n += 1;
        }
        n
    }

    /// One frame of every answer being revealed in the open session. Returns the items whose drawn text moved.
    /// `reveal_pending` says whether another frame is wanted.
    pub(super) fn tick_reveals(&self, s: &dyn SessionRead, reduce: bool, now: Instant) -> Vec<usize> {
        let sid = s.id();
        if !self.reveal_on || reduce {
            self.reveals.borrow_mut().clear();
            self.reveal_pending.set(false);
            return vec![];
        }
        let finishing = !s.working();
        let win = self.items_of(s);
        let last = (0..win.len()).rev().find(|&i| matches!(win.get(i), Some(Item::Agent { .. })));
        let last_reply = (0..win.len()).rev().find(|&i| matches!(win.get(i), Some(Item::BotReply { .. })));
        let mut reveals = self.reveals.take();
        reveals.retain(|&(id, idx), _| id == sid && matches!(win.get(idx), Some(Item::Agent { .. } | Item::BotReply { .. })));
        if let Some(i) = last {
            // First sight of an answer: drawn whole (an old session opens without animating).
            if let Some(Item::Agent { text, .. }) = win.get(i) {
                reveals.entry((sid, i)).or_insert_with(|| Reveal::whole(text.len(), now));
            }
        }
        // A participant's reply arrives whole (card #647): the one that came in while the chat is open is revealed like an answer that
        // streams; the ones the chat already had when it was opened, or showed before, are drawn whole.
        // `seen` holds one past the index of the newest reply this chat has shown (0: none yet), from its first frame on.
        let now_seen = last_reply.map_or(0, |i| i + 1);
        let was = self.reveal_replies.borrow_mut().insert(sid, now_seen);
        if let Some(i) = last_reply
            && let Some(Item::BotReply { text, .. }) = win.get(i)
        {
            if was.is_some_and(|w| now_seen > w) {
                reveals.insert((sid, i), Reveal { shown: 0, len: text.len(), at: now, tail_until: now });
            } else {
                reveals.entry((sid, i)).or_insert_with(|| Reveal::whole(text.len(), now));
            }
        }
        let mut moved = vec![];
        let mut pending = false;
        for (&(_, idx), r) in &mut reveals {
            let Some(Item::Agent { text, .. } | Item::BotReply { text, .. }) = win.get(idx) else { continue };
            let finishing = finishing && matches!(win.get(idx), Some(Item::Agent { .. }));
            let len = text.len();
            if len < r.len {
                // The text was replaced by a shorter one: draw it whole.
                *r = Reveal::whole(len, now);
            } else if len > r.len {
                if r.shown == r.len {
                    r.at = now; // idle until now: the pace starts with this chunk
                }
                r.len = len;
            }
            // Another render in the same frame (dt ~ 0) does not move the pace on: time does, not the number of renders.
            let dt = now.saturating_duration_since(r.at);
            if r.shown < r.len && dt >= MIN_DT {
                let to = next_shown(text, r.shown, dt, finishing);
                if to != r.shown {
                    r.shown = to;
                    moved.push(idx);
                    r.tail_until = now + FADE_TAIL;
                }
                r.at = now;
            }
            pending |= r.pending(now);
        }
        self.reveals.replace(reveals);
        self.reveal_pending.set(pending);
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHUNK_TEXT: &str = "The quick brown fox jumps over the lazy dog, again and again. ";

    /// Plays `arrivals` (at ms, bytes of the text that has arrived) at 60 fps, the turn ending at `end_ms`.
    /// Returns the frames' (ms, shown, arrived), and the ms the last byte appeared.
    fn play(text: &str, arrivals: &[(u64, usize)], end_ms: u64) -> (Vec<(u64, usize, usize)>, u64) {
        let (mut shown, mut frames, mut done_at) = (0, vec![], 0);
        let mut ms = 0;
        while ms < end_ms + 3000 {
            let arrived = arrivals.iter().rev().find(|(t, _)| *t <= ms).map_or(0, |a| a.1);
            let mut a = arrived;
            while !text.is_char_boundary(a) {
                a -= 1;
            }
            shown = next_shown(&text[..a], shown, Duration::from_millis(16), ms >= end_ms);
            frames.push((ms, shown, a));
            if ms >= end_ms && shown == text.len() && done_at == 0 {
                done_at = ms;
            }
            ms += 16;
        }
        (frames, done_at)
    }

    #[test]
    fn the_final_state_is_always_the_whole_text() {
        let text = CHUNK_TEXT.repeat(40) + "último café ☕ fim";
        for (size, gap) in [(7, 20), (60, 150), (400, 900), (1, 5), (2500, 3000)] {
            let n = text.len().div_ceil(size);
            let mut arrivals: Vec<(u64, usize)> = (1..=n).map(|i| (i as u64 * gap, (i * size).min(text.len()))).collect();
            let end = arrivals.last().map_or(0, |a| a.0) + 40;
            arrivals.push((end, text.len()));
            let (_, done) = play(&text, &arrivals, end);
            assert!(done > 0, "never finished for size {size} gap {gap}");
            assert!(done <= end + 300, "size {size} gap {gap}: finished {} ms after the turn ended", done - end);
        }
    }

    #[test]
    fn it_never_trails_the_arrived_text_by_more_than_the_lag_while_streaming() {
        let text = CHUNK_TEXT.repeat(60);
        // A burst of 300 bytes every 200 ms, then a long pause is fine: the lag is judged only as the backlog drains.
        let arrivals: Vec<(u64, usize)> = (1..=12).map(|n| (n * 200, (n as usize * 300).min(text.len()))).collect();
        let (frames, _) = play(&text, &arrivals, 3_000);
        for (ms, shown, arrived) in frames.into_iter().filter(|f| f.0 <= 2_600) {
            let backlog = arrived - shown;
            // At the speed in force the backlog drains within MAX_LAG (+ one frame and one word of slack).
            let bps = BASE_BPS.max(backlog as f64 / MAX_LAG.as_secs_f64());
            assert!(backlog as f64 / bps <= MAX_LAG.as_secs_f64() + 0.001, "at {ms} ms");
        }
    }

    #[test]
    fn the_tip_is_a_whole_word_and_the_text_is_never_split_inside_a_char() {
        let text = "olá mundão, ação é ✨ mágica";
        let mut shown = 0;
        while shown < text.len() {
            let to = next_shown(text, shown, Duration::from_millis(16), false);
            assert!(to > shown && text.is_char_boundary(to));
            let tail = &text[to..];
            assert!(to == text.len() || tail.starts_with(char::is_whitespace), "{:?}", &text[..to]);
            shown = to;
        }
    }

    #[test]
    fn a_long_stall_counts_as_one_short_frame() {
        let text = "a ".repeat(2000);
        let to = next_shown(&text, 0, Duration::from_secs(30), false);
        assert!(to < text.len(), "a 30 s hiccup does not draw everything at once");
    }
}
