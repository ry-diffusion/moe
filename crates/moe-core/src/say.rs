//! Small rules of the conversation's rows that both interfaces follow (moved from `moe-ui` by MOE-1102): when a long message of yours is
//! cut, the date under it, a thought's caption, what an error is about.

use jiff::{Timestamp, ZonedDateTime};
use moe_i18n::I18n;

use crate::orchestrator::StopWhy;
use crate::{Decision, Next, Step, StepStatus};

/// Detects legacy saved duplicate error strings (`"{msg}\n\n**Error:** {msg}"` or `"**Error:** {msg}"`).
pub fn legacy_error_text(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("**Error:** ") {
        let rest = rest.trim();
        return (!rest.is_empty()).then_some(rest);
    }
    let (before, after) = trimmed.split_once("\n\n**Error:** ")?;
    let (before, after) = (before.trim(), after.trim());
    (before == after && !after.is_empty()).then_some(after)
}

/// How much of the work the chat shows (Claude's "transcript view"). What the person opened or closed (`turned`) is the other way round from
/// what the view does by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TranscriptView {
    #[default]
    Normal,
    /// Thinking stays open.
    Thinking,
    /// Thinking and every step group stay open.
    Verbose,
}

impl TranscriptView {
    pub fn thought_is_open(self, writing: bool, turned: bool) -> bool {
        (writing || self != Self::Normal) != turned
    }

    pub fn steps_are_open(self, turned: bool) -> bool {
        (self == Self::Verbose) != turned
    }
}

/// Lines of a message of yours that stay visible while it is cut.
pub const CUT_LINES: f32 = 9.5;

/// A message is cut only when it is at least this many lines longer than [`CUT_LINES`]: "Show more" never hides a line or two.
pub const CUT_SLACK: f32 = 2.5;

/// Characters that fit one line of a message of yours at [`USER_MAX_W`] (an average; the cut is decided without measuring).
pub const CHARS_PER_LINE: usize = 64;

/// How many lines `text` takes in a bubble [`USER_MAX_W`] wide, counted without measuring: each line of the text wraps every
/// [`CHARS_PER_LINE`] characters, an empty line counts as one.
pub fn estimated_lines(text: &str) -> usize {
    text.lines().map(|l| l.chars().count().div_ceil(CHARS_PER_LINE).max(1)).sum()
}

/// Whether a message of yours is long enough to be cut with "Show more".
pub fn is_long(text: &str) -> bool {
    estimated_lines(text) as f32 > CUT_LINES + CUT_SLACK
}

/// The date under a message: the hour when it was written today, else the day and the month's short name ("5 dez"), with the year
/// when it is not this one. `months` is the twelve short names, in order. Times are civil (already in the reader's zone).
pub fn message_date(at: (i16, i8, i8, i8, i8), today: (i16, i8, i8), months: &[&str]) -> String {
    let (y, m, d, h, min) = at;
    if (y, m, d) == today {
        return format!("{h:02}:{min:02}");
    }
    let month = usize::try_from(m - 1).ok().and_then(|ix| months.get(ix)).copied().unwrap_or("");
    if y == today.0 { format!("{d} {month}") } else { format!("{d} {month} {y}") }
}

/// The step a plan strip names: the one running, else the first still pending, else (all done) the last one.
pub fn plan_current(steps: &[Step]) -> Option<usize> {
    steps.iter().position(|s| s.status == StepStatus::Running).or_else(|| steps.iter().position(|s| s.status == StepStatus::Pending)).or_else(|| steps.len().checked_sub(1))
}

/// The label of a settled thought: "Thought for 5s" once it streamed at least a second, plain "Thought" when it has no time
/// (a transcript from before thoughts were timed, or a replay that came all at once). While it streams the row shimmers instead.
pub fn thought_caption(i: &I18n, ms: u64) -> String {
    let secs = ms / 1000;
    if secs == 0 {
        return i.t("thought");
    }
    let time = if secs >= 60 { i.ta("thought-time-ms", &[("m", (secs / 60).into()), ("s", (secs % 60).into())]) } else { i.ta("thought-time-s", &[("s", secs.into())]) };
    i.ta("thought-for", &[("time", time.into())])
}

pub fn secs_text(s: u64) -> String {
    if s >= 3600 { format!("{}h{:02}m", s / 3600, s / 60 % 60) } else if s >= 60 { format!("{}m{:02}s", s / 60, s % 60) } else { format!("{s}s") }
}

pub fn tokens_text(n: u64) -> String {
    if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else if n >= 1000 { format!("{:.1}k", n as f64 / 1e3) } else { n.to_string() }
}

/// The line of a thought that stands for it: the last one while it is written, the first one after.
pub fn thought_line(text: &str, last: bool) -> Option<&str> {
    let mut lines = text.split('\n').map(str::trim).filter(|l| !l.is_empty());
    if last { lines.next_back() } else { lines.next() }
}

