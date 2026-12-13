//! Watchers (card #571, ADR 0070, amends ADR 0022): a persisted target + triggers + owner record. This module is the pure model: what a
//! poll result means, which trigger fires, when to poll next. The Host methods that register, pause and deliver are in `check_watches.rs`.
//! Every function takes `now` (seconds), so tests never sleep.

use serde::{Deserialize, Serialize};

use crate::checks::short;

/// Seconds between polls of a healthy watcher.
pub const BASE_POLL: i64 = 30;
/// The longest wait between polls while GitHub keeps failing.
pub const MAX_POLL: i64 = 600;
/// A watcher with no new event for this long ends (ADR 0070 item 4: a review often takes days).
pub const IDLE_EXPIRY: i64 = 7 * 24 * 60 * 60;
/// Consecutive failed polls after which monitoring stops.
pub const MAX_ERRORS: u32 = 8;
pub const PER_SESSION: usize = 8;
pub const PER_PROJECT: usize = 20;
/// An ended watcher stays on the board this long after its last event, then is pruned.
pub const ENDED_KEEP: i64 = 24 * 60 * 60;

/// What is watched. Tagged so a CI run, an issue or a URL can join without a schema change.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind")]
pub enum Target {
    GithubPr { repo: String, number: u64 },
}

impl Target {
    pub fn github_pr(repo: &str, number: u64) -> Result<Self, String> {
        let parts: Vec<_> = repo.split('/').collect();
        if parts.len() != 2 || parts.iter().any(|p| p.is_empty() || p.len() > 100 || p.starts_with('-') || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))) {
            return Err("repo must be owner/repository on GitHub".into());
        }
        if number == 0 || number > i64::MAX as u64 {
            return Err("pr must be a positive pull request number".into());
        }
        Ok(Self::GithubPr { repo: repo.into(), number })
    }

    /// `https://github.com/o/r/pull/7` or `o/r#7`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let bad = || "paste a GitHub pull request URL or owner/repo#number".to_string();
        if let Some(rest) = text.strip_prefix("https://github.com/").or_else(|| text.strip_prefix("http://github.com/")) {
            let p: Vec<_> = rest.trim_end_matches('/').split('/').collect();
            if p.len() >= 4 && p[2] == "pull" {
                let number = p[3].parse::<u64>().map_err(|_| bad())?;
                return Self::github_pr(&format!("{}/{}", p[0], p[1]), number);
            }
            return Err(bad());
        }
        let (repo, number) = text.split_once('#').ok_or_else(bad)?;
        Self::github_pr(repo, number.parse::<u64>().map_err(|_| bad())?)
    }

    pub fn label(&self) -> String {
        let Self::GithubPr { repo, number } = self;
        format!("{repo}#{number}")
    }
}

