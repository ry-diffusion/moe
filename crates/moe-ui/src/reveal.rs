//! Card #621, the pure half (moved here by card #654): how an answer that streams in is paced, word by word. The shell's `view/reveal.rs`
//! holds the part that reads the transcript.

use crate::time::Instant;
use std::time::Duration;

/// Reading speed when nothing is queued up, in bytes per second.
pub const BASE_BPS: f64 = 110.;
/// The picture is never further behind the arrived text than this (the speed grows with the backlog).
pub const MAX_LAG: Duration = Duration::from_millis(400);
/// Once the turn is over, what is left appears within this.
pub const FINISH: Duration = Duration::from_millis(250);
/// The tip's fade (gpui-component's `STREAM_FADE` is 280 ms): frames keep coming this long after the last word.
pub const FADE_TAIL: Duration = Duration::from_millis(300);
/// A frame never counts for more than this, so a stalled app does not jump.
pub const MAX_DT: Duration = Duration::from_millis(100);
/// Less than this since the last step is the same frame.
pub const MIN_DT: Duration = Duration::from_millis(4);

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

