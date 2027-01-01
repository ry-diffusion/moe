//! Characterization of the ACP → `Item` fold (card #343, area 3, ADR 0049 phase 1.1): a recorded event
//! sequence goes through `Transcript::apply` / `push_permission` / `end_turn` (what `Moe::on_event` calls),
//! and the resulting items are asserted. `on_event`'s own routing (replaying, steer receipts, permission rules) is
//! in the `moe` crate's `app::characterization` tests. Where today's result looks wrong it says `KNOWN-WRONG`.

use moe_core::{Item, StepStatus, ToolStatus, Transcript};
use serde_json::{Value, json};

fn up(u: Value) -> Value {
    json!({"sessionId": "s", "update": u})
}

fn chunk(kind: &str, text: &str) -> Value {
    up(json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}))
}

/// One recorded turn: the user speaks, the agent thinks, answers in chunks, runs a shell tool and an edit,
/// plans, asks permission, and the turn ends with usage.
#[test]
fn a_recorded_turn_folds_into_items() {
    let mut t = Transcript::default();
    t.push_user("fix the bug".into(), vec![]);
    for e in [
        chunk("agent_thought_chunk", "hmm "),
        chunk("agent_thought_chunk", "ok"),
        chunk("agent_message_chunk", "Looking "),
        chunk("agent_message_chunk", "at it."),
        up(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Run tests", "kind": "execute", "status": "pending", "rawInput": {"command": "cargo test"}})),
        up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "in_progress"})),
        up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "2 passed"}}]})),
        up(json!({"sessionUpdate": "tool_call", "toolCallId": "t2", "title": "Edit a.rs", "kind": "edit", "status": "in_progress"})),
        up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t2", "status": "completed", "content": [{"type": "diff", "path": "a.rs", "oldText": "a", "newText": "b"}]})),
        up(json!({"sessionUpdate": "plan", "entries": [{"content": "fix", "status": "completed"}, {"content": "test", "status": "in_progress"}, {"content": "ship", "status": "pending"}]})),
        up(json!({"sessionUpdate": "usage_update", "used": 1200, "size": 200_000, "cost": {"amount": 0.5, "currency": "USD"}})),
    ] {
        t.apply(&e);
    }
    t.push_permission(json!(7), &json!({
        "toolCall": {"title": "Bash", "rawInput": {"command": "rm -rf target"}, "_meta": {"moe": {"tool": "Bash"}}},
        "options": [{"optionId": "a", "name": "Allow once", "kind": "allow_once"}, {"optionId": "r", "name": "Reject", "kind": "reject_once"}]
    }));
    let stop = t.end_turn(&json!({"stopReason": "end_turn", "usage": {"totalTokens": 900}}), 12);
    assert_eq!(stop, "end_turn");

    let kinds: Vec<&str> = t
        .items
        .iter()
        .map(|i| match i {
            Item::User { .. } => "user",
            Item::Thought { .. } => "thought",
            Item::Agent { .. } => "agent",
            Item::Tool(_) => "tool",
            Item::Plan(_) => "plan",
            Item::Permission(_) => "permission",
            Item::TurnEnd { .. } => "turn_end",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["user", "thought", "agent", "tool", "tool", "plan", "permission", "turn_end"]);
    assert!(matches!(&t.items[1], Item::Thought { text, .. } if text == "hmm ok"), "chunks of one kind merge");
    assert!(matches!(&t.items[2], Item::Agent { text, .. } if text == "Looking at it."));
    let Item::Tool(sh) = &t.items[3] else { unreachable!() };
    assert_eq!((sh.id.as_str(), sh.kind.as_str(), sh.status, sh.command.as_deref(), sh.output.as_str()), ("t1", "execute", ToolStatus::Done, Some("cargo test"), "2 passed"));
    let Item::Tool(ed) = &t.items[4] else { unreachable!() };
    assert_eq!((ed.status, ed.diffs.len(), ed.diffs[0].path.as_str(), ed.diffs[0].old.as_deref(), ed.diffs[0].new.as_str()), (ToolStatus::Done, 1, "a.rs", Some("a"), "b"));
    let Item::Plan(p) = &t.items[5] else { unreachable!() };
    assert_eq!(p.iter().map(|s| (s.content.as_str(), s.status)).collect::<Vec<_>>(), [("fix", StepStatus::Done), ("test", StepStatus::Running), ("ship", StepStatus::Pending)]);
    let Item::Permission(perm) = &t.items[6] else { unreachable!() };
    assert_eq!((perm.title.as_str(), perm.command.as_deref(), perm.tool.as_deref(), perm.target.as_deref(), perm.answer.is_none()), ("Bash", Some("rm -rf target"), Some("Bash"), Some("rm -rf target"), true));
    assert_eq!(perm.options.iter().map(|o| (o.id.as_str(), o.kind.as_str())).collect::<Vec<_>>(), [("a", "allow_once"), ("r", "reject_once")]);
    assert!(matches!(&t.items[7], Item::TurnEnd { secs: 12, stop } if stop == "end_turn"));
    // Usage: context from the update, tokens / turns / seconds from the turn's end.
    assert_eq!((t.usage.ctx_used, t.usage.ctx_size, t.usage.cost.clone()), (1200, 200_000, Some((0.5, "USD".to_string()))));
    assert_eq!((t.usage.tokens, t.usage.turns, t.usage.agent_secs), (900, 1, 12));
    assert_eq!(t.last_agent_text(), Some("Looking at it."));
}

