//! The Host half of the automatic continue after a transient turn failure (card #458, ADR 0051–0053).
//!
//! Everything here is sync and decides: [`Host::retry_turn_end`] says what a finished turn earns,
//! [`Host::retry_pass`] says which continues go out now. The shell only starts the timer and the
//! reachability probe, sends the text and posts the notice. The state lives in `pending_queues`
//! (ADR 0038) so a restart neither drops a pending continue nor sends one twice.

use std::time::Duration;

use moe_core::Item;
use moe_i18n::I18n;

use crate::host::Host;
use crate::pending::StoredRetry;
use crate::retry::{self, Next, Transient, TurnFailure};
use crate::session::Session;

/// The API hosts of the two engines: reaching either one is enough to try again.
const PROBE_HOSTS: [&str; 2] = ["api.anthropic.com:443", "chatgpt.com:443"];

/// True when one of the engines' API hosts accepts a connection (blocking, up to 3 s each).
pub fn reachable() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    PROBE_HOSTS.iter().any(|h| {
        h.to_socket_addrs().is_ok_and(|mut a| {
            a.any(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_ok())
        })
    })
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// A pass later than this after the previous one means the Mac slept in between.
const WOKE_GAP_SECS: i64 = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct RetryState {
    pub reason: Transient,
    pub due: Option<i64>,
    pub sent: Vec<i64>,
    pub notified: Option<i64>,
    pub users: usize,
}

impl RetryState {
    /// What is worth keeping: a pending continue, or tries still inside the hour.
    pub fn to_stored(&self, now: i64) -> Option<StoredRetry> {
        let sent: Vec<i64> = self
            .sent
            .iter()
            .copied()
            .filter(|t| now - t < retry::WINDOW_SECS)
            .collect();
        let notified = self.notified.filter(|t| now - t < retry::WINDOW_SECS);
        if self.due.is_none() && sent.is_empty() && notified.is_none() {
            return None;
        }
        Some(StoredRetry {
            reason: self.reason.code().into(),
            due: self.due,
            sent,
            notified,
            users: self.users,
        })
    }
}

/// How a session takes part: workers on a card and orchestrators continue by themselves; plain chats only get the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Auto,
    NoticeOnly,
    Never,
}

pub fn role_of(s: &Session) -> Role {
    match s.role.as_str() {
        "coordinator" => Role::Auto,
        "worker" if s.card_id.is_some() => Role::Auto,
        "chat" => Role::NoticeOnly,
        _ => Role::Never,
    }
}

/// What the shell does after a turn end.
#[derive(Clone, Debug, PartialEq)]
pub enum RetryOutcome {
    /// Not a transient failure, or the feature is off, or this end must not continue.
    Ignore,
    /// One continue is booked: start a timer for `after` seconds and run [`Host::retry_pass`] when it fires.
    Scheduled { after: i64, reason: Transient },
    /// Tell the orchestrator (the project's coordinator), no continue: a plain chat, or the hour's tries are used.
    Notice { reason: Transient, exhausted: bool },
}

/// A continue that goes out now.
#[derive(Clone, Debug, PartialEq)]
pub struct RetrySend {
    pub sid: u64,
    pub reason: Transient,
}

fn user_count(s: &Session) -> usize {
    s.t.items
        .iter()
        .filter(|i| matches!(i, Item::User { .. }))
        .count()
}

/// The turn stopped on a permission request or a question to the user.
fn awaiting_user(s: &Session) -> bool {
    s.t.items
        .iter()
        .rev()
        .find(|i| {
            !matches!(
                i,
                Item::Orchestrator { .. } | Item::TurnEnd { .. } | Item::Error { .. }
            )
        })
        .is_some_and(|i| matches!(i, Item::Permission(p) if p.answer.is_none()))
}

impl Host {
    /// The user's stop (■, `stop_session`) is remembered until the turn ends; read it before closing the turn.
    pub fn take_user_stopped(&mut self, sid: u64) -> bool {
        self.session_mut(sid)
            .is_some_and(|s| std::mem::take(&mut s.user_stopped))
    }

