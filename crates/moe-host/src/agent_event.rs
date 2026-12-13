//! What an agent event does on the Host, split from what the shell shows (card #501, ADR 0061). The old `on_event` of the
//! shell did both in one body; now the Host half is plain functions here, with no GPUI, and the shell half is a list of
//! typed `UiEffect`s that the shell runs at the same point of the event as before.
//!
//! Two phases, in the order the shell always had: `observe_agent_event` (the live rate limits, and the effects the event
//! asks for) runs first, then `take_agent_event` (the transcript fold, with the permission rules).

use moe_acp::{AgentKind, Event};

use crate::connect::Applied;
use crate::host::Host;

/// A UI effect an agent event asks the shell for. The Host decides that it happens; the shell decides how it looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEffect {
    /// A question card arrived: it takes the keyboard when it shows.
    AskAutofocus(u64),
    /// The agent said its quota is rejected: the shell sleeps the agent or suggests a migration.
    QuotaHit {
        agent: AgentKind,
        profile: Option<String>,
    },
    /// The session moved to another engine (card #512): a question card that waited on the old one no longer takes the keyboard.
    ClearAskAutofocus(u64),
    /// An integrate ended (card #511): the toast says the card landed, or why it did not (`note`).
    Integrated {
        card: i64,
        landed: bool,
        note: String,
    },
    /// Cards landed and the build that holds them is ready (card #533): the toast and the macOS notification list `cards` (id, title, in Moe's own project).
    AutopilotLanded { cards: Vec<(i64, String, bool)> },
    /// `bundle.sh` failed (card #533): nothing restarts.
    AutopilotBuildFailed { error: String },
    /// The restart is announced for `n` cards, with a Postpone button; the Host restarts (or cancels) when the announce time is up (card #533).
    RestartAnnounce { n: usize },
    /// The announced restart was cancelled: the app is busy again (card #533).
    RestartCancelled,
    /// The disk got low and Autopilot stopped spawning (card #533): `freed` bytes were swept first; the toast and the notification say how much is free and needed.
    AutopilotDiskLow { free: u64, min: u64, freed: u64 },
    /// The disk is back above the minimum: the low-disk toast goes (card #533).
    AutopilotDiskBack,
    /// A session started on a folder that was not a project yet (card #534): the project was added; the window saves the settings and looks for its worktrees.
    ProjectAdded(std::path::PathBuf),
    /// A turn ended in `dir` (card #534): the inspector's uncommitted-changes count for that folder is read again.
    RefreshGit(std::path::PathBuf),
    /// Something needs the user and no card carries it (card #534): a toast with `text`.
    NeedsYou { text: String },
    /// Relaunch the app now (card #533). The window saves and relaunches; the Host already decided.
    Restart,
}

impl Host {
    /// An agent event from connection `generation`, whole, as one actor message (card #537): refused (`None`) when a newer connection took
    /// over, else the Host's half (live limits, the effects the shell is asked to run) and the fold into the transcript. Messages are served
    /// in order, so the events of one agent are folded in the order they arrived.
    pub fn take_event(
        &mut self,
        sid: u64,
        generation: u64,
        ev: Event,
        lang: moe_i18n::Lang,
    ) -> Option<(Vec<UiEffect>, crate::connect::Applied)> {
        if !crate::connect::is_current_connection(&self.sessions, sid, generation) {
            return None;
        }
        let effects = self.observe_agent_event(sid, &ev);
        let applied = self.take_agent_event_ending_turns(sid, ev, lang);
        Some((effects, applied))
    }