/// A tool still running when the turn ends is cut: its status is Done normally, Failed when the turn was cancelled.
/// A tool re-announced under the same id replaces its row; an update for an unknown id is ignored.
#[test]
fn tools_are_closed_by_the_turn_end_and_deduplicated_by_id() {
    let mut t = Transcript::default();
    t.apply(&up(json!({"sessionUpdate": "tool_call", "toolCallId": "a", "title": "one", "status": "in_progress"})));
    t.apply(&up(json!({"sessionUpdate": "tool_call", "toolCallId": "a", "title": "one again", "status": "in_progress"})));
    t.apply(&up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "ghost", "status": "completed"})));
    assert_eq!(t.items.len(), 1);
    assert!(matches!(&t.items[0], Item::Tool(x) if x.title == "one again"));
    t.end_turn(&json!({"stopReason": "cancelled"}), 1);
    assert!(matches!(&t.items[0], Item::Tool(x) if x.status == ToolStatus::Failed && x.cut), "cancelled: running tools are cut");
    t.apply(&up(json!({"sessionUpdate": "tool_call", "toolCallId": "b", "title": "two", "status": "in_progress"})));
    t.end_turn(&json!({"stopReason": "end_turn"}), 1);
    assert!(matches!(&t.items[2], Item::Tool(x) if x.status == ToolStatus::Done && x.cut));
    // Without `totalTokens`, input + output are summed.
    t.end_turn(&json!({"stopReason": "end_turn", "usage": {"inputTokens": 10, "outputTokens": 5}}), 0);
    assert_eq!(t.usage.tokens, 15);
}

/// One plan per turn: a later plan in the same turn replaces it, a plan after a new user message is a new item.
#[test]
fn a_plan_is_replaced_within_a_turn_and_new_after_the_next_user_message() {
    let mut t = Transcript::default();
    let plan = |c: &str| up(json!({"sessionUpdate": "plan", "entries": [{"content": c, "status": "pending"}]}));
    t.push_user("go".into(), vec![]);
    t.apply(&plan("v1"));
    t.apply(&plan("v2"));
    t.push_user("again".into(), vec![]);
    t.apply(&plan("v3"));
    let plans: Vec<&str> = t.items.iter().filter_map(|i| if let Item::Plan(p) = i { Some(p[0].content.as_str()) } else { None }).collect();
    assert_eq!(plans, ["v2", "v3"]);
}

/// An error update right after the same text as an agent message replaces that duplicate; an identical error is not repeated.
#[test]
fn an_error_replaces_the_agent_text_it_repeats() {
    let mut t = Transcript::default();
    t.apply(&chunk("agent_message_chunk", "rate limited"));
    t.apply(&up(json!({"sessionUpdate": "error", "message": "rate limited"})));
    t.apply(&up(json!({"sessionUpdate": "error", "message": "rate limited"})));
    assert_eq!(t.items.len(), 1);
    assert!(matches!(&t.items[0], Item::Error { text } if text == "rate limited"));
    t.apply(&up(json!({"sessionUpdate": "error", "message": "   "})));
    assert_eq!(t.items.len(), 1, "an empty error says nothing");
}