    /// A worker or reviewer turn ended. `failure` is what the engine reported (None for a clean end), `stopped` the
    /// user's stop. Returns what the shell must do; the state is saved in `pending_queues`.
    pub fn retry_turn_end(
        &mut self,
        sid: u64,
        failure: Option<&TurnFailure>,
        stopped: bool,
        now: i64,
    ) -> RetryOutcome {
        // Any end settles the previous booking: the session ran again or was stopped.
        if let Some(r) = self.retries.get_mut(&sid)
            && r.due.take().is_some()
        {
            self.persist_pending();
        }
        if !self.auto_continue || stopped {
            return RetryOutcome::Ignore;
        }
        let Some(reason) = failure.and_then(retry::classify) else {
            return RetryOutcome::Ignore;
        };
        let Some(s) = self.session(sid) else {
            return RetryOutcome::Ignore;
        };
        let role = role_of(s);
        if role == Role::Never || s.archived || awaiting_user(s) {
            return RetryOutcome::Ignore;
        }
        let users = user_count(s);
        let state = self.retries.entry(sid).or_insert(RetryState {
            reason,
            due: None,
            sent: Vec::new(),
            notified: None,
            users,
        });
        state.reason = reason;
        state.users = users;
        state.sent.retain(|t| now - t < retry::WINDOW_SECS);
        let outcome = if role == Role::NoticeOnly {
            RetryOutcome::Notice {
                reason,
                exhausted: false,
            }
        } else {
            match retry::next_try(&state.sent, now) {
                Next::After(d) => {
                    state.due = Some(now + d);
                    RetryOutcome::Scheduled { after: d, reason }
                }
                Next::Exhausted => RetryOutcome::Notice {
                    reason,
                    exhausted: true,
                },
            }
        };
        // One notice per hour per session, so a flapping network does not flood the orchestrator.
        if matches!(outcome, RetryOutcome::Notice { .. }) {
            if state.notified.is_some_and(|t| now - t < retry::WINDOW_SECS) {
                self.persist_pending();
                return RetryOutcome::Ignore;
            }
            state.notified = Some(now);
        }
        self.persist_pending();
        outcome
    }

    /// The continues due at `now`. `online` is the shell's reachability probe. The first pass after a long gap
    /// (the Mac slept) only waits, so the network has a tick to come back. A booking whose session is busy,
    /// stopped, archived, written to meanwhile or holding queued messages is dropped, not sent.
    /// The send is recorded and saved before it is returned: a restart cannot send it twice.
    /// Called on every minute tick, even when nothing is due, so a long gap means the Mac slept.
    pub fn retry_tick_seen(&mut self, now: i64) {
        if self.retries.values().all(|r| r.due.is_none_or(|d| d > now)) {
            self.retry_last_pass = now;
        }
    }

    pub fn retry_pass(&mut self, now: i64, online: bool) -> Vec<RetrySend> {
        let woke = self.retry_last_pass != 0 && now - self.retry_last_pass > WOKE_GAP_SECS;
        self.retry_last_pass = now;
        let due: Vec<u64> = self
            .retries
            .iter()
            .filter(|(_, r)| r.due.is_some_and(|d| d <= now))
            .map(|(id, _)| *id)
            .collect();
        let mut out = Vec::new();
        let mut changed = false;
        for sid in due {
            let ok = self.session(sid).is_some_and(|s| {
                let r = &self.retries[&sid];
                self.auto_continue
                    && role_of(s) == Role::Auto
                    && !s.archived
                    && !s.running
                    && !s.connecting
                    && !s.reattaching
                    && !s.user_stopped
                    && s.can_send()
                    && s.queued.is_empty()
                    && s.queue.is_empty()
                    && user_count(s) == r.users
                    && !awaiting_user(s)
            });
            let Some(r) = self.retries.get_mut(&sid) else {
                continue;
            };
            if !ok {
                tracing::info!(sid, "automatic continue dropped: the session moved on");
                r.due = None;
                changed = true;
                continue;
            }
            if woke || !online {
                tracing::debug!(
                    sid,
                    woke,
                    online,
                    "automatic continue waits for the next tick"
                );
                continue;
            }
            r.due = None;
            r.sent.push(now);
            out.push(RetrySend {
                sid,
                reason: r.reason,
            });
            changed = true;
        }
        let before = self.retries.len();
        self.retries.retain(|_, r| r.to_stored(now).is_some());
        if changed || before != self.retries.len() {
            self.persist_pending();
            // The write is awaited before the shell sends anything.
            crate::store::flush();
        }
        out
    }

