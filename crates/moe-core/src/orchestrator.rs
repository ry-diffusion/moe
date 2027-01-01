//! Reads a finished turn and decides the next move: fix what broke now, verify edits
//! before calling it done, continue (or skip) the plan's next step, or stop and ask a human.
//!
//! The rules target problems seen in real sessions: agents declaring "done" without
//! running anything, retrying the same failing command in a loop, and users typing
//! "continue" by hand dozens of times.

use serde::{Deserialize, Serialize};

use crate::transcript::{Item, StepStatus, Transcript};

/// How much the orchestrator may do on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Level {
    /// Never decides.
    Off,
    /// Decides and shows the suggestion; the user sends it.
    Lite,
    /// Sends follow-ups on its own, up to a few rounds.
    #[default]
    Full,
    /// More rounds, and approves "allow once" permission prompts by itself.
    Ultra,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Off, Level::Lite, Level::Full, Level::Ultra];

    pub fn code(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Lite => "lite",
            Level::Full => "full",
            Level::Ultra => "ultra",
        }
    }

    /// Follow-ups sent without the user, per user message.
    pub fn max_rounds(self) -> u32 {
        match self {
            Level::Off | Level::Lite => 0,
            Level::Full => 6,
            Level::Ultra => 20,
        }
    }

    pub fn auto_approve(self) -> bool {
        self == Level::Ultra
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Next {
    /// A command failed in this turn and nothing fixed it.
    FixNow { what: String },
    /// Files changed but nothing ran afterwards to prove they work.
    Verify,
    /// The plan still has work.
    NextStep { step: String, done: usize, total: usize },
    /// The turn ran out of tokens or turn requests mid-work.
    Resume,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Decision {
    Done,
    Continue(Next),
    /// Needs a human: refusal, cancel, or the same failure over and over.
    Stop { reason: StopWhy },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StopWhy {
    Cancelled,
    Refused,
    /// The same command failed this many times across the session.
    Loop { what: String, times: usize },
    RoundLimit,
}

impl Next {
    /// The follow-up sent to the agent. English: every agent handles it, and it
    /// never depends on the UI language.
    pub fn prompt(&self) -> String {
        match self {
            Next::FixNow { what } => format!(
                "[orchestrator] This failed and is still broken: `{what}`. Fix the root cause now, before any other step, then re-run it to show it passes."
            ),
            Next::Verify => "[orchestrator] You changed files but ran nothing afterwards. Verify now: run the project's build/typecheck/tests (whatever applies) and show the output as evidence. If it fails, fix it.".into(),
            Next::NextStep { step, done, total } => format!(
                "[orchestrator] Plan progress {done}/{total}. Continue with the next step: \"{step}\". If that step is no longer needed (already done, obsolete, or out of scope), skip it, mark it completed in the plan, say why in one line, and move on."
            ),
            Next::Resume => "[orchestrator] You were cut off mid-work. Continue exactly where you stopped.".into(),
        }
    }
}

/// Commands that count as verification evidence.
const VERIFY: [&str; 22] = [
    "test", "build", "check", "clippy", "lint", "tsc", "typecheck", "pytest", "vitest", "jest", "go vet", "mix compile", "cargo run",
    "xcodebuild", "swift build", "make", "gradle", "playwright", "curl", "svelte-check", "eslint", "biome",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Whether the command contains a verification word on word boundaries: `cargo test` and
/// `npm run test:unit` do, `git checkout`, `cat Makefile` and `ls tests/` do not.
fn is_verification(cmd: &str) -> bool {
    let c = words(cmd);
    VERIFY.iter().any(|v| {
        let v = words(v);
        c.windows(v.len()).any(|w| w == v.as_slice())
    })
}

/// Same failure this many times means the agent is looping.
const LOOP_AT: usize = 3;

/// The command without leading `cd … &&` hops, so `cd /x && cargo build` and `cargo test` do not collide on `cd`.
fn strip_cd(mut cmd: &str) -> &str {
    loop {
        let t = cmd.trim_start();
        match t.strip_prefix("cd ").and_then(|r| r.split_once("&&")) {
            Some((_, rest)) => cmd = rest,
            None => return t,
        }
    }
}

fn key(cmd: &str) -> String {
    strip_cd(cmd).split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

/// `stop` is the turn's ACP stop reason. `rounds` is how many follow-ups the
/// orchestrator already sent since the user's last own message.
pub fn decide(t: &Transcript, stop: &str, level: Level, rounds: u32) -> Decision {
    let d = decide_inner(t, stop);
    tracing::info!(?d, stop, ?level, rounds, "orchestrator decision");
    match d {
        Decision::Continue(_) if level != Level::Lite && rounds >= level.max_rounds() => Decision::Stop { reason: StopWhy::RoundLimit },
        d => d,
    }
}

fn decide_inner(t: &Transcript, stop: &str) -> Decision {
    match stop {
        "cancelled" => return Decision::Stop { reason: StopWhy::Cancelled },
        "refusal" => return Decision::Stop { reason: StopWhy::Refused },
        _ => {}
    }

    // Loop: one command keeps failing across the session. A later success of the same command clears its failures.
    // A step cut by the end of its turn is neither, here and below.
    let mut fails: Vec<(String, usize)> = vec![];
    for tool in t.tools().filter(|x| x.failed() || x.succeeded()) {
        let k = key(tool.command.as_deref().unwrap_or(&tool.title));
        if tool.succeeded() {
            fails.retain(|(f, _)| *f != k);
            continue;
        }
        match fails.iter_mut().find(|(f, _)| *f == k) {
            Some((_, n)) => *n += 1,
            None => fails.push((k, 1)),
        }
    }
    if let Some((what, times)) = fails.into_iter().find(|(_, n)| *n >= LOOP_AT) {
        return Decision::Stop { reason: StopWhy::Loop { what, times } };
    }

    let turn: Vec<_> = t.turn_items().filter_map(|i| if let Item::Tool(x) = i { Some(x) } else { None }).collect();
    // A failure counts as fixed when the same command later succeeded in the turn.
    let unfixed = turn.iter().enumerate().rev().find(|(i, x)| {
        x.failed() && x.kind == "execute" && {
            let k = key(x.command.as_deref().unwrap_or(&x.title));
            !turn[i + 1..].iter().any(|y| y.succeeded() && key(y.command.as_deref().unwrap_or(&y.title)) == k)
        }
    });
    if let Some((_, x)) = unfixed {
        return Decision::Continue(Next::FixNow { what: x.command.clone().unwrap_or_else(|| x.title.clone()) });
    }

    if matches!(stop, "max_tokens" | "max_turn_requests") {
        return Decision::Continue(Next::Resume);
    }

    if let Some(last_edit) = turn.iter().rposition(|x| x.edits()) {
        let verified = turn[last_edit + 1..]
            .iter()
            .any(|x| x.succeeded() && (x.kind == "execute" || x.command.is_some()) && is_verification(x.command.as_deref().unwrap_or(&x.title)));
        if !verified {
            return Decision::Continue(Next::Verify);
        }
    }

    if let Some(plan) = t.plan() {
        let done = plan.iter().filter(|s| s.status == StepStatus::Done).count();
        let next = plan.iter().find(|s| s.status == StepStatus::Running).or_else(|| plan.iter().find(|s| s.status == StepStatus::Pending));
        if let Some(step) = next {
            return Decision::Continue(Next::NextStep { step: step.content.clone(), done, total: plan.len() });
        }
    }
    Decision::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn tool(t: &mut Transcript, id: &str, kind: &str, cmd: &str, status: &str) {
        t.apply(&json!({"update": {"sessionUpdate": "tool_call", "toolCallId": id, "title": cmd, "kind": kind, "status": status, "rawInput": {"command": cmd}}}));
    }

    fn turn() -> Transcript {
        let mut t = Transcript::default();
        t.push_user("do it".into(), vec![]);
        t
    }

    #[test]
    fn unverified_edits_ask_for_verification() {
        let mut t = turn();
        tool(&mut t, "1", "edit", "src/main.rs", "completed");
        assert_eq!(decide(&t, "end_turn", Level::Full, 0), Decision::Continue(Next::Verify));
        tool(&mut t, "2", "execute", "cargo test", "completed");
        assert_eq!(decide(&t, "end_turn", Level::Full, 0), Decision::Done);
    }

    #[test]
    fn failures_get_fixed_now_unless_retried_ok() {
        let mut t = turn();
        tool(&mut t, "1", "execute", "bun run build", "failed");
        assert!(matches!(decide(&t, "end_turn", Level::Full, 0), Decision::Continue(Next::FixNow { .. })));
        tool(&mut t, "2", "execute", "bun run build", "completed");
        assert_eq!(decide(&t, "end_turn", Level::Full, 0), Decision::Done);
    }

    #[test]
    fn repeated_failures_stop_as_a_loop() {
        let mut t = turn();
        for i in 0..3 {
            tool(&mut t, &i.to_string(), "execute", "npm test -- --watch=false", "failed");
        }
        assert!(matches!(decide(&t, "end_turn", Level::Full, 0), Decision::Stop { reason: StopWhy::Loop { times: 3, .. } }));
    }

    /// MOE-1561: what the person stopped, and what lost its end, did not fail and did not run well.
    #[test]
    fn a_stopped_command_is_not_counted_as_a_failure() {
        let mut t = turn();
        for i in 0..LOOP_AT {
            tool(&mut t, &i.to_string(), "execute", "cargo test", "in_progress");
            t.end_turn(&json!({"stopReason": "cancelled"}), 1);
        }
        tool(&mut t, "last", "execute", "cargo test", "in_progress");
        t.end_turn(&json!({"stopReason": "cancelled"}), 1);
        assert_eq!(decide(&t, "end_turn", Level::Full, 0), Decision::Done, "no loop, and nothing to fix");
    }

    #[test]
    fn a_cut_command_verifies_nothing_and_clears_no_failure() {
        let mut t = turn();
        tool(&mut t, "1", "execute", "cargo test", "failed");
        tool(&mut t, "2", "execute", "cargo test", "in_progress");
        t.end_turn(&json!({"stopReason": "end_turn"}), 1);
        assert!(matches!(decide(&t, "end_turn", Level::Full, 0), Decision::Continue(Next::FixNow { .. })));
        let mut t = turn();
        tool(&mut t, "1", "edit", "src/main.rs", "completed");
        tool(&mut t, "2", "execute", "cargo test", "in_progress");
        t.end_turn(&json!({"stopReason": "end_turn"}), 1);
        assert_eq!(decide(&t, "end_turn", Level::Full, 0), Decision::Continue(Next::Verify));
    }

    #[test]
    fn a_later_success_clears_earlier_failures() {
        let mut t = turn();
        for i in 0..3 {
            tool(&mut t, &i.to_string(), "execute", "cargo test", "failed");
        }
        tool(&mut t, "ok", "execute", "cargo test", "completed");
        tool(&mut t, "edit", "edit", "src/a.rs", "completed");
        assert!(!matches!(decide(&t, "end_turn", Level::Full, 0), Decision::Stop { .. }));
    }

    #[test]
    fn cd_prefixed_commands_key_on_the_command() {
        assert_eq!(key("cd /x && cargo build"), key("cargo build"));
        assert_eq!(key("cd /x && cd y && cargo test --lib"), "cargo test --lib");
        let mut t = turn();
        for (i, c) in ["cd /x && cargo build", "cd /x && cargo test", "cd /x && cargo clippy"].iter().enumerate() {
            tool(&mut t, &i.to_string(), "execute", c, "failed");
        }
        assert!(!matches!(decide(&t, "end_turn", Level::Full, 0), Decision::Stop { reason: StopWhy::Loop { .. } }));
        for i in 3..6 {
            tool(&mut t, &i.to_string(), "execute", "cd /x && cargo build", "failed");
        }
        assert!(matches!(decide(&t, "end_turn", Level::Full, 0), Decision::Stop { reason: StopWhy::Loop { .. } }));
    }

    #[test]
    fn verification_matches_on_word_boundaries() {
        for c in ["cargo test", "npm run test:unit", "cd /x && cargo clippy --all", "go vet ./...", "svelte-check", "make"] {
            assert!(is_verification(c), "{c}");
        }
        for c in ["git checkout main", "cat Makefile", "ls tests/", "git commit -m prefix"] {
            assert!(!is_verification(c), "{c}");
        }
    }

    #[test]
    fn plan_continues_with_the_running_step_and_respects_round_limit() {
        let mut t = turn();
        let e = |c: &str, s: &str| -> Value { json!({"content": c, "priority": "medium", "status": s}) };
        t.apply(&json!({"update": {"sessionUpdate": "plan", "entries": [e("a", "completed"), e("b", "in_progress"), e("c", "pending")]}}));
        assert_eq!(decide(&t, "end_turn", Level::Full, 0), Decision::Continue(Next::NextStep { step: "b".into(), done: 1, total: 3 }));
        assert_eq!(decide(&t, "end_turn", Level::Full, 6), Decision::Stop { reason: StopWhy::RoundLimit });
        // Lite only suggests, so the round limit never applies.
        assert!(matches!(decide(&t, "end_turn", Level::Lite, 99), Decision::Continue(_)));
        assert_eq!(decide(&t, "cancelled", Level::Full, 0), Decision::Stop { reason: StopWhy::Cancelled });
    }
}