/// Replayed history (`session/load`): user chunks merge into one bubble, a plugin's message is its own row,
/// compaction shows as one marker that finishes in place, and unknown update kinds are ignored.
#[test]
fn replayed_history_compaction_and_unknown_updates() {
    let mut t = Transcript::default();
    t.apply(&chunk("user_message_chunk", "hel"));
    t.apply(&chunk("user_message_chunk", "lo"));
    t.apply(&up(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "tick"}, "_meta": {"moe": {"plugin": "clock"}}})));
    t.apply(&up(json!({"sessionUpdate": "compaction", "status": "started", "preTokens": 900})));
    t.apply(&up(json!({"sessionUpdate": "compaction", "status": "completed", "preTokens": 900, "postTokens": 100, "idle": true})));
    t.apply(&up(json!({"sessionUpdate": "from_the_future"})));
    assert!(matches!(&t.items[0], Item::User { text, system: None, .. } if text == "hello"));
    assert!(matches!(&t.items[1], Item::User { text, system: Some(s), .. } if text == "tick" && s == "plugin:clock"));
    assert!(matches!(&t.items[2], Item::Compact { done: true, from: 900, to: Some(100), idle: true, .. }));
    assert_eq!(t.items.len(), 3);
}

/// `session_info_update` carries Moe's side channel: title, the resume id, MCP server status, the follow-up suggestion.
#[test]
fn session_info_updates_set_title_resume_mcp_and_suggestion() {
    let mut t = Transcript::default();
    t.apply(&up(json!({"sessionUpdate": "session_info_update", "title": "Fix it", "_meta": {"moe": {
        "resume": "abc", "suggestion": "  run the tests  ", "mcp": [{"name": "moe", "status": "connected"}, {"name": "x", "status": "failed", "error": "boom"}]
    }}})));
    assert_eq!((t.title.as_deref(), t.resume.as_deref(), t.suggestion.as_deref()), (Some("Fix it"), Some("abc"), Some("run the tests")));
    assert_eq!(t.mcp.iter().map(|m| (m.name.as_str(), m.status.as_str(), m.error.as_deref())).collect::<Vec<_>>(), [("moe", "connected", None), ("x", "failed", Some("boom"))]);
}

/// A permission from an MCP tool takes its server and tool from an unformatted title (`mcp__<server>__<tool>`); one with `questions` carries them (the question card).
#[test]
fn permission_requests_name_mcp_tools_and_carry_questions() {
    let mut t = Transcript::default();
    t.push_permission(json!(1), &json!({"toolCall": {"title": "mcp__moe__board_move", "rawInput": {"card": 3}}, "options": []}));
    t.push_permission(json!(2), &json!({"toolCall": {"title": "Ask", "_meta": {"moe": {"tool": "AskUserQuestion", "questions": [
        {"header": "H", "question": "Which?", "multiSelect": false, "options": [{"label": "A", "description": "a"}, {"label": "B", "description": "b"}]}
    ]}}}, "options": []}));
    let Item::Permission(p) = &t.items[0] else { unreachable!() };
    assert_eq!(p.tool.as_deref(), Some("mcp__moe__board_move"));
    let Item::Permission(q) = &t.items[1] else { unreachable!() };
    assert_eq!((q.questions.len(), q.questions[0].question.as_str(), q.questions[0].options.len()), (1, "Which?", 2));
}

/// Card #574: the rest of an answer that lands after its turn's end joins the answer before the turn end.
#[test]
fn a_chunk_after_the_turn_end_joins_the_answer_before_it() {
    let mut t = Transcript::default();
    t.push_user("q".into(), vec![]);
    t.apply(&chunk("agent_message_chunk", "| a |\n|---|\n|"));
    t.items.push(Item::TurnEnd { secs: 1, stop: "end_turn".into() });
    t.apply(&chunk("agent_message_chunk", " 1 |"));
    let kinds: Vec<_> = t.items.iter().map(|i| matches!(i, Item::Agent { .. })).collect();
    assert_eq!(kinds, [false, true, false], "user, one answer, turn end");
    assert!(matches!(&t.items[1], Item::Agent { text, .. } if text == "| a |\n|---|\n| 1 |"));
    // The next turn's answer is its own.
    t.push_user("again".into(), vec![]);
    t.apply(&chunk("agent_message_chunk", "new"));
    assert_eq!(t.items.iter().filter(|i| matches!(i, Item::Agent { .. })).count(), 2);
}

/// What the user sees between two chunks keeps them apart: a thought is not skipped.
#[test]
fn a_thought_between_chunks_keeps_two_answers() {
    let mut t = Transcript::default();
    t.apply(&chunk("agent_message_chunk", "a"));
    t.apply(&chunk("agent_thought_chunk", "hm"));
    t.apply(&chunk("agent_message_chunk", "b"));
    assert_eq!(t.items.iter().filter(|i| matches!(i, Item::Agent { .. })).count(), 2);
}
