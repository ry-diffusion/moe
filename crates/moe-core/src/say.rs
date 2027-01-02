//! Small rules of the conversation's rows that both interfaces follow (moved from `moe-ui` by MOE-1102): when a long message of yours is
//! cut, the date under it, a thought's caption, what an error is about.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
    /// The code of each script and what it answered, in the place of the steps it took (MOE-1504).
    Scripts,
}

impl TranscriptView {
    pub fn thought_is_open(self, writing: bool, turned: bool) -> bool {
        (writing || matches!(self, Self::Thinking | Self::Verbose)) != turned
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

// ---- The panel of the context ring (MOE-1103). ----

/// Where a Claude session stands on compacting its context while idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdleCompactState {
    /// Armed: will run `/compact` at `SystemTime` (before the 1h prompt cache expires).
    Scheduled(#[serde(with = "unix_secs")] SystemTime),
    /// Currently running idle compaction.
    Running,
    /// Enabled for this Claude session; will arm once context reaches `min_tokens`.
    BelowThreshold { min_tokens: u64 },
    /// Paused because Claude's 5h or 7d usage limit is >= 90%.
    NearLimit,
    /// Already compacted while idle since the last user turn.
    Done,
    /// Explicitly disabled in `~/.claude/settings.json` or env.
    Disabled,
    /// Not applicable (non-Claude, 5m cache, busy, or cache already expired).
    Inactive,
}

mod unix_secs {
    use super::{Duration, SystemTime, UNIX_EPOCH};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(at: &SystemTime, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<SystemTime, D::Error> {
        let secs = u64::deserialize(d)?;
        UNIX_EPOCH.checked_add(Duration::from_secs(secs)).ok_or_else(|| serde::de::Error::custom("a time out of range"))
    }
}

/// When an idle session is compacted, and whether that is about to happen or happens now. `None`: there is nothing to say.
pub fn idle_compact(i: &I18n, state: IdleCompactState, now: SystemTime) -> Option<(String, bool)> {
    Some(match state {
        IdleCompactState::Scheduled(at) => match at.duration_since(now).unwrap_or_default().as_secs() {
            ..60 => (i.t("idle-compact-soon"), true),
            left => (i.ta("idle-compact-in", &[("t", format!("{}m", (left + 30) / 60).into())]), true),
        },
        IdleCompactState::Running => (i.t("idle-compact-running"), true),
        IdleCompactState::BelowThreshold { min_tokens } => (i.ta("idle-compact-at", &[("tokens", tokens_text(min_tokens).into())]), false),
        IdleCompactState::NearLimit => (i.t("idle-compact-near-limit"), false),
        IdleCompactState::Done => (i.t("idle-compact-done"), false),
        IdleCompactState::Disabled => (i.t("idle-compact-off"), false),
        IdleCompactState::Inactive => return None,
    })
}

/// The name of a part of the context window, or the agent's own where we have no word for it.
pub fn context_part(i: &I18n, name: &str) -> String {
    let key = format!("ctx-{}", name.to_lowercase().replace([' ', '(', ')'], "-").trim_end_matches('-'));
    i.t_or(&key, name)
}

/// The name of a limit of the plan ("5h", "7d", ...).
pub fn limit_name(i: &I18n, window: &str) -> String {
    i.t_or(&format!("limits-{window}"), window)
}

/// When a limit starts again; `None` once it did. Both in unix seconds.
pub fn limit_resets(i: &I18n, at: Option<i64>, now: i64) -> Option<String> {
    Some(i.ta("limits-resets-in", &[("t", format_reset_in(at?, now)?.into())]))
}

/// Human-friendly reset countdown (e.g. `"2h 14m"` / `"3d 4h"` / `"18m"`).
pub fn format_reset_in(resets_at: i64, now_secs: i64) -> Option<String> {
    let diff = resets_at - now_secs;
    if diff <= 0 {
        return None;
    }
    let mins = (diff + 30) / 60;
    if mins < 60 {
        return Some(format!("{}m", mins.max(1)));
    }
    let hours = mins / 60;
    let rem_m = mins % 60;
    if hours < 24 {
        return Some(if rem_m > 0 { format!("{hours}h {rem_m}m") } else { format!("{hours}h") });
    }
    let days = hours / 24;
    let rem_h = hours % 24;
    Some(if rem_h > 0 { format!("{days}d {rem_h}h") } else { format!("{days}d") })
}

/// The session so far, in one line: its cost, tokens, turns and time. What is still zero is left out.
pub fn session_stats(i: &I18n, cost: Option<&(f64, String)>, tokens: u64, turns: u32, secs: u64) -> String {
    let cost = cost.map(|(n, currency)| if currency == "USD" { format!("${n:.2}") } else { format!("{n:.2} {currency}") });
    let tokens = (tokens > 0).then(|| format!("{} {}", tokens_text(tokens), i.t("st-tokens")));
    let turns = (turns > 0).then(|| i.ta("st-turns", &[("n", turns.into())]));
    let secs = (secs > 0).then(|| secs_text(secs));
    [cost, tokens, turns, secs].into_iter().flatten().collect::<Vec<_>>().join(" · ")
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

/// An error as the person reads it: its message and the notes after it. What Moe knows is in their language, and the rest stays as the engine
/// said it.
pub fn error_said(i: &I18n, text: &str, now: i64) -> (String, Vec<String>) {
    const DAY: i64 = 24 * 60 * 60;
    let (main, notes) = error_parts(text);
    // Only the hour is said, so one of another day keeps the words that name it.
    let back = crate::sleep::parse_reset(text, now, None).filter(|at| (now..now + DAY).contains(at));
    if let Some(at) = back.filter(|_| Trouble::of(text) == Trouble::Limit) {
        let at = crate::sleep::clock(at, None);
        return (i.ta("err-limit-back", &[("at", at.into())]), vec![]);
    }
    let exited = main.strip_prefix("the ").unwrap_or(main).strip_prefix("agent exited");
    if let Some(last) = exited {
        let last = last.trim_start_matches(['.', ' ']);
        let notes = std::iter::once(last).chain(notes).filter(|n| !n.is_empty());
        return (i.t("err-agent-exited"), notes.map(String::from).collect());
    }
    (main.to_string(), notes.into_iter().map(String::from).collect())
}

/// The line while the context is compacted. `leaving`: who the conversation goes to then.
pub fn compacting(i: &I18n, idle: bool, leaving: Option<&str>) -> String {
    match leaving {
        Some(to) => i.ta("compacting-leaving", &[("to", to.to_owned().into())]),
        None => i.t(if idle { "compacting-idle" } else { "compacting" }),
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

/// When the day of `now` began where the person is. Both in Unix seconds.
pub fn day_start(now: i64) -> i64 {
    let at = Timestamp::from_second(now).ok().map(|t| t.to_zoned_datetime(ZonedDateTime::now().time_zone().clone()));
    at.and_then(|t| t.start_of_day().ok()).map_or(now, |t| t.timestamp().as_second())
}

/// The day something happened on, for what is told day by day: "Hoje · quarta, 31 dez", or "sexta, 5 dez 2025" of another year.
fn day_at(i: &I18n, at: i64, now: &ZonedDateTime) -> Option<String> {
    let day = Timestamp::from_second(at).ok()?.to_zoned_datetime(now.time_zone().clone()).date();
    let (weeks, months) = (i.t("weekdays"), i.t("months-short"));
    let nth = |words: &str, n: i8| words.split_whitespace().nth(usize::try_from(n - 1).unwrap_or_default()).unwrap_or_default().to_string();
    let week = nth(&weeks, day.weekday().to_monday_one_offset());
    let year = if day.year() == now.year() { String::new() } else { format!(" {}", day.year()) };
    let said = format!("{week}, {} {}{year}", day.day(), nth(&months, day.month()));
    let near = match now.date() {
        today if today == day => Some("day-today"),
        today if today.yesterday().ok() == Some(day) => Some("day-yesterday"),
        _ => None,
    };
    Some(near.map_or_else(|| said.clone(), |id| format!("{} · {said}", i.t(id))))
}

/// [`day_at`] on this computer's clock.
pub fn day_now(i: &I18n, at: i64) -> Option<String> {
    day_at(i, at, &ZonedDateTime::now())
}

/// [`sent_at`] on this computer's clock. `None` for a message that has no time.
pub fn sent_now(i: &I18n, at: u64) -> Option<String> {
    (at > 0).then(|| sent_at(i, at, &ZonedDateTime::now()))
}

#[cfg(test)]
mod usage_tests {
    use super::*;
    use moe_i18n::Lang;

    #[test]
    fn what_is_known_of_an_error_is_in_the_words_of_the_person() {
        let i = I18n::new(Lang::PtBr);
        let now = crate::sleep::parse_reset("resets 9pm", 1_798_800_000, None).unwrap() - 60;
        let said = |text| error_said(&i, text, now);
        assert_eq!(said("You've hit your limit · resets 9pm"), ("Volta às 21:00.".into(), vec![]));
        assert_eq!(said("agent exited. no space left"), ("O agente fechou antes de terminar.".into(), vec!["no space left".into()]));
        assert_eq!(said("the agent exited"), ("O agente fechou antes de terminar.".into(), vec![]));
        // One of another day names its day, and what is not known stays as it was said.
        assert_eq!(said("Weekly limit · resets Dec 3, 9am").1, ["resets Dec 3, 9am"]);
        assert_eq!(said("500 · req_1"), ("500".into(), vec!["req_1".into()]));
    }

    #[test]
    fn the_panel_of_the_ring_is_in_words() {
        let i = I18n::new(Lang::PtBr);
        let now = UNIX_EPOCH + Duration::from_secs(1_000);
        let at = |secs| idle_compact(&i, IdleCompactState::Scheduled(now + Duration::from_secs(secs)), now).unwrap();
        assert_eq!((at(59), at(150)), (("em instantes".into(), true), ("em 3m".into(), true)));
        assert_eq!(idle_compact(&i, IdleCompactState::BelowThreshold { min_tokens: 100_000 }, now), Some(("a partir de 100.0k".into(), false)));
        assert_eq!(idle_compact(&i, IdleCompactState::Inactive, now), None);
        assert_eq!((context_part(&i, "MCP tools (deferred)"), context_part(&i, "Novo")), ("Ferramentas MCP (carregamento adiado)".into(), "Novo".into()));
        assert_eq!((limit_resets(&i, Some(3_600), 0), limit_resets(&i, Some(1), 2)), (Some("renova em 1h".into()), None));
        assert_eq!(session_stats(&i, Some(&(1.5, "EUR".into())), 0, 1, 0), "1.50 EUR · 1 turno");
    }

    #[test]
    fn a_day_is_called_by_its_name_and_the_near_ones_by_theirs() {
        let i = I18n::new(Lang::PtBr);
        // 2026-12-31 22:00 UTC.
        let at = 1_798_754_400;
        let now = Timestamp::from_second(at).unwrap().to_zoned_datetime(jiff::tz::TimeZone::UTC);
        let day = 86_400;
        assert_eq!(day_at(&i, at, &now).unwrap(), "Hoje · quinta, 31 dez");
        assert_eq!(day_at(&i, at - day, &now).unwrap(), "Ontem · quarta, 30 dez");
        assert_eq!(day_at(&i, at - 2 * day, &now).unwrap(), "terça, 29 dez");
        assert_eq!(day_at(&i, at - 366 * day, &now).unwrap(), "terça, 30 dez 2025");
    }

    #[test]
    fn the_time_of_a_compaction_travels_in_seconds() {
        let state = IdleCompactState::Scheduled(UNIX_EPOCH + Duration::from_secs(1_780_000_000));
        let sent = serde_json::to_string(&state).unwrap();
        assert_eq!(sent, r#"{"scheduled":1780000000}"#);
        assert_eq!(serde_json::from_str::<IdleCompactState>(&sent).unwrap(), state);
    }
}