    /// Seconds until the earliest pending continue (for the shell's timer), if any.
    /// A worker or orchestrator turn ended (card #508): books the continue (the timer runs on the Host runtime and comes back as a
    /// message), or parks the notice for the shell. Posted, never waited for.
    pub fn retry_turn_ended(
        &mut self,
        sid: u64,
        failure: Option<&TurnFailure>,
        stopped: bool,
        now: i64,
    ) {
        match self.retry_turn_end(sid, failure, stopped, now) {
            RetryOutcome::Ignore => {}
            RetryOutcome::Scheduled { after, reason } => {
                tracing::info!(
                    sid,
                    after,
                    reason = reason.code(),
                    "turn cut off by a transient error; one automatic continue is booked"
                );
                self.retry_after(Duration::from_secs(after.max(0) as u64));
            }
            RetryOutcome::Notice { reason, exhausted } => {
                self.done
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .retry_notices
                    .push((sid, reason, exhausted));
                self.changes.notify(crate::host::Change::Done);
            }
        }
    }

    /// Runs [`Self::retry_tick`] on this actor after `delay`.
    fn retry_after(&self, delay: Duration) {
        let Some(me) = self.mailbox.clone() else {
            return;
        };
        self.runtime
            .after(delay, move || {
                me.post_named("retry_tick", |h| h.retry_tick(now_secs()))
            })
            .detach();
    }

    /// The minute tick and the booking timers: when a continue is due and no probe runs, probes reachability off the actor and
    /// comes back with [`Self::retry_probed`]. `retry_probing` never leaves the actor, so two ticks cannot start two probes.
    pub fn retry_tick(&mut self, now: i64) {
        self.retry_tick_seen(now);
        if self.retry_next_due(now) != Some(0) || std::mem::replace(&mut self.retry_probing, true) {
            return;
        }
        let Some(me) = self.mailbox.clone() else {
            self.retry_probing = false;
            return;
        };
        self.runtime
            .spawn(async move {
                let online = smol::unblock(reachable).await;
                me.post_named("retry_probed", move |h| h.retry_probed(now_secs(), online));
            })
            .detach();
    }

    /// The probe answered: decides which continues go out and parks them for the shell, which only sends the text.
    pub fn retry_probed(&mut self, now: i64, online: bool) {
        self.retry_probing = false;
        let sends = self.retry_pass(now, online);
        if !sends.is_empty() {
            self.done
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .retry_sends
                .extend(sends);
            self.changes.notify(crate::host::Change::Done);
        }
    }

    pub fn retry_next_due(&self, now: i64) -> Option<i64> {
        self.retries
            .values()
            .filter_map(|r| r.due)
            .min()
            .map(|d| (d - now).max(0))
    }

    /// Puts back what a previous run left booked, by session key (ids change between runs).
    pub fn restore_retries(&mut self, snap: &crate::pending::Snapshot) {
        for (key, r) in &snap.retries {
            let Some(s) = self.sessions.iter().find(|s| &s.key == key) else {
                tracing::warn!(
                    key,
                    "automatic continue for a session that no longer exists; dropped"
                );
                continue;
            };
            let Some(reason) = Transient::from_code(&r.reason) else {
                continue;
            };
            self.retries.insert(
                s.id,
                RetryState {
                    reason,
                    due: r.due,
                    sent: r.sent.clone(),
                    notified: r.notified,
                    users: r.users,
                },
            );
        }
        if !snap.retries.is_empty() {
            tracing::info!(n = snap.retries.len(), "automatic continues restored");
        }
    }
}

