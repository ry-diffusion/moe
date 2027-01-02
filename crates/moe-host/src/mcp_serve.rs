//! The one handler of the sessions MCP's Host-only tools (card #541, ADR 0053 and the amendment to ADR 0062).
//!
//! The desktop and the daemon both call [`serve_prepared`] after the Host has proven the caller and run the role guard
//! ([`crate::host::Host::mcp_prepare`]). It has no GPUI and no thread of its own: it is a future over the Host handle, so the
//! daemon blocks on it on its connection thread and the shell spawns it. What only a window can do (forget a deleted session in
//! the navigation, caches and selection) is returned as a [`UiEffect`] that the daemon ignores and the shell applies.
//!
//! A tool this handler does not serve returns `None`: the shell keeps its own arm for it (`start_session` and others) and the daemon
//! answers "not available in the daemon yet" until that tool moves here too.

use serde_json::Value;

use crate::actor::HostHandle;
use crate::mcp::McpPrepared;
use crate::relay::Outbound;
use crate::orchestra::cards::{CardMoved, MoveArgs, move_precheck, move_write, moved_message};
use crate::sessions::Deleted;

/// The tools [`serve_prepared`] answers.
pub const SERVED: [&str; 36] = [
    "send_message", "list_sessions", "get_session", "artifact", "update_plan", "doing", "mark_chapter", "wrap_up", "watch_pr", "dismiss_task", "board_move", "stop_session", "chat_reply", "hub_post",
    // Card #561: the board and admin tools and `start_session`, served over the Host for the app and the daemon.
    "present_files", "board_list", "board_add", "board_bundle", "board_link_design", "board_design_reply", "board_decide", "board_comment", "board_review", "board_review_answer", "board_ask_review", "adr", "set_base_branch", "spawn_worker", "integrate", "start_session", "spawn_task",
    // Card #816: Moe draws its own picture.
    "snapshot_ui",
    // Card #824: run_task, for the app and the daemon alike.
    "run_task",
    "view_save",
    "symbols",
    "agent",
];

/// What only a window does after a tool ran. The daemon ignores them (and logs them at debug).
#[derive(Debug)]
pub enum UiEffect {
    /// Sessions were deleted: forget them in the navigation, the caches and the selection.
    Deleted(Deleted),
    /// A card moved (card #559): its board view goes to the mirrors and the window repaints. The Host already ran everything the move leads to.
    Moved(CardMoved),
    /// Something a window shows changed (a session came back from the archive): repaint.
    Repaint,
    /// The board changed under the Host's own hand (card #561): the window re-reads it, once `after` fires when a background job (the
    /// `FigCraft` link or reply) is still to land.
    BoardChanged { after: Option<futures::channel::oneshot::Receiver<()>> },
    /// `start_session` made session `id` on the Host (card #561); `from` is the session that asked. The window of a request that came from
    /// no session (the user's own) shows and selects it; the Host already did everything else.
    SessionStarted { id: u64, from: Option<u64> },
}

/// The answer of a tool and the window-only effects it asks for.
#[derive(Debug)]
pub struct Served {
    pub text: Result<String, String>,
    pub effects: Vec<UiEffect>,
}

impl Served {
    fn text(text: Result<String, String>) -> Self {
        Self { text, effects: vec![] }
    }
}

/// Whether [`serve_prepared`] answers `tool`.
pub fn serves(tool: &str) -> bool {
    SERVED.contains(&tool)
}

const CLOSING: &str = "moe is closing";

async fn view_save(h: &HostHandle, from: Option<u64>, args: Value) -> Result<String, String> {
    let sid = from.ok_or("view_save works from inside a Moe session")?;
    let root = h.call_async("mcp_view_root", move |host| host.session(sid).map(|s| s.cwd.clone())).await.ok_or(CLOSING)?.ok_or("calling session is gone")?;
    // Up to 50 MB read and hashed: not on the actor, which on the desktop is also the UI.
    let view = smol::unblock(move || moe_core::view::read(&root, &args)).await.map_err(|e| e.to_string())?;
    // Kept by project too, for the list of its Views. Without it the View is still in the conversation.
    let (view, row) = h.call_async("mcp_view_row", move |host| (host.view_row(sid, &view), view)).await.map(|(row, view)| (view, row)).ok_or(CLOSING)?;
    if let Some((project, row)) = row {
        crate::store::call("save view", move |db| db.view_put(&project, &row)).await;
    }
    h.call_async("mcp_view_save", move |host| {
        let r = host.view_save(sid, view);
        if r.is_ok() {
            host.save(sid);
        }
        r
    })
    .await
    .ok_or(CLOSING)?
}

