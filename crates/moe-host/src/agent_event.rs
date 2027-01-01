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
    QuotaHit { agent: AgentKind, profile: Option<String> },
    /// The session moved to another engine (card #512): a question card that waited on the old one no longer takes the keyboard.
    ClearAskAutofocus(u64),
    /// An integrate ended (card #511): the toast says the card landed, or why it did not (`note`).
    Integrated { card: i64, landed: bool, note: String },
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
    /// A client dismissed a notice (card #1124): its toast leaves.
    DismissNotice { owner: String, id: String },
    /// A client pressed a button of one of the app's own notices (card #1124): the window does what the toast's button does.
    ActNotice { id: String, action: String },
    /// A client changed a setting the window keeps in memory (card MOE-1224): it takes the new value, and saves it with its own.
    Preference(moe_proto::Preference),
    /// A client turned a plugin on or off (card MOE-1224).
    PluginsChanged,
    /// Relaunch the app now (card #533). The window saves and relaunches; the Host already decided.
    Restart,
}

impl Host {
    /// An agent event from connection `generation`, whole, as one actor message (card #537): refused (`None`) when a newer connection took
    /// over, else the Host's half (live limits, the effects the shell is asked to run) and the fold into the transcript. Messages are served
    /// in order, so the events of one agent are folded in the order they arrived.
    pub fn take_event(&mut self, sid: u64, generation: u64, ev: Event, lang: moe_i18n::Lang) -> Option<(Vec<UiEffect>, crate::connect::Applied)> {
        if !crate::connect::is_current_connection(&self.sessions, sid, generation) {
            return None;
        }
        let effects = self.observe_agent_event(sid, &ev);
        let read = matches!(&ev, Event::Update(p) if p["update"]["sessionUpdate"] == "_moe_steer_taken");
        let applied = self.take_agent_event_ending_turns(sid, ev, lang);
        // Counted after the fold: a turn result that waited for this event closes the turn after it, never before (card #650).
        self.event_taken(sid, generation);
        if read {
            // What the agent read in the middle of its turn waits no more, on the disk too: a restart gave it all of it again.
            self.persist_pending();
        }
        Some((effects, applied))
    }

    /// A batch of agent events from connection `generation`, folded in order as one actor message (card #650): what the shell had already
    /// drained from the agent's channel. `None` when a newer connection took over (the whole batch is refused, as one event is); else the
    /// Host's effects and the fold of each event, in the order they arrived.
    pub fn take_events(&mut self, sid: u64, generation: u64, events: Vec<Event>, lang: moe_i18n::Lang) -> Option<Vec<(Vec<UiEffect>, crate::connect::Applied)>> {
        if !crate::connect::is_current_connection(&self.sessions, sid, generation) {
            return None;
        }
        Some(events.into_iter().filter_map(|ev| self.take_event(sid, generation, ev, lang)).collect())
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
        let Event::Update(params) = ev else { return effects };
        if params["update"]["sessionUpdate"] != "session_info_update" {
            return effects;
        }
        // A script that went on without its call ended: its agent gets what it gave, and a turn when it has none (MOE-1516).
        let script = &params["update"]["_meta"]["moe"]["script"];
        if let Some(n) = script["n"].as_u64() {
            let how = if script["failed"] == true { "failed" } else { "ended" };
            let more = if script["more"] == true { format!("\n[cut: await result({n}) gives all of it]") } else { String::new() };
            self.task_note(sid, format!("[moe] Script {n} {how}. It gave:\n{}{more}", crate::relay::quoted(script["text"].as_str().unwrap_or_default())), true);
        }
        // Live rate-limit updates from the Claude Code stream.
        if let Some(rl) = params["update"]["_meta"]["moe"]["rateLimit"].as_object() {
            let val = serde_json::Value::Object(rl.clone());
            let (agent, profile) = self.session(sid).map_or((AgentKind::Claude, None), |s| (s.agent, s.profile_id.clone()));
            self.profile_limits.entry((agent, profile.clone())).or_default().apply_event(&val);
            if val["status"] == "rejected" {
                effects.push(UiEffect::QuotaHit { agent, profile });
            }
        }
        if let Some(limits) = crate::limits::parse_codex_rate_limits(&params["update"]["_meta"]["moe"]["codexRateLimits"])
            && let Some(s) = self.sessions.iter().find(|s| s.id == sid && s.agent == AgentKind::Codex)
        {
            let profile = s.profile_id.clone();
            self.profile_limits.entry((AgentKind::Codex, profile)).or_default().apply_live_codex(limits);
        }
        effects
    }

