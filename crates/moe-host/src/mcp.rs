//! The sessions MCP's decisions: who the caller is, what a tool may do, how sessions are listed and what the
//! in-session tools (artifact, plan, chapter) change. Sync `impl Host` methods; the shell serves the socket,
//! spawns the slow halves and repaints (card #453, ADR 0053). Tool behavior is unchanged: the #347/#348 parity tests
//! in the shell pin it.

use std::path::PathBuf;

use moe_core::Item;
use serde_json::{Value, json};

use crate::host::Host;
use crate::mcp_rules::{Caller, ListArgs, ListQuery, ListRow, LAST_MESSAGE_CUT, authenticate_checked, cut_text, resolve_target, select_sessions};
use crate::session::Session;

/// Everything a sessions-MCP call needs from the Host before the shell touches it (card #537): decided in one actor message, so the UI thread
/// never waits for it. The caller is proven, the role guard has run, and a tool that is only a read of the sessions is already answered.
#[derive(Debug)]
pub struct McpPrepared {
    pub auth: Caller,
    /// The role guard's refusal, if any: the call ends here.
    pub refused: Result<(), String>,
    /// The session the tool names by `session_id`, resolved for the caller; for `dismiss_task` also checked with `may_dismiss`.
    pub target: Option<Result<u64, String>>,
    /// The finished answer of `list_sessions` and `get_session`.
    pub text: Option<Result<String, String>>,
    /// `send_message`: how it is delivered and who it is from, decided with the target's state; the session was brought back from an
    /// automatic archive first (`unarchived`).
    pub delivery: Option<Result<Planned, String>>,
    /// `stop_session`: the guard and the target (does its turn run, which card is the worker's).
    pub stop: Option<Result<crate::write::StopTarget, String>>,
}

/// The Host's decision for a `send_message` (card #537).
#[derive(Debug)]
pub struct Planned {
    pub how: crate::mcp_rules::Delivery,
    pub sender: String,
    pub unarchived: bool,
}

/// Turns every card a tool call names into its number, so nothing after this reads a written form (card #1123): `MOE-1099`, `moe-1099`,
/// `#1099`, `"1099"` and `1099` are the same card. The code of another project is refused with the card that number is.
pub fn number_cards(args: &mut Value) -> Result<(), String> {
    fn number(v: &mut Value) -> Result<(), String> {
        let Some(s) = v.as_str() else { return Ok(()) };
        let card = moe_core::code::parse(s).ok_or_else(|| format!("{s:?} is not a card: write its code, like MOE-1099, or its number"))?;
        let id = match card.code {
            None => card.id,
            Some(_) => crate::store::read("card by code", |db| Ok(db.resolve_card(&card).map_err(|e| e.to_string()))).unwrap_or_else(|| Err("could not read the board".into()))?,
        };
        *v = json!(id);
        Ok(())
    }
    for key in ["card", "bundle", "part_of"] {
        args.get_mut(key).map_or(Ok(()), number)?;
    }
    for key in ["cards", "add", "remove", "depends_on"] {
        args.get_mut(key).and_then(Value::as_array_mut).into_iter().flatten().try_for_each(number)?;
    }
    Ok(())
}

/// The one role guard of the sessions MCP; `board_tool` keeps only the own-card/epoch check.
pub fn check_role(tool: &str, args: &Value, role: &str) -> Result<(), String> {
    let from_lane = args["card"].as_i64().filter(|_| tool == "board_move").and_then(|c| crate::store::read("card", |db| db.card(c))).map(|c| c.lane);
    crate::orchestra::cards::tool_allowed(role, tool, from_lane.as_deref(), args["lane"].as_str())
}

/// A terminal is the person's own shell, where nothing holds a contract: who has one types nothing in it.
fn check_terminal(tool: &str, args: &Value, caller: Option<&Session>) -> Result<(), String> {
    let types = tool == "run_in_terminal" || (tool == "open_terminal_tab" && args["command"].as_str().is_some_and(|c| !c.trim().is_empty()));
    if types && caller.is_some_and(|s| s.held().is_some()) {
        return Err(format!("your contract does not reach the person's terminal, so {tool} runs no command for you. Use $ or moe.run, or say in your answer what should run there"));
    }
    Ok(())
}

