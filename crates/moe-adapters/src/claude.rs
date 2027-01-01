//! Claude Code through its stream-json protocol (what Claude Desktop and the Agent SDK use).

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::script::{self, Scripts};
use crate::{Acp, AdapterError, Backend, Choice, Done, Result, permission_options};

/// The `--settings` value for the signature setting (card #496), or `None` to leave Claude's own default alone.
/// Empty strings switch the trailer and the footer off (and `includeCoAuthoredBy: false` the older key); custom text
/// replaces them. A flag setting, so it holds for lean agents too, which skip the user's settings.json.
fn attribution_settings(a: &moe_acp::Attribution) -> Option<String> {
    match a {
        moe_acp::Attribution::Agent => None,
        other => Some(json!({"attribution": {"commit": other.commit_text(), "pr": other.pr_text()}, "includeCoAuthoredBy": false}).to_string()),
    }
}

struct Turn {
    done: Option<Done>,
    cancelled: bool,
    /// Steers written but not yet echoed (`--replay-user-messages`): one still pending at
    /// `result` reached the CLI after the turn ended and runs as a turn of its own.
    steers: HashMap<String, Steer>,
    changes: HashMap<String, (String, bool, Done)>,
    /// Ids of the Bash tasks running in the foreground (`task_started` `local_bash`, not yet
    /// backgrounded or ended): a steer moves them to the background first (card #747).
    fg_bash: HashSet<String>,
    result: Option<Value>,
}

struct Steer {
    message: Option<u64>,
    blocks: Vec<Value>,
}

impl Turn {
    /// `claude` is gone: fail the prompt, and answer what waits on it (a `change_steer` would
    /// otherwise block Stop forever).
    #[cfg(test)]
    fn ended(&mut self) {
        let (done, replies) = self.take_ended();
        if let Some(done) = done {
            done(Err("claude exited".into()));
        }
        for reply in replies {
            reply(Ok(json!({"applied": false})));
        }
    }

    /// The state change of `ended`, handing the callbacks back to run after the lock drops.
    fn take_ended(&mut self) -> (Option<Done>, Vec<Done>) {
        self.steers.clear();
        self.fg_bash.clear();
        (self.done.take(), self.changes.drain().map(|(_, (_, _, reply))| reply).collect())
    }

    /// Follows the foreground Bash tasks from the CLI's `system` task messages.
    fn track_shell(&mut self, v: &Value) {
        let Some(id) = v["task_id"].as_str() else { return };
        match v["subtype"].as_str() {
            Some("task_started") if v["task_type"] == "local_bash" && v["is_backgrounded"] != true => {
                self.fg_bash.insert(id.to_string());
            }
            Some("task_updated") if v["patch"]["is_backgrounded"] == true => {
                self.fg_bash.remove(id);
            }
            Some("task_notification") => {
                self.fg_bash.remove(id);
            }
            _ => {}
        }
    }

    /// A late steer can start its own turn. If it is withdrawn instead, finish the
    /// original prompt with the result we already received.
    #[cfg(test)]
    fn finish(&mut self) -> bool {
        self.take_finish().is_some_and(|(done, result)| {
            done(Ok(result));
            true
        })
    }

    /// Like `finish`, but hands the callback back so the caller can run it after dropping the lock.
    fn take_finish(&mut self) -> Option<(Done, Value)> {
        if !self.steers.is_empty() || self.result.is_none() {
            return None;
        }
        let result = self.result.take().unwrap();
        self.done.take().map(|done| (done, result))
    }
}

pub struct Claude {
    model: Mutex<Option<String>>,
    mode: Arc<Mutex<Option<String>>>,
    /// The scripts, when `script` is Claude's only tool (MOE-1466).
    script: Option<Scripts>,
    stdin: Mutex<ChildStdin>,
    /// Orders steer / `change_steer` / cancel writes. Lock order: `order` → `turn`; `stdin` is a leaf.
    /// Neither `turn` nor `order` is held while a reply or `done` callback runs, so callbacks may
    /// re-enter the adapter. Registered-before-write: steers and changes enter `turn` before their
    /// pipe write and are undone if it fails.
    order: Mutex<()>,
    child: Mutex<Child>,
    turn: Arc<Mutex<Turn>>,
}

/// `Turn::ended` for a shared turn, with the callbacks run after the guard drops.
fn end_turn(turn: &Mutex<Turn>) {
    let (done, replies) = turn.lock().unwrap().take_ended();
    if let Some(done) = done {
        done(Err("claude exited".into()));
    }
    for reply in replies {
        reply(Ok(json!({"applied": false})));
    }
}

/// What Claude Desktop asks the engine for: the plugin band above the prompt.
fn ui_target() -> Value {
    json!({"component": "AbovePrompt", "instance_id": "moe-above", "surface": "desktop", "props": {"maxRows": 12}})
}

/// Asks Claude Code's plugin engine to draw the band (answered as a `control_response`).
/// `_meta.moe.turnError` for a `result` event that is an error: the message, the HTTP status when the CLI gave
/// one and whether the stream ended with no stop reason.
fn turn_error(v: &Value) -> Value {
    json!({"message": v["result"].as_str().unwrap_or_default(), "status": v["api_error_status"], "noStopReason": v["stop_reason"].is_null() && v["result"].as_str().is_none_or(|r| r.trim().is_empty())})
}

fn ask_ui(w: &Mutex<ChildStdin>) {
    let mut req = ui_target();
    req["subtype"] = json!("ui_render");
    write_line(w, &json!({"type": "control_request", "request_id": format!("moe-ui-render-{}", next_id()), "request": req}));
}

/// Asks Claude Code for its MCP servers' state and what fills the context window
/// (Claude Desktop's `mcp_status` and `get_context_usage`); answered as `control_responses`.
fn ask_status(w: &Mutex<ChildStdin>) {
    let n = next_id();
    write_line(w, &json!({"type": "control_request", "request_id": format!("moe-st-mcp-{n}"), "request": {"subtype": "mcp_status"}}));
    write_line(w, &json!({"type": "control_request", "request_id": format!("moe-st-ctx-{n}"), "request": {"subtype": "get_context_usage"}}));
}

/// Asks for the slash commands and skills with their descriptions (the init message lists bare names).
fn ask_commands(w: &Mutex<ChildStdin>) {
    write_line(w, &json!({"type": "control_request", "request_id": format!("moe-cmds-{}", next_id()), "request": {"subtype": "initialize"}}));
}

/// The ACP update for the `initialize` `control_response` (None when it failed).
fn commands_update(r: &Value) -> Option<Value> {
    (r["subtype"] == "success").then(|| json!({"sessionUpdate": "available_commands_update", "availableCommands": r["response"]["commands"]}))
}

/// A random v4-shaped uuid, for the steer's echo (no uuid crate for one id).
fn uuid4() -> String {
    use std::hash::{BuildHasher, Hasher};
    let half = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(next_id());
        h.finish()
    };
    let (a, b) = (half(), half());
    format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", a >> 32, (a >> 16) & 0xffff, a & 0xfff, ((b >> 48) & 0x3fff) | 0x8000, b & 0xffff_ffff_ffff)
}

/// ACP prompt blocks → Claude message content.
fn content(blocks: &[Value]) -> Vec<Value> {
    blocks
        .iter()
        .filter_map(|b| match b["type"].as_str() {
            Some("image") => Some(json!({"type": "image", "source": {"type": "base64", "media_type": b["mimeType"], "data": b["data"]}})),
            _ => crate::block_text(b).map(|t| json!({"type": "text", "text": t})),
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn content_for_test(blocks: &[Value]) -> Vec<Value> {
    content(blocks)
}

/// A user message that joins the running turn: Claude Desktop's steer, a plain `stream-json`
/// user message with `priority: "next"` (no `control_request` exists for it).
fn steer_line(uuid: &str, blocks: &[Value], now: bool) -> Value {
    json!({"type": "user", "uuid": uuid, "priority": if now { "now" } else { "next" }, "parent_tool_use_id": null, "message": {"role": "user", "content": content(blocks)}})
}

/// `control_request` that moves every foreground Bash to the background (Claude Code's
/// `background_tasks`, the Ctrl+B of the terminal UI). The command goes on running and its output
/// arrives as a background task; a CLI without it answers `unsupported_request`, which is ignored.
fn background_request() -> Value {
    json!({"type": "control_request", "request_id": format!("moe-bg-{}", next_id()), "request": {"subtype": "background_tasks"}})
}

fn next_id() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn write_line(w: &Mutex<ChildStdin>, v: &Value) {
    if let Err(e) = try_write_line(w, v) {
        tracing::warn!(error = %e, "write to claude failed");
    }
}

fn try_write_line(w: &Mutex<ChildStdin>, v: &Value) -> std::io::Result<()> {
    let mut w = w.lock().unwrap();
    writeln!(w, "{v}").and_then(|()| w.flush())
}

/// The MCPs of a session, in a file only this user reads (MOE-1445): their `env` has the session's token and the keys of the user's own
/// servers, and what is in the arguments of a process anybody on the computer can list. Gone when dropped.
struct McpFile(PathBuf);

impl McpFile {
    fn new(servers: &serde_json::Map<String, Value>) -> std::io::Result<Self> {
        let file = Self(std::env::temp_dir().join(format!("moe-mcp-{}.json", uuid4())));
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        o.open(&file.0)?.write_all(json!({"mcpServers": servers}).to_string().as_bytes())?;
        Ok(file)
    }
}

impl Drop for McpFile {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.0) {
            tracing::warn!(error = %e, file = %self.0.display(), "the file of the MCPs stayed");
        }
    }
}

/// The arguments `claude` starts with: the stream-json protocol, Moe's MCPs, the lean flags and the user's choices.
fn claude_args(mcp: Option<&Path>, choice: &Choice, guard_exe: Option<&Path>) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        // Claude Code predicts the next user prompt after each turn (a `prompt_suggestion` message).
        "--prompt-suggestions",
        "true",
        "--permission-prompt-tool",
        "stdio",
        // Lets a later set_permission_mode bypassPermissions through (Claude Desktop passes it too).
        "--allow-dangerously-skip-permissions",
        // Echoes each user message (with our uuid) when the CLI takes it in: how a steer is known to have joined.
        "--replay-user-messages",
    ]
    .map(String::from)
    .to_vec();
    // The signature setting (card #496): none, custom text, or (agent default) nothing passed.
    // Card #824: with run_task on, a `PreToolUse` hook on Bash refuses a declared task run directly, in every permission mode.
    let settings = attribution_settings(&choice.attribution);
    let settings = match guard_exe {
        Some(exe) => Some(moe_core::tasks::load::claude_hook_settings(exe, settings.as_deref())),
        None => settings,
    };
    if let Some(settings) = settings {
        args.extend(["--settings".into(), settings]);
    }
    if let Some(file) = mcp {
        args.extend(["--mcp-config".into(), file.display().to_string()]);
    }
    if choice.script {
        // No tool of Claude's own; the only server is the adapter itself.
        args.extend(["--tools", ""].map(String::from));
    }
    if choice.script || choice.lean {
        args.push("--strict-mcp-config".into());
    }
    if choice.lean {
        // Lean agent (ADR 0037): only the MCPs above, no skills/commands, and no user-level settings (plugins, hooks).
        args.extend(["--disable-slash-commands", "--setting-sources", "project,local"].map(String::from));
    }
    if let Some(m) = &choice.model {
        args.extend(["--model".into(), m.clone()]);
    }
    if let Some(e) = &choice.effort {
        args.extend(["--effort".into(), e.clone()]);
    }
    if let Some(m) = &choice.permission_mode {
        args.extend(["--permission-mode".into(), m.clone()]);
    }
    if let Some(r) = &choice.resume {
        tracing::info!(session = %r, "resuming claude session");
        args.extend(["--resume".into(), r.clone()]);
    }
    // Without this, -p sends no thinking text at all (Claude Desktop passes it too).
    let thinking = choice.thinking.as_deref().filter(|t| matches!(*t, "summarized" | "highlights" | "omitted")).unwrap_or("summarized");
    args.extend(["--thinking-display".into(), thinking.into()]);
    args
}