    /// Second phase: the transcript fold. Persistent permission rules answer a permission request before the session's
    /// mode does (`lang` is the shell's language, for the rule's matching text).
    pub fn take_agent_event(&mut self, sid: u64, ev: Event, lang: moe_i18n::Lang) -> Applied {
        let rule_ctx = matches!(ev, Event::Permission { .. }).then(|| (self.perm_rules.clone(), self.project_of(sid).map_or_default(|p| p.display().to_string()), moe_i18n::I18n::new(lang)));
        self.apply_agent_event(sid, ev, |s, idx| {
            rule_ctx.is_some_and(|(rules, project, i)| crate::perm::rule_answer(s, idx, &rules, &project, &i)) || crate::perm::auto_answer(s, idx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn host() -> Host {
        let mut h = Host::new();
        h.sessions.push(crate::session::Session::new(1, AgentKind::Claude, ".".into(), moe_core::Level::Off));
        h
    }

    #[test]
    fn a_question_card_asks_for_autofocus_and_a_plain_permission_does_not() {
        let mut h = host();
        let q = Event::Permission { id: json!(1), params: json!({"toolCall": {"_meta": {"moe": {"questions": []}}}}) };
        assert_eq!(h.observe_agent_event(1, &q), vec![UiEffect::AskAutofocus(1)]);
        let plain = Event::Permission { id: json!(2), params: json!({"toolCall": {}}) };
        assert_eq!(h.observe_agent_event(1, &plain), vec![]);
    }

    #[test]
    fn a_rejected_rate_limit_asks_for_the_quota_effect_and_records_the_limit() {
        let mut h = host();
        let rejected = Event::Update(json!({"update": {"sessionUpdate": "session_info_update", "_meta": {"moe": {"rateLimit": {"status": "rejected"}}}}}));
        let fx = h.observe_agent_event(1, &rejected);
        assert_eq!(fx, vec![UiEffect::QuotaHit { agent: AgentKind::Claude, profile: None }]);
        assert!(h.profile_limits.contains_key(&(AgentKind::Claude, None)));
        let ok = Event::Update(json!({"update": {"sessionUpdate": "session_info_update", "_meta": {"moe": {"rateLimit": {"status": "allowed"}}}}}));
        assert_eq!(h.observe_agent_event(1, &ok), vec![]);
    }

    fn texts(h: &Host) -> Vec<String> {
        h.sessions[0].t.items.iter().filter_map(|i| if let moe_core::Item::Agent { text, .. } = i { Some(text.clone()) } else { None }).collect()
    }

    /// Card #650: a batch of chunks folds to the same transcript as the same chunks one at a time, and a stale generation refuses it whole.
    #[test]
    fn a_batch_folds_like_one_event_at_a_time_and_a_stale_generation_refuses_it() {
        let chunk = |i: usize| Event::Update(json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": format!("{i} ")}}}));
        let lang = moe_i18n::Lang::detect();
        let (mut one, mut batch) = (host(), host());
        let generation = one.sessions[0].connection.generation();
        for i in 0..500 {
            one.take_event(1, generation, chunk(i), lang);
        }
        let results = batch.take_events(1, generation, (0..500).map(chunk).collect(), lang).expect("current generation");
        assert_eq!(results.len(), 500);
        assert_eq!(texts(&one), texts(&batch));
        assert_eq!(batch.turn_wait_taken(1), 500);
        assert!(batch.take_events(1, generation + 1, vec![chunk(0)], lang).is_none());
    }

    #[test]
    fn other_updates_ask_for_nothing() {
        let mut h = host();
        let chunk = Event::Update(json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x"}}}));
        assert_eq!(h.observe_agent_event(1, &chunk), vec![]);
        assert_eq!(h.observe_agent_event(9, &chunk), vec![]);
    }
}