    /// First phase of an agent event: updates the live plan limits (Claude's and Codex's rate limits) and returns the UI
    /// effects the event asks for, in the order the shell runs them. Does not touch the transcript.
    pub fn observe_agent_event(&mut self, sid: u64, ev: &Event) -> Vec<UiEffect> {
        let mut effects = Vec::new();
        if let Event::Permission { params, .. } = ev
            && params["toolCall"]["_meta"]["moe"]["questions"].is_array()
        {
            effects.push(UiEffect::AskAutofocus(sid));
        }
        let Event::Update(params) = ev else {
            return effects;
        };
        if params["update"]["sessionUpdate"] != "session_info_update" {
            return effects;
        }
        // Live rate-limit updates from the Claude Code stream.
        if let Some(rl) = params["update"]["_meta"]["moe"]["rateLimit"].as_object() {
            let val = serde_json::Value::Object(rl.clone());
            let (agent, profile) = self.session(sid).map_or((AgentKind::Claude, None), |s| {
                (s.agent, s.profile_id.clone())
            });
            self.profile_limits
                .entry((agent, profile.clone()))
                .or_default()
                .apply_event(&val);
            if val["status"] == "rejected" {
                effects.push(UiEffect::QuotaHit { agent, profile });
            }
        }
        if let Some(limits) = crate::limits::parse_codex_rate_limits(
            &params["update"]["_meta"]["moe"]["codexRateLimits"],
        ) && let Some(s) = self
            .sessions
            .iter()
            .find(|s| s.id == sid && s.agent == AgentKind::Codex)
        {
            let profile = s.profile_id.clone();
            self.profile_limits
                .entry((AgentKind::Codex, profile))
                .or_default()
                .apply_live_codex(limits);
        }
        effects
    }

    /// Second phase: the transcript fold. Persistent permission rules answer a permission request before the session's
    /// mode does (`lang` is the shell's language, for the rule's matching text).
    pub fn take_agent_event(&mut self, sid: u64, ev: Event, lang: moe_i18n::Lang) -> Applied {
        let rule_ctx = matches!(ev, Event::Permission { .. }).then(|| {
            (
                self.perm_rules.clone(),
                self.project_of(sid)
                    .map_or_default(|p| p.display().to_string()),
                moe_i18n::I18n::new(lang),
            )
        });
        self.apply_agent_event(sid, ev, |s, idx| {
            rule_ctx.is_some_and(|(rules, project, i)| {
                crate::perm::rule_answer(s, idx, &rules, &project, &i)
            }) || crate::perm::auto_answer(s, idx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn host() -> Host {
        let mut h = Host::new();
        h.sessions.push(crate::session::Session::new(
            1,
            AgentKind::Claude,
            ".".into(),
            moe_core::Level::Off,
        ));
        h
    }

    #[test]
    fn a_question_card_asks_for_autofocus_and_a_plain_permission_does_not() {
        let mut h = host();
        let q = Event::Permission {
            id: json!(1),
            params: json!({"toolCall": {"_meta": {"moe": {"questions": []}}}}),
        };
        assert_eq!(
            h.observe_agent_event(1, &q),
            vec![UiEffect::AskAutofocus(1)]
        );
        let plain = Event::Permission {
            id: json!(2),
            params: json!({"toolCall": {}}),
        };
        assert_eq!(h.observe_agent_event(1, &plain), vec![]);
    }

    #[test]
    fn a_rejected_rate_limit_asks_for_the_quota_effect_and_records_the_limit() {
        let mut h = host();
        let rejected = Event::Update(
            json!({"update": {"sessionUpdate": "session_info_update", "_meta": {"moe": {"rateLimit": {"status": "rejected"}}}}}),
        );
        let fx = h.observe_agent_event(1, &rejected);
        assert_eq!(
            fx,
            vec![UiEffect::QuotaHit {
                agent: AgentKind::Claude,
                profile: None
            }]
        );
        assert!(h.profile_limits.contains_key(&(AgentKind::Claude, None)));
        let ok = Event::Update(
            json!({"update": {"sessionUpdate": "session_info_update", "_meta": {"moe": {"rateLimit": {"status": "allowed"}}}}}),
        );
        assert_eq!(h.observe_agent_event(1, &ok), vec![]);
    }

    #[test]
    fn other_updates_ask_for_nothing() {
        let mut h = host();
        let chunk = Event::Update(
            json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x"}}}),
        );
        assert_eq!(h.observe_agent_event(1, &chunk), vec![]);
        assert_eq!(h.observe_agent_event(9, &Event::Loaded), vec![]);
    }
}
