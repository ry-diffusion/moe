//! Session sleeping on the Host actor (card #509, ADR 0055): a plan limit puts every session of an agent account to sleep and the
//! quota reset wakes them. The decision, the probe of the limits, the saves and the wake plan all run here, one message at a time;
//! the shell only gets what needs a window through [`Done::sleep_effects`] (the quota toasts) and the snapshot. The note to the
//! orchestrator and what a woken session sends are applied here too (card #563), so the daemon does the same. The pure rules stay in `moe_core::sleep`.

use moe_acp::AgentKind;
use moe_core::sleep::{self, LimitMode, Wake};

use crate::host::{Change, Host};
use crate::limits::PlanLimits;
use crate::retry_host::now_secs;
use crate::edit::SessionEdit;

/// What the shell does after the Host changed a sleep.
#[derive(Debug)]
pub enum SleepEffect {
    /// Migrate mode: the shell raises the quota-migration toast for the account.
    SuggestMigration { agent: AgentKind, profile: Option<String> },
    /// The account fell asleep: the shell drops its quota toast.
    Asleep { agent: AgentKind },
}

/// What a finished limits poll asks of the shell.
#[derive(Debug)]
pub struct LimitsPolled {
    pub changed: bool,
    pub idle_compaction: bool,
}

/// The limits of `(agent, config dir)` fetched off the actor (blocking).
fn fetch_for(agent: AgentKind, dir: Option<std::path::PathBuf>) -> Option<PlanLimits> {
    match (agent, dir) {
        (AgentKind::Claude, None) => crate::limits::fetch_claude_limits(),
        (AgentKind::Claude, Some(d)) => crate::limits::fetch_claude_limits_in(Some(&d)),
        (AgentKind::Codex, None) => crate::limits::fetch_codex_limits(),
        (AgentKind::Codex, Some(d)) => crate::limits::fetch_codex_limits_in(Some(&d)),
        (AgentKind::Agy, _) => crate::limits::fetch_agy_limits(),
    }
}

impl Host {
    fn park_sleep(&mut self, e: SleepEffect) {
        self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sleep_effects.push(e);
        self.changes.notify(Change::Done);
    }

    /// The sleeps, saved (ADR 0002).
    pub fn save_sleeps(&self) {
        let json = self.sleeps.to_json();
        crate::store::send("save sleeps", move |db| db.set_setting("sleeps", &json));
    }

    /// The reset of the window that blocks `(agent, profile)`: from the limits API, the live `rate_limit_event` or Codex's snapshot.
    fn exact_reset(&self, agent: AgentKind, profile: Option<&str>, now: i64) -> Option<i64> {
        let limits = self.limits_for(agent, profile)?;
        if agent == AgentKind::Codex { limits.codex_blocking_reset(now) } else { limits.blocking_reset(now) }
    }

    /// Marks the sessions a previous run left cut (once, after the sessions load).
    pub fn restore_saved_cuts(&mut self) {
        let keys: Vec<String> = crate::store::read("load sleep cuts", |db| db.setting("sleep_cut")).flatten().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        self.restore_cuts(&keys);
    }

    /// A turn failed with `msg`: a plan limit puts the agent to sleep (or, in migrate mode, asks the shell for the toast); any other
    /// failure of a sleeping agent's session marks the turn as cut so it continues on wake.
    pub fn turn_failed(&mut self, sid: u64, msg: &str, reported_at: Option<i64>, now: i64) {
        let Some(s) = self.session(sid) else { return };
        let (agent, profile) = (s.agent, s.profile_id.clone());
        let codex = agent == AgentKind::Codex;
        let exact = self.exact_reset(agent, profile.as_deref(), now);
        // A busy server is the plan's limit only when the plan says that it ended too.
        let limited = || sleep::is_plan_limit(msg) || moe_core::migrate::is_rate_limit_error(msg) && (exact.is_some() || !sleep::is_passing(msg));
        let quota_failure = if codex { reported_at.is_some() || sleep::is_codex_plan_limit(msg) } else { limited() };
        if quota_failure {
            if self.limit_mode == LimitMode::Migrate {
                self.park_sleep(SleepEffect::SuggestMigration { agent, profile });
                return;
            }
            let until = if codex {
                let known = exact.or_else(|| self.sleeps.until(&sleep::key(agent.code(), profile.as_deref())));
                Some(sleep::codex_sleep_until(msg, known, reported_at.unwrap_or(now).min(now), None))
            } else {
                sleep::sleep_until(msg, exact, now)
            };
            if let Some(until) = until {
                self.sleep_agent(agent, profile.as_deref(), until, now);
            }
        }
        if self.sleeps.until(&sleep::key(agent.code(), profile.as_deref())).is_some() && self.edit(sid, SessionEdit::SetSleepCut(true)).is_some() {
            self.save_cuts();
        }
    }

