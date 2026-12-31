//! Session sleeping (card #151): when an agent hits its plan limit every session of that
//! agent sleeps until the quota resets. Pure logic: the reset parser, the per-agent sleep
//! state, and the wake plan. The app wires it to sessions, leases and the UI.

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

/// Seconds after the reset before sessions wake (the quota rarely resets to the second).
pub const WAKE_GRACE: i64 = 60;
/// The one-shot timer wakes this many seconds after the reset (card #854), the 1-minute tick being the fallback at [`WAKE_GRACE`].
pub const TIMER_GRACE: i64 = 2;
/// A sleep younger than this is never ended by a usage poll that shows free quota: the API can
/// lag behind the rejection that started the sleep.
pub const FREE_WAKE_GUARD: i64 = 5 * 60;

/// Whether a usage poll that saw the quota free may end the sleep that began at `started`.
/// `observed_free` must come from a successful poll with the window data present; a failed or
/// partial poll is never free.
pub fn free_wake(asleep: bool, started: i64, now: i64, observed_free: bool) -> bool {
    asleep && observed_free && now - started >= FREE_WAKE_GUARD
}

/// Used when neither the limits API nor the error text says when the quota resets.
pub const FALLBACK_SLEEP: i64 = 30 * 60;

fn zone(name: Option<&str>) -> TimeZone {
    name.and_then(|n| TimeZone::get(n).ok())
        .unwrap_or_else(TimeZone::system)
}

fn month(word: &str) -> Option<i8> {
    const M: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let w = word.get(..3)?.to_ascii_lowercase();
    M.iter().position(|m| *m == w).map(|i| i as i8 + 1)
}

/// `1pm`, `1:30pm`, `9 PM`, `13:00` → (hour, minute).
fn clock_time(s: &str) -> Option<(i8, i8)> {
    let s = s.trim().to_ascii_lowercase();
    let (body, pm) = match (s.strip_suffix("pm"), s.strip_suffix("am")) {
        (Some(b), _) => (b.trim(), Some(true)),
        (_, Some(b)) => (b.trim(), Some(false)),
        _ => (s.as_str(), None),
    };
    let (h, m) = body.split_once(':').unwrap_or((body, "0"));
    let (mut h, m): (i8, i8) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    if !(0..60).contains(&m) {
        return None;
    }
    match pm {
        Some(pm) => {
            if !(1..=12).contains(&h) {
                return None;
            }
            h = h % 12 + if pm { 12 } else { 0 };
        }
        None if !(0..24).contains(&h) => return None,
        None => {}
    }
    Some((h, m))
}

/// Reads the reset moment (unix seconds) out of a plan-limit message, e.g.
/// `You've hit your 5-hour limit · resets 1pm (America/Sao_Paulo)`, `resets 9pm`,
/// `resets Dec 3, 9am (Europe/London)`. A time without a date is the next such time after
/// `now`; a missing or unknown timezone means `local` (a zone name; `None` = the system's).
pub fn parse_reset(text: &str, now: i64, local: Option<&str>) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    let codex_hint = is_codex_plan_limit(text) && lower.contains("try again at ");
    let marker = if codex_hint { "try again at " } else { "resets" };
    let rest = text[lower.find(marker)? + marker.len()..].trim();
    let (when, tz) = match rest.split_once('(') {
        Some((w, t)) => (w.trim(), t.split(')').next().map(str::trim)),
        None => (rest, None),
    };
    let tz = tz
        .and_then(|n| TimeZone::get(n).ok())
        .unwrap_or_else(|| zone(local));
    let (day, time) = match when.split_once(',') {
        Some((d, t)) => (Some(d.trim()), t),
        None => (None, when),
    };
    let (h, m) = clock_time(time.trim_end_matches(['.', ' ']))?;
    let now_z = Timestamp::from_second(now)
        .ok()?
        .to_zoned_datetime(tz.clone());
    let at = |d: Date| d.at(h, m, 0, 0).to_zoned_datetime(tz.clone()).ok();
    let target: ZonedDateTime = if let Some(d) = day {
        let (mo, dd) = d.split_once(' ')?;
        let (mo, dd): (i8, i8) = (month(mo)?, dd.trim().parse().ok()?);
        let this_year = at(Date::new(now_z.year(), mo, dd).ok()?)?;
        if this_year.timestamp().as_second() >= now {
            this_year
        } else {
            at(Date::new(now_z.year() + 1, mo, dd).ok()?)?
        }
    } else {
        let today = at(now_z.date())?;
        let today_secs = today.timestamp().as_second();
        if today_secs > now {
            today
        } else if codex_hint && now - today_secs < 2 * WAKE_GRACE {
            // The first minute covers clock rounding, the second covers reset propagation.
            return Some(now + 1);
        } else {
            at(now_z.date().tomorrow().ok()?)?
        }
    };
    Some(target.timestamp().as_second())
}