/// `symbols` (MOE-1507): from the map of the project of who asks.
async fn symbols(h: &HostHandle, from: Option<u64>, args: Value) -> Result<String, String> {
    let sid = from.ok_or("this tool only works from inside a Moe session")?;
    let at = h.call_async("mcp_symbols", move |host| host.project_of(sid).zip(host.session(sid).map(|s| s.cwd.clone()))).await.ok_or(CLOSING)?;
    let (project, cwd) = at.ok_or("calling session is gone")?;
    let away = !cwd.starts_with(&project);
    smol::unblock(move || crate::code_map::answer(&project, &args, away)).await
}

/// Runs `tool` for a caller the Host already proved. `None` when this handler does not serve the tool.
pub async fn serve_prepared(h: HostHandle, tool: String, args: Value, prep: McpPrepared) -> Option<Served> {
    let tool = tool.as_str();
    if !serves(tool) {
        return None;
    }
    if let Err(e) = prep.refused {
        return Some(Served::text(Err(e)));
    }
    let from = prep.auth.session;
    // On the actor: a code is looked up in the database, and the desktop runs this future on its UI thread.
    let args = match h.call_async("mcp_number_cards", move |_| { let mut args = args; crate::mcp::number_cards(&mut args).map(|()| args) }).await {
        Some(Ok(args)) => args,
        Some(Err(e)) => return Some(Served::text(Err(e))),
        None => return Some(Served::text(Err(CLOSING.into()))),
    };
    Some(match tool {
        "list_sessions" | "get_session" => Served::text(prep.text.unwrap_or_else(|| Err("no answer".into()))),
        "artifact" => Served::text(
            h.call_async("mcp_artifact", move |host| {
                let r = host.publish_artifact(from, &args);
                if r.is_ok()
                    && let Some(sid) = from
                {
                    host.save(sid);
                }
                r
            })
            .await
            .unwrap_or_else(|| Err(CLOSING.into())),
        ),
        "present_files" => Served::text(
            h.call_async("mcp_present_files", move |host| {
                let r = host.present_files(from, &args);
                if r.is_ok()
                    && let Some(sid) = from
                {
                    host.save(sid);
                }
                r
            })
            .await
            .unwrap_or_else(|| Err(CLOSING.into())),
        ),
        "view_save" => Served::text(view_save(&h, from, args).await),
        "update_plan" | "doing" | "mark_chapter" | "wrap_up" => {
            let tool = tool.to_string();
            Served::text(h.call_async("mcp_transcript_tool", move |host| host.transcript_tool(&tool, from, &args)).await.unwrap_or_else(|| Err(CLOSING.into())))
        }
        "watch_pr" => match from {
            None => Served::text(Err("this tool only works from inside a Moe session".into())),
            Some(sid) => Served::text(h.call_async("mcp_watch_pr", move |host| host.watch_pr(sid, &args)).await.unwrap_or_else(|| Err(CLOSING.into()))),
        },
        // Today's meaning, kept: dismissing deletes the session, through the one delete path.
        "dismiss_task" => match prep.target.unwrap_or_else(|| Err("session_id is required".into())) {
            Err(e) => Served::text(Err(e)),
            Ok(id) => match h.call_async("mcp_dismiss_task", move |host| host.delete_sessions(vec![id])).await {
                None => Served::text(Err(CLOSING.into())),
                Some(deleted) => Served { text: Ok(format!("session {id} dismissed")), effects: vec![UiEffect::Deleted(deleted)] },
            },
        },
        "run_task" => match from {
            None => Served::text(Err("this tool only works from inside a Moe session".into())),
            Some(sid) => Served::text(h.call_async("mcp_run_task", move |host| host.run_task(sid, &args)).await.unwrap_or_else(|| Err(CLOSING.into()))),
        },
        "symbols" => Served::text(symbols(&h, from, args).await),
        "agent" => match from {
            None => Served::text(Err("this tool only works from inside a Moe session".into())),
            Some(sid) => Served::text(h.call_async("mcp_agent", move |host| host.helper(sid, &args).map(|v| v.to_string())).await.unwrap_or_else(|| Err(CLOSING.into()))),
        },
        "chat_reply" => match from {
            None => Served::text(Err("this tool only works from inside a Moe session".into())),
            Some(sid) => Served::text(h.call_async("mcp_chat_reply", move |host| host.chat_reply(sid, &args)).await.unwrap_or_else(|| Err(CLOSING.into()))),
        },
        "hub_post" => match from {
            None => Served::text(Err("this tool only works from inside a Moe session".into())),
            Some(sid) => Served::text(h.call_async("mcp_hub_post", move |host| host.hub_post(sid, &args)).await.unwrap_or_else(|| Err(CLOSING.into()))),
        },
        "send_message" => send_message(&h, from, &args, prep).await,
        "board_move" => board_move(&h, from, &prep.auth.role, &args).await,
        "stop_session" => {
            let (id, stop) = match (prep.target, prep.stop) {
                (Some(Ok(id)), Some(Ok(stop))) => (id, stop),
                (Some(Err(e)), _) | (_, Some(Err(e))) => return Some(Served::text(Err(e))),
                _ => return Some(Served::text(Err("no stop target".into()))),
            };
            let end = args["end"].as_bool().unwrap_or(false);
            let reason = args["reason"].as_str().unwrap_or("stopped by its orchestrator").to_string();
            let lane = match crate::write::stop_lane(args["lane"].as_str(), end) {
                Ok(l) => l,
                Err(e) => return Some(Served::text(Err(e.to_string()))),
            };
            match h.call_async("mcp_stop_session", move |host| host.stop_planned(id, &stop, end, &reason, lane)).await {
                None => Served::text(Err(CLOSING.into())),
                Some((text, moved)) => Served { text: Ok(text), effects: moved.map(UiEffect::Moved).into_iter().collect() },
            }
        }
        t if crate::mcp_board::serves(t) => crate::mcp_board::serve_board(h, t, args, from, prep.auth.role).await,
        "start_session" | "spawn_task" => start_session(&h, &args, from).await,
        "snapshot_ui" => Served::text(crate::snapshot_ui::serve(&h, &args, from).await),
        _ => return None,
    })
}