/// The reason in words, for the continue message and the notice.
pub fn reason_text(i: &I18n, reason: Transient) -> String {
    i.t(&format!("retry-reason-{}", reason.code()))
}

/// The one "continue" turn: it says why the last turn stopped.
pub fn continue_text(i: &I18n, reason: Transient) -> String {
    i.ta(
        "retry-continue",
        &[("reason", reason_text(i, reason).into())],
    )
}

/// The notice for the orchestrator, for a session that cannot (or can no longer) continue by itself.
pub fn notice_text(i: &I18n, title: &str, reason: Transient, exhausted: bool) -> String {
    let id = if exhausted {
        "retry-notice-exhausted"
    } else {
        "retry-notice-chat"
    };
    i.ta(
        id,
        &[
            ("title", title.to_string().into()),
            ("reason", reason_text(i, reason).into()),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::tests::ONE_AT_A_TIME;
    use moe_acp::AgentKind;
    use moe_core::Level;

    const NOW: i64 = 1_800_000_000;

    fn sleep_failure() -> TurnFailure {
        TurnFailure::text(
            "API Error: Your computer went to sleep mid-response. The response above may be incomplete.",
        )
    }

    fn session(id: u64, key: &str, role: &str, card: Option<i64>) -> Session {
        let mut s = Session::new(id, AgentKind::Claude, "/tmp".into(), Level::Off);
        s.key = key.into();
        s.role = role.into();
        s.card_id = card;
        s.t.push_user("brief".into(), vec![]);
        s.t.items.push(Item::Error {
            text: sleep_failure().message,
        });
        s
    }

    fn host(sessions: Vec<Session>) -> Host {
        let mut h = Host::new();
        h.auto_continue = true;
        h.sessions = sessions;
        h
    }

    fn worker_host() -> Host {
        host(vec![session(1, "w", "worker", Some(458))])
    }

    #[test]
    fn it_is_off_until_the_setting_is_on() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = worker_host();
        h.auto_continue = false;
        assert_eq!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Ignore
        );
        assert!(h.retries.is_empty());
    }

    #[test]
    fn a_worker_cut_by_sleep_gets_one_continue_after_30s_then_2min_then_10min_then_a_notice() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = worker_host();
        let mut now = NOW;
        for (after, n) in [(30, 1), (120, 2), (600, 3)] {
            assert_eq!(
                h.retry_turn_end(1, Some(&sleep_failure()), false, now),
                RetryOutcome::Scheduled {
                    after,
                    reason: Transient::Slept
                }
            );
            assert_eq!(
                h.retry_pass(now + after - 1, true),
                vec![],
                "not before it is due"
            );
            let sent = h.retry_pass(now + after, true);
            assert_eq!(
                sent,
                vec![RetrySend {
                    sid: 1,
                    reason: Transient::Slept
                }]
            );
            assert_eq!(h.retries[&1].sent.len(), n);
            assert_eq!(
                h.retry_pass(now + after + 1, true),
                vec![],
                "one continue per booking"
            );
            now += after + 5;
        }
        // Three tries in the hour: the fourth failure only tells the orchestrator, once.
        assert_eq!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, now),
            RetryOutcome::Notice {
                reason: Transient::Slept,
                exhausted: true
            }
        );
        assert_eq!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, now + 60),
            RetryOutcome::Ignore,
            "no notice flood"
        );
        assert_eq!(h.retry_pass(now + 3000, true), vec![]);
        // An hour after the first try the budget is back.
        let later = NOW + retry::WINDOW_SECS + 100;
        assert_eq!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, later),
            RetryOutcome::Scheduled {
                after: 600,
                reason: Transient::Slept
            },
            "the first try aged out; two are still inside the hour"
        );
    }

    #[test]
    fn an_orchestrator_continues_too_and_a_plain_chat_only_gets_the_notice() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = host(vec![
            session(1, "c", "coordinator", None),
            session(2, "chat", "chat", None),
            session(3, "side", "side", None),
            session(4, "w", "worker", None),
        ]);
        assert!(matches!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Scheduled { .. }
        ));
        assert_eq!(
            h.retry_turn_end(2, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Notice {
                reason: Transient::Slept,
                exhausted: false
            }
        );
        assert!(
            h.retry_pass(NOW + 1000, true).iter().all(|s| s.sid == 1),
            "the chat is never continued"
        );
        assert_eq!(
            h.retry_turn_end(3, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Ignore
        );
        assert_eq!(
            h.retry_turn_end(4, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Ignore,
            "a worker with no card holds no lease"
        );
    }

    #[test]
    fn what_is_not_transient_is_not_continued() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = worker_host();
        for m in [
            "You've hit your 5-hour limit",
            "API Error: 400 invalid_request_error",
            "model gone",
        ] {
            assert_eq!(
                h.retry_turn_end(1, Some(&TurnFailure::text(m)), false, NOW),
                RetryOutcome::Ignore,
                "{m}"
            );
        }
        assert_eq!(h.retry_turn_end(1, None, false, NOW), RetryOutcome::Ignore);
    }

    #[test]
    fn no_continue_after_the_users_stop() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = worker_host();
        // The Stop button / stop_session mark the running turn; the end reads and clears the mark.
        h.sessions[0].running = true;
        let started = h.begin_cancel(1);
        assert!(started.is_some() && h.sessions[0].user_stopped);
        let stopped = h.take_user_stopped(1);
        assert!(stopped && !h.sessions[0].user_stopped);
        assert_eq!(
            h.retry_turn_end(1, Some(&sleep_failure()), stopped, NOW),
            RetryOutcome::Ignore
        );
        assert!(h.retries.is_empty());
        // A stop after the booking cancels it.
        h.sessions[0].running = false;
        assert!(matches!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Scheduled { .. }
        ));
        assert_eq!(
            h.retry_turn_end(1, None, true, NOW + 5),
            RetryOutcome::Ignore
        );
        assert_eq!(h.retry_pass(NOW + 1000, true), vec![]);
    }

    #[test]
    fn no_continue_when_the_turn_ended_on_a_permission_or_a_question() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let perm = |questions: serde_json::Value| -> Item {
            Item::Permission(serde_json::from_value(serde_json::json!({"rpc_id": 1, "title": "Allow Bash?", "command": null, "options": [], "answer": null, "questions": questions})).unwrap())
        };
        for item in [
            perm(serde_json::json!([])),
            perm(
                serde_json::json!([{"question": "Which?", "header": "h", "options": [], "multi": false}]),
            ),
        ] {
            let mut h = worker_host();
            h.sessions[0].t.items.insert(1, item);
            assert_eq!(
                h.retry_turn_end(1, Some(&sleep_failure()), false, NOW),
                RetryOutcome::Ignore
            );
        }
        // An answered permission is history, not a wait.
        let mut h = worker_host();
        let Item::Permission(mut p) = perm(serde_json::json!([])) else {
            unreachable!()
        };
        p.answer = Some("Allow".into());
        h.sessions[0].t.items.insert(1, Item::Permission(p));
        assert!(matches!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Scheduled { .. }
        ));
    }

    #[test]
    fn a_booking_is_dropped_when_the_session_moved_on() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let book = |h: &mut Host| {
            assert!(matches!(
                h.retry_turn_end(1, Some(&sleep_failure()), false, NOW),
                RetryOutcome::Scheduled { .. }
            ))
        };
        let cases: [(&str, fn(&mut Session)); 5] = [
            ("someone wrote", |s| s.t.push_user("hello".into(), vec![])),
            ("running again", |s| s.running = true),
            ("a message is queued", |s| {
                s.queued.push(crate::session::PendingMessage::new(
                    "q".into(),
                    vec![],
                    None,
                ))
            }),
            ("archived", |s| s.archived = true),
            ("stopped", |s| s.user_stopped = true),
        ];
        for (what, change) in cases {
            let mut h = worker_host();
            book(&mut h);
            change(&mut h.sessions[0]);
            assert_eq!(h.retry_pass(NOW + 60, true), vec![], "{what}");
            assert!(
                h.retries.get(&1).is_none_or(|r| r.due.is_none()),
                "{what}: the booking is gone"
            );
        }
    }

    #[test]
    fn it_waits_for_the_network_and_for_a_tick_after_the_mac_wakes() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = worker_host();
        assert!(matches!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Scheduled { .. }
        ));
        assert_eq!(h.retry_pass(NOW + 30, false), vec![], "offline");
        assert_eq!(h.retries[&1].due, Some(NOW + 30), "still booked");
        assert_eq!(h.retry_next_due(NOW + 40), Some(0));
        // The next pass comes after the Mac slept for an hour: it waits one tick instead of sending into a dead network.
        assert_eq!(h.retry_pass(NOW + 3600, true), vec![]);
        assert_eq!(h.retry_pass(NOW + 3660, true).len(), 1);
    }

    #[test]
    fn minute_ticks_keep_a_long_backoff_from_looking_like_a_wake() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = worker_host();
        h.retry_tick_seen(NOW);
        assert!(matches!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, NOW),
            RetryOutcome::Scheduled { after: 30, .. }
        ));
        assert_eq!(h.retry_pass(NOW + 30, true).len(), 1);
        assert!(matches!(
            h.retry_turn_end(1, Some(&sleep_failure()), false, NOW + 35),
            RetryOutcome::Scheduled { after: 120, .. }
        ));
        for m in 1..=3 {
            h.retry_tick_seen(NOW + 35 + 60 * m);
        }
        assert_eq!(
            h.retry_pass(NOW + 155, true).len(),
            1,
            "no extra tick: the ticks in between were seen"
        );
    }

    #[test]
    fn a_pending_continue_survives_a_restart_and_is_never_sent_twice() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::store::with("test: no pending backup", |db| {
            db.set_setting("pending_backup", "test")
        });
        let now = now_secs();
        let mut a = worker_host();
        assert!(matches!(
            a.retry_turn_end(1, Some(&sleep_failure()), false, now),
            RetryOutcome::Scheduled { .. }
        ));
        crate::store::flush();

        // Restart 1: before the continue went out. The new run (ids differ) still has it booked.
        let mut b = host(vec![session(10, "w", "worker", Some(458))]);
        b.restore_pending();
        assert_eq!(b.retries[&10].due, Some(now + 30));
        let sent = b.retry_pass(now + 31, true);
        assert_eq!(
            sent,
            vec![RetrySend {
                sid: 10,
                reason: Transient::Slept
            }]
        );
        crate::store::flush();

        // Restart 2: after it went out. The stored copy has no due time, only the try for the cap.
        let mut c = host(vec![session(20, "w", "worker", Some(458))]);
        c.restore_pending();
        assert_eq!(c.retries[&20].due, None);
        assert_eq!(c.retries[&20].sent, vec![now + 31]);
        assert_eq!(c.retry_pass(now + 3000, true), vec![], "not sent again");
        // The cap carries over too: two more failures are allowed, a third is not.
        assert_eq!(
            c.retry_turn_end(20, Some(&sleep_failure()), false, now + 100),
            RetryOutcome::Scheduled {
                after: 120,
                reason: Transient::Slept
            }
        );
        // Nothing left to remember an hour later: the key clears.
        c.retries.clear();
        c.persist_pending();
        crate::store::flush();
        assert!(crate::store::load_pending().retries.is_empty());
    }

    #[test]
    fn the_messages_exist_in_both_languages() {
        for lang in [moe_i18n::Lang::PtBr, moe_i18n::Lang::En] {
            let i = I18n::new(lang);
            for r in [
                Transient::Slept,
                Transient::Network,
                Transient::Overloaded,
                Transient::ServerError,
                Transient::StreamCut,
            ] {
                assert!(
                    !reason_text(&i, r).starts_with("retry-reason"),
                    "{lang:?} {r:?}"
                );
                let text = continue_text(&i, r);
                assert!(
                    text.contains(&reason_text(&i, r)) && !text.contains("{$"),
                    "{text}"
                );
                for exhausted in [true, false] {
                    let n = notice_text(&i, "Card 458", r, exhausted);
                    assert!(
                        n.contains("Card 458") && !n.starts_with("retry-") && !n.contains("{$"),
                        "{n}"
                    );
                }
            }
        }
        assert_eq!(
            continue_text(&I18n::new(moe_i18n::Lang::En), Transient::Slept),
            "Your last turn was cut off by the computer went to sleep mid-response; continue where you stopped."
        );
    }

    /// Card #508: the booking, the probe flag and the decision live on the actor; the shell gets what to send through `Done`.
    #[test]
    fn on_the_actor_the_turn_end_books_the_probe_flag_is_a_cas_and_the_send_is_parked() {
        use crate::actor::HostActor;
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = worker_host();
        h.auto_continue = true;
        let actor = HostActor::start(h);
        let hd = actor.handle();
        // A transient end books a continue; nothing is due yet, so a tick starts no probe.
        let f = sleep_failure();
        hd.post_named("turn_ended", move |h| {
            h.retry_turn_ended(1, Some(&f), false, NOW)
        });
        hd.post_named("tick", |h| h.retry_tick(NOW));
        let (booked, probing) = hd
            .test_read("state", |h| {
                (h.retries.get(&1).and_then(|r| r.due), h.retry_probing)
            })
            .unwrap();
        assert_eq!(booked, Some(NOW + 30));
        assert!(!probing, "nothing due: no probe");
        // Due: the first tick takes the flag, the second finds it taken and starts nothing.
        let (first, second) = hd
            .test_call("two ticks", |h| {
                h.retry_tick(NOW + 30);
                let first = h.retry_probing;
                h.retry_tick(NOW + 31);
                (first, h.retry_probing)
            })
            .unwrap();
        assert!(first && second);
        // The probe answered (here: by hand, online): the flag clears and the send is parked, once.
        hd.post_named("probed", |h| h.retry_probed(NOW + 32, true));
        let (probing, sends) = hd
            .test_call("after probe", |h| {
                (h.retry_probing, h.take_done().retry_sends)
            })
            .unwrap();
        assert!(!probing);
        assert_eq!(sends.len(), 1);
        assert_eq!(sends[0].sid, 1);
        let again = hd.test_call("again", |h| {
            h.retry_probed(NOW + 33, true);
            h.take_done().retry_sends.len()
        });
        assert_eq!(again, Some(0), "a booking is sent once");
    }

    #[test]
    fn on_the_actor_a_notice_is_parked_for_the_shell() {
        use crate::actor::HostActor;
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = worker_host();
        h.auto_continue = true;
        let actor = HostActor::start(h);
        let hd = actor.handle();
        let notices = hd
            .test_call("notices", |h| {
                // The hour's tries are used up: the third end in the hour only tells the orchestrator.
                for k in 0..8 {
                    h.retry_turn_ended(1, Some(&sleep_failure()), false, NOW + k);
                    h.retry_pass(NOW + k + 1000, true);
                }
                h.take_done().retry_notices
            })
            .unwrap();
        assert!(
            !notices.is_empty() && notices.iter().all(|(sid, _, _)| *sid == 1),
            "{notices:?}"
        );
    }
}