fn unix(t: std::time::SystemTime) -> i64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn last_error(s: &Session) -> Option<String> {
    s.t.items.iter().rev().find_map(|it| match it {
        moe_core::Item::Error { text } => Some(cut_text(text, crate::mcp_rules::LAST_MESSAGE_CUT)),
        _ => None,
    })
}

/// The contract of a helper with nothing said.
static NOTHING: moe_core::contract::Contract = moe_core::contract::Contract { files: vec![], never: vec![] };

/// The longest sentence of `doing`: a line of a list.
const SAID_MAX: usize = 90;

/// What the last step of the turn that says what it is for says.
fn doing(s: &Session) -> Option<&str> {
    let turn = s.t.items.iter().rev().take_while(|i| !matches!(i, moe_core::Item::User { system: None, .. } | moe_core::Item::TurnEnd { .. }));
    let mut said = turn.filter_map(|i| if let moe_core::Item::Tool(t) = i { moe_core::steps::purpose(t) } else { None });
    said.next().filter(|_| s.working())
}

/// An agent asks for a session to talk to it: the place in the lists is only words it would pay for.
fn for_agents(info: moe_proto::SessionInfo) -> moe_proto::SessionInfo {
    moe_proto::SessionInfo { place: None, ..info }
}

impl Host {
    /// The project a session works for: its card's, or its folder.
    pub fn project_of(&self, sid: u64) -> Option<PathBuf> {
        let s = self.session(sid)?;
        // It may be in the worktree of who started it.
        if let Some(of) = s.parent.filter(|_| s.role == moe_core::HELPER) {
            return self.project_of(of);
        }
        // The cards cache is rebuilt on every board change; the database is only asked for a card it lacks.
        let card = s.card_id.and_then(|id| self.cards_by_id.get(&id).cloned().or_else(|| crate::store::read("card", |db| db.card(id))));
        match card {
            Some(c) => Some(PathBuf::from(c.project)),
            None => Some(crate::projects::project_of_copy(&self.projects, &s.cwd).unwrap_or(&s.cwd).clone()),
        }
    }

    /// Who made an MCP call, proven by its token (see `authenticate_checked`).
    pub fn authenticate_call(&self, tool: &str, from: Option<&str>, token: Option<&str>) -> Caller {
        let sessions: Vec<(u64, &str, &str)> = self.sessions.iter().map(|s| (s.id, s.key.as_str(), s.role.as_str())).collect();
        let tokens = crate::store::read("session tokens", moe_db::Db::session_tokens);
        let c = authenticate_checked(&sessions, tokens.as_deref(), from, token);
        if c.session.is_none() {
            tracing::warn!(tool, ?from, has_token = token.is_some(), "sessions MCP caller is not a proven session; limited to the untrusted role");
        }
        c
    }