/// "13:00" in `local` for the badge, the composer hint and the coordinator note.
pub fn clock(until: i64, local: Option<&str>) -> String {
    Timestamp::from_second(until).map_or_else(
        |_| "?".into(),
        |t| {
            t.to_zoned_datetime(zone(local))
                .strftime("%H:%M")
                .to_string()
        },
    )
}

/// The reset the error text names wins (it is the window that just failed); then the limits
/// API's blocking window; then a blind guess.
pub fn choose_until(exact: Option<i64>, parsed: Option<i64>, now: i64) -> i64 {
    [parsed, exact]
        .into_iter()
        .flatten()
        .find(|t| *t > now)
        .unwrap_or(now + FALLBACK_SLEEP)
}

/// What Moe does when an agent hits its plan limit (Settings › Agents).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LimitMode {
    /// Pause every session of that agent and resume when the quota resets.
    #[default]
    Sleep,
    /// Offer to migrate the sessions to another account or engine (ADR 0017).
    Migrate,
}

impl LimitMode {
    pub fn from_code(code: Option<&str>) -> Self {
        if code == Some("migrate") {
            Self::Migrate
        } else {
            Self::Sleep
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Sleep => "sleep",
            Self::Migrate => "migrate",
        }
    }
}

/// A real plan limit ("You've hit your 5-hour limit · resets 1pm"), not a transient 429/529.
pub fn is_plan_limit(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    !is_context_limit(text) && t.contains("hit your") && t.contains("limit") || t.contains("usage limit") || t.contains("limit reached")
}

/// The servers are busy or too many requests came at once: it passes by itself, and says nothing of the plan.
pub fn is_passing(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    !is_plan_limit(text) && !t.contains("quota") && (t.contains("overloaded") || t.contains("529") || t.contains("429"))
}

/// The request did not fit the model's context window (card #566): not a plan limit, so no sleep, retry or migration.
pub fn is_context_limit(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ["prompt is too long", "context window", "context length", "maximum context", "too many tokens"].iter().any(|k| t.contains(k))
}

/// A Codex plan denial, including the normalized text sent by Moe's adapter.
pub fn is_codex_plan_limit(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("hit your usage limit") || text.contains("usage limit reached") || text.starts_with("codex usage limit:")
}

/// Whether `text` (an error or an `error` update) puts the agent to sleep, and until when:
/// only a plan limit does (its text, a reset time in it, or a blocking window from the limits
/// API); "overloaded" or a bare 429 never does.
pub fn sleep_until(text: &str, exact: Option<i64>, now: i64) -> Option<i64> {
    let parsed = parse_reset(text, now, None);
    (is_plan_limit(text) || parsed.is_some() || exact.is_some()).then(|| choose_until(exact, parsed, now))
}

/// Codex sends a local clock with no date. Resolve it against the failure time even on replay.
pub fn codex_sleep_until(text: &str, exact: Option<i64>, reported_at: i64, local: Option<&str>) -> i64 {
    exact.or_else(|| parse_reset(text, reported_at, local)).unwrap_or(reported_at + FALLBACK_SLEEP)
}