/// `start_session` (card #561): one contract for the app and the daemon. The session is born on the Host; the prompt is optional and,
/// without one, no turn starts. Where the window shows or selects it comes back as [`UiEffect::SessionStarted`].
async fn start_session(h: &HostHandle, a: &Value, from: Option<u64>) -> Served {
    let prompt = a["prompt"].as_str().map(str::to_string);
    let model = a["model"].as_str().map(str::trim).filter(|m| !m.is_empty()).map(str::to_owned);
    let (title, agent, cwd) = (a["title"].as_str().map(str::to_owned), a["agent"].as_str().map(str::to_owned), a["cwd"].as_str().map(std::path::PathBuf::from));
    let Some((agent, cwd)) = h.call_async("mcp_start_target", move |host| host.start_target(from, agent.as_deref(), cwd, host.new_session.agent, &host.new_session.cwd.clone())).await else {
        return Served::text(Err(CLOSING.into()));
    };
    // git runs here, not on the actor.
    let c = cwd.clone();
    let branch = smol::unblock(move || crate::session::git_branch(&c)).await;
    let made = h
        .call_async("mcp_start_session", move |host| {
            let (agent, model) = host.grade(model.as_deref(), agent).map_or((agent, model), |g| (g.agent, g.model));
            let id = host.create_background_session(agent, cwd, from, branch);
            host.name_new_session(id, title.as_deref(), prompt.as_deref());
            if let Some(s) = host.session_mut(id).filter(|_| model.is_some()) {
                s.model = model;
            }
            host.save(id);
            if let Some(prompt) = prompt {
                host.send_prompt(id, prompt, vec![], vec![], None);
            }
            host.session(id).map(|s| (id, s.key.clone()))
        })
        .await;
    match made {
        None => Served::text(Err(CLOSING.into())),
        Some(None) => Served::text(Err("the session was not created".into())),
        Some(Some((id, key))) => Served { text: Ok(serde_json::json!({"session_id": key, "status": "started"}).to_string()), effects: vec![UiEffect::SessionStarted { id, from }] },
    }
}

