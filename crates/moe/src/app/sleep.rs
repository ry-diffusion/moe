//! Session sleeping (card #151): a plan limit pauses every session of that agent account
//! and wakes them when the quota resets. The decisions live in `moe_core::sleep`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui::Context;
use moe_core::sleep::{self, LimitMode, Sleeper, Wake};

use super::Moe;
use crate::session::Session;
use crate::store;

pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub(crate) fn key_of(s: &Session) -> String {
    sleep::key(s.agent.code(), s.profile_id.as_deref())
}

impl Moe {
    /// When the agent account of session `sid` wakes up, if it sleeps.
    pub fn sleeping_until(&self, sid: u64) -> Option<i64> {
        self.host.sessions.iter().find(|s| s.id == sid).and_then(|s| self.sleep_until_of(s))
    }

    /// When the agent account of `s` wakes up, if it sleeps. The one rule behind the TTL,
    /// idle compaction and lease paths.
    pub(crate) fn sleep_until_of(&self, s: &Session) -> Option<i64> {
        self.host.sleeps.until(&key_of(s))
    }

    /// Whether the agent account of `s` has a sleep entry.
    pub(crate) fn is_asleep(&self, s: &Session) -> bool {
        self.sleep_until_of(s).is_some()
    }

    /// "13:00" for the badges, in the system timezone.
    pub fn sleep_clock(until: i64) -> String {
        sleep::clock(until, None)
    }

    fn save_sleeps(&self) {
        let json = self.host.sleeps.to_json();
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
        let keys: Vec<&str> = self.host.sessions.iter().filter(|s| s.sleep_cut).map(|s| s.key.as_str()).collect();
        let json = serde_json::json!(keys).to_string();
        store::send("save sleep cuts", move |db| db.set_setting("sleep_cut", &json));
    }

    /// Marks the sessions a previous run left cut (called once after the sessions load).
    pub(super) fn restore_cuts(&mut self) {
        let keys: Vec<String> = store::read("load sleep cuts", |db| db.setting("sleep_cut")).flatten().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        for s in self.host.sessions.iter_mut().filter(|s| keys.contains(&s.key)) {
            s.sleep_cut = true;
        }
    }