    /// The Host's half of a sessions-MCP call (card #537): who called, the role guard, the target session and the tools that only read sessions.
    pub fn mcp_prepare(&mut self, tool: &str, args: &Value, from: Option<&str>, token: Option<&str>) -> McpPrepared {
        let auth = self.authenticate_call(tool, from, token);
        let mut args = args.clone();
        let refused = number_cards(&mut args).and_then(|()| check_role(tool, &args, &auth.role)).and_then(|()| check_terminal(tool, &args, auth.session.and_then(|id| self.session(id))));
        let mut prepared = McpPrepared { auth, refused, target: None, text: None, delivery: None, stop: None };
        if prepared.refused.is_err() {
            return prepared;
        }
        let caller = prepared.auth.session;
        let target = || args["session_id"].as_str().ok_or_else(|| "session_id is required".to_string()).and_then(|v| self.resolve_session(v, caller));
        match tool {
            "list_sessions" => {
                let q = ListArgs { all: args["all"].as_bool(), status: args["status"].as_str(), project: args["project"].as_str(), session_id: args["session_id"].as_str() };
                prepared.text = Some(self.list_sessions_data(caller, &q).map(|(note, list)| (note, list.into_iter().map(for_agents).collect::<Vec<_>>())).map(|(note, list)| match note {
                    Some(n) => format!("{n}\n{}", serde_json::to_string_pretty(&list).unwrap_or_default()),
                    None => serde_json::to_string_pretty(&list).unwrap_or_default(),
                }));
            }
            "get_session" => {
                let of = target();
                let unread = of.as_ref().ok().filter(|id| self.session(**id).is_some_and(|s| !s.transcript_loaded)).copied();
                let text = of.and_then(|id| self.session_data(id)).map(|info| serde_json::to_string_pretty(&for_agents(info)).unwrap_or_default());
                if let Some(id) = unread {
                    self.begin_load(id);
                }
                // After the data, which stays what it was: nothing said is not the same as not read yet.
                prepared.text = Some(text.map(|t| if unread.is_some() { t + "\n[its conversation is being read from the disk: ask again in a moment for its turns and its last message]" } else { t }));
            }
            "send_message" => {
                // "@Lia" is an agent of the caller's project, and "@Project" that project's orchestrator; only here, so no other tool gains a
                // way to a session.
                let target = match args["session_id"].as_str().and_then(|v| v.strip_prefix('@')) {
                    Some(name) => {
                        let here = caller.and_then(|c| self.project_of(c));
                        here.and_then(|p| self.agent_called(&p, name)).unwrap_or_else(|| self.orchestrator_called(name))
                    }
                    None => target(),
                };
                // The same order as the tool: the message is checked before anything changes, then the session comes back, then the delivery is decided.
                if let (Ok(id), Some(_)) = (&target, args["message"].as_str()) {
                    let id = *id;
                    let unarchived = self.auto_unarchive(id);
                    prepared.delivery = Some(self.delivery_how(false, id, args["priority"].as_str().unwrap_or("next")).map(|how| Planned { how, sender: self.sender_label(caller), unarchived }));
                }
                prepared.target = Some(target);
            }
            "stop_session" => {
                let target = target();
                if let Ok(id) = &target {
                    prepared.stop = Some(self.stop_target(caller, *id));
                }
                prepared.target = Some(target);
            }
            "dismiss_task" => prepared.target = Some(target().and_then(|id| self.may_dismiss(caller, id).map(|()| id))),
            _ => {}
        }
        prepared
    }

    /// A session as the protocol and the sessions MCP show it. `session_id` is its key: numeric ids are
    /// renumbered on every Moe launch, so an id held across a restart would name another session.
    pub fn session_info(&self, s: &Session, cut: Option<usize>) -> moe_proto::SessionInfo {
        moe_proto::SessionInfo {
            session_id: s.key.clone(),
            title: s.display_title().to_string(),
            agent: s.agent.code().to_string(),
            cwd: s.cwd.display().to_string(),
            status: match s.status() {
                "connecting" => moe_proto::SessionStatus::Connecting,
                "running" => moe_proto::SessionStatus::Running,
                "idle" => moe_proto::SessionStatus::Idle,
                _ => moe_proto::SessionStatus::Closed,
            },
            parent: s.parent.and_then(|p| self.sessions.iter().find(|x| x.id == p)).map(|p| p.key.clone()),
            plan: s.t.plan().unwrap_or_default().iter().map(moe_proto::PlanStep::from).collect(),
            last_message: s.t.last_agent_text().map(|t| cut.map_or_else(|| t.to_string(), |n| cut_text(t, n))),
            turns: s.t.usage.turns,
            tokens: s.t.usage.tokens,
            place: Some(self.session_place(s)),
        }
    }

