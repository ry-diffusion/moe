//! Session sleeping (card #151): a plan limit pauses every session of that agent account
//! and wakes them when the quota resets. The decisions live in `moe_core::sleep`.


use gpui::Context;
use moe_core::sleep::{self, LimitMode, Wake};

use super::{Moe, SessionEdit};
use moe_host::store;

pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub(crate) fn key_of(s: &dyn moe_proto::SessionRead) -> String {
    sleep::key(s.agent_code(), s.profile_id())
}

impl Moe {
    /// When the agent account of session `sid` wakes up, if it sleeps.
    pub fn sleeping_until(&self, sid: u64) -> Option<i64> {
        self.door_sleep_until(sid)
    }

    /// "13:00" for the badges, in the system timezone.
    pub fn sleep_clock(until: i64) -> String {
        sleep::clock(until, None)
    }

    fn save_sleeps(&self) {
        let json = self.door_sleeps_json();
        store::send("save sleeps", move |db| db.set_setting("sleeps", &json));
    }

    /// The reset of the window that is blocking `(agent, profile)`, from the limits API,
    /// the live `rate_limit_event` or Codex's snapshot.
    fn exact_reset(&self, agent: moe_acp::AgentKind, profile: Option<&str>, now: i64) -> Option<i64> {
        let limits = self.limits_for(agent, profile)?;
        if agent == moe_acp::AgentKind::Codex { limits.codex_blocking_reset(now) } else { limits.blocking_reset(now) }
    }

    /// Which sessions were cut by the limit is saved with the sleep, so a restart still
    /// continues them on wake (ADR 0002).
    pub(super) fn save_cuts(&self) {
        let keys: Vec<&str> = self.sessions().all().filter(|s| s.sleep_cut()).map(moe_proto::SessionRead::key).collect();
        let json = serde_json::json!(keys).to_string();
        store::send("save sleep cuts", move |db| db.set_setting("sleep_cut", &json));
    }

    /// Marks the sessions a previous run left cut (called once after the sessions load).
    pub(super) fn restore_cuts(&mut self) {
        let keys: Vec<String> = store::read("load sleep cuts", |db| db.setting("sleep_cut")).flatten().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        self.door_restore_cuts(&keys);
    }

    /// A turn failed with `msg`: a plan limit puts the agent to sleep (or raises the migrate
    /// toast, per the setting); any other failure of a sleeping agent's session marks the turn
    /// as cut so it continues on wake.
    pub(super) fn turn_failed(&mut self, sid: u64, msg: &str, reported_at: Option<i64>, cx: &mut Context<Self>) {
        let Some(s) = self.sessions().get(sid) else { return };
        let (agent, profile) = (Self::agent_of(s), s.profile_id().map(str::to_string));
        let codex = agent == moe_acp::AgentKind::Codex;
        let quota_failure = if codex {
            reported_at.is_some() || sleep::is_codex_plan_limit(msg)
        } else {
            sleep::is_plan_limit(msg) || moe_core::migrate::is_rate_limit_error(msg)
        };
        if quota_failure {
            if self.door_limit_mode() == LimitMode::Migrate {
                self.suggest_quota_migration_from(agent, profile.as_deref(), cx);
                return;
            }
            let now = now_secs();
            let exact = self.exact_reset(agent, profile.as_deref(), now);
            let until = if codex {
                let known = exact.or_else(|| self.door_sleep_until_key(&sleep::key(agent.code(), profile.as_deref())));
                Some(sleep::codex_sleep_until(msg, known, reported_at.unwrap_or(now).min(now), None))
            } else {
                sleep::sleep_until(msg, exact, now)
            };
            if let Some(until) = until {
                self.sleep_agent(agent, profile.as_deref(), until, cx);
            }
        }
        if self.door_sleep_until_key(&sleep::key(agent.code(), profile.as_deref())).is_some() && self.edit(sid, SessionEdit::SetSleepCut(true)).is_some() {
            self.save_cuts();
        }
    }

    /// The limits poll or a rejected `rate_limit_event` saw `(agent, profile)` blocked: sleep until
    /// the window's exact reset, or (migrate mode) raise the toast.
    pub(super) fn quota_hit(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, cx: &mut Context<Self>) {
        if self.door_limit_mode() == LimitMode::Migrate {
            self.suggest_quota_migration_from(agent, profile, cx);
        } else if let Some(until) = self.exact_reset(agent, profile, now_secs()) {
            self.sleep_agent(agent, profile, until, cx);
        }
    }

    /// A usage poll saw `(agent, profile)` with free quota: ends a sleep that outlived the guard.
    pub(super) fn quota_free_seen(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, cx: &mut Context<Self>) {
        let key = sleep::key(agent.code(), profile);
        let now = now_secs();
        let asleep = self.door_sleep_until_key(&key).is_some();
        // A sleep from a previous run has no start in memory: the guard counts from this first look.
        let started = self.door_sleep_first_seen(&key, now);
        if !asleep {
            self.door_sleep_forget_start(&key);
            return;
        }
        if sleep::free_wake(asleep, started, now, true) {
            let sessions: Vec<u64> = self.sessions().all().filter(|s| !s.archived() && key_of(*s) == key).map(moe_proto::SessionRead::id).collect();
            tracing::info!(key, ?sessions, reason = "usage poll shows free quota", "automatic wake");
            self.wake_agent(&key, cx);
        }
    }