    /// A turn failed with `msg`: a plan limit puts the agent to sleep (or raises the migrate
    /// toast, per the setting); any other failure of a sleeping agent's session marks the turn
    /// as cut so it continues on wake.
    pub(super) fn turn_failed(&mut self, sid: u64, msg: &str, reported_at: Option<i64>, cx: &mut Context<Self>) {
        let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) else { return };
        let (agent, profile) = (s.agent, s.profile_id.clone());
        let codex = agent == moe_acp::AgentKind::Codex;
        let quota_failure = if codex {
            reported_at.is_some() || sleep::is_codex_plan_limit(msg)
        } else {
            sleep::is_plan_limit(msg) || moe_core::migrate::is_rate_limit_error(msg)
        };
        if quota_failure {
            if self.host.limit_mode == LimitMode::Migrate {
                self.suggest_quota_migration_from(agent, profile.as_deref(), cx);
                return;
            }
            let now = now_secs();
            let exact = self.exact_reset(agent, profile.as_deref(), now);
            let until = if codex {
                let known = exact.or_else(|| self.host.sleeps.until(&sleep::key(agent.code(), profile.as_deref())));
                Some(sleep::codex_sleep_until(msg, known, reported_at.unwrap_or(now).min(now), None))
            } else {
                sleep::sleep_until(msg, exact, now)
            };
            if let Some(until) = until {
                self.sleep_agent(agent, profile.as_deref(), until, cx);
            }
        }
        if self.host.sleeps.until(&sleep::key(agent.code(), profile.as_deref())).is_some()
            && let Some(s) = self.session_mut(sid)
        {
            s.sleep_cut = true;
            self.save_cuts();
        }
    }

    /// The limits poll or a rejected `rate_limit_event` saw `(agent, profile)` blocked: sleep until
    /// the window's exact reset, or (migrate mode) raise the toast.
    pub(super) fn quota_hit(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, cx: &mut Context<Self>) {
        if self.host.limit_mode == LimitMode::Migrate {
            self.suggest_quota_migration_from(agent, profile, cx);
        } else if let Some(until) = self.exact_reset(agent, profile, now_secs()) {
            self.sleep_agent(agent, profile, until, cx);
        }
    }

    /// A usage poll saw `(agent, profile)` with free quota: ends a sleep that outlived the guard.
    pub(super) fn quota_free_seen(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, cx: &mut Context<Self>) {
        let key = sleep::key(agent.code(), profile);
        let now = now_secs();
        let asleep = self.host.sleeps.until(&key).is_some();
        // A sleep from a previous run has no start in memory: the guard counts from this first look.
        let started = *self.host.sleep_started.entry(key.clone()).or_insert(now);
        if !asleep {
            self.host.sleep_started.remove(&key);
            return;
        }
        if sleep::free_wake(asleep, started, now, true) {
            let sessions: Vec<u64> = self.host.sessions.iter().filter(|s| !s.archived && key_of(s) == key).map(|s| s.id).collect();
            tracing::info!(key, ?sessions, reason = "usage poll shows free quota", "automatic wake");
            self.wake_agent(&key, cx);
        }
    }

    /// Puts every session of `(agent, profile)` to sleep until `until`. Nothing is stopped:
    /// the holders stay; running sessions are marked cut and sleep once their turn errors out.
    pub fn sleep_agent(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, until: i64, cx: &mut Context<Self>) {
        let key = sleep::key(agent.code(), profile);
        let change = self.host.sleeps.set(&key, until);
        let first = change == sleep::SleepChange::First;
        self.host.sleep_started.entry(key.clone()).or_insert_with(now_secs);
        if change != sleep::SleepChange::Same {
            self.save_sleeps();
        }
        let mut projects = BTreeSet::new();
        let mut n = 0;
        for s in self.host.sessions.iter_mut().filter(|s| !s.archived && s.role != "side" && s.agent == agent && s.profile_id.as_deref() == profile) {
            n += 1;
            s.sleep_cut |= s.turn_active();
            if let Some(c) = s.card_id.and_then(|c| store::read("card", |db| db.card(c)))
                && matches!(s.role.as_str(), "worker" | "reviewer")
            {
                projects.insert(PathBuf::from(c.project));
            }
        }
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
        self.host.sleep_started.remove(key);
        if !self.host.sleeps.clear(key) {
            return;
        }
        self.save_sleeps();
        let roster: Vec<Sleeper> = self
            .host.sessions
            .iter()
            .map(|s| Sleeper { id: s.id, key: key_of(s), role: s.role.as_str(), queued: s.queued.len() + s.queue.len(), cut: s.sleep_cut && !s.running && !s.connecting, archived: s.archived })
            .collect();
        let plan = sleep::wake_plan(&roster, key);
        tracing::info!(key, sessions = plan.len(), "agent awake; its sessions resume");
        for (sid, action) in plan {
            if let Some(s) = self.session_mut(sid) {
                s.sleep_cut = false;
            }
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
        if let Some(key) = self.host.sessions.iter().find(|s| s.id == sid).map(key_of) {
            self.wake_agent(&key, cx);
        }
    }

    /// Every minute (leases tick): for agents whose reset has passed, checks the limits first.
    /// A window that is still blocked pushes the sleep back; otherwise (or when the check
    /// fails) the agent wakes.
    pub fn wake_due(&mut self, cx: &mut Context<Self>) {
        for key in self.host.sleeps.due(now_secs()) {
            let Some(expected_reset) = self.host.sleeps.until(&key) else { continue };
            if !self.host.sleep_probing.insert(key.clone()) {
                continue;
            }
            let (code, pid) = key.split_once(':').map_or((key.as_str(), None), |(c, p)| (c, Some(p.to_string())));
            let Some(agent) = moe_acp::AgentKind::from_code(code) else {
                self.host.sleep_probing.remove(&key);
                self.wake_agent(&key, cx);
                continue;
            };
            let dir = pid.as_deref().and_then(|p| self.host.agent_profiles.iter().find(|x| x.id == p)).map(|p| p.config_dir.clone());
            let own = (agent, pid.clone());
            cx.spawn(async move |this, cx| {
                let lim = cx
                    .background_executor()
                    .spawn(async move {
                        match (agent, dir) {
                            (moe_acp::AgentKind::Claude, None) => crate::limits::fetch_claude_limits(),
                            (moe_acp::AgentKind::Claude, Some(d)) => crate::limits::fetch_claude_limits_in(Some(&d)),
                            (moe_acp::AgentKind::Codex, None) => crate::limits::fetch_codex_limits(),
                            (moe_acp::AgentKind::Codex, Some(d)) => crate::limits::fetch_codex_limits_in(Some(&d)),
                            (moe_acp::AgentKind::Agy, _) => crate::limits::fetch_agy_limits(),
                        }
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.host.sleep_probing.remove(&key);
                    if this.host.sleeps.until(&key) != Some(expected_reset) {
                        return;
                    }
                    let now = now_secs();
                    let live = this.host.profile_limits.get(&own).filter(|l| l.live_codex);
                    let still = live.or(lim.as_ref()).and_then(|l| {
                        if agent == moe_acp::AgentKind::Codex { l.codex_blocking_reset(now) } else { l.blocking_reset(now) }
                    });
                    if live.is_none() && let Some(l) = lim {
                        this.host.profile_limits.insert(own, l);
                    }
                    match still {
                        Some(until) => {
                            tracing::info!(key, until, "quota still blocked at wake time; sleeping again");
                            if this.host.sleeps.set(&key, until) != sleep::SleepChange::Same {
                                this.save_sleeps();
                            }
                            cx.notify();
                        }
                        None => this.wake_agent(&key, cx),
                    }
                });
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn key_of_matches_the_old_inline_expression() {
        let mut s = Session::new(1, moe_acp::AgentKind::Claude, ".".into(), moe_core::Level::Off);
        s.profile_id = None;
        let bare = key_of(&s);
        assert_eq!(bare, sleep::key(s.agent.code(), None));
        s.profile_id = Some("work".into());
        assert_eq!(key_of(&s), sleep::key(s.agent.code(), Some("work")));
        assert_ne!(key_of(&s), bare);
    }
}