/// `board_move`: the caller's own-card rule, the fenced write on moe-io (awaited: its result decides who owns the card) and then one Host
/// message that lands the card and runs what follows (gates, notices, stops), the same for the desktop and the daemon (card #559).
async fn board_move(h: &HostHandle, from: Option<u64>, role: &str, a: &Value) -> Served {
    let id = a["card"].as_i64();
    let (Some(id), Some(lane)) = (id, a["lane"].as_str()) else { return Served::text(Err(if id.is_none() { "card is required" } else { "lane is required" }.into())) };
    // The start queue (card #737): a place in line, nothing else changes. Only the orchestrator orders the line.
    if let Some(n) = a["queue_position"].as_i64() {
        if matches!(role, "worker" | "reviewer") {
            return Served::text(Err(format!("a {role} cannot reorder the start queue; ask the orchestrator")));
        }
        return Served::text(match h.call_async("mcp_queue_position", move |host| host.queue_move_to(id, n)).await {
            Some(r) => r,
            None => Err(CLOSING.into()),
        });
    }
    let args = MoveArgs {
        id,
        lane: lane.to_string(),
        epoch: a["epoch"].as_i64(),
        note: a["note"].as_str().map(str::to_string),
        deps: a["depends_on"].as_array().map(|arr| arr.iter().filter_map(Value::as_i64).collect()),
    };
    let Some(caller_card) = h.call_async("mcp_caller_card", move |host| from.and_then(|f| host.session(f)).and_then(|s| s.card_id)).await else {
        return Served::text(Err(CLOSING.into()));
    };
    if let Err(e) = move_precheck(role, caller_card, args.id, args.epoch) {
        return Served::text(Err(e));
    }
    // Card #745: the orchestrator may set or clear the card's worker model with a move; nobody else (a worker could pick its own review model).
    let model_set = match card_model_arg(role, a) {
        Ok(m) => m,
        Err(e) => return Served::text(Err(e)),
    };
    // The move of a reviewer is its verdict (MOE-1591), held to the same rules as the one of board_review.
    if let (true, Some(from)) = (role == "reviewer", from) {
        return Served::text(reviewer_move(h, from, args).await);
    }
    // git runs here, not on the actor. The person's own move is not looked at: they are over any contract.
    if args.lane == "validating"
        && let Err(e) = smol::unblock(move || crate::contract::handed_over(id)).await
    {
        return Served::text(Err(e));
    }
    let (role_w, note) = (role.to_string(), args.note.clone());
    let (who, name) = crate::mcp_board::written_by(h, from).await;
    let written = crate::store::call("move card", move |db| {
        let moved = move_write(db, &role_w, &args)?;
        if moved.is_ok() {
            db.moved_by(args.id, who, &name)?;
        }
        // In the same write, so the card the Host caches already carries the model.
        match (moved, &model_set) {
            (Ok((before, _)), Some((model, agent))) => Ok(Ok((before, db.set_card_model(args.id, model.as_deref(), agent.as_deref())?))),
            (moved, _) => Ok(moved),
        }
    })
    .await;
    let (before, card) = match written {
        None => return Served::text(Err("could not update depends_on (check for missing card or cycle)".into())),
        Some(Err(e)) => return Served::text(Err(e)),
        Some(Ok(pair)) => pair,
    };
    let role = role.to_string();
    match h.call_async("mcp_board_move", move |host| {
        let moved = host.card_landed(&before, &card, note.as_deref(), &role);
        let left = if card.lane == "ready" { host.readied_by_hand(card.id) } else { vec![] };
        (moved, left)
    }).await {
        None => Served::text(Err(CLOSING.into())),
        Some((moved, left)) => {
            let still = if left.is_empty() { String::new() } else { format!(". It does not go in yet: {}", left.join("; ")) };
            Served { text: Ok(moved_message(&moved.card) + &still), effects: vec![UiEffect::Moved(moved)] }
        }
    }
}