    /// The limits poll or a rejected `rate_limit_event` saw `(agent, profile)` blocked: sleep until the window's exact reset, or (migrate
    /// mode) ask for the toast.
    pub fn quota_hit(&mut self, agent: AgentKind, profile: Option<&str>, now: i64) {
        if self.limit_mode == LimitMode::Migrate {
            self.park_sleep(SleepEffect::SuggestMigration { agent, profile: profile.map(str::to_owned) });
        } else if let Some(until) = self.exact_reset(agent, profile, now) {
            self.sleep_agent(agent, profile, until, now);
        }
    }

    /// A usage poll saw `(agent, profile)` with free quota: ends a sleep that outlived the guard.
    pub fn quota_free_seen(&mut self, agent: AgentKind, profile: Option<&str>, now: i64) {
        let key = sleep::key(agent.code(), profile);
        let asleep = self.sleeps.until(&key).is_some();
        // A sleep from a previous run has no start in memory: the guard counts from this first look.
        let started = *self.sleep_started.entry(key.clone()).or_insert(now);
        if !asleep {
            self.sleep_started.remove(&key);
            return;
        }
        if sleep::free_wake(asleep, started, now, true) {
            let sessions: Vec<u64> = self.sessions.iter().filter(|s| !s.archived && sleep::key(s.agent.code(), s.profile_id.as_deref()) == key).map(|s| s.id).collect();
            tracing::info!(key, ?sessions, reason = "usage poll shows free quota", "automatic wake");
            self.wake_agent(&key);
        }
    }

    /// Puts every session of `(agent, profile)` to sleep until `until`. Nothing is stopped: the holders stay; running sessions are
    /// marked cut and sleep once their turn errors out.
    pub fn sleep_agent(&mut self, agent: AgentKind, profile: Option<&str>, until: i64, now: i64) {
        let key = sleep::key(agent.code(), profile);
        let change = self.sleeps.set(&key, until);
        self.sleep_started.entry(key).or_insert(now);
        let first = change == sleep::SleepChange::First;
        if change != sleep::SleepChange::Same {
            self.save_sleeps();
            self.rearm_sleep_timer(now);
        }
        let (sessions, projects) = self.cut_sessions_asleep(agent, profile);
        self.save_cuts();
        tracing::info!(agent = agent.code(), ?profile, until, sessions, first, "agent asleep on its plan limit");
        // The first sleep of an account tells each project's orchestrator (card #563: here, so the daemon does it too).
        if first {
            let note = format!("{} is out of quota until {}; {sessions} sessions sleeping, they resume on their own.", agent.name(), sleep::clock(until, None));
            for p in projects {
                // One asleep on this same account would only wake at the reset to read that it slept (card MOE-1229).
                if self.coordinator(&p).and_then(|c| self.session(c)).is_some_and(|c| self.sleep_until_of(c).is_some()) {
                    continue;
                }
                self.notify_coordinator(&p, note.clone(), false);
            }
        }
        self.park_sleep(SleepEffect::Asleep { agent });
    }