    /// Where the lists of a client put the session (card #1101).
    fn session_place(&self, s: &Session) -> moe_proto::SessionPlace {
        let (mut waiting, mut views) = (false, s.tests_kept);
        for item in s.t.items.iter() {
            match item {
                moe_core::Item::Permission(p) => waiting |= p.answer.is_none(),
                moe_core::Item::View { .. } => views += 1,
                _ => {}
            }
        }
        // A plan waits for the person once its agent stopped, as it was told to.
        waiting |= !s.working() && s.t.shown_plan().is_some_and(|(_, p)| p.answer.is_none());
        moe_proto::SessionPlace {
            role: s.role.clone(),
            card: s.card_id,
            project: match s.card_id {
                Some(id) => self.cards_by_id.get(&id).map(|c| c.project.clone()),
                None if matches!(s.role.as_str(), moe_core::HELPER | moe_core::MEMBER) => self.project_of(s.id).map(|p| p.display().to_string()),
                None => crate::projects::project_of_copy(&self.projects, &s.cwd).map(|p| p.display().to_string()),
            },
            archived: s.archived,
            waiting,
            views,
            in_chats: s.cwd == crate::settings::data_dir().join("chats"),
            hub: self.hub_mark(s),
            // The same rows that say it in the current interface.
            last_activity: s.has_activity().then(|| unix(s.last_activity)),
            asleep_until: self.held_until(s),
            model: s.model.clone(),
            failed: s.failed,
            failure: s.failed.then(|| last_error(s)).flatten(),
            turn_started: s.turn_started.map(|t| moe_db::now() - t.elapsed().as_secs() as i64),
            code: s.code_at().cloned(),
            doing: doing(s).map(str::to_string),
            now: s.says.clone().filter(|_| s.working()),
            grade: matches!(s.role.as_str(), "worker" | moe_core::HELPER | moe_core::MEMBER).then(|| crate::orchestra::picks::grade_behind(s.agent, s.model.as_deref())).flatten().map(str::to_string),
            edited: s.edited().cloned(),
            contract: s.held(),
            agent_from: s.agent_from.clone(),
        }
    }

    /// When the account wakes, for a session with work that waits for it: a quota belongs to the whole account, so the rows with nothing
    /// to do say nothing (`moe-ui`, `sidebar.rs`, `row_reset`).
    pub(crate) fn held_until(&self, s: &Session) -> Option<i64> {
        if self.sleeps.is_empty() || s.archived || !(s.working() || s.sleep_cut || moe_proto::SessionRead::has_unsent(s)) {
            return None;
        }
        self.sleep_until_of(s).filter(|&until| until > moe_db::now())
    }

    /// Whether what a list shows of a session differs from what its followers were told. Read every step for every session, so it
    /// copies nothing.
    pub(crate) fn place_moved(&self, s: &Session, told: Option<&moe_proto::SessionPlace>) -> bool {
        // `waiting` and `failure` move with the items; the card's project does not change.
        told.is_none_or(|p| {
            p.archived != s.archived
                || p.card != s.card_id
                || p.role != s.role
                || p.model != s.model
                || p.failed != s.failed
                || p.last_activity.is_some_and(|at| at != unix(s.last_activity))
                || p.turn_started.is_some() != s.turn_started.is_some()
                || p.asleep_until != self.held_until(s)
                || p.hub != self.hub_mark(s)
                || p.code.as_ref() != s.code_at()
                || p.doing.as_deref() != doing(s)
                || p.now.as_ref() != s.says.as_ref().filter(|_| s.working())
                || p.edited.as_ref() != s.edited()
                || p.contract.as_ref() != s.contract.as_ref().or_else(|| matches!(s.role.as_str(), moe_core::HELPER | moe_core::MEMBER).then_some(&NOTHING))
                || p.agent_from != s.agent_from
        })
    }

    pub fn session_json(&self, s: &Session, cut: Option<usize>) -> Value {
        serde_json::to_value(for_agents(self.session_info(s, cut))).unwrap_or(Value::Null)
    }

    /// Resolves a `session_id` (a key, or the aliases "orchestrator" and "parent" relative to `caller`) to a
    /// session. The one resolver of the sessions MCP and the in-process client.
    pub fn resolve_session(&self, v: &str, caller: Option<u64>) -> Result<u64, String> {
        let me = caller.and_then(|c| self.session(c));
        let orchestrators: Vec<u64> = caller
            .and_then(|c| self.project_of(c))
            .map_or_default(|p| self.sessions.iter().filter(|s| s.role == "coordinator" && s.cwd == p && !s.archived).map(|s| s.id).collect());
        let live: Vec<(u64, &str, String)> = self.sessions.iter().map(|s| (s.id, s.key.as_str(), s.display_title().to_string())).collect();
        let live: Vec<(u64, &str, &str)> = live.iter().map(|(i, k, t)| (*i, *k, t.as_str())).collect();
        resolve_target(v, &live, &orchestrators, me.and_then(|m| m.parent))
    }