    /// Puts every session of `(agent, profile)` to sleep until `until`. Nothing is stopped:
    /// the holders stay; running sessions are marked cut and sleep once their turn errors out.
    pub fn sleep_agent(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, until: i64, cx: &mut Context<Self>) {
        let key = sleep::key(agent.code(), profile);
        let change = self.door_sleep_set(&key, until, true);
        let first = change == sleep::SleepChange::First;
        if change != sleep::SleepChange::Same {
            self.save_sleeps();
        }
        let (n, projects) = self.door_cut_sessions_asleep(agent, profile);
        self.save_cuts();
        tracing::info!(agent = agent.code(), ?profile, until, sessions = n, first, "agent asleep on its plan limit");
        self.toasts.dismiss(crate::toast::APP, &format!("quota-{}", agent.code()));
        if first {
            let note = format!("{} is out of quota until {}; {n} sessions sleeping, they resume on their own.", agent.name(), Self::sleep_clock(until));
            for p in projects {
                self.notify_coordinator(&p, note.clone(), false, cx);
            }
        }
        cx.notify();
    }

    /// Wakes `key` now: sessions leave the sleeping state in wake order; those cut mid-turn get
    /// "continue", those with queued messages send them, in order.
    pub fn wake_agent(&mut self, key: &str, cx: &mut Context<Self>) {
        self.door_sleep_forget_start(key);
        if !self.door_sleep_clear(key) {
            return;
        }
        self.save_sleeps();
        let plan = self.door_wake_plan(key);
        tracing::info!(key, sessions = plan.len(), "agent awake; its sessions resume");
        for (sid, action) in plan {
            self.edit(sid, SessionEdit::SetSleepCut(false));
            match action {
                Wake::Queued => self.send_queued(sid, cx),
                Wake::Continue => self.send_user(sid, "continue".into(), vec![], cx),
                Wake::Idle => {}
            }
        }
        self.save_cuts();
        cx.notify();
    }

    /// The "Wake now" action of a sleeping session's agent.
    pub fn wake_now(&mut self, sid: u64, cx: &mut Context<Self>) {
        if let Some(key) = self.sessions().get(sid).map(key_of) {
            self.wake_agent(&key, cx);
        }
    }

    /// Every minute (leases tick): for agents whose reset has passed, checks the limits first.
    /// A window that is still blocked pushes the sleep back; otherwise (or when the check
    /// fails) the agent wakes.
    pub fn wake_due(&mut self, cx: &mut Context<Self>) {
        for key in self.door_sleeps_due(now_secs()) {
            let Some(expected_reset) = self.door_sleep_until_key(&key) else { continue };
            if !self.door_sleep_probe_begin(&key) {
                continue;
            }
            let (code, pid) = key.split_once(':').map_or((key.as_str(), None), |(c, p)| (c, Some(p.to_string())));
            let Some(agent) = moe_acp::AgentKind::from_code(code) else {
                self.door_sleep_probe_end(&key);
                self.wake_agent(&key, cx);
                continue;
            };
            self.door_probe_sleep(key, expected_reset, agent, pid);
        }
    }

    /// A quota probe came back: a window still blocked pushes the sleep back, otherwise the agent wakes.
    pub(super) fn apply_sleep_probe(&mut self, p: moe_host::work::SleepProbed, cx: &mut Context<Self>) {
        let moe_host::work::SleepProbed { key, expected_reset, limits: lim } = p;
        self.door_sleep_probe_end(&key);
        if self.door_sleep_until_key(&key) != Some(expected_reset) {
            return;
        }
        let (code, pid) = key.split_once(':').map_or((key.as_str(), None), |(c, p)| (c, Some(p.to_string())));
        let Some(agent) = moe_acp::AgentKind::from_code(code) else { return };
        let still = self.door_apply_probed_limits(agent, pid, lim, now_secs());
        match still {
            Some(until) => {
                tracing::info!(key, until, "quota still blocked at wake time; sleeping again");
                if self.door_sleep_set(&key, until, false) != sleep::SleepChange::Same {
                    self.save_sleeps();
                }
                cx.notify();
            }
            None => self.wake_agent(&key, cx),
        }
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn key_of_matches_the_old_inline_expression() {
        let mut s = moe_host::session::Session::new(1, moe_acp::AgentKind::Claude, ".".into(), moe_core::Level::Off);
        s.profile_id = None;
        let bare = key_of(&s as &dyn moe_proto::SessionRead);
        assert_eq!(bare, sleep::key(s.agent.code(), None));
        s.profile_id = Some("work".into());
        assert_eq!(key_of(&s as &dyn moe_proto::SessionRead), sleep::key(s.agent.code(), Some("work")));
        assert_ne!(key_of(&s as &dyn moe_proto::SessionRead), bare);
    }
}