impl Claude {
    pub fn start(acp: Acp, sid: String, cwd: &Path, mcp: &[(String, String, Vec<String>, Vec<(String, String)>)], choice: &Choice) -> Result<Arc<Self>> {
        let bin = moe_acp::which("claude").ok_or(AdapterError::NotFound("claude"))?;
        let servers: serde_json::Map<String, Value> = mcp
            .iter()
            .map(|(name, cmd, args, env)| {
                // env arrives as (name, value) pairs; the CLI wants an object of strings.
                let env: serde_json::Map<String, Value> = env.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
                (name.clone(), json!({"command": cmd, "args": args, "env": env}))
            })
            .collect();
        let mut servers = servers;
        let user = claude_json(std::env::var_os("CLAUDE_CONFIG_DIR"));
        others(&mut servers, choice, cwd, &user, &script::settings());
        let mut reached: Vec<_> = mcp.iter().map(|m| (m.clone(), true)).collect();
        if choice.script {
            reached.extend(servers.iter().filter(|(name, _)| !mcp.iter().any(|m| m.0 == **name)).filter_map(script::entry).map(|e| (e, false)));
            // The servers are the script's: Claude sees only the one the adapter is.
            servers = serde_json::Map::from_iter([(script::SERVER.to_string(), json!({"type": "sdk", "name": script::SERVER}))]);
        }
        let guard = moe_core::tasks::load::guard_on();
        let guard_exe = if guard { std::env::current_exe().ok() } else { None };
        let mut mcp_file = if servers.is_empty() { None } else { Some(McpFile::new(&servers)?) };
        let mut cmd = Command::new(&bin);
        cmd.args(claude_args(mcp_file.as_ref().map(|f| f.0.as_path()), choice, guard_exe.as_deref())).current_dir(cwd).env("PATH", moe_acp::search_path()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        moe_acp::configure_background_command(&mut cmd);
        let mut child = cmd.spawn()?;
        tracing::info!(bin = %bin.display(), cwd = %cwd.display(), mcp = servers.len(), "claude started");
        let stdin = child.stdin.take().ok_or(AdapterError::Backend("claude has no stdin".into()))?;
        let stdout = child.stdout.take().ok_or(AdapterError::Backend("claude has no stdout".into()))?;
        let mode = Arc::new(Mutex::new(choice.permission_mode.clone()));
        let always = Arc::new(Mutex::new(HashSet::new()));
        let script = choice.script.then(|| {
            let (up, ask) = ((acp.clone(), sid.clone()), (acp.clone(), sid.clone()));
            let scripts = Scripts::new(moe_acp::AgentKind::Claude, cwd, reached, guard, mode.clone(), always.clone(), Box::new(move |u| up.0.update(&up.1, u)), Box::new(move |call, options, then| ask.0.ask_permission(&ask.1, call, options, then)));
            if choice.talks {
                scripts.talk();
            }
            if choice.commits {
                scripts.commits();
            }
            scripts.hold(choice.contract.clone());
            scripts
        });
        let me = Arc::new(Claude { script, mode, model: Mutex::new(choice.model.clone()), stdin: Mutex::new(stdin), order: Mutex::new(()), child: Mutex::new(child), turn: Arc::new(Mutex::new(Turn { done: None, cancelled: false, steers: HashMap::new(), changes: HashMap::new(), fg_bash: HashSet::new(), result: None })) });

        let weak = Arc::downgrade(&me);
        let turn_end = me.turn.clone();
        let mut st = Translate { acp, sid, cwd: cwd.to_path_buf(), guard, always, streamed_text: false, streamed_thinking: false, subagents: HashMap::new(), last_ctx_used: 0, compacted: false, cache_ttl_secs: None };
        crate::read_lines(
            stdout,
            move |v| {
                // Claude read it before it says anything.
                mcp_file.take();
                let Some(me) = weak.upgrade() else { return };
                st.on(&me, &v);
            },
            move || {
                tracing::warn!("claude exited");
                end_turn(&turn_end);
            },
        );
        ask_ui(&me.stdin);
        ask_status(&me.stdin);
        ask_commands(&me.stdin);
        Ok(me)
    }
}

impl Backend for Claude {
    fn hold(&self, contract: Option<moe_core::contract::Contract>) -> bool {
        self.script.as_ref().map(|s| s.hold(contract)).is_some()
    }

    fn prompt(&self, blocks: &[Value], choice: &Choice, done: Done) {
        // Switching model mid-session goes through the SDK control protocol.
        if let Some(m) = &choice.model
            && self.model.lock().unwrap().as_ref() != Some(m)
        {
            tracing::info!(model = %m, "claude set_model");
            write_line(&self.stdin, &json!({"type": "control_request", "request_id": format!("moe-model-{m}"), "request": {"subtype": "set_model", "model": m}}));
            *self.model.lock().unwrap() = Some(m.clone());
        }
        if let Some(m) = &choice.permission_mode
            && self.mode.lock().unwrap().as_ref() != Some(m)
        {
            tracing::info!(mode = %m, "claude set_permission_mode");
            write_line(&self.stdin, &json!({"type": "control_request", "request_id": format!("moe-mode-{m}"), "request": {"subtype": "set_permission_mode", "mode": m}}));
            *self.mode.lock().unwrap() = Some(m.clone());
        }
        if choice.effort.is_some() {
            tracing::debug!(effort = ?choice.effort, "claude effort applies from session start only");
        }
        {
            let mut t = self.turn.lock().unwrap();
            t.done = Some(done);
            t.cancelled = false;
        }
        let written = try_write_line(&self.stdin, &json!({"type": "user", "message": {"role": "user", "content": content(blocks)}}));
        // A dead claude never answers, and the write only fails with EPIPE when nobody else holds
        // the pipe's read end (a parallel spawn can inherit it), so ask the child too (ADR 0032).
        let exited = matches!(self.child.lock().unwrap().try_wait(), Ok(Some(_)));
        if written.is_err() || exited {
            tracing::warn!(error = ?written.err(), exited, "prompt to claude failed: process is gone");
            end_turn(&self.turn);
        }
    }

    fn steer(&self, blocks: &[Value], message: Option<u64>, now: bool, reply: Done) {
        // `order` keeps this write ahead of a later cancel's; `turn` is only held for bookkeeping,
        // never across the pipe write, and `reply` runs with no lock held (it may re-enter).
        let result = {
            let _order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
            {
                let t = self.turn.lock().unwrap();
                if t.done.is_none() || t.cancelled {
                    drop(t);
                    return reply(Err("no turn running".into()));
                }
            }
            // A Bash that runs in the foreground would hold the steer until it ends: move it to the
            // background first, as Ctrl+B does (card #747). The CLI then reads the steer at once.
            if !self.turn.lock().unwrap().fg_bash.is_empty() {
                tracing::info!(priority = if now { "now" } else { "next" }, "steer while a Bash runs: moving it to the background");
                write_line(&self.stdin, &background_request());
            }
            // A script would hold it too. A notice of Moe waits: most of them are of what the script itself follows.
            if let Some(s) = self.script.as_ref().filter(|_| !blocks.first().is_some_and(|b| b["text"].as_str().is_some_and(|t| t.starts_with("[moe] ")))) {
                s.let_go();
            }
            let uuid = uuid4();
            tracing::info!(%uuid, "claude steer");
            // Registered before the write so the reader thread can never see the echo first.
            self.turn.lock().unwrap().steers.insert(uuid.clone(), Steer { message, blocks: blocks.to_vec() });
            match try_write_line(&self.stdin, &steer_line(&uuid, blocks, now)) {
                Ok(()) => Ok(json!({"uuid": uuid, "pending": message.is_some()})),
                Err(e) => {
                    self.turn.lock().unwrap().steers.remove(&uuid);
                    Err(e.to_string())
                }
            }
        };
        reply(result);
    }

    fn change_steer(&self, message: u64, now: bool, reply: Done) {
        let failure = {
            let _order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
            let uuid = self.turn.lock().unwrap().steers.iter().find(|(_, s)| s.message == Some(message)).map(|(u, _)| u.clone());
            let Some(uuid) = uuid else {
                return reply(Ok(json!({"applied": false})));
            };
            let rid = format!("moe-steer-change-{}", next_id());
            // Registered before the write, like steer; undone if the write fails.
            self.turn.lock().unwrap().changes.insert(rid.clone(), (uuid.clone(), now, reply));
            match try_write_line(&self.stdin, &json!({"type": "control_request", "request_id": rid, "request": {"subtype": "cancel_async_message", "message_uuid": uuid}})) {
                Ok(()) => return,
                Err(e) => {
                    let back = self.turn.lock().unwrap().changes.remove(&rid);
                    back.map(|(_, _, reply)| (reply, e.to_string()))
                }
            }
        };
        if let Some((reply, e)) = failure {
            reply(Err(e));
        }
    }

    fn models(&self) -> Value {
        let efforts = json!(["low", "medium", "high", "xhigh", "max"]);
        // The default is whatever Claude Code is configured to use; name it like Claude does.
        let configured = configured_model();
        let current = self.model.lock().unwrap().clone().or_else(|| configured.clone()).unwrap_or_else(|| "opus".into());
        let mut list = vec![
            // Not first: a session without a model shows the first entry (composer), and that must stay the default.
            json!({"modelId": "opus", "name": pretty_model("opus"), "efforts": efforts}),
            json!({"modelId": FABLE, "name": pretty_model(FABLE), "efforts": efforts}),
            json!({"modelId": "sonnet", "name": pretty_model("sonnet"), "efforts": efforts}),
            json!({"modelId": "haiku", "name": pretty_model("haiku"), "efforts": []}),
        ];
        if !list.iter().any(|m| m["modelId"] == current.as_str()) {
            list.insert(0, json!({"modelId": current, "name": pretty_model(&current), "efforts": efforts}));
        }
        json!({"currentModelId": current, "availableModels": list})
    }

    fn ui_press(&self, plugin: &str, handle: u64) {
        tracing::info!(plugin, handle, "claude ui_press");
        write_line(&self.stdin, &json!({"type": "control_request", "request_id": format!("moe-ui-press-{}", next_id()), "request": {"subtype": "ui_press", "plugin": plugin, "handle": handle, "render": ui_target()}}));
    }