    /// `list_sessions`: the optional note ("3 of 9 sessions shown...") and the sessions. One entry in full
    /// (no note) when asked by `session_id`; otherwise the lean default (live + the caller's children).
    pub fn list_sessions_data(&self, caller: Option<u64>, a: &ListArgs) -> Result<(Option<String>, Vec<moe_proto::SessionInfo>), String> {
        if let Some(key) = a.session_id {
            let id = self.resolve_session(key, caller)?;
            return Ok((None, vec![self.session_data(id)?]));
        }
        let rows: Vec<ListRow> = self.sessions.iter().map(|s| ListRow { status: s.status(), parent: s.parent, folder: s.folder(), cwd: s.cwd.display().to_string() }).collect();
        let q = ListQuery { all: a.all.unwrap_or(false), status: a.status, project: a.project };
        let picked = select_sessions(&rows, caller, &q);
        let total = rows.len();
        let list: Vec<moe_proto::SessionInfo> = picked.iter().map(|&i| self.session_info(&self.sessions[i], Some(LAST_MESSAGE_CUT))).collect();
        let note = if picked.len() < total && !q.all { format!("{} of {total} sessions shown (live ones and your children, last_message cut to {LAST_MESSAGE_CUT} chars); all:true lists every one, session_id gives one in full", picked.len()) } else { format!("{} sessions", picked.len()) };
        Ok((Some(note), list))
    }

    /// `get_session`: one session in full.
    pub fn session_data(&self, id: u64) -> Result<moe_proto::SessionInfo, String> {
        let s = self.session(id).ok_or("no such session")?;
        Ok(self.session_info(s, None))
    }

    /// `dismiss_task`'s guard: the caller may only dismiss itself or a session it started.
    pub fn may_dismiss(&self, from: Option<u64>, id: u64) -> Result<(), String> {
        let s = self.session(id).ok_or("no such session")?;
        if let Some(f) = from.and_then(|f| self.session(f)) {
            crate::mcp_rules::may_stop(f.id, &f.role, id, s.parent, false)?;
        }
        Ok(())
    }

    /// `artifact`: publishes (or updates) an artifact in the calling session's transcript. The shell saves and repaints.
    pub fn publish_artifact(&mut self, from: Option<u64>, a: &Value) -> Result<String, String> {
        let sid = from.ok_or("artifacts are published from inside a Moe session")?;
        if let Some(go) = a["approved"].as_bool() {
            return self.plan_said(sid, go);
        }
        let asked = match self.plan_asked(sid, a) {
            Err(wait) if wait.starts_with(crate::plan::NOT_YET) => return Ok(wait),
            asked => asked?,
        };
        let (plan, content) = match asked {
            Some((plan, words)) => (Some(plan), words),
            None => (None, (String::new(), a["content"].as_str().ok_or("content is required")?.to_string())),
        };
        // A plan is called what its issue, or its file, calls it.
        let (named, content) = content;
        let heading = plan.as_ref().and_then(|_| content.lines().find_map(|l| l.strip_prefix("# ")));
        let named = Some(named.as_str()).filter(|n| !n.is_empty());
        let title = named.or(a["title"].as_str()).or(heading).unwrap_or("").trim().to_string();
        let kind = a["kind"].as_str().unwrap_or("");
        if !kind.is_empty() && !moe_core::artifact::KINDS.contains(&kind) {
            return Err(format!("kind must be one of {:?}", moe_core::artifact::KINDS));
        }
        let s = self.session_mut(sid).ok_or("calling session is gone")?;
        let art = s.t.publish(a["id"].as_str(), kind, &title, content);
        tracing::info!(sid, id = %art.id, version = art.version, kind = %art.kind, "artifact published");
        let waits = self.plan_published(sid, plan);
        Ok(format!("Artifact {} v{} ({}) is shown in Moe as a card; update it with id \"{}\".{waits}", art.title, art.version, art.kind, art.id))
    }