/// What an error of the conversation is about, which decides its headline and its tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Context,
    Limit,
    Connection,
    Other,
}

impl Trouble {
    pub fn of(text: &str) -> Self {
        let lower = text.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        if crate::sleep::is_context_limit(text) {
            Self::Context
        } else if has(&["limit", "credits", "quota", "rate"]) {
            Self::Limit
        } else if has(&["exited", "connect", "timed out", "network"]) {
            Self::Connection
        } else {
            Self::Other
        }
    }

    /// The i18n key of its headline.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Context => "err-context",
            Self::Limit => "err-rate-limit",
            Self::Connection => "err-connection",
            Self::Other => "err-generic",
        }
    }

    /// It passes with time or with a smaller conversation: a warning, not a failure.
    pub const fn passes(self) -> bool {
        matches!(self, Self::Context | Self::Limit)
    }
}

/// An error's message and the notes after it ("resets 9pm"), which are written with " · " between them.
pub fn error_parts(text: &str) -> (&str, Vec<&str>) {
    let mut parts = text.split(" · ").map(str::trim).filter(|s| !s.is_empty());
    match (parts.next(), parts.collect::<Vec<_>>()) {
        (Some(first), rest) if !rest.is_empty() => (first, rest),
        _ => (text.trim(), vec![]),
    }
}

/// The line that says the context was compacted, and how much that saved.
pub fn compacted(i: &I18n, from: u64, to: Option<u64>, idle: bool) -> String {
    let saved = to.and_then(|t| (from > t).then_some(from - t));
    let tokens = |key: &str, n: u64| i.ta(key, &[("tokens", tokens_text(n).into())]);
    match (idle, saved, from) {
        (true, Some(s), _) => tokens("compacted-idle-saved", s),
        (true, None, f) if f > 0 => tokens("compacted-idle-from", f),
        (true, None, _) => i.t("compacted-idle"),
        (false, Some(s), _) => tokens("compacted-saved", s),
        (false, None, f) if f > 0 => tokens("compacted-from", f),
        (false, None, _) => i.t("compacted"),
    }
}

/// What the orchestrator decided, in words.
pub fn decision_text(i: &I18n, d: &Decision) -> String {
    let v = |s: &String| -> moe_i18n::Value<'static> { s.clone().into() };
    match d {
        Decision::Done => i.t("orch-done"),
        Decision::Continue(Next::FixNow { what }) => i.ta("orch-fix", &[("what", v(what))]),
        Decision::Continue(Next::Verify) => i.t("orch-verify"),
        Decision::Continue(Next::NextStep { step, done, total }) => i.ta(
            "orch-next",
            &[
                ("step", v(step)),
                ("done", (*done).into()),
                ("total", (*total).into()),
            ],
        ),
        Decision::Continue(Next::Resume) => i.t("orch-resume"),
        Decision::Stop {
            reason: StopWhy::Loop { what, times },
        } => i.ta("orch-loop", &[("what", v(what)), ("n", (*times).into())]),
        Decision::Stop {
            reason: StopWhy::RoundLimit,
        } => i.t("orch-limit"),
        Decision::Stop {
            reason: StopWhy::Cancelled,
        } => i.t("orch-cancelled"),
        Decision::Stop {
            reason: StopWhy::Refused,
        } => i.t("orch-refused"),
    }
}

/// The date under a message of yours sent at `at` (seconds): the hour today, else the day and the month ("5 dez").
pub fn sent_at(i: &I18n, at: u64, now: &ZonedDateTime) -> String {
    let Ok(ts) = Timestamp::from_second(i64::try_from(at).unwrap_or(i64::MAX)) else {
        return String::new();
    };
    let t = ts.to_zoned_datetime(now.time_zone().clone());
    let months = i.t("months-short");
    let months: Vec<&str> = months.split_whitespace().collect();
    message_date(
        (t.year(), t.month(), t.day(), t.hour(), t.minute()),
        (now.year(), now.month(), now.day()),
        &months,
    )
}

/// The hour of a message on this computer's clock, "14:05". `None` for a message that has no time.
pub fn hour_now(at: u64) -> Option<String> {
    let at = Timestamp::from_second(i64::try_from(at).ok()?).ok().filter(|_| at > 0)?;
    let t = at.to_zoned_datetime(ZonedDateTime::now().time_zone().clone());
    Some(format!("{:02}:{:02}", t.hour(), t.minute()))
}

/// [`sent_at`] on this computer's clock. `None` for a message that has no time.
pub fn sent_now(i: &I18n, at: u64) -> Option<String> {
    (at > 0).then(|| sent_at(i, at, &ZonedDateTime::now()))
}