/// The sleep key: an agent kind (`claude`) or one of its accounts (`claude:work`).
pub fn key(agent: &str, profile: Option<&str>) -> String {
    profile.map_or_else(|| agent.to_string(), |p| format!("{agent}:{p}"))
}

/// Which agents sleep and until when (unix seconds). Persisted as JSON in the db.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sleeps(BTreeMap<String, i64>);

impl Sleeps {
    pub fn from_json(text: &str) -> Self {
        Self(serde_json::from_str(text).unwrap_or_default())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.0).unwrap_or_default()
    }

    /// Marks `key` asleep until `until`. True when it was not asleep before (first report).
    pub fn put(&mut self, key: &str, until: i64) -> bool {
        self.0.insert(key.to_string(), until).is_none()
    }

    /// Like [`Self::put`], but a reset within [`RESET_JITTER`] of the stored one is the same
    /// reset (the APIs flap by a second between polls): nothing changes.
    pub fn set(&mut self, key: &str, until: i64) -> SleepChange {
        match self.0.get(key) {
            Some(&old) if same_reset(old, until) => SleepChange::Same,
            Some(_) => {
                self.0.insert(key.to_string(), until);
                SleepChange::Moved
            }
            None => {
                self.0.insert(key.to_string(), until);
                SleepChange::First
            }
        }
    }

    pub fn until(&self, key: &str) -> Option<i64> {
        self.0.get(key).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self, key: &str) -> bool {
        self.0.remove(key).is_some()
    }

    /// Keys whose reset (plus the grace) has passed, oldest first.
    pub fn due(&self, now: i64) -> Vec<String> {
        self.due_after(now, WAKE_GRACE)
    }

    /// The earliest reset that has not yet passed its `grace` (what the one-shot timer waits for).
    pub fn next_pending(&self, now: i64, grace: i64) -> Option<i64> {
        self.0.values().copied().filter(|u| *u + grace > now).min()
    }

    /// [`Self::due`] with a chosen grace.
    pub fn due_after(&self, now: i64, grace: i64) -> Vec<String> {
        let mut due: Vec<_> = self
            .0
            .iter()
            .filter(|(_, u)| **u + grace <= now)
            .collect();
        due.sort_by_key(|(_, u)| **u);
        due.into_iter().map(|(k, _)| k.clone()).collect()
    }
}

/// A worker or reviewer keeps renewing its lease while it runs, while its agent sleeps, or while
/// it waits on its own background task (a build it will pick up when it finishes).
pub fn renews_lease(running: bool, connecting: bool, sleeping: bool, waiting_on_task: bool) -> bool {
    running || connecting || sleeping || waiting_on_task
}

/// What a session does when its agent wakes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// Send its queued messages, in order.
    Queued,
    /// Its turn was cut by the limit: tell it to continue.
    Continue,
    /// Nothing to resume: it just leaves the sleeping state.
    Idle,
}

/// Resets closer than this many seconds are the same reset.
pub const RESET_JITTER: i64 = 5;

/// True when two reset times differ only by the jitter the limits APIs show between polls.
pub fn same_reset(a: i64, b: i64) -> bool {
    (a - b).abs() < RESET_JITTER
}

/// What [`Sleeps::set`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepChange {
    /// The agent was not asleep.
    First,
    /// Asleep already, now until a different time.
    Moved,
    /// Same reset within the jitter: nothing was written.
    Same,
}

#[derive(Clone, Debug)]
pub struct Sleeper<'a> {
    pub id: u64,
    pub key: String,
    pub role: &'a str,
    pub queued: usize,
    /// The turn errored out on the limit (or was still running when the agent went to sleep).
    pub cut: bool,
    /// Archived sessions are in the plan so their cut mark is cleared, but they resume nothing.
    pub archived: bool,
}