/// Who gets the notes: one session (by its stable key) or the project's orchestrator.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind")]
pub enum Owner {
    Session { key: String },
    Board { project: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub enum Trigger {
    /// The checks reached a final result, green or red.
    ChecksFinished,
    /// A check failed (fires even while others still run).
    ChecksFailed,
    /// A new review or comment.
    ReviewActivity,
    /// Merged or closed.
    Closed,
}

impl Trigger {
    pub const ALL: [Trigger; 4] = [Self::ChecksFinished, Self::ChecksFailed, Self::ReviewActivity, Self::Closed];

    pub fn code(self) -> &'static str {
        match self {
            Self::ChecksFinished => "checks_finished",
            Self::ChecksFailed => "checks_failed",
            Self::ReviewActivity => "review",
            Self::Closed => "closed",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.code() == code)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum State {
    /// Polling, nothing delivered yet.
    Watching,
    /// Delivered at least once and still polling.
    Fired,
    Paused,
    Ended,
}

impl State {
    pub fn code(self) -> &'static str {
        match self {
            Self::Watching => "watching",
            Self::Fired => "fired",
            Self::Paused => "paused",
            Self::Ended => "ended",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checks {
    /// No checks yet, or some still running and none failed.
    Pending,
    Passed(usize),
    Failed(Vec<String>),
}

/// One poll of a pull request, as typed data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub state: PrState,
    pub head: String,
    pub url: String,
    pub checks: Checks,
    /// `reviews/comments` counts: a new review or comment changes it.
    pub reviews: String,
}

/// What was already reported, so a repeated poll never repeats a delivery.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Cursor {
    pub checks: Option<String>,
    pub review: Option<String>,
}

/// One note waiting to be delivered to the owner.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Event {
    pub trigger: Option<Trigger>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Watcher {
    pub id: String,
    pub owner: Owner,
    /// The project it counts against (limits).
    pub project: String,
    pub target: Target,
    pub triggers: Vec<Trigger>,
    pub on_finish: String,
    /// Ends after its first delivery (what `watch_pr` always did); otherwise it keeps watching until the PR closes or 7 quiet days.
    pub once: bool,
    pub state: State,
    pub created: i64,
    /// The last event or renew: the 7 days count from here.
    pub last_event: i64,
    pub cursor: Cursor,
    pub outbox: Vec<Event>,
    /// Memory only: the next poll and the failed polls in a row.
    #[serde(skip)]
    pub next_poll: i64,
    #[serde(skip)]
    pub errors: u32,
}

impl Watcher {
    pub fn new(owner: Owner, project: &str, target: Target, triggers: Vec<Trigger>, on_finish: &str, once: bool, now: i64) -> Result<Self, String> {
        if on_finish.chars().count() > 1000 {
            return Err("on_finish must be at most 1000 characters".into());
        }
        let mut triggers = triggers;
        if triggers.is_empty() {
            triggers = vec![Trigger::ChecksFinished, Trigger::Closed];
        }
        triggers.dedup();
        Ok(Self {
            id: crate::store::new_key(),
            owner,
            project: project.into(),
            target,
            triggers,
            on_finish: on_finish.into(),
            once,
            state: State::Watching,
            created: now,
            last_event: now,
            cursor: Cursor::default(),
            outbox: vec![],
            next_poll: 0,
            errors: 0,
        })
    }

    pub fn has(&self, t: Trigger) -> bool {
        self.triggers.contains(&t)
    }

    /// Polled now: live, and its wait is over.
    pub fn due(&self, now: i64) -> bool {
        matches!(self.state, State::Watching | State::Fired) && self.next_poll <= now
    }

    pub fn live(&self) -> bool {
        self.state != State::Ended
    }

    fn push(&mut self, trigger: Option<Trigger>, headline: String, now: i64) {
        let mut message = format!("[moe] Watcher {}: {}\n{headline}", self.id, self.target.label());
        if !self.on_finish.is_empty() {
            message.push('\n');
            message.push_str(&self.on_finish);
        }
        self.outbox.push(Event { trigger, message });
        self.last_event = now;
        self.state = if self.once { State::Ended } else { State::Fired };
    }

    fn end(&mut self, headline: String, now: i64) {
        self.push(None, headline, now);
        self.state = State::Ended;
    }

    /// Ends a watcher that went 7 days without an event. Runs without a poll, so a quiet watcher costs no gh call.
    pub fn expire(&mut self, now: i64) {
        if matches!(self.state, State::Watching | State::Fired) && now.saturating_sub(self.last_event) >= IDLE_EXPIRY {
            self.end("Watching stopped after 7 days without news. Nothing was confirmed.".into(), now);
        }
    }

    /// A user or agent asked to keep it: the 7 days start again.
    pub fn renew(&mut self, now: i64) {
        if self.state != State::Ended {
            self.last_event = now;
        }
    }

    pub fn pause(&mut self) {
        if matches!(self.state, State::Watching | State::Fired) {
            self.state = State::Paused;
        }
    }

    pub fn resume(&mut self, now: i64) {
        if self.state == State::Paused {
            self.state = if self.outbox.is_empty() && self.last_event == self.created { State::Watching } else { State::Fired };
            self.last_event = now;
            self.next_poll = 0;
        }
    }

    /// Applies a successful poll: fires each trigger once per distinct occurrence and ends the watcher when the PR closes.
    pub fn apply(&mut self, snap: &Snapshot, now: i64) {
        if !matches!(self.state, State::Watching | State::Fired) {
            return;
        }
        self.errors = 0;
        self.next_poll = now + BASE_POLL;
        let link = &snap.url;
        let head = &snap.head;
        if snap.state != PrState::Open {
            if self.has(Trigger::Closed) {
                let s = if snap.state == PrState::Merged { "MERGED" } else { "CLOSED" };
                self.push(Some(Trigger::Closed), format!("PR is {s}. Head: {head}. {link}"), now);
            }
            self.state = State::Ended;
            return;
        }
        match &snap.checks {
            Checks::Pending => {}
            Checks::Passed(n) => {
                let key = format!("{head}:passed");
                if self.has(Trigger::ChecksFinished) && self.cursor.checks.as_deref() != Some(&key) {
                    self.cursor.checks = Some(key);
                    self.push(Some(Trigger::ChecksFinished), format!("All {n} checks passed (success, neutral or skipped). Head: {head}. {link}"), now);
                }
            }
            Checks::Failed(list) => {
                let key = format!("{head}:failed");
                if (self.has(Trigger::ChecksFinished) || self.has(Trigger::ChecksFailed)) && self.cursor.checks.as_deref() != Some(&key) {
                    self.cursor.checks = Some(key);
                    let trigger = if self.has(Trigger::ChecksFailed) { Trigger::ChecksFailed } else { Trigger::ChecksFinished };
                    self.push(Some(trigger), format!("Checks failed: {}. Head: {head}. {link}", list.join("; ")), now);
                }
            }
        }
        // The first poll only records what is already there.
        match self.cursor.review.clone() {
            None => self.cursor.review = Some(snap.reviews.clone()),
            Some(seen) if seen != snap.reviews => {
                self.cursor.review = Some(snap.reviews.clone());
                if self.has(Trigger::ReviewActivity) {
                    self.push(Some(Trigger::ReviewActivity), format!("New review or comment (reviews/comments: {} -> {}). {link}", seen, snap.reviews), now);
                }
            }
            Some(_) => {}
        }
        self.expire(now);
    }

    /// Applies a failed poll: waits twice as long each time (up to 10 minutes) and gives up after [`MAX_ERRORS`].
    pub fn apply_error(&mut self, error: &str, now: i64) {
        if !matches!(self.state, State::Watching | State::Fired) {
            return;
        }
        self.errors += 1;
        self.next_poll = now + (BASE_POLL << self.errors.min(10)).min(MAX_POLL);
        if self.errors >= MAX_ERRORS {
            self.end(format!("Monitoring stopped after {MAX_ERRORS} failed queries: {}", short(error, 500)), now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(state: PrState, checks: Checks, reviews: &str) -> Snapshot {
        Snapshot { state, head: "a".repeat(40), url: "u".into(), checks, reviews: reviews.into() }
    }

    fn watcher(triggers: Vec<Trigger>, once: bool) -> Watcher {
        Watcher::new(Owner::Session { key: "k".into() }, "p", Target::github_pr("o/r", 1).unwrap(), triggers, "", once, 0).unwrap()
    }

    #[test]
    fn parses_urls_and_short_form() {
        assert_eq!(Target::parse("https://github.com/o/r/pull/7/files").unwrap().label(), "o/r#7");
        assert_eq!(Target::parse(" o/r#7 ").unwrap().label(), "o/r#7");
        assert!(Target::parse("nonsense").is_err());
        assert!(Target::parse("--x/r#1").is_err());
    }

    #[test]
    fn each_trigger_fires_once_per_occurrence() {
        let mut w = watcher(Trigger::ALL.to_vec(), false);
        w.apply(&snap(PrState::Open, Checks::Pending, "0/0"), 10);
        assert!(w.outbox.is_empty() && w.state == State::Watching);
        let failed = snap(PrState::Open, Checks::Failed(vec!["\"x\": FAILURE".into()]), "0/0");
        w.apply(&failed, 40);
        w.apply(&failed, 70);
        assert_eq!(w.outbox.len(), 1, "a failure is reported once");
        assert_eq!(w.state, State::Fired);
        w.apply(&snap(PrState::Open, Checks::Failed(vec![]), "1/0"), 100);
        assert_eq!(w.outbox.len(), 2, "a review is a new occurrence; the same failure is not");
        w.apply(&snap(PrState::Open, Checks::Passed(3), "1/0"), 130);
        w.apply(&snap(PrState::Open, Checks::Passed(3), "1/0"), 160);
        assert_eq!(w.outbox.len(), 3);
        w.apply(&snap(PrState::Merged, Checks::Pending, "1/0"), 190);
        assert_eq!(w.outbox.len(), 4);
        assert_eq!(w.state, State::Ended);
        let n = w.outbox.len();
        w.apply(&snap(PrState::Merged, Checks::Pending, "1/0"), 220);
        assert_eq!(w.outbox.len(), n, "an ended watcher never fires again");
    }

    #[test]
    fn a_once_watcher_ends_after_its_first_note_and_closed_ends_without_the_trigger() {
        let mut w = watcher(vec![Trigger::ChecksFinished], true);
        w.apply(&snap(PrState::Open, Checks::Passed(1), "0/0"), 1);
        assert_eq!((w.outbox.len(), w.state), (1, State::Ended));
        let mut q = watcher(vec![Trigger::ReviewActivity], false);
        q.apply(&snap(PrState::Closed, Checks::Pending, "0/0"), 1);
        assert_eq!((q.outbox.len(), q.state), (0, State::Ended));
    }

    #[test]
    fn backoff_doubles_to_ten_minutes_then_gives_up_and_success_resets() {
        let mut w = watcher(vec![], false);
        let mut waits = vec![];
        for _ in 0..3 {
            w.apply_error("offline", 0);
            waits.push(w.next_poll);
        }
        assert_eq!(waits, vec![60, 120, 240]);
        w.apply(&snap(PrState::Open, Checks::Pending, "0/0"), 1000);
        assert_eq!((w.errors, w.next_poll), (0, 1030));
        for _ in 0..8 {
            w.apply_error("offline", 0);
        }
        assert_eq!(w.next_poll, MAX_POLL);
        assert_eq!(w.state, State::Ended);
        assert!(w.outbox[0].message.contains("8 failed queries"));
    }

    #[test]
    fn seven_quiet_days_end_it_and_an_event_or_renew_restarts_the_count() {
        let mut w = watcher(vec![Trigger::ReviewActivity], false);
        w.renew(IDLE_EXPIRY - 1);
        w.expire(IDLE_EXPIRY + 5);
        assert_eq!(w.state, State::Watching, "renew restarted the 7 days");
        w.expire(IDLE_EXPIRY - 1 + IDLE_EXPIRY);
        assert_eq!(w.state, State::Ended);
        assert_eq!(w.outbox.len(), 1);
    }

    #[test]
    fn paused_watchers_are_not_due_and_ignore_results() {
        let mut w = watcher(vec![], false);
        assert!(w.due(0));
        w.pause();
        assert!(!w.due(1_000_000));
        w.apply(&snap(PrState::Open, Checks::Passed(1), "0/0"), 5);
        assert_eq!(w.outbox.len(), 0);
        w.resume(10);
        assert!(w.due(10) && w.state == State::Watching);
    }

    #[test]
    fn the_record_survives_a_round_trip_without_the_poll_clock() {
        let mut w = watcher(vec![], false);
        w.apply_error("x", 5);
        let back: Watcher = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        assert_eq!((back.next_poll, back.errors), (0, 0));
        assert_eq!(back.id, w.id);
    }
}