    /// What waking `key` does to each of its sessions, in order.
    pub fn wake_plan(&self, key: &str) -> Vec<(u64, Wake)> {
        let roster: Vec<sleep::Sleeper> = self
            .sessions
            .iter()
            .map(|s| sleep::Sleeper { id: s.id, key: sleep::key(s.agent.code(), s.profile_id.as_deref()), role: s.role.as_str(), queued: s.queued.len() + s.queue.len(), cut: s.sleep_cut && !s.running && !s.connecting, archived: s.archived })
            .collect();
        sleep::wake_plan(&roster, key)
    }

    /// Wakes `key` now: sessions leave the sleeping state in wake order; the shell sends "continue" to those cut mid-turn and their
    /// queued messages to the others, in that order.
    pub fn wake_agent(&mut self, key: &str) {
        self.sleep_started.remove(key);
        if !self.sleeps.clear(key) {
            return;
        }
        self.save_sleeps();
        self.rearm_sleep_timer(now_secs());
        let plan = self.wake_plan(key);
        tracing::info!(key, sessions = plan.len(), "agent awake; its sessions resume");
        let mut sends = Vec::new();
        for (sid, wake) in plan {
            self.edit(sid, SessionEdit::SetSleepCut(false));
            if wake != Wake::Idle {
                sends.push((sid, wake));
            }
        }
        self.save_cuts();
        // The sessions are awake and saved; now each sends what its wake says, in wake order (card #563: on the actor).
        for (sid, wake) in sends {
            // Through the queue, so a big conversation compacts before its message (card MOE-1229).
            if wake == Wake::Continue {
                self.hold_message(sid, "continue".into(), vec![], vec![], None);
                self.persist_pending();
            }
            self.edit(sid, SessionEdit::SetCompactOnWake(true));
            if self.must_wait_for_load(sid) {
                self.begin_load(sid);
            }
            self.send_queued(sid);
        }
    }

    /// The "Wake now" action of a sleeping session's agent.
    pub fn wake_now(&mut self, sid: u64) {
        if let Some(key) = self.session(sid).map(|s| sleep::key(s.agent.code(), s.profile_id.as_deref())) {
            self.wake_agent(&key);
        }
    }

    /// Every minute: for agents whose reset has passed, checks the limits first (off the actor). A window that is still blocked pushes
    /// the sleep back; otherwise (or when the agent is unknown) the agent wakes. `sleep_probing` never leaves the actor, so two ticks
    /// cannot start two probes of one account.
    pub fn wake_due(&mut self, now: i64) {
        self.probe_due(now, sleep::WAKE_GRACE);
        self.rearm_sleep_timer(now);
    }

    /// Arms the one-shot timer for the earliest reset still to come (card #854), so a session wakes seconds after `until`, not at the
    /// next tick. Idempotent: the same reset keeps its timer; no pending sleep cancels it. Called whenever the sleeps change and on every tick.
    pub fn rearm_sleep_timer(&mut self, now: i64) {
        let next = self.sleeps.next_pending(now, sleep::TIMER_GRACE);
        if self.sleep_timer.as_ref().map(|(u, _)| *u) == next {
            return;
        }
        self.sleep_timer = None;
        let (Some(until), Some(me)) = (next, self.mailbox.clone()) else { return };
        let delay = std::time::Duration::from_secs((until + sleep::TIMER_GRACE - now).max(0) as u64);
        let task = self.runtime.after(delay, move || me.post_named("sleep_timer", move |h| h.sleep_timer_fired(until, now_secs())));
        self.sleep_timer = Some((until, task));
    }

    /// The one-shot timer for `until` fired: probes what is due and arms the next. A stale firing (the sleep moved) wakes nothing the
    /// guards in [`Self::sleep_probed`] and [`Self::wake_agent`] would not also allow.
    pub fn sleep_timer_fired(&mut self, until: i64, now: i64) {
        if self.sleep_timer.as_ref().is_some_and(|(u, _)| *u == until) {
            self.sleep_timer = None;
        }
        self.probe_due(now, sleep::TIMER_GRACE);
        self.rearm_sleep_timer(now);
    }