    fn cancel(&self) {
        // `order` covers only the bookkeeping and the interrupt write; every callback runs after it
        // and `turn` are released, so one that re-enters the adapter cannot deadlock.
        let (replies, finished) = {
            let _order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
            let replies: Vec<Done> = {
                let mut t = self.turn.lock().unwrap();
                t.cancelled = true;
                t.steers.clear();
                t.changes.drain().map(|(_, (_, _, reply))| reply).collect()
            };
            tracing::info!("interrupting claude");
            if let Some(s) = &self.script {
                s.stop();
            }
            // cancel_queued: unread steers go too, so no turn starts after Stop.
            write_line(&self.stdin, &json!({"type": "control_request", "request_id": format!("moe-int-{}", next_id()), "request": {"subtype": "interrupt", "cancel_queued": true}}));
            let mut t = self.turn.lock().unwrap();
            if let Some(result) = &mut t.result {
                result["stopReason"] = json!("cancelled");
            }
            (replies, t.take_finish())
        };
        for reply in replies {
            reply(Ok(json!({"applied": false})));
        }
        if let Some((done, result)) = finished {
            done(Ok(result));
        }
    }
}

impl Drop for Claude {
    fn drop(&mut self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

struct Translate {
    acp: Acp,
    sid: String,
    /// The session's folder and whether direct runs of its tasks are refused (card #824).
    cwd: std::path::PathBuf,
    guard: bool,
    /// Tools the user allowed for the whole session.
    always: Arc<Mutex<HashSet<String>>>,
    /// Text came as stream deltas this message, so the final assistant message must not repeat it.
    streamed_text: bool,
    /// Thinking arrived as deltas for this message; otherwise it comes whole in the
    /// assistant message (e.g. --thinking-display highlights) and is sent from there.
    streamed_thinking: bool,
    /// Tool calls each running subagent made, keyed by its parent call.
    subagents: HashMap<String, u32>,
    /// Context tokens of the most recent single API request (not cumulative across tool calls).
    last_ctx_used: u64,
    /// It compacted, and the summary it goes on with did not come yet.
    compacted: bool,
    /// Prompt cache TTL observed in `message.usage.cache_creation` (3600 for 1h, 300 for 5m).
    cache_ttl_secs: Option<u64>,
}

fn ctx_tokens(usage: &Value) -> u64 {
    ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"]
        .iter()
        .filter_map(|k| usage[k].as_u64())
        .sum()
}

fn cache_ttl_secs(usage: &Value) -> Option<u64> {
    let cc = usage.get("cache_creation")?;
    if cc["ephemeral_1h_input_tokens"].as_u64().unwrap_or(0) > 0 {
        Some(3600)
    } else if cc["ephemeral_5m_input_tokens"].as_u64().unwrap_or(0) > 0 {
        Some(300)
    } else {
        None
    }
}

/// `model` from ~/.claude/settings.json, if set.
fn configured_model() -> Option<String> {
    let home = moe_acp::home_dir();
    let text = std::fs::read_to_string(home.join(".claude/settings.json")).ok()?;
    serde_json::from_str::<Value>(&text).ok()?["model"].as_str().map(str::to_string)
}

/// Full id: the CLI accepts it on accounts that have Fable; the short alias is unverified.
const FABLE: &str = "claude-fable-5-2";

/// "claude-opus-5-5" → "Opus 5.5", "sonnet[1m]" → "Sonnet (1M)", "opus" → "Opus".
pub(crate) fn pretty_model(id: &str) -> String {
    let (base, ctx) = id.split_once('[').map_or((id, None), |(b, r)| (b, Some(r.trim_end_matches(']').to_uppercase())));
    let base = base.trim_start_matches("claude-");
    let mut parts = base.split('-');
    let family = parts.next().unwrap_or(base);
    let version: Vec<&str> = parts.take_while(|p| p.chars().all(|c| c.is_ascii_digit()) && p.len() <= 2).collect();
    let mut name = family.chars().next().map_or_default(|c| c.to_uppercase().collect::<String>() + &family[c.len_utf8()..]);
    // Fable is shown without its version, like the picker's other families.
    if !version.is_empty() && family != "fable" {
        name = format!("{name} {}", version.join("."));
    }
    match ctx {
        Some(c) => format!("{name} ({c})"),
        None => name,
    }
}

pub(crate) fn tool_kind(name: &str) -> &'static str {
    match name {
        "Bash" | "BashOutput" | "KillShell" | "REPL" | script::TOOL => "execute",
        "Read" | "NotebookRead" => "read",
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => "edit",
        "Grep" | "Glob" | "LS" => "search",
        "WebFetch" | "WebSearch" => "fetch",
        _ => "other",
    }
}

/// What Claude goes on with after it compacted: the first of its own words, which are the whole summary.
fn summary_after(compacted: &mut bool, v: &Value) -> Option<Value> {
    let text = v["message"]["content"].as_str().filter(|_| *compacted && v["isSynthetic"] == true)?;
    *compacted = false;
    Some(json!({"sessionUpdate": "compaction", "status": "summary", "text": text}))
}

/// The user's `.claude.json`: in `$CLAUDE_CONFIG_DIR` (a profile, ADR 0018) when set, else the home directory.
fn claude_json(config_dir: Option<std::ffi::OsString>) -> PathBuf {
    config_dir.map_or_else(moe_acp::home_dir, PathBuf::from).join(".claude.json")
}

fn mcp_servers_in(file: &Path) -> Value {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map_or(Value::Null, |v| v["mcpServers"].clone())
}

/// The servers of the person and of the project that the agent reaches besides Moe's: none when it is `alone`.
fn others(servers: &mut serde_json::Map<String, Value>, choice: &Choice, cwd: &Path, user: &Path, settings: &Path) {
    if choice.alone {
        return;
    }
    if choice.lean {
        project_mcp(servers, cwd);
        keep_user_mcp(servers, &choice.keep_mcp, user);
    } else if choice.script {
        script::connectors(servers, cwd, user, settings);
    }
}

/// `--strict-mcp-config` would also drop the project's own `.mcp.json`: put its servers back (Moe's own names win).
fn project_mcp(servers: &mut serde_json::Map<String, Value>, cwd: &Path) {
    if let Some(found) = mcp_servers_in(&cwd.join(".mcp.json")).as_object() {
        for (name, def) in found {
            servers.entry(name.clone()).or_insert_with(|| def.clone());
        }
    }
}

/// Adds the servers named in `keep` from the user's Claude config `file` to `servers`; names already there stay as they are.
fn keep_user_mcp(servers: &mut serde_json::Map<String, Value>, keep: &[String], file: &Path) {
    if keep.is_empty() {
        return;
    }
    let cfg = mcp_servers_in(file);
    for name in keep {
        if let Some(def) = cfg.get(name) {
            servers.entry(name.clone()).or_insert_with(|| def.clone());
        } else {
            tracing::warn!(server = %name, "lean agent: kept MCP not found in the user's claude config");
        }
    }
}

/// `mcp__<server>__<tool>` → (server, tool); the server may hold single underscores.
pub(crate) fn mcp_parts(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix("mcp__")?.rsplit_once("__").filter(|(s, t)| !s.is_empty() && !t.is_empty())
}

/// `display` is the CLI's `tool_use_meta[].display_name` for the call, when it sent one.
pub(crate) fn tool_title(name: &str, input: &Value, display: Option<&str>) -> String {
    let s = |k: &str| input[k].as_str().unwrap_or_default();
    match name {
        "Bash" => input["description"].as_str().map_or_else(|| s("command").to_string(), str::to_string),
        "Read" | "Edit" | "MultiEdit" | "Write" => format!("{name} {}", s("file_path")),
        "Grep" | "Glob" => format!("{name} {}", s("pattern")),
        "WebFetch" => format!("Fetch {}", s("url")),
        "WebSearch" => format!("Search {}", s("query")),
        "Task" | "Agent" => format!("Agent: {}", s("description")),
        // Code Mode: one JavaScript script per call; its description says what it does.
        "REPL" | script::TOOL => input["description"].as_str().map_or_else(|| "Script".to_string(), str::to_string),
        n if let Some((server, tool)) = mcp_parts(n) => crate::mcp_label(server, tool, display),
        n => n.to_string(),
    }
}

/// ACP tool-call content for edits: diffs from the tool input.
pub(crate) fn edit_content(name: &str, input: &Value) -> Vec<Value> {
    let path = input["file_path"].as_str().unwrap_or_default();
    match name {
        "Edit" => vec![json!({"type": "diff", "path": path, "oldText": input["old_string"], "newText": input["new_string"]})],
        "Write" => vec![json!({"type": "diff", "path": path, "oldText": null, "newText": input["content"]})],
        "MultiEdit" => input["edits"].as_array().map_or_default(|a| a.iter().map(|e| json!({"type": "diff", "path": path, "oldText": e["old_string"], "newText": e["new_string"]})).collect()),
        _ => vec![],
    }
}

/// ACP `tool_call` for the `tool_use` block `b` of the assistant message `v`. MCP calls carry their
/// server in `_meta.moe.server` and the CLI's display name (`tool_use_meta`) in the title.
pub(crate) fn tool_call(v: &Value, b: &Value) -> Value {
    let name = b["name"].as_str().unwrap_or_default();
    let input = &b["input"];
    let display = v["tool_use_meta"].as_array().and_then(|a| a.iter().find(|m| m["id"] == b["id"])).and_then(|m| m["display_name"].as_str());
    // A Code Mode script shows as its code, like a command.
    let code = matches!(name, "REPL" | script::TOOL);
    let raw = if code { json!({"command": input["code"], "description": input["description"]}) } else { input.clone() };
    let mut call = json!({
        "sessionUpdate": "tool_call", "toolCallId": b["id"], "title": tool_title(name, input, display), "kind": tool_kind(name),
        "status": "in_progress", "rawInput": raw, "content": edit_content(name, input),
    });
    if code {
        call["_meta"] = json!({"moe": {"tool": "script"}});
    } else if let Some((server, tool)) = mcp_parts(name) {
        call["_meta"] = json!({"moe": {"server": server.replace('_', " "), "tool": tool}});
    }
    call
}

/// The options of a question, which is answered and never only allowed.
pub(crate) fn ask_options() -> Value {
    json!([{"optionId": "allow", "name": "Answer", "kind": "allow_once"}, {"optionId": "reject", "name": "Skip", "kind": "reject_once"}])
}

/// Claude Desktop's task status (events.js `F`): killed/cancelled stop, blocked fails, the rest completes.
fn task_status(s: &str) -> &'static str {
    match s {
        "running" => "running",
        "failed" | "blocked" => "failed",
        "stopped" | "killed" | "cancelled" => "stopped",
        _ => "completed",
    }
}

/// A background-task `system` message → Moe's `_meta.moe` (`task`, or `tasks` for the live
/// list). None for anything else and for what Claude Desktop hides: spawned sessions,
/// ambient and `skip_transcript` tasks.
fn task_meta(v: &Value, at: u64) -> Option<Value> {
    let sub = v["subtype"].as_str()?;
    if sub == "background_tasks_changed" {
        let live: Vec<Value> = v["tasks"]
            .as_array()?
            .iter()
            .filter(|t| t["ambient"] != true && t["task_type"] != "spawned_session")
            .map(|t| json!({"id": t["task_id"], "kind": t["task_type"], "title": t["description"], "parent": t["parent_task_id"]}))
            .collect();
        return Some(json!({"tasks": live, "at": at}));
    }
    let event = match sub {
        "task_started" => "started",
        "task_progress" => "progress",
        "task_notification" => "done",
        "task_updated" => "updated",
        _ => return None,
    };
    if v["task_type"] == "spawned_session" || v["ambient"] == true || v["skip_transcript"] == true {
        return None;
    }
    let mut t = json!({"event": event, "id": v["task_id"].as_str()?});
    let status = if event == "updated" { &v["patch"]["status"] } else { &v["status"] };
    for (k, x) in [("kind", &v["task_type"]), ("title", &v["description"]), ("parent", &v["parent_task_id"]), ("summary", &v["summary"]), ("outputFile", &v["output_file"]), ("durationMs", &v["usage"]["duration_ms"])] {
        if !x.is_null() {
            t[k] = x.clone();
        }
    }
    if let Some(s) = status.as_str() {
        t["status"] = json!(task_status(s));
    }
    if event == "updated" && v["patch"]["is_backgrounded"] == true {
        t["backgrounded"] = json!(true);
    }
    Some(json!({"task": t, "at": at}))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Tool result content (string or blocks) → ACP tool content.
pub(crate) fn result_content(c: &Value) -> Vec<Value> {
    match c {
        Value::String(s) => vec![json!({"type": "content", "content": {"type": "text", "text": s}})],
        Value::Array(a) => a
            .iter()
            .filter_map(|b| match b["type"].as_str() {
                Some("text") => Some(json!({"type": "content", "content": {"type": "text", "text": b["text"]}})),
                // A server's own picture has no `source`.
                Some("image") if b["source"].is_null() => Some(json!({"type": "content", "content": {"type": "image", "mimeType": b["mimeType"], "data": b["data"]}})),
                Some("image") => Some(json!({"type": "content", "content": {"type": "image", "mimeType": b["source"]["media_type"], "data": b["source"]["data"]}})),
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}

/// ACP `tool_call_update` of a call that ended.
pub(crate) fn tool_result(id: &Value, failed: bool, said: &Value) -> Value {
    let mut u = json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": if failed { "failed" } else { "completed" }});
    let content = result_content(said);
    // Keep the diff the call showed; only add output for non-edits.
    if !content.is_empty() {
        u["rawOutput"] = json!({"output": content.iter().filter_map(|c| c["content"]["text"].as_str()).collect::<Vec<_>>().join("\n")});
        if content.iter().any(|c| c["content"]["type"] == "image") || failed {
            u["content"] = json!(content);
        }
    }
    u
}

/// Extracts a short, single-line summary of a subagent tool call's input (path, command, query…).
fn subagent_tool_detail(input: &Value) -> Option<String> {
    let raw = input["file_path"]
        .as_str()
        .or_else(|| input["path"].as_str())
        .or_else(|| input["command"].as_str())
        .or_else(|| input["pattern"].as_str())
        .or_else(|| input["query"].as_str())
        .or_else(|| input["description"].as_str())
        .or_else(|| input["url"].as_str())?;
    let line = raw.lines().find(|l| !l.trim().is_empty())?.trim();
    if line.is_empty() {
        return None;
    }
    let truncated = if line.chars().count() > 80 {
        format!("{}…", line.chars().take(79).collect::<String>())
    } else {
        line.to_string()
    };
    Some(truncated)
}

/// A subagent's message (one with `parent_tool_use_id`) stays out of the main conversation, as in
/// Claude Desktop: `None` for the main agent's own messages, otherwise only the updates that record
/// the subagent's tool calls and completions on its parent Agent row ("Read · 4" + full step list).
fn subagent_updates(counts: &mut HashMap<String, u32>, v: &Value) -> Option<Vec<Value>> {
    let parent = v["parent_tool_use_id"].as_str()?;
    if !matches!(v["type"].as_str(), Some("assistant" | "user" | "stream_event")) {
        return None;
    }
    let mut out = vec![];
    if v["type"] == "assistant" {
        for b in v["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use") {
            let name = b["name"].as_str().unwrap_or_default();
            let latest = mcp_parts(name).map_or_else(|| name.to_string(), |(server, tool)| crate::mcp_label(server, tool, None));
            let call_id = b["id"].as_str().unwrap_or_default();
            let detail = subagent_tool_detail(&b["input"]);
            let n = counts.entry(parent.to_string()).or_default();
            *n += 1;
            out.push(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": parent,
                "_meta": {"moe": {"subagent": {
                    "latest": latest,
                    "count": *n,
                    "call": {"id": call_id, "name": latest, "detail": detail}
                }}}
            }));
        }
    } else if v["type"] == "user" {
        for b in v["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
            if let Some(call_id) = b["tool_use_id"].as_str() {
                let failed = b["is_error"] == true;
                out.push(json!({
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": parent,
                    "_meta": {"moe": {"subagent": {
                        "result": {"id": call_id, "failed": failed}
                    }}}
                }));
            }
        }
    }
    Some(out)
}

impl Translate {
    fn up(&self, u: Value) {
        self.acp.update(&self.sid, u);
    }

    fn record_usage(&mut self, usage: &Value) {
        let n = ctx_tokens(usage);
        if n > 0 {
            self.last_ctx_used = n;
        }
        if let Some(ttl) = cache_ttl_secs(usage)
            && self.cache_ttl_secs != Some(ttl)
        {
            self.cache_ttl_secs = Some(ttl);
            self.up(json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"cacheTtlSecs": ttl}}}));
        }
    }

    fn on(&mut self, me: &Arc<Claude>, v: &Value) {
        if let Some(ups) = subagent_updates(&mut self.subagents, v) {
            for u in ups {
                self.up(u);
            }
            return;
        }
        if v["type"] == "system" {
            me.turn.lock().unwrap().track_shell(v);
        }
        match v["type"].as_str().unwrap_or_default() {
            "system" if v["subtype"] == "init" => {
                let cmds: Vec<Value> = v["slash_commands"].as_array().map_or_default(|a| a.iter().filter_map(Value::as_str).map(|c| json!({"name": c, "description": ""})).collect());
                tracing::info!(model = %v["model"], commands = cmds.len(), "claude session init");
                self.up(json!({"sessionUpdate": "available_commands_update", "availableCommands": cmds}));
                if let Some(id) = v["session_id"].as_str() {
                    self.acp.resume_token(&self.sid, id);
                }
            }
            "system" if v["subtype"] == "status" && v["status"] == "compacting" => {
                tracing::info!("claude compacting the conversation");
                self.up(json!({"sessionUpdate": "compaction", "status": "in_progress"}));
            }
            "system" if v["subtype"] == "compact_boundary" => {
                let m = &v["compact_metadata"];
                self.last_ctx_used = 0;
                self.compacted = true;
                tracing::info!(trigger = %m["trigger"], pre = %m["pre_tokens"], post = %m["post_tokens"], "claude compacted the conversation");
                self.up(json!({"sessionUpdate": "compaction", "status": "completed", "preTokens": m["pre_tokens"], "postTokens": m["post_tokens"]}));
            }
            "prompt_suggestion" => {
                if let Some(s) = v["suggestion"].as_str() {
                    self.up(json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"suggestion": s}}}));
                }
            }
            "rate_limit_event" if v["rate_limit_info"].is_object() => {
                self.up(json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"rateLimit": v["rate_limit_info"]}}}));
            }
            "stream_event" => {
                let e = &v["event"];
                match (e["type"].as_str(), e["delta"]["type"].as_str()) {
                    (Some("message_start"), _) => {
                        self.streamed_text = false;
                        self.streamed_thinking = false;
                        self.record_usage(&e["message"]["usage"]);
                    }
                    (Some("content_block_delta"), Some("text_delta")) => {
                        if let Some(t) = e["delta"]["text"].as_str().filter(|t| !t.is_empty()) {
                            self.streamed_text = true;
                            self.up(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}}));
                        }
                    }
                    (Some("content_block_delta"), Some("thinking_delta")) => {
                        if let Some(t) = e["delta"]["thinking"].as_str().filter(|t| !t.is_empty()) {
                            self.streamed_thinking = true;
                            // `at` stamps the chunk so the reasoning time is the same wherever the transcript is folded (card #675).
                            self.up(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": t}, "_meta": {"moe": {"at": now_ms()}}}));
                        }
                    }
                    _ => {}
                }
            }
            "assistant" => {
                self.record_usage(&v["message"]["usage"]);
                for b in v["message"]["content"].as_array().into_iter().flatten() {
                    match b["type"].as_str() {
                        Some("text") if !self.streamed_text => self.up(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": b["text"]}})),
                        Some("thinking") if !self.streamed_thinking && b["thinking"].as_str().is_some_and(|t| !t.trim().is_empty()) => {
                            self.up(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": b["thinking"]}}));
                        }
                        Some("tool_use") => {
                            let name = b["name"].as_str().unwrap_or_default();
                            let input = &b["input"];
                            if name == "TodoWrite" {
                                let entries: Vec<Value> = input["todos"].as_array().into_iter().flatten().map(|t| json!({"content": t["content"], "priority": "medium", "status": t["status"]})).collect();
                                self.up(json!({"sessionUpdate": "plan", "entries": entries}));
                                continue;
                            }
                            self.up(tool_call(v, b));
                        }
                        _ => {}
                    }
                }
            }
            "user" => {
                if let Some(u) = summary_after(&mut self.compacted, v) {
                    self.up(u);
                }
                // A plugin's message (a heads up's "Chat in main session") starts its own turn
                // without a prompt of Moe's: show it, and show the turn as running.
                if let Some(ups) = plugin_message(v) {
                    tracing::info!(plugin = %v["origin"]["name"], "claude runs a plugin's message");
                    ups.into_iter().for_each(|u| self.up(u));
                }
                if let Some(u) = v["uuid"].as_str() {
                    let mut t = me.turn.lock().unwrap();
                    if let Some(steer) = t.steers.remove(u) {
                        t.result = None; // A late steer started another turn; wait for its result.
                        tracing::info!(uuid = u, "claude took the steer in");
                        if let Some(message) = steer.message {
                            self.up(json!({"sessionUpdate": "_moe_steer_taken", "messageId": message}));
                        }
                    }
                }
                for b in v["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
                    self.up(tool_result(&b["tool_use_id"], b["is_error"] == true, &b["content"]));
                }
            }
            "result" => {
                // `result.usage` sums every API call in the turn (many tool calls can exceed the
                // context window!). Use the last single-request usage when available.
                let used = if self.last_ctx_used > 0 { self.last_ctx_used } else { ctx_tokens(&v["usage"]) };
                let size = v["modelUsage"].as_object().and_then(|m| m.values().find_map(|x| x["contextWindow"].as_u64())).unwrap_or(200_000);
                let mut u = json!({"sessionUpdate": "usage_update", "used": used, "size": size});
                if let Some(c) = v["total_cost_usd"].as_f64() {
                    u["cost"] = json!({"amount": c, "currency": "USD"});
                }
                self.up(u);
                let (input, output) = (v["usage"]["input_tokens"].as_u64().unwrap_or(0), v["usage"]["output_tokens"].as_u64().unwrap_or(0));
                let mut t = me.turn.lock().unwrap();
                let stop = if t.cancelled {
                    "cancelled"
                } else {
                    match v["subtype"].as_str() {
                        Some("error_max_turns") => "max_turn_requests",
                        _ => "end_turn",
                    }
                };
                tracing::info!(subtype = %v["subtype"], stop, cost = %v["total_cost_usd"], "claude turn ended");
                if v["is_error"] == true && stop == "end_turn" && let Some(msg) = v["result"].as_str() {
                    self.up(json!({"sessionUpdate": "error", "message": msg}));
                }
                let mut result = json!({"stopReason": stop, "usage": {"inputTokens": input, "outputTokens": output, "totalTokens": input + output}});
                if v["is_error"] == true && stop == "end_turn" {
                    // What Moe needs to tell a cut turn (sleep, network, 5xx) from a real answer (card #458).
                    result["_meta"]["moe"]["turnError"] = turn_error(v);
                }
                t.result = Some(result);
                if !t.steers.is_empty() {
                    // The CLI runs the late steer next; the prompt ends with that turn.
                    tracing::info!(pending = t.steers.len(), "turn ended before a steer was read; waiting for its turn");
                    // Its echo only comes when that turn begins, up to half a minute later: Moe shows it as
                    // taken now. One the person is changing is left alone: it may still be withdrawn.
                    let Turn { steers, changes, .. } = &mut *t;
                    let mut taken: Vec<u64> = steers.iter_mut().filter(|(uuid, _)| !changes.values().any(|(u, ..)| u == *uuid)).filter_map(|(_, s)| s.message.take()).collect();
                    taken.sort_unstable();
                    for message in taken {
                        self.up(json!({"sessionUpdate": "_moe_steer_taken", "messageId": message}));
                    }
                }
                // Callbacks and pipe writes run after the guard drops (they may re-enter the adapter).
                let finished = t.take_finish();
                let pending_steer = !t.steers.is_empty();
                drop(t);
                if let Some((done, result)) = finished {
                    done(Ok(result));
                } else if !pending_steer {
                    // No prompt of Moe's: the end of work a background task woke.
                    self.up(json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"awake": false, "at": now_ms()}}}));
                }
                ask_ui(&me.stdin);
                ask_status(&me.stdin);
            }
            "control_request" => self.control(me, v),
            "system" if v["subtype"] == "ui_invalidate" => ask_ui(&me.stdin),
            "system" if let Some(mut m) = task_meta(v, now_ms()) => {
                // A task that ends with no prompt running wakes the CLI into a turn of its own
                // (card #28): shown as working until that turn's prompt-less `result`.
                if m["task"]["event"] == "done" && m["task"]["status"] != "running" && me.turn.lock().unwrap().done.is_none() {
                    tracing::info!(task = %m["task"]["id"], "background task ended between turns; claude wakes on its own");
                    m["awake"] = json!(true);
                }
                self.up(json!({"sessionUpdate": "session_info_update", "_meta": {"moe": m}}));
            }
            "control_response" => {
                let r = &v["response"];
                let rid = r["request_id"].as_str().unwrap_or_default();
                if rid.starts_with("moe-steer-change-") {
                    // `turn` is only held for bookkeeping: never across the pipe write, and
                    // `reply` / `done` run with no lock held (they may re-enter the adapter).
                    let removed = me.turn.lock().unwrap().changes.remove(rid);
                    let Some((uuid, now, reply)) = removed else { return };
                    if r["subtype"] != "success" {
                        return reply(Err(r["error"].as_str().unwrap_or("Claude refused the queue change").into()));
                    }
                    let steer = if r["response"]["cancelled"] == true { me.turn.lock().unwrap().steers.remove(&uuid) } else { None };
                    let Some(steer) = steer else { return reply(Ok(json!({"applied": false}))) };
                    let mut resend_failed = None;
                    if now {
                        let _order = me.order.lock().unwrap_or_else(PoisonError::into_inner);
                        let uuid = uuid4();
                        // Registered before the write so the turn never looks steer-free in between.
                        let blocks = steer.blocks.clone();
                        me.turn.lock().unwrap().steers.insert(uuid.clone(), steer);
                        if let Err(e) = try_write_line(&me.stdin, &steer_line(&uuid, &blocks, true)) {
                            me.turn.lock().unwrap().steers.remove(&uuid);
                            resend_failed = Some(e.to_string());
                        }
                    }
                    reply(Ok(match resend_failed {
                        Some(e) => json!({"applied": true, "resendFailed": e}),
                        None => json!({"applied": true}),
                    }));
                    let finished = me.turn.lock().unwrap().take_finish();
                    if let Some((done, result)) = finished {
                        done(Ok(result));
                    }
                    return;
                }
                if rid.starts_with("moe-cmds-") {
                    if let Some(u) = commands_update(r) {
                        tracing::info!(commands = u["availableCommands"].as_array().map_or(0, Vec::len), "claude commands with descriptions");
                        self.up(u);
                    }
                    return;
                }
                if rid.starts_with("moe-st-mcp") && r["subtype"] == "success" {
                    // Names and state only: configs carry secrets (headers, tokens).
                    let list: Vec<Value> = r["response"]["mcpServers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|m| json!({"name": m["name"], "status": m["status"], "error": m["error"]}))
                        .collect();
                    tracing::debug!(servers = list.len(), "claude mcp status");
                    self.up(json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"mcp": list}}}));
                    return;
                }
                if rid.starts_with("moe-st-ctx") && r["subtype"] == "success" {
                    let c = &r["response"];
                    let cats: Vec<Value> = c["categories"].as_array().into_iter().flatten().map(|x| json!({"name": x["name"], "tokens": x["tokens"], "kind": x["kind"]})).collect();
                    if let (Some(total), Some(max)) = (c["totalTokens"].as_u64(), c["maxTokens"].as_u64())
                        && max > 0
                    {
                        self.last_ctx_used = total;
                        self.up(json!({"sessionUpdate": "usage_update", "used": total, "size": max}));
                    }
                    self.up(json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"context": {"total": c["totalTokens"], "max": c["maxTokens"], "categories": cats}}}}));
                    return;
                }
                if !rid.starts_with("moe-ui-") {
                    return;
                }
                let press = rid.starts_with("moe-ui-press");
                let body = if press { &r["response"]["drawn"] } else { &r["response"] };
                if r["subtype"] != "success" {
                    tracing::debug!(rid, error = %r["error"], "claude ui request refused");
                } else if body["tree"].is_object() {
                    tracing::debug!(tree = %body["tree"], "plugin_ui AbovePrompt received");
                    self.up(json!({"sessionUpdate": "plugin_ui", "component": "AbovePrompt", "tree": body["tree"]}));
                } else if press {
                    // A press that drew nothing (stale handle): ask for a fresh band.
                    ask_ui(&me.stdin);
                } else {
                    self.up(json!({"sessionUpdate": "plugin_ui", "component": "AbovePrompt", "tree": null}));
                }
            }
            other => tracing::debug!(kind = other, "claude message ignored"),
        }
    }

    fn control(&mut self, me: &Arc<Claude>, v: &Value) {
        let rid = v["request_id"].clone();
        let req = &v["request"];
        if req["subtype"] == "mcp_message"
            && let Some(s) = &me.script
        {
            let weak = Arc::downgrade(me);
            return s.on(0, &req["message"], move |said| {
                if let Some(me) = weak.upgrade() {
                    write_line(&me.stdin, &json!({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": {"mcp_response": said}}}));
                }
            });
        }
        if req["subtype"] != "can_use_tool" {
            tracing::debug!(subtype = %req["subtype"], "claude control request ignored");
            write_line(&me.stdin, &json!({"type": "control_response", "response": {"subtype": "error", "request_id": rid, "error": "not supported by moe"}}));
            return;
        }
        let name = req["tool_name"].as_str().unwrap_or_default().to_string();
        let input = req["input"].clone();
        // Card #824: a declared task run directly is refused before anyone is asked (the hook does it too; this covers a Claude
        // whose hooks are off).
        if name == "Bash"
            && let Some(msg) = input["command"].as_str().and_then(|c| moe_core::tasks::load::refusal_in(&self.cwd, c, self.guard))
        {
            tracing::info!(tool = %name, "direct run of a task refused in the permission path");
            write_line(&me.stdin, &json!({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": {"behavior": "deny", "message": msg}}}));
            return;
        }
        let allow = json!({"behavior": "allow", "updatedInput": input});
        // The script itself does nothing: each of its steps asks for itself.
        if name == script::TOOL
            && let Some(s) = &me.script
        {
            s.asked(req["tool_use_id"].as_str().unwrap_or_default());
            write_line(&me.stdin, &json!({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": allow}}));
            return;
        }
        // AskUserQuestion is answered, never allowed blindly: "always" would hand Claude empty answers.
        let ask = name == "AskUserQuestion";
        // "Always allow" for the session is the app's to apply, after the persistent rules (a deny rule still wins).
        let session_always = !ask && self.always.lock().unwrap().contains(&name);
        let mut tool_call = json!({"toolCallId": req["tool_use_id"].as_str().unwrap_or(&name), "title": tool_title(&name, &input, None), "kind": tool_kind(&name), "rawInput": input});
        let options = if ask {
            tool_call["_meta"] = json!({"moe": {"questions": input["questions"]}});
            ask_options()
        } else {
            // Persistent permission rules match on the tool name (the app applies them).
            tool_call["_meta"]["moe"]["tool"] = json!(name);
            if session_always {
                tool_call["_meta"]["moe"]["sessionAlways"] = json!(true);
            }
            permission_options()
        };
        let weak = Arc::downgrade(me);
        let always = self.always.clone();
        self.acp.ask_permission(&self.sid, tool_call, options, move |choice, result| {
            let Some(me) = weak.upgrade() else { return };
            let response = match choice.as_deref() {
                Some("allow") if ask => ask_answer(&input, &result["_meta"]["moe"]["answers"]),
                Some("allow") => allow,
                Some("always") => {
                    always.lock().unwrap().insert(name.clone());
                    allow
                }
                _ => json!({"behavior": "deny", "message": "The user rejected this action in Moe."}),
            };
            tracing::info!(tool = %name, ?choice, "permission decided");
            write_line(&me.stdin, &json!({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": response}}));
        });
    }
}

/// `AskUserQuestion`'s permission answer: the input plus the user's answers, or a deny when none came.
fn ask_answer(input: &Value, answers: &Value) -> Value {
    if !answers.is_object() {
        return json!({"behavior": "deny", "message": "The user did not answer in Moe."});
    }
    let mut updated = input.clone();
    updated["answers"] = answers.clone();
    json!({"behavior": "allow", "updatedInput": updated})
}

/// A plugin's message (`origin.kind == "plugin"`) as the user bubble plus "awake"; None for other users lines.
fn plugin_message(v: &Value) -> Option<Vec<Value>> {
    if v["origin"]["kind"] != "plugin" {
        return None;
    }
    let c = &v["message"]["content"];
    let text = c.as_str().map_or_else(|| c.as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"), str::to_string);
    let name = v["origin"]["name"].as_str().unwrap_or("plugin");
    Some(vec![
        json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": plugin_text(&text)}, "_meta": {"moe": {"plugin": name}}}),
        json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"awake": true, "at": now_ms()}}}),
    ])
}

/// The plugin's own words: without Claude Code's "The X plugin sent a message:" lead and its
/// "This is how Claude Code surfaces…" footer, which are for the model, not the user.
fn plugin_text(text: &str) -> String {
    let body = text.split_once("\n\nThis is how Claude Code surfaces").map_or(text, |(b, _)| b);
    let body = match body.split_once(" plugin sent a message:") {
        Some((lead, rest)) if lead.starts_with("The ") && !lead.contains('\n') => rest,
        _ => body,
    };
    body.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_of(a: moe_acp::Attribution, lean: bool) -> Option<Value> {
        let args = claude_args(None, &Choice { lean, attribution: a, ..Choice::default() }, None);
        let at = args.iter().position(|x| x == "--settings")?;
        Some(serde_json::from_str(&args[at + 1]).unwrap())
    }

    #[test]
    fn the_signature_setting_reaches_claude_in_each_option_lean_or_not() {
        use moe_acp::Attribution;
        for lean in [false, true] {
            // Nenhuma: empty commit and PR attribution, and the older key off.
            let none = settings_of(Attribution::None, lean).expect("none passes --settings");
            assert_eq!(none, json!({"attribution": {"commit": "", "pr": ""}, "includeCoAuthoredBy": false}));
            // Padrão do agente: nothing is passed, so Claude's own behaviour stands.
            assert_eq!(settings_of(Attribution::Agent, lean), None);
            // Texto próprio: the user's two lines.
            let custom = settings_of(Attribution::Custom { commit: "Co-Authored-By: Me <me@x>".into(), pr: "feito com Moe".into() }, lean).unwrap();
            assert_eq!(custom, json!({"attribution": {"commit": "Co-Authored-By: Me <me@x>", "pr": "feito com Moe"}, "includeCoAuthoredBy": false}));
            // The lean flags are still there next to it, and the default Choice signs nothing.
            let args = claude_args(None, &Choice { lean, ..Choice::default() }, None);
            assert_eq!(args.iter().any(|a| a == "--setting-sources"), lean);
            assert!(args.iter().any(|a| a == "--settings"));
        }
    }

    #[test]
    fn the_signature_setting_travels_through_the_session_meta() {
        let meta = json!({"_meta": {"moe": {"lean": true, "attribution": moe_acp::Attribution::Custom { commit: "c".into(), pr: "p".into() }.to_meta()}}});
        let c = Choice::from_meta(&meta);
        assert_eq!(c.attribution, moe_acp::Attribution::Custom { commit: "c".into(), pr: "p".into() });
        assert!(claude_args(None, &c, None).contains(&"--settings".to_string()));
        // A caller that sends no attribution (older host, bench) gets none, not the agent's signature.
        assert_eq!(Choice::from_meta(&json!({})).attribution, moe_acp::Attribution::None);
    }

    fn scratch(name: &str, file: &str, body: &str) -> moe_tmp::TempPath {
        let d = moe_tmp::TempPath::new(&format!("moe-lean-{name}"), "");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(file), body).unwrap();
        d
    }

    /// MOE-1445: `ps` shows the arguments of a process to anybody.
    #[test]
    fn the_secrets_of_the_mcps_go_in_a_private_file_and_not_in_the_arguments() {
        let servers = json!({"moe": {"command": "moe", "env": {"MOE_TOKEN": "s3cret"}}}).as_object().unwrap().clone();
        let file = McpFile::new(&servers).unwrap();
        let path = file.0.clone();
        let args = claude_args(Some(&path), &Choice::default(), None);
        assert!(args.windows(2).any(|a| a[0] == "--mcp-config" && Path::new(&a[1]) == path) && !args.concat().contains("s3cret"));
        assert_eq!(mcp_servers_in(&path)["moe"]["env"]["MOE_TOKEN"], "s3cret");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        drop(file);
        assert!(!path.exists());
    }

    #[test]
    fn keep_user_mcp_copies_found_skips_missing_and_never_overwrites() {
        let d = scratch("keep", ".claude.json", r#"{"mcpServers": {"figcraft": {"command": "fc"}, "backboard": {"command": "user-bb"}}}"#);
        let mut servers = serde_json::Map::new();
        servers.insert("backboard".into(), json!({"command": "moe-bb"}));
        keep_user_mcp(&mut servers, &["figcraft".into(), "backboard".into(), "nope".into()], &d.join(".claude.json"));
        assert_eq!(servers["figcraft"], json!({"command": "fc"}));
        assert_eq!(servers["backboard"], json!({"command": "moe-bb"}));
        assert!(!servers.contains_key("nope"));
        // No file at all: nothing added, no panic.
        keep_user_mcp(&mut servers, &["figcraft".into()], &d.join("missing.json"));
    }

    /// MOE-1590: a member of the council reads and comments. With a server of the person's it would write where nobody asked it to.
    #[test]
    fn one_that_is_alone_gets_no_server_of_the_person_nor_of_the_project() {
        let user = scratch("alone-user", ".claude.json", r#"{"mcpServers": {"chat": {"command": "chat"}}}"#);
        let project = scratch("alone-project", ".mcp.json", r#"{"mcpServers": {"repo-db": {"command": "db"}}}"#);
        let of = |choice: Choice| {
            let mut servers = serde_json::Map::new();
            others(&mut servers, &choice, &project, &user.join(".claude.json"), &user.join("settings.json"));
            servers.keys().cloned().collect::<Vec<_>>()
        };
        assert_eq!(of(Choice { script: true, ..Choice::default() }), ["chat"], "any other reaches what the person has");
        assert_eq!(of(Choice { lean: true, ..Choice::default() }), ["repo-db"]);
        assert!(of(Choice { script: true, alone: true, ..Choice::default() }).is_empty());
        assert!(of(Choice { lean: true, alone: true, keep_mcp: vec!["chat".into()], ..Choice::default() }).is_empty());
        assert!(Choice::from_meta(&json!({"_meta": {"moe": {"alone": true}}})).alone && !Choice::from_meta(&json!({})).alone);
    }

    #[test]
    fn claude_json_follows_the_profile_config_dir() {
        assert_eq!(claude_json(Some("/p/claude-2".into())), PathBuf::from("/p/claude-2/.claude.json"));
        assert_eq!(claude_json(None), moe_acp::home_dir().join(".claude.json"));
    }

    #[test]
    fn project_mcp_json_survives_strict_config() {
        let d = scratch("proj", ".mcp.json", r#"{"mcpServers": {"repo-db": {"command": "db"}, "moe": {"command": "project-moe"}}}"#);
        let mut servers = serde_json::Map::new();
        servers.insert("moe".into(), json!({"command": "real-moe"}));
        project_mcp(&mut servers, &d);
        assert_eq!(servers["repo-db"], json!({"command": "db"}));
        assert_eq!(servers["moe"], json!({"command": "real-moe"}));
        project_mcp(&mut servers, &d.join("none")); // no .mcp.json: unchanged
        assert_eq!(servers.len(), 2);
    }

    #[test]
    fn initialize_reply_becomes_available_commands() {
        let ok = json!({"subtype": "success", "request_id": "moe-cmds-1", "response": {"commands": [{"name": "review", "description": "Review a PR", "argumentHint": "[pr]"}]}});
        let u = commands_update(&ok).unwrap();
        assert_eq!(u["sessionUpdate"], "available_commands_update");
        assert_eq!(u["availableCommands"][0], json!({"name": "review", "description": "Review a PR", "argumentHint": "[pr]"}));
        assert!(commands_update(&json!({"subtype": "error", "error": "x"})).is_none());
    }

    #[test]
    fn an_error_result_becomes_a_turn_error() {
        let sleep = json!({"type": "result", "subtype": "success", "is_error": true, "api_error_status": null, "stop_reason": null,
            "result": "API Error: Your computer went to sleep mid-response. The response above may be incomplete."});
        assert_eq!(turn_error(&sleep), json!({"message": "API Error: Your computer went to sleep mid-response. The response above may be incomplete.", "status": null, "noStopReason": false}));
        let empty = json!({"is_error": true, "stop_reason": null, "result": ""});
        assert_eq!(turn_error(&empty)["noStopReason"], true);
        let auth = json!({"is_error": true, "stop_reason": null, "result": "Invalid API key · Please run /login"});
        assert_eq!(turn_error(&auth)["noStopReason"], false);
        let overloaded = json!({"is_error": true, "api_error_status": 529, "stop_reason": "end_turn", "result": "API Error: 529 overloaded_error"});
        assert_eq!(turn_error(&overloaded), json!({"message": "API Error: 529 overloaded_error", "status": 529, "noStopReason": false}));
    }

    #[test]
    fn ask_user_question_carries_answers() {
        let input = json!({"questions": [{"question": "Q?"}]});
        let r = ask_answer(&input, &json!({"Q?": "yes"}));
        assert_eq!((r["behavior"].as_str(), r["updatedInput"]["answers"]["Q?"].as_str(), r["updatedInput"]["questions"][0]["question"].as_str()), (Some("allow"), Some("yes"), Some("Q?")));
        assert_eq!(ask_answer(&input, &Value::Null)["behavior"], "deny");
    }

    #[test]
    fn steer_is_a_next_priority_user_message() {
        let l = steer_line("u-1", &[json!({"type": "text", "text": "also this"}), json!({"type": "image", "mimeType": "image/png", "data": "AA=="})], false);
        assert_eq!(
            l,
            json!({"type": "user", "uuid": "u-1", "priority": "next", "parent_tool_use_id": null, "message": {"role": "user", "content": [
                {"type": "text", "text": "also this"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AA=="}}
            ]}})
        );
        assert_eq!(steer_line("u-2", &[], true)["priority"], "now");
        let u = uuid4();
        assert_eq!((u.len(), u.as_bytes()[14], u.split('-').count()), (36, b'4', 5));
        assert_ne!(u, uuid4());
    }

    #[test]
    fn foreground_bash_is_tracked_from_task_messages() {
        let mut t = Turn { done: None, cancelled: false, steers: HashMap::new(), changes: HashMap::new(), fg_bash: HashSet::new(), result: None };
        t.track_shell(&json!({"subtype": "task_started", "task_id": "b1", "task_type": "local_bash", "is_backgrounded": false}));
        t.track_shell(&json!({"subtype": "task_started", "task_id": "a1", "task_type": "local_agent", "is_backgrounded": false}));
        t.track_shell(&json!({"subtype": "task_started", "task_id": "b2", "task_type": "local_bash", "is_backgrounded": true}));
        assert_eq!(t.fg_bash, HashSet::from(["b1".to_string()]));
        t.track_shell(&json!({"subtype": "task_updated", "task_id": "b1", "patch": {"is_backgrounded": true}}));
        assert!(t.fg_bash.is_empty());
        t.track_shell(&json!({"subtype": "task_started", "task_id": "b3", "task_type": "local_bash"}));
        t.track_shell(&json!({"subtype": "task_notification", "task_id": "b3", "status": "completed"}));
        assert!(t.fg_bash.is_empty());
        let moved = json!({"subtype": "task_updated", "task_id": "b1", "patch": {"is_backgrounded": true}});
        assert_eq!(task_meta(&moved, 1).unwrap()["task"], json!({"event": "updated", "id": "b1", "backgrounded": true}));
    }

    #[cfg(unix)]
    fn written_lines(file: &std::path::Path, want: usize) -> Vec<Value> {
        for _ in 0..100 {
            let lines: Vec<Value> = std::fs::read_to_string(file).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
            if lines.len() >= want {
                return lines;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("fewer than {want} lines reached the fake claude");
    }

    #[cfg(unix)]
    #[test]
    fn a_steer_during_bash_asks_for_the_background_before_the_message() {
        let file = std::env::temp_dir().join(format!("moe-bgsteer-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let claude = claude_writing_to(&file);
        {
            let mut t = claude.turn.lock().unwrap();
            t.done = Some(Box::new(|_| {}));
            t.track_shell(&json!({"subtype": "task_started", "task_id": "b1", "task_type": "local_bash", "is_backgrounded": false}));
        }
        claude.steer(&[json!({"type": "text", "text": "look here"})], Some(1), false, Box::new(|r| assert!(r.is_ok())));
        let lines = written_lines(&file, 2);
        assert_eq!((lines[0]["type"].as_str(), lines[0]["request"]["subtype"].as_str()), (Some("control_request"), Some("background_tasks")));
        assert_eq!((lines[1]["type"].as_str(), lines[1]["priority"].as_str()), (Some("user"), Some("next")));
        // The task goes on after it is moved: the next steer does not ask again.
        claude.turn.lock().unwrap().track_shell(&json!({"subtype": "task_updated", "task_id": "b1", "patch": {"is_backgrounded": true}}));
        claude.steer(&[json!({"type": "text", "text": "again"})], Some(2), true, Box::new(|_| {}));
        let lines = written_lines(&file, 3);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[2]["priority"], "now");
        drop(claude);
        let _ = std::fs::remove_file(&file);
    }

    #[cfg(unix)]
    #[test]
    fn a_steer_with_no_bash_running_sends_only_the_message() {
        let file = std::env::temp_dir().join(format!("moe-nobgsteer-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let claude = claude_writing_to(&file);
        claude.turn.lock().unwrap().done = Some(Box::new(|_| {}));
        claude.steer(&[json!({"type": "text", "text": "x"})], Some(1), false, Box::new(|_| {}));
        let lines = written_lines(&file, 1);
        std::thread::sleep(std::time::Duration::from_millis(200));
        let lines2 = written_lines(&file, 1);
        assert_eq!((lines.len(), lines2.len(), lines2[0]["type"].as_str()), (1, 1, Some("user")));
        drop(claude);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn withdrawing_the_last_late_steer_releases_the_saved_result() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut t = Turn {
            done: Some(Box::new(move |r| tx.send(r).unwrap())),
            cancelled: false,
            steers: HashMap::from([("u-1".into(), Steer { message: Some(1), blocks: vec![] })]),
            changes: HashMap::new(),
            fg_bash: HashSet::new(),
            result: Some(json!({"stopReason": "end_turn"})),
        };
        assert!(!t.finish(), "a late steer can start another turn");
        t.steers.remove("u-1");
        assert!(t.finish(), "when withdrawn, the original turn can finish");
        assert_eq!(rx.recv().unwrap().unwrap()["stopReason"], "end_turn");
        assert!(!t.finish());
    }

    #[test]
    fn a_prompt_to_a_dead_claude_fails_instead_of_hanging() {
        #[cfg(unix)]
        let mut child = Command::new("/bin/sh").args(["-c", "exit 0"]).stdin(Stdio::piped()).spawn().unwrap();
        #[cfg(windows)]
        let mut child = Command::new("cmd.exe").args(["/C", "exit 0"]).stdin(Stdio::piped()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        child.wait().unwrap();
        let claude = Claude { script: None, mode: Arc::default(), model: Mutex::new(None), stdin: Mutex::new(stdin), order: Mutex::new(()), child: Mutex::new(child), turn: Arc::new(Mutex::new(Turn { done: None, cancelled: false, steers: HashMap::new(), changes: HashMap::new(), fg_bash: HashSet::new(), result: None })) };
        let (tx, rx) = std::sync::mpsc::channel();
        claude.prompt(&[json!({"type": "text", "text": "hi"})], &Choice::default(), Box::new(move |r| tx.send(r).unwrap()));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap_err(), "claude exited");
    }

    #[cfg(unix)]
    fn claude_writing_to(file: &std::path::Path) -> Claude {
        let mut child = Command::new("/bin/sh").args(["-c", "cat >\"$0\"", file.to_str().unwrap()]).stdin(Stdio::piped()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        Claude { script: None, mode: Arc::default(), model: Mutex::new(None), stdin: Mutex::new(stdin), order: Mutex::new(()), child: Mutex::new(child), turn: Arc::new(Mutex::new(Turn { done: None, cancelled: false, steers: HashMap::new(), changes: HashMap::new(), fg_bash: HashSet::new(), result: None })) }
    }

    /// A fake project (proj-a) that declares `test_This`.
    fn tasks_project(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moe-adapter-tasks-{name}-{}", std::process::id())).join("proj-a");
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::write(d.join(".moe/tasks.toml"), "[[task]]\nname = \"test_This\"\ncmd = \"cargo test ${args}\"\n").unwrap();
        d
    }

    #[cfg(unix)]
    #[test]
    fn a_direct_cargo_test_is_refused_with_the_exact_message_and_nobody_is_asked() {
        let file = std::env::temp_dir().join(format!("moe-refuse-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let me = Arc::new(claude_writing_to(&file));
        let acp = Acp::new();
        let mut st = Translate { acp: acp.clone(), sid: "s".into(), cwd: tasks_project("claude"), guard: true, always: Arc::new(Mutex::new(HashSet::new())), streamed_text: false, streamed_thinking: false, subagents: HashMap::new(), last_ctx_used: 0, compacted: false, cache_ttl_secs: None };
        let ask = |cmd: &str, id: &str| json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool", "tool_name": "Bash", "tool_use_id": id, "input": {"command": cmd}}});
        st.control(&me, &ask("FOO=1 cargo test -p x && git status", "r1"));
        let lines = written_lines(&file, 1);
        assert_eq!(lines[0]["response"]["request_id"], "r1");
        assert_eq!(lines[0]["response"]["response"], json!({"behavior": "deny", "message": "DO NOT RUN `cargo test -p x` directly anymore. Use run_task {name: \"test_This\", args: \"-p x\"}"}));
        assert!(acp.waiting.lock().unwrap().is_empty(), "refused without a permission prompt");
        // A light command, and any command when the refusal is off, go to the usual permission path.
        st.control(&me, &ask("git status", "r2"));
        assert_eq!(acp.waiting.lock().unwrap().len(), 1);
        st.guard = false;
        st.control(&me, &ask("cargo test -p x", "r3"));
        assert_eq!(acp.waiting.lock().unwrap().len(), 2);
    }

    #[test]
    fn the_bash_hook_rides_in_the_settings_merged_with_the_signature() {
        let exe = std::path::Path::new("/Applications/Moe.app/Contents/MacOS/moe");
        let a = moe_acp::Attribution::Custom { commit: "Feito com Moe".into(), pr: "Feito com Moe".into() };
        let args = claude_args(None, &Choice { attribution: a, ..Choice::default() }, Some(exe));
        let i = args.iter().position(|x| x == "--settings").expect("settings passed");
        let v: Value = serde_json::from_str(&args[i + 1]).unwrap();
        assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], "Bash");
        assert_eq!(v["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "/Applications/Moe.app/Contents/MacOS/moe task-guard");
        assert!(v.as_object().unwrap().len() > 1, "the signature setting is still there: {v}");
        let off = claude_args(None, &Choice::default(), None);
        assert!(off.iter().all(|x| !x.contains("task-guard")), "no hook while run_task is off");
    }

    #[cfg(unix)]
    #[test]
    fn the_model_list_has_fable_with_its_efforts_after_the_default() {
        let claude = claude_writing_to(std::path::Path::new("/dev/null"));
        let list = claude.models()["availableModels"].clone();
        let fable = list.as_array().unwrap().iter().find(|m| m["modelId"] == "claude-fable-5-2").expect("fable listed");
        assert_eq!(fable["name"], "Fable");
        assert_eq!(fable["efforts"], json!(["low", "medium", "high", "xhigh", "max"]));
        assert_ne!(list[0]["modelId"], "claude-fable-5-2", "the first entry is what a session without a model shows");
    }

    #[cfg(unix)]
    #[test]
    fn set_model_with_the_fable_id_reaches_claude_code_like_any_other() {
        let file = std::env::temp_dir().join(format!("moe-fable-{}.jsonl", std::process::id()));
        let claude = claude_writing_to(&file);
        claude.prompt(&[json!({"type": "text", "text": "x"})], &Choice { model: Some("claude-fable-5-2".into()), ..Default::default() }, Box::new(|_| {}));
        let mut text = String::new();
        for _ in 0..100 {
            text = std::fs::read_to_string(&file).unwrap_or_default();
            if text.contains("set_model") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        drop(claude);
        std::fs::remove_file(&file).ok();
        let line: Value = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).find(|v| v["request"]["subtype"] == "set_model").expect("a set_model control_request");
        assert_eq!((line["type"].as_str(), line["request"]["model"].as_str(), line["request_id"].as_str()), (Some("control_request"), Some("claude-fable-5-2"), Some("moe-model-claude-fable-5-2")));
    }

    #[cfg(unix)]
    #[test]
    fn a_steer_reply_that_reenters_cancel_does_not_deadlock() {
        let mut child = Command::new("/bin/sh").args(["-c", "cat >/dev/null"]).stdin(Stdio::piped()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let claude = Arc::new(Claude { script: None, mode: Arc::default(), model: Mutex::new(None), stdin: Mutex::new(stdin), order: Mutex::new(()), child: Mutex::new(child), turn: Arc::new(Mutex::new(Turn { done: Some(Box::new(|_| {})), cancelled: false, steers: HashMap::new(), changes: HashMap::new(), fg_bash: HashSet::new(), result: None })) });
        let (tx, rx) = std::sync::mpsc::channel();
        let me = claude.clone();
        std::thread::spawn(move || {
            let inner = me.clone();
            me.steer(&[json!({"type": "text", "text": "x"})], Some(1), false, Box::new(move |r| {
                inner.cancel();
                tx.send(r).unwrap();
            }));
        });
        assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).expect("steer reply re-entering cancel deadlocked").is_ok());
        assert!(claude.turn.lock().unwrap().cancelled);
    }

    #[cfg(unix)]
    #[test]
    fn a_change_steer_reply_that_reenters_cancel_does_not_deadlock() {
        let mut child = Command::new("/bin/sh").args(["-c", "cat >/dev/null"]).stdin(Stdio::piped()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let claude = Arc::new(Claude { script: None, mode: Arc::default(), model: Mutex::new(None), stdin: Mutex::new(stdin), order: Mutex::new(()), child: Mutex::new(child), turn: Arc::new(Mutex::new(Turn { done: Some(Box::new(|_| {})), cancelled: false, steers: HashMap::from([("u".into(), Steer { message: Some(1), blocks: vec![] })]), changes: HashMap::new(), fg_bash: HashSet::new(), result: None })) });
        let (tx, rx) = std::sync::mpsc::channel();
        let me = claude.clone();
        let inner = claude.clone();
        // The reader thread's answer to the cancel_async_message request, replayed by hand.
        me.turn.lock().unwrap().changes.insert("moe-steer-change-1".into(), ("u".into(), true, Box::new(move |r| {
            inner.cancel();
            tx.send(r).unwrap();
        })));
        let t = std::thread::spawn(move || {
            let acp = Acp::new();
            let mut st = Translate { acp, sid: "s".into(), cwd: std::env::temp_dir(), guard: false, always: Arc::new(Mutex::new(HashSet::new())), streamed_text: false, streamed_thinking: false, subagents: HashMap::new(), last_ctx_used: 0, compacted: false, cache_ttl_secs: None };
            st.on(&me, &json!({"type": "control_response", "response": {"subtype": "success", "request_id": "moe-steer-change-1", "response": {"cancelled": true}}}));
        });
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(10)).expect("change_steer reply re-entering cancel deadlocked").unwrap()["applied"], true);
        t.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_done_or_change_reply_that_reenters_cancel_from_cancel_does_not_deadlock() {
        let mut child = Command::new("/bin/sh").args(["-c", "cat >/dev/null"]).stdin(Stdio::piped()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (tx2, rx2) = std::sync::mpsc::channel();
        let claude = Arc::new_cyclic(|weak: &std::sync::Weak<Claude>| {
            let (w1, w2) = (weak.clone(), weak.clone());
            let mut t = Turn { done: Some(Box::new(move |r| {
                // Runs inside the outer cancel's tail: re-enter cancel and steer.
                if let Some(c) = w1.upgrade() {
                    c.cancel();
                }
                tx.send(r).unwrap();
            })), cancelled: false, steers: HashMap::new(), changes: HashMap::new(), fg_bash: HashSet::new(), result: Some(json!({"stopReason": "end_turn"})) };
            t.changes.insert("r".into(), ("u".into(), false, Box::new(move |r| {
                if let Some(c) = w2.upgrade() {
                    c.change_steer(1, false, Box::new(|_| {}));
                }
                tx2.send(r).unwrap();
            })));
            Claude { script: None, mode: Arc::default(), model: Mutex::new(None), stdin: Mutex::new(stdin), order: Mutex::new(()), child: Mutex::new(child), turn: Arc::new(Mutex::new(t)) }
        });
        let c = claude.clone();
        std::thread::spawn(move || c.cancel());
        assert_eq!(rx2.recv_timeout(std::time::Duration::from_secs(10)).expect("change reply re-entering the adapter deadlocked").unwrap()["applied"], false);
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(10)).expect("done re-entering cancel deadlocked").unwrap()["stopReason"], "cancelled");
    }

    #[cfg(unix)]
    #[test]
    fn a_message_the_turn_ended_before_is_taken_at_once_and_only_once() {
        let file = std::env::temp_dir().join(format!("moe-late-steer-{}.jsonl", std::process::id()));
        let claude = Arc::new(claude_writing_to(&file));
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let mut t = claude.turn.lock().unwrap();
            t.done = Some(Box::new(move |r| tx.send(r).unwrap()));
            for (uuid, message) in [("late", 1), ("being-changed", 2)] {
                t.steers.insert(uuid.into(), Steer { message: Some(message), blocks: vec![] });
            }
            t.changes.insert("r".into(), ("being-changed".into(), false, Box::new(|_| {})));
        }
        let left = |uuid: &str| claude.turn.lock().unwrap().steers.get(uuid).map(|s| s.message);
        let mut st = Translate { acp: Acp::new(), sid: "s".into(), cwd: std::env::temp_dir(), guard: false, always: Arc::new(Mutex::new(HashSet::new())), streamed_text: false, streamed_thinking: false, subagents: HashMap::new(), last_ctx_used: 0, compacted: false, cache_ttl_secs: None };
        let result = json!({"type": "result", "subtype": "success", "usage": {}});
        st.on(&claude, &result);
        assert_eq!(left("late"), Some(None), "told to Moe, and still waited for");
        assert_eq!(left("being-changed"), Some(Some(2)), "it can still be withdrawn");
        assert!(rx.try_recv().is_err(), "the prompt ends with the turn of the late message");
        for uuid in ["late", "being-changed"] {
            st.on(&claude, &json!({"type": "user", "uuid": uuid, "message": {"content": []}}));
            assert_eq!(left(uuid), None);
        }
        st.on(&claude, &result);
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap()["stopReason"], "end_turn");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn claude_exiting_answers_a_pending_change_steer() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut t = Turn { done: None, cancelled: false, steers: HashMap::from([("u".into(), Steer { message: Some(1), blocks: vec![] })]), changes: HashMap::new(), fg_bash: HashSet::new(), result: None };
        t.changes.insert("r".into(), ("u".into(), true, Box::new(move |r| tx.send(r).unwrap())));
        t.ended();
        assert_eq!(rx.recv().unwrap().unwrap()["applied"], false);
        assert!(t.steers.is_empty() && t.changes.is_empty());
    }

    /// As Claude Code 2 sends it (seen on 2026-12-26): the end of the compaction, then the summary as words of its own.
    #[test]
    fn the_first_words_of_its_own_after_a_compaction_are_the_summary() {
        let words = |own: bool, text: Value| json!({"type": "user", "isSynthetic": own, "message": {"role": "user", "content": text}});
        let mut compacted = false;
        assert_eq!(summary_after(&mut compacted, &words(true, json!("This session is being continued"))), None, "no compaction before it");
        compacted = true;
        assert_eq!(summary_after(&mut compacted, &words(false, json!("what the person said"))), None);
        assert_eq!(summary_after(&mut compacted, &words(true, json!([{"type": "tool_result"}]))), None);
        let told = summary_after(&mut compacted, &words(true, json!("This session is being continued"))).unwrap();
        assert_eq!((told["status"].as_str(), told["text"].as_str()), (Some("summary"), Some("This session is being continued")));
        assert_eq!(summary_after(&mut compacted, &words(true, json!("more"))), None, "once");
    }

    #[test]
    fn reads_background_task_events() {
        let started = json!({"type": "system", "subtype": "task_started", "task_id": "b1", "tool_use_id": "tu", "description": "npm test", "task_type": "local_bash", "uuid": "u", "session_id": "s"});
        assert_eq!(task_meta(&started, 7), Some(json!({"at": 7, "task": {"event": "started", "id": "b1", "kind": "local_bash", "title": "npm test"}})));
        let progress = json!({"type": "system", "subtype": "task_progress", "task_id": "a1", "description": "Explore", "usage": {"total_tokens": 9, "tool_uses": 2, "duration_ms": 1500}, "summary": "reading"});
        assert_eq!(task_meta(&progress, 8).unwrap()["task"], json!({"event": "progress", "id": "a1", "title": "Explore", "summary": "reading", "durationMs": 1500}));
        let done = json!({"type": "system", "subtype": "task_notification", "task_id": "b1", "status": "completed", "output_file": "/tmp/o", "summary": "ok"});
        assert_eq!(task_meta(&done, 9).unwrap()["task"], json!({"event": "done", "id": "b1", "status": "completed", "outputFile": "/tmp/o", "summary": "ok"}));
        let killed = json!({"type": "system", "subtype": "task_updated", "task_id": "b1", "patch": {"status": "killed"}});
        assert_eq!(task_meta(&killed, 9).unwrap()["task"], json!({"event": "updated", "id": "b1", "status": "stopped"}));
        let live = json!({"type": "system", "subtype": "background_tasks_changed", "tasks": [
            {"task_id": "w1", "task_type": "local_workflow", "description": "Review", "parent_task_id": null},
            {"task_id": "h", "task_type": "local_agent", "description": "hidden", "ambient": true},
        ]});
        assert_eq!(task_meta(&live, 10), Some(json!({"at": 10, "tasks": [{"id": "w1", "kind": "local_workflow", "title": "Review", "parent": null}]})));
        // What Claude Desktop hides, and what isn't a task event.
        for hidden in [json!({"subtype": "task_started", "task_id": "x", "task_type": "spawned_session"}), json!({"subtype": "task_notification", "task_id": "x", "ambient": true}), json!({"subtype": "task_progress", "task_id": "x", "skip_transcript": true}), json!({"subtype": "task_started"}), json!({"subtype": "init"})] {
            assert_eq!(task_meta(&hidden, 0), None, "{hidden}");
        }
        let st: Vec<&str> = ["running", "completed", "failed", "stopped", "killed", "cancelled", "blocked", "pending"].map(task_status).to_vec();
        assert_eq!(st, ["running", "completed", "failed", "stopped", "stopped", "stopped", "failed", "completed"]);
    }

    #[test]
    fn mcp_calls_read_tool_use_meta() {
        let v = json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": "mcp__backboard__list_tasks", "input": {}},
            {"type": "tool_use", "id": "t2", "name": "mcp__acme-orders__get_order", "input": {}},
        ]}, "tool_use_meta": [{"id": "t2", "display_name": "Fetch an order"}, {"id": "t1", "display_name": "List tasks"}]});
        let c = v["message"]["content"].as_array().unwrap();
        let (a, b) = (tool_call(&v, &c[0]), tool_call(&v, &c[1]));
        assert_eq!((a["title"].as_str(), a["_meta"]["moe"]["server"].as_str()), (Some("backboard: list tasks"), Some("backboard")));
        assert_eq!((b["title"].as_str(), b["_meta"]["moe"]["server"].as_str()), (Some("acme-orders: Fetch an order"), Some("acme-orders")));
        assert_eq!((a["_meta"]["moe"]["tool"].as_str(), b["_meta"]["moe"]["tool"].as_str()), (Some("list_tasks"), Some("get_order")));
        let plain = tool_call(&json!({}), &json!({"type": "tool_use", "id": "t3", "name": "Read", "input": {"file_path": "/a"}}));
        assert_eq!((plain["title"].as_str(), plain.get("_meta")), (Some("Read /a"), None));
    }

    #[test]
    fn plugin_message_shows_and_wakes() {
        let v = json!({"type": "user", "origin": {"kind": "plugin", "name": "cc-plugin-you-should-know"}, "message": {"role": "user", "content": "The plugin sent a message: Heads up"}});
        let ups = plugin_message(&v).unwrap();
        assert_eq!((ups[0]["sessionUpdate"].as_str(), ups[0]["content"]["text"].as_str()), (Some("user_message_chunk"), Some("The plugin sent a message: Heads up")));
        assert_eq!(ups[0]["_meta"]["moe"]["plugin"], "cc-plugin-you-should-know");
        let raw = "The cc-plugin-you-should-kn… plugin sent a message: Here is a note:\n\n> Heads up\n\nThis is how Claude Code surfaces a prompt a plugin submits between turns — it starts this turn in the user's place. Address the message above.";
        assert_eq!(plugin_text(raw), "Here is a note:\n\n> Heads up");
        assert_eq!(ups[1]["_meta"]["moe"]["awake"], true);
        let blocks = json!({"origin": {"kind": "plugin"}, "message": {"content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]}});
        assert_eq!(plugin_message(&blocks).unwrap()[0]["content"]["text"], "a\nb");
        assert_eq!(plugin_message(&json!({"origin": {"kind": "peer"}, "message": {"content": "x"}})), None);
        assert_eq!(plugin_message(&json!({"message": {"content": [{"type": "tool_result"}]}})), None);
    }

    #[test]
    fn subagent_messages_only_count_on_the_parent() {
        let mut counts = HashMap::new();
        let main = json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [{"type": "text", "text": "hi"}]}});
        assert_eq!(subagent_updates(&mut counts, &main), None, "the main agent's messages go through");
        let text = json!({"type": "assistant", "parent_tool_use_id": "agent-1", "message": {"content": [{"type": "text", "text": "subagent thinking out loud"}]}});
        assert_eq!(subagent_updates(&mut counts, &text), Some(vec![]), "no agent_message_chunk for subagent text");
        let delta = json!({"type": "stream_event", "parent_tool_use_id": "agent-1", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "x"}}});
        assert_eq!(subagent_updates(&mut counts, &delta), Some(vec![]));
        let result = json!({"type": "user", "parent_tool_use_id": "agent-1", "message": {"content": [{"type": "tool_result", "tool_use_id": "s1", "content": "ok"}]}});
        let res_ups = subagent_updates(&mut counts, &result).unwrap();
        assert_eq!(res_ups.len(), 1);
        assert_eq!(res_ups[0]["_meta"]["moe"]["subagent"]["result"], json!({"id": "s1", "failed": false}));
        let tools = json!({"type": "assistant", "parent_tool_use_id": "agent-1", "message": {"content": [
            {"type": "tool_use", "id": "s1", "name": "Read", "input": {}},
            {"type": "tool_use", "id": "s2", "name": "mcp__backboard__list_tasks", "input": {}},
        ]}});
        let ups = subagent_updates(&mut counts, &tools).unwrap();
        assert_eq!(ups.len(), 2);
        assert!(ups.iter().all(|u| u["sessionUpdate"] == "tool_call_update" && u["toolCallId"] == "agent-1"), "no tool_call rows of its own");
        assert_eq!((ups[1]["_meta"]["moe"]["subagent"]["latest"].as_str(), ups[1]["_meta"]["moe"]["subagent"]["count"].as_u64()), (Some("backboard: list tasks"), Some(2)));
    }

    #[test]
    fn maps_tools() {
        assert_eq!(tool_kind("Bash"), "execute");
        assert_eq!(pretty_model("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(pretty_model("sonnet[1m]"), "Sonnet (1M)");
        assert_eq!(pretty_model("opus"), "Opus");
        assert_eq!(pretty_model("claude-fable-5-2"), "Fable");
        assert_eq!(tool_title("Bash", &json!({"command": "ls", "description": "List"}), None), "List");
        assert_eq!(tool_title("mcp__backboard__add_task", &json!({}), None), "backboard: add task");
        assert_eq!(tool_title("mcp__claude_ai_Linear__list_issues", &json!({}), Some("Find issues")), "claude ai Linear: Find issues");
        assert_eq!(edit_content("Edit", &json!({"file_path": "a", "old_string": "x", "new_string": "y"}))[0]["newText"], "y");
        let c = result_content(&json!([{"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AA=="}}]));
        assert_eq!(c[0]["content"]["mimeType"], "image/png");
    }
}