/// Sessions of `key`, in wake order (coordinators first so they hear the workers resume,
/// then reviewers, then workers; by id within a role), with what each one does.
pub fn wake_plan(sessions: &[Sleeper], key: &str) -> Vec<(u64, Wake)> {
    let rank = |r: &str| match r {
        "coordinator" => 0,
        "reviewer" => 1,
        "worker" => 2,
        _ => 3,
    };
    let mut hit: Vec<&Sleeper> = sessions.iter().filter(|s| s.key == key).collect();
    hit.sort_by_key(|s| (rank(s.role), s.id));
    hit.into_iter()
        .map(|s| {
            (
                s.id,
                if s.archived {
                    Wake::Idle
                } else if s.queued > 0 {
                    Wake::Queued
                } else if s.cut {
                    Wake::Continue
                } else {
                    Wake::Idle
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> i64 {
        s.parse::<Timestamp>().unwrap().as_second()
    }

    #[test]
    fn reblocked_after_automatic_wake_sleeps_again_and_keeps_queue() {
        let mut sleeps = Sleeps::default();
        assert!(sleeps.put("claude", 5_000));
        assert!(sleeps.clear("claude"), "automatic wake clears the sleep");
        assert!(sleeps.put("claude", 9_000), "a new block is a first sleep again");
        assert_eq!(sleeps.until("claude"), Some(9_000));
        let queued = [Sleeper { id: 1, key: "claude".into(), role: "worker", queued: 2, cut: false, archived: false }];
        assert_eq!(wake_plan(&queued, "claude"), vec![(1, Wake::Queued)], "queued messages survive to the next wake");
    }

    #[test]
    fn archived_cut_session_is_planned_but_resumes_nothing() {
        let roster = [
            Sleeper { id: 1, key: "claude".into(), role: "worker", queued: 0, cut: true, archived: true },
            Sleeper { id: 2, key: "claude".into(), role: "worker", queued: 1, cut: true, archived: true },
            Sleeper { id: 3, key: "claude".into(), role: "worker", queued: 0, cut: true, archived: false },
            Sleeper { id: 4, key: "codex".into(), role: "worker", queued: 0, cut: true, archived: true },
        ];
        assert_eq!(wake_plan(&roster, "claude"), vec![(1, Wake::Idle), (2, Wake::Idle), (3, Wake::Continue)]);
    }

    /// An archived session cut before the wake: the wake plans it (so its cut mark is
    /// cleared), and after unarchive + migrate it no longer gets a stray "continue".
    #[test]
    fn archived_cut_session_does_not_continue_after_unarchive_and_migrate() {
        use crate::migrate::{ContinuationContext, should_continue_after_migration};
        use crate::Transcript;
        let roster = [Sleeper { id: 1, key: "claude".into(), role: "chat", queued: 0, cut: true, archived: true }];
        let plan = wake_plan(&roster, "claude");
        assert_eq!(plan, vec![(1, Wake::Idle)], "planned, so the cut mark is cleared");
        let cut_after_wake = !plan.iter().any(|(id, _)| *id == 1); // the app clears sleep_cut for every planned id
        let ctx = ContinuationContext { role: "chat", sleep_cut: cut_after_wake, ..Default::default() };
        assert!(!should_continue_after_migration(&Transcript::default(), &ctx));
        let stale = ContinuationContext { role: "chat", sleep_cut: true, ..Default::default() };
        assert!(should_continue_after_migration(&Transcript::default(), &stale), "the old behaviour");
    }

    #[test]
    fn reset_jitter_is_the_same_reset() {
        assert!(same_reset(1_599, 1_600), "the 599/600 flap");
        assert!(same_reset(1_600, 1_599));
        assert!(!same_reset(1_600, 1_600 + RESET_JITTER));
        let mut s = Sleeps::default();
        assert_eq!(s.set("k", 1_600), SleepChange::First);
        assert_eq!(s.set("k", 1_599), SleepChange::Same);
        assert_eq!(s.until("k"), Some(1_600), "the stored reset does not move");
        assert_eq!(s.set("k", 9_000), SleepChange::Moved);
        assert_eq!(s.until("k"), Some(9_000));
    }

    #[test]
    fn free_wake_decision() {
        let t = 1_000;
        assert!(free_wake(true, t, t + FREE_WAKE_GUARD, true), "boundary wakes");
        assert!(!free_wake(true, t, t + FREE_WAKE_GUARD - 1, true), "inside the guard stays");
        assert!(!free_wake(true, t, t + FREE_WAKE_GUARD + 600, false), "still blocked or unknown stays");
        assert!(!free_wake(false, t, t + FREE_WAKE_GUARD, true), "not asleep");
    }

    // 2026-12-02 15:00 UTC = 12:00 in São Paulo (UTC-3).
    const NOW: &str = "2026-12-02T15:00:00Z";

    #[test]
    fn hour_with_timezone() {
        let got = parse_reset(
            "Usage limit reached · You've hit your 5-hour limit · resets 1pm (America/Sao_Paulo)",
            ts(NOW),
            Some("UTC"),
        );
        assert_eq!(got, Some(ts("2026-12-02T16:00:00Z")));
    }

    #[test]
    fn hour_without_timezone_uses_local() {
        assert_eq!(
            parse_reset("resets 9pm", ts(NOW), Some("America/Sao_Paulo")),
            Some(ts("2026-12-03T00:00:00Z"))
        );
        assert_eq!(
            parse_reset("resets 9pm", ts(NOW), Some("UTC")),
            Some(ts("2026-12-02T21:00:00Z"))
        );
    }

    #[test]
    fn minutes_and_other_zone() {
        // 1:30pm London (UTC+0 in December) already passed at 15:00 UTC → tomorrow.
        assert_eq!(
            parse_reset("resets 1:30pm (Europe/London)", ts(NOW), Some("UTC")),
            Some(ts("2026-12-03T13:30:00Z"))
        );
        assert_eq!(
            parse_reset("resets 4:30pm (Europe/London)", ts(NOW), Some("UTC")),
            Some(ts("2026-12-02T16:30:00Z"))
        );
    }

    #[test]
    fn rolls_over_to_the_next_day() {
        // 11am São Paulo already passed at 12:00 → tomorrow.
        assert_eq!(
            parse_reset("resets 11am (America/Sao_Paulo)", ts(NOW), None),
            Some(ts("2026-12-03T14:00:00Z"))
        );
        // exactly now counts as passed
        assert_eq!(
            parse_reset("resets 12pm (America/Sao_Paulo)", ts(NOW), None),
            Some(ts("2026-12-03T15:00:00Z"))
        );
        assert_eq!(
            parse_reset("resets 12am (UTC)", ts(NOW), None),
            Some(ts("2026-12-03T00:00:00Z"))
        );
    }

    #[test]
    fn explicit_date_and_year_rollover() {
        assert_eq!(
            parse_reset("resets Dec 3, 9am (Europe/London)", ts(NOW), None),
            Some(ts("2026-12-03T09:00:00Z"))
        );
        assert_eq!(
            parse_reset("resets Jan 5, 9am (UTC)", ts(NOW), None),
            Some(ts("2027-01-05T09:00:00Z"))
        );
        assert_eq!(
            parse_reset("resets Dec 2, 9am (UTC)", ts(NOW), None),
            Some(ts("2027-12-02T09:00:00Z"))
        );
    }

    #[test]
    fn twenty_four_hour_and_garbage() {
        assert_eq!(
            parse_reset("resets 13:00 (UTC)", ts(NOW), None),
            Some(ts("2026-12-03T13:00:00Z"))
        );
        assert_eq!(parse_reset("no reset here", ts(NOW), None), None);
        assert_eq!(parse_reset("resets soon", ts(NOW), None), None);
        assert_eq!(parse_reset("resets 13pm", ts(NOW), None), None);
        // unknown zone falls back to local
        assert_eq!(
            parse_reset("resets 9pm (Mars/Base)", ts(NOW), Some("UTC")),
            Some(ts("2026-12-02T21:00:00Z"))
        );
    }

    #[test]
    fn parses_codex_local_time_and_the_reset_minute() {
        let msg = "You’ve hit your usage limit. Upgrade to Pro or try again at 7:08 PM.";
        assert_eq!(parse_reset(msg, ts(NOW), Some("America/Sao_Paulo")), Some(ts("2026-12-02T22:08:00Z")));
        let reset_minute = ts("2026-12-02T22:08:48Z");
        assert_eq!(parse_reset(msg, reset_minute, Some("America/Sao_Paulo")), Some(reset_minute + 1));
        let delayed = ts("2026-12-02T22:09:10Z");
        assert_eq!(parse_reset(msg, delayed, Some("America/Sao_Paulo")), Some(delayed + 1));
        assert!(!is_codex_plan_limit("Context limit reached"));
        assert_eq!(parse_reset(msg, ts("2026-12-03T01:00:00Z"), Some("America/Sao_Paulo")), Some(ts("2026-12-03T22:08:00Z")));
        assert_eq!(parse_reset("Too many requests, try again at 7:08 PM.", ts(NOW), Some("UTC")), None);
        assert_eq!(parse_reset("Codex usage limit: try again at Feb 30, 7:08 PM.", ts(NOW), Some("UTC")), None);
    }

    #[test]
    fn a_replayed_codex_error_uses_the_original_reset() {
        let reported = ts("2026-12-02T19:08:53Z");
        let reset = ts("2026-12-02T22:08:00Z");
        let msg = "You’ve hit your usage limit. Try again at 7:08 PM.";
        let mut sleeps = Sleeps::default();
        sleeps.put("codex:work", codex_sleep_until(msg, None, reported, Some("America/Sao_Paulo")));
        assert_eq!(sleeps.until("codex:work"), Some(reset));
        assert_eq!(sleeps.due(ts("2026-12-02T22:10:00Z")), vec!["codex:work"]);
        assert_eq!(codex_sleep_until(msg, Some(reset + 57), reported, Some("America/Sao_Paulo")), reset + 57);
        assert_eq!(codex_sleep_until("Usage limit reached", None, reported, None), reported + FALLBACK_SLEEP);
    }

    #[test]
    fn text_beats_exact_beats_guess() {
        assert_eq!(choose_until(Some(500), Some(400), 100), 400);
        assert_eq!(choose_until(Some(500), None, 100), 500);
        assert_eq!(choose_until(None, Some(400), 100), 400);
        assert_eq!(choose_until(Some(50), Some(400), 100), 400);
        assert_eq!(choose_until(Some(500), Some(50), 100), 500);
        assert_eq!(choose_until(None, None, 100), 100 + FALLBACK_SLEEP);
    }

    #[test]
    fn clock_formats_in_zone() {
        assert_eq!(
            clock(ts("2026-12-02T16:00:00Z"), Some("America/Sao_Paulo")),
            "13:00"
        );
    }

    #[test]
    fn sleeps_persist_and_wake_after_grace() {
        let mut s = Sleeps::default();
        assert!(s.put("claude", 2000));
        assert!(!s.put("claude", 2000));
        assert!(s.put("codex:work", 1500));
        assert_eq!(Sleeps::from_json(&s.to_json()), s);
        assert_eq!(s.due(2000 + WAKE_GRACE - 1).len(), 1);
        assert_eq!(s.due(2000 + WAKE_GRACE), vec!["codex:work", "claude"]);
        assert!(s.clear("claude") && !s.clear("claude"));
        assert_eq!(s.until("claude"), None);
        // a probe that finds the window still blocked pushes the sleep back
        s.put("codex:work", 9000);
        assert_eq!(s.due(1500 + WAKE_GRACE).len(), 0);
        assert_eq!(key("claude", None), "claude");
        assert_eq!(key("claude", Some("w")), "claude:w");
    }

    #[test]
    fn only_plan_limits_sleep() {
        let now = ts(NOW);
        let hit = "Usage limit reached · You've hit your 5-hour limit · resets 1pm (America/Sao_Paulo)";
        assert_eq!(sleep_until(hit, None, now), Some(ts("2026-12-02T16:00:00Z")));
        assert_eq!(sleep_until("You've hit your limit", None, now), Some(now + FALLBACK_SLEEP));
        assert_eq!(sleep_until("usage limit", Some(now + 99), now), Some(now + 99));
        // the reset in the text wins over the limits API's
        assert_eq!(sleep_until(hit, Some(now + 5), now), Some(ts("2026-12-02T16:00:00Z")));
        // transient errors do not, unless the limits API says a window is blocked
        assert_eq!(sleep_until("API Error: 529 overloaded_error", None, now), None);
        assert_eq!(sleep_until("429 Too Many Requests", None, now), None);
        assert_eq!(sleep_until("rate limit", None, now), None);
        assert!(!is_plan_limit("overloaded") && is_plan_limit("You've hit your 5-hour limit"));
    }

    /// Card #566: "Prompt is too long" is a context limit, never a plan limit, even when its token count holds "429".
    #[test]
    fn a_busy_server_passes_and_a_limit_does_not() {
        for busy in ["API Error: 529 overloaded_error", "429 Too Many Requests"] {
            assert!(is_passing(busy), "{busy}");
        }
        for limit in ["You've hit your 5-hour limit", "429 RESOURCE_EXHAUSTED: quota exceeded", "rate limit exceeded", "x"] {
            assert!(!is_passing(limit), "{limit}");
        }
    }

    #[test]
    fn a_prompt_too_long_is_a_context_limit_not_a_plan_limit() {
        let e = "Prompt is too long · the request is ~1142937 tokens (limit 1000000) but this conversation is only ~629969 tokens";
        assert!(is_context_limit(e));
        assert!(!is_plan_limit(e) && !crate::migrate::is_rate_limit_error(e));
        assert_eq!(sleep_until(e, None, 0), None);
        assert!(!is_context_limit("You've hit your 5-hour limit") && crate::migrate::is_rate_limit_error("429 Too Many Requests"));
    }

    #[test]
    fn limit_mode_defaults_to_sleep() {
        assert_eq!(LimitMode::default(), LimitMode::Sleep);
        assert_eq!(LimitMode::from_code(None), LimitMode::Sleep);
        assert_eq!(LimitMode::from_code(Some("migrate")), LimitMode::Migrate);
        assert_eq!(
            LimitMode::from_code(Some(LimitMode::Migrate.code())),
            LimitMode::Migrate
        );
        assert_eq!(LimitMode::from_code(Some("junk")), LimitMode::Sleep);
    }

    #[test]
    fn sleeping_workers_keep_their_lease() {
        assert!(renews_lease(false, false, true, false));
        assert!(renews_lease(true, false, false, false));
        assert!(renews_lease(false, false, false, true), "idle but its background build still runs");
        assert!(!renews_lease(false, false, false, false));
    }

    #[test]
    fn wake_plan_orders_roles_and_picks_actions() {
        let s = |id, key: &str, role, queued, cut| Sleeper {
            id,
            key: key.into(),
            role,
            queued,
            cut,
            archived: false,
        };
        let all = [
            s(5, "claude", "worker", 0, true),
            s(2, "claude", "coordinator", 2, false),
            s(9, "codex", "worker", 1, true),
            s(3, "claude", "worker", 0, false),
            s(4, "claude", "reviewer", 1, true),
        ];
        assert_eq!(
            wake_plan(&all, "claude"),
            vec![
                (2, Wake::Queued),
                (4, Wake::Queued),
                (3, Wake::Idle),
                (5, Wake::Continue)
            ]
        );
        assert_eq!(wake_plan(&all, "agy").len(), 0);
    }
}