    /// `present_files` (card #699, ADR 0098): shows files the agent made in the calling session's chat. Every path is checked against the session's
    /// folder by [`moe_core::present`]; the item keeps paths and facts only. `MOE_NO_PRESENT_FILES=1` turns the tool off without touching saved
    /// transcripts (the items already in them are still drawn).
    pub fn present_files(&mut self, from: Option<u64>, a: &Value) -> Result<String, String> {
        if !self.present_files_on {
            return Err("present_files is turned off in this Moe".into());
        }
        let sid = from.ok_or("present_files works from inside a Moe session")?;
        let paths: Vec<String> = a["paths"].as_array().ok_or("paths is required: a list of file paths")?.iter().filter_map(|p| p.as_str().map(str::to_string)).collect();
        let caption: String = a["caption"].as_str().unwrap_or_default().trim().chars().take(500).collect();
        let s = self.session_mut(sid).ok_or("calling session is gone")?;
        let files = moe_core::present::describe_all(&s.cwd, &paths).map_err(|e| e.to_string())?;
        let n = files.len();
        tracing::info!(sid, files = n, "files presented");
        s.t.items.push(Item::Files { caption, files });
        Ok(format!("{n} file{} shown in the chat.", if n == 1 { "" } else { "s" }))
    }

    /// The project of the list this session works in.
    pub(crate) fn listed_project_of(&self, sid: u64) -> Option<String> {
        let at = self.project_of(sid)?;
        let around = self.projects.iter().filter(|p| at.starts_with(p));
        around.max_by_key(|p| p.as_os_str().len()).map(|p| crate::orchestra::project_key(p))
    }

    /// The project a View saved by this session is of, and what is kept of it there.
    pub(crate) fn view_row(&self, sid: u64, view: &moe_core::view::Recorded) -> Option<(String, moe_db::ViewRow)> {
        let s = self.session(sid)?;
        Some((self.listed_project_of(sid)?, crate::saved_views::row(&s.key, s.agent.name(), view)))
    }

    /// `view_save` once its pictures are read ([`moe_core::view::read`]): puts the item in the calling session's chat.
    pub fn view_save(&mut self, sid: u64, view: moe_core::view::Recorded) -> Result<String, String> {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let s = self.session_mut(sid).ok_or("calling session is gone")?;
        let n = view.steps.len();
        tracing::info!(sid, steps = n, "view saved");
        s.t.items.push(Item::View { title: view.title, by: s.agent.name().into(), at, steps: view.steps });
        Ok(format!("View saved and shown in the chat: {n} step{}.", if n == 1 { "" } else { "s" }))
    }