/// A reviewer that says its verdict by moving the card: ready approves, building asks for what the note says.
async fn reviewer_move(h: &HostHandle, from: u64, args: MoveArgs) -> Result<String, String> {
    use moe_db::review::{APPROVED, CHANGES};
    let id = args.id;
    let card = h.call_async("mcp_review_card", move |host| host.cached_card(id)).await.ok_or(CLOSING)?.ok_or("no such card")?;
    if args.epoch != Some(card.lease_epoch) {
        return Err("move refused (stale lease epoch or bad lane)".into());
    }
    let line = args.note.as_deref().map_or_default(crate::comment::cut);
    let verdict = if args.lane == "ready" { APPROVED } else { CHANGES };
    if verdict == CHANGES && line.is_empty() {
        return Err("say in the note what has to change".into());
    }
    if let Some(deps) = args.deps.clone() {
        let (role, epoch) = ("reviewer", args.epoch);
        crate::store::call("review deps", move |db| crate::orchestra::cards::set_deps_fenced(db, role, id, epoch, &deps).map_or_else(|e| Ok(Err(e)), |()| Ok(Ok(())))).await.ok_or("could not update depends_on")??;
    }
    let dir = crate::orchestra::cards::card_dir(&card);
    let head = smol::unblock(move || crate::orchestra::cards::head_of_guarded(&dir)).await.ok_or("the commit of the branch could not be read: try again")?;
    h.call_async("mcp_review_move", move |host| {
        host.seat_for_move(from, id, &head);
        let commit = host.seat_of(from, id)?.1;
        host.review_given(from, id, crate::review::Given { commit, verdict: verdict.into(), line, ..Default::default() }, Some(&head))
    })
    .await
    .ok_or(CLOSING)?
}

/// The `model` and `agent` of a `board_move` (card #745): `None` when the call carries neither; an empty string clears. Only the orchestrator may
/// set them, and an unknown engine is refused.
fn card_model_arg(role: &str, a: &Value) -> Result<Option<(Option<String>, Option<String>)>, String> {
    if a.get("model").is_none() && a.get("agent").is_none() {
        return Ok(None);
    }
    if role != "coordinator" {
        return Err("only the orchestrator sets a card's model or agent".into());
    }
    let pick = |k: &str| a[k].as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let (model, agent) = (pick("model"), pick("agent"));
    if let Some(bad) = agent.as_deref().filter(|c| moe_acp::AgentKind::from_code(c).is_none()) {
        return Err(format!("agent {bad:?} is not an engine: claude, codex or agy"));
    }
    Ok(Some((model, agent)))
}

/// `send_message`: the loop guard, the delivery and the question to the user all run in one Host message, the same for the desktop and the
/// daemon (card #560). The checks keep the tool's order: the target, then the message, then the plan the Host made when it prepared the call.
async fn send_message(h: &HostHandle, from: Option<u64>, a: &Value, prep: McpPrepared) -> Served {
    let id = match prep.target {
        Some(Ok(id)) => id,
        Some(Err(e)) => return Served::text(Err(e)),
        None => return Served::text(Err("session_id is required".into())),
    };
    let Some(msg) = a["message"].as_str() else { return Served::text(Err("message is required".into())) };
    let priority = a["priority"].as_str().unwrap_or("next").to_string();
    let planned = match prep.delivery {
        Some(Ok(p)) => p,
        Some(Err(e)) => return Served::text(Err(e)),
        None => return Served::text(Err("no delivery plan".into())),
    };
    let out = Outbound { from, user: false, to: id, msg: msg.to_string(), images: vec![], files: vec![], priority, how: planned.how, sender: planned.sender };
    let text = match h.call_async("mcp_send_message", move |host| host.deliver_planned(out, false)).await {
        None => Err(CLOSING.into()),
        Some(r) => r.map(|d| d.text),
    };
    Served { text, effects: if planned.unarchived { vec![UiEffect::Repaint] } else { vec![] } }
}

#[cfg(test)]
mod card_model_tests {
    use serde_json::json;

    use super::card_model_arg;

    #[test]
    fn a_move_without_model_or_agent_changes_nothing() {
        assert_eq!(card_model_arg("coordinator", &json!({"card": 1, "lane": "inbox"})), Ok(None));
        assert_eq!(card_model_arg("worker", &json!({"card": 1, "lane": "validating"})), Ok(None));
    }

    #[test]
    fn only_the_orchestrator_sets_the_model_and_an_empty_one_clears() {
        assert_eq!(card_model_arg("coordinator", &json!({"model": " opus ", "agent": "claude"})), Ok(Some((Some("opus".into()), Some("claude".into())))));
        assert_eq!(card_model_arg("coordinator", &json!({"model": ""})), Ok(Some((None, None))));
        for role in ["worker", "reviewer"] {
            assert!(card_model_arg(role, &json!({"model": "opus"})).is_err(), "{role}");
        }
        assert!(card_model_arg("coordinator", &json!({"agent": "gpt"})).is_err());
    }
}