    fn probe_due(&mut self, now: i64, grace: i64) {
        for key in self.sleeps.due_after(now, grace) {
            let Some(expected_reset) = self.sleeps.until(&key) else { continue };
            if !self.sleep_probing.insert(key.clone()) {
                continue;
            }
            let (code, pid) = key.split_once(':').map_or((key.as_str(), None), |(c, p)| (c, Some(p.to_string())));
            let Some(agent) = AgentKind::from_code(code) else {
                self.sleep_probing.remove(&key);
                self.wake_agent(&key);
                continue;
            };
            let dir = pid.as_deref().and_then(|p| self.agent_profiles.iter().find(|x| x.id == p)).map(|p| p.config_dir.clone());
            let Some(me) = self.mailbox.clone() else {
                self.sleep_probing.remove(&key);
                continue;
            };
            self.runtime
                .spawn(async move {
                    let limits = smol::unblock(move || fetch_for(agent, dir)).await;
                    me.post_named("sleep_probed", move |h| h.sleep_probed(key, expected_reset, limits, now_secs()));
                })
                .detach();
        }
    }

    /// A quota probe came back: a window still blocked pushes the sleep back, otherwise the agent wakes. Limits already held live (a
    /// Codex `rate_limit_event`) are kept over the probe's.
    pub fn sleep_probed(&mut self, key: String, expected_reset: i64, limits: Option<PlanLimits>, now: i64) {
        self.sleep_probing.remove(&key);
        if self.sleeps.until(&key) != Some(expected_reset) {
            return;
        }
        let (code, pid) = key.split_once(':').map_or((key.as_str(), None), |(c, p)| (c, Some(p.to_string())));
        let Some(agent) = AgentKind::from_code(code) else { return };
        let own = (agent, pid);
        let live = self.profile_limits.get(&own).filter(|l| l.live_codex);
        let still = live.or(limits.as_ref()).and_then(|l| if agent == AgentKind::Codex { l.codex_blocking_reset(now) } else { l.blocking_reset(now) });
        if live.is_none()
            && let Some(l) = limits
        {
            self.profile_limits.insert(own, l);
        }
        match still {
            Some(until) => {
                tracing::info!(key, until, "quota still blocked at wake time; sleeping again");
                if self.sleeps.set(&key, until) != sleep::SleepChange::Same {
                    self.save_sleeps();
                    self.rearm_sleep_timer(now);
                }
                self.changes.notify(Change::Frame);
            }
            None => self.wake_agent(&key),
        }
    }

    /// Starts the limits poll when it is due (startup, then every 3 minutes): the fetch runs off the actor and lands in [`Self::limits_polled`].
    pub fn poll_limits_if_due(&mut self) {
        if self.limits_fetched.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(180)) {
            return;
        }
        let Some(profiles) = self.limits_begin() else { return };
        let Some(me) = self.mailbox.clone() else {
            self.limits_in_flight = false;
            return;
        };
        self.runtime
            .spawn(async move {
                let (fetched, idle_on) = smol::unblock(move || (Host::fetch_limits(&profiles), crate::session::idle_compaction_enabled())).await;
                me.post_named("limits_polled", move |h| h.limits_polled(fetched, idle_on, now_secs()));
            })
            .detach();
    }

    /// A limits poll answered: stores it, tells the sleeps which accounts hit the cap or show free quota, and parks what the shell
    /// repaints.
    pub fn limits_polled(&mut self, fetched: crate::board::LimitsFetch, idle_on: bool, now: i64) {
        let applied = self.apply_limits(fetched, now);
        // Card #563: the flag lives on the Host, so the daemon's minute pass sees what the poll read.
        self.idle_compaction_enabled = idle_on;
        for (kind, pid) in &applied.hit {
            self.quota_hit(*kind, pid.as_deref(), now);
        }
        for (kind, pid) in &applied.free {
            self.quota_free_seen(*kind, pid.as_deref(), now);
        }
        self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).limits_polled.push(LimitsPolled { changed: applied.changed, idle_compaction: idle_on });
        self.changes.notify(Change::Done);
    }
}