    /// `update_plan`, `mark_chapter` and `wrap_up`: they edit the calling session's transcript. `doing` is only for the lists.
    pub fn transcript_tool(&mut self, tool: &str, from: Option<u64>, a: &Value) -> Result<String, String> {
        let sid = from.ok_or("this tool only works from inside a Moe session")?;
        let s = self.session_mut(sid).ok_or("calling session is gone")?;
        match tool {
            "update_plan" => {
                let entries: Vec<Value> = a["items"].as_array().or(a["entries"].as_array()).cloned().unwrap_or_default();
                let entries: Vec<Value> = entries.iter().map(|e| json!({"content": e["content"].as_str().or(e["title"].as_str()).unwrap_or_default(), "status": e["status"].as_str().unwrap_or("pending")})).collect();
                s.t.apply(&json!({"update": {"sessionUpdate": "plan", "entries": entries}}));
            }
            "doing" => {
                let said = a["text"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
                if said.is_empty() {
                    return Err("text is required: one sentence of what you are doing and what it is for".into());
                }
                s.says = Some(moe_proto::Now { said: crate::orchestra::short(&said, SAID_MAX), since: moe_db::now() });
            }
            "mark_chapter" => s.t.items.push(Item::Chapter { title: a["title"].as_str().unwrap_or_default().to_string() }),
            _ => s.t.items.push(Item::Chapter { title: format!("✓ {}", a["recap"].as_str().or(a["summary"].as_str()).unwrap_or_default()) }),
        }
        Ok("ok".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a session behind it a caller is the untrusted role, and the in-session tools refuse it.
    #[test]
    fn an_unproven_caller_reaches_no_session_tool() {
        let mut h = Host::new();
        assert_eq!(h.publish_artifact(None, &json!({"content": "x"})).unwrap_err(), "artifacts are published from inside a Moe session");
        assert_eq!(h.transcript_tool("mark_chapter", None, &json!({})).unwrap_err(), "this tool only works from inside a Moe session");
        assert_eq!(h.transcript_tool("mark_chapter", Some(9), &json!({})).unwrap_err(), "calling session is gone");
        assert_eq!(h.present_files(None, &json!({"paths": ["a"]})).unwrap_err(), "present_files works from inside a Moe session");
        assert_eq!(h.present_files(Some(9), &json!({"paths": ["a"]})).unwrap_err(), "calling session is gone");
        assert_eq!(h.session_data(9).unwrap_err(), "no such session");
        assert_eq!(h.may_dismiss(None, 9).unwrap_err(), "no such session");
        assert_eq!(h.project_of(9), None);
    }
    /// A host with one session that has something of each of what a list shows of it (card MOE-1179).
    fn with_a_troubled_session(cwd: &std::path::Path) -> Host {
        let mut h = Host::new();
        let mut s = Session::new(1, moe_acp::AgentKind::Claude, cwd.to_path_buf(), moe_core::Level::default());
        s.key = "k1".into();
        s.role = "worker".into();
        s.model = Some("claude-sonnet-5".into());
        s.failed = true;
        s.sleep_cut = true;
        s.turn_started = Some(std::time::Instant::now());
        s.t.items.push(moe_core::Item::User { text: "go".into(), images: vec![], files: vec![], at: 1, system: None });
        s.t.items.push(moe_core::Item::Error { text: "no agent".into() });
        h.sessions.push(s);
        h
    }

    #[test]
    fn a_list_is_told_of_the_time_the_model_and_the_trouble_and_an_agent_is_not() {
        let mut h = with_a_troubled_session(&std::env::temp_dir());
        let place = h.session_data(1).unwrap().place.unwrap();
        assert!(place.last_activity.is_some() && place.turn_started.is_some());
        assert_eq!((place.model.as_deref(), place.failed, place.failure.as_deref()), (Some("claude-sonnet-5"), true, Some("no agent")));
        assert_eq!(place.asleep_until, None, "no limit is out");
        assert!(!h.place_moved(&h.sessions[0], Some(&place)));
        h.sessions[0].model = None;
        assert!(h.place_moved(&h.sessions[0], Some(&place)), "another model is told");
        let said = h.session_json(&h.sessions[0], None).to_string();
        for field in ["place", "last_activity", "asleep_until", "\"model\"", "failed", "failure", "turn_started", "no agent"] {
            assert!(!said.contains(field), "an agent reads {field}: {said}");
        }
    }

    /// MOE-1522: the terminal is the person's own shell, and nothing holds a contract there.
    #[test]
    fn who_has_a_contract_types_nothing_in_the_persons_terminal() {
        let mut h = with_a_troubled_session(&std::env::temp_dir());
        let may = |h: &mut Host, tool: &str, args: Value| h.mcp_prepare(tool, &args, Some("k1"), None).refused;
        let ls = json!({"command": "ls"});
        assert!(may(&mut h, "run_in_terminal", ls.clone()).is_ok(), "a worker with none, as before");
        h.sessions[0].contract = Some(moe_core::contract::Contract::whole());
        for role in ["worker", moe_core::HELPER] {
            h.sessions[0].role = role.into();
            for tool in ["run_in_terminal", "open_terminal_tab"] {
                assert!(may(&mut h, tool, ls.clone()).unwrap_err().contains("your contract does not reach the person's terminal"), "{role} {tool}");
            }
            assert!(may(&mut h, "open_terminal_tab", json!({"cwd": "/tmp"})).is_ok() && may(&mut h, "read_terminal", json!({})).is_ok(), "{role}");
        }
        h.sessions[0].contract = None;
        assert!(may(&mut h, "run_in_terminal", ls).is_err(), "a helper always has one");
    }

    #[test]
    fn a_usage_limit_is_said_of_a_session_with_work_that_waits_for_it() {
        let mut h = with_a_troubled_session(&std::env::temp_dir());
        let key = moe_core::sleep::key(h.sessions[0].agent.code(), None);
        let until = moe_db::now() + 3600;
        h.sleeps = moe_core::sleep::Sleeps::from_json(&format!("{{{}:{until}}}", serde_json::to_string(&key).unwrap()));
        assert_eq!(h.session_data(1).unwrap().place.unwrap().asleep_until, Some(until));
        h.sessions[0].sleep_cut = false;
        h.sessions[0].turn_started = None;
        assert_eq!(h.session_data(1).unwrap().place.unwrap().asleep_until, None, "nothing of it waits");
    }

}
