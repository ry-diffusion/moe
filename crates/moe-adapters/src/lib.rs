#![cfg_attr(test, allow(clippy::disallowed_methods))] // tests may spawn unnamed threads
//! Moe's own ACP adapters: `moe acp claude`, `moe acp codex` and `moe acp agy` speak ACP on stdio
//! and drive the installed CLIs through their native protocols, the same ones their
//! desktop apps use:
//! - Claude Code: `claude -p` with stream-json in/out and `--permission-prompt-tool stdio`
//!   (Claude Desktop / Agent SDK control protocol).
//! - Codex: `codex app-server` (JSON-RPC, threads/turns/items).
//! - Antigravity: `agy acp`, which speaks ACP already and gets Moe's script here.
//!
//! No Node, no third-party adapter packages.

mod agy;
mod claude;
mod codex;
mod rpc;
mod script;

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use moe_core::contract::Contract;
use serde_json::{Value, json};

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("unknown adapter {0} (expected claude, codex or agy)")]
    Unknown(String),
    #[error("{0} not found on PATH")]
    NotFound(&'static str),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Backend(String),
}

pub type Result<T, E = AdapterError> = std::result::Result<T, E>;

/// Called once when a prompt's turn ends: the ACP `session/prompt` result, or an error message.
pub type Done = Box<dyn FnOnce(std::result::Result<Value, String>) + Send>;

/// One running agent conversation behind an ACP session.
pub trait Backend: Send + Sync {
    /// `choice` is Moe's model/effort pick for this turn (`_meta.moe`), when it changed.
    fn prompt(&self, blocks: &[Value], choice: &Choice, done: Done);
    fn cancel(&self);
    /// One of the choices of the agent itself, by the request ACP has for it.
    fn configure(&self, _params: &Value, done: Done) {
        done(Err("this agent takes its choices with each prompt".into()));
    }
    /// Models this agent offers, as ACP `SessionModelState`-like JSON.
    fn models(&self) -> Value;
    /// A press on a plugin UI button (Claude Code mods' `press` handle).
    fn ui_press(&self, _plugin: &str, _handle: u64) {}
    /// A user message that joins the running turn (Moe's `_moe/steer`); `reply` gets an
    /// error when there is no turn to join or the agent can't steer, and the client queues it.
    fn steer(&self, _blocks: &[Value], _message: Option<u64>, _now: bool, reply: Done) {
        reply(Err("this agent can't steer a running turn".into()));
    }
    fn change_steer(&self, _message: u64, _now: bool, reply: Done) {
        reply(Err("this agent can't change a pending steer".into()));
    }
    /// What this agent may change, from its next step on (Moe's `_moe/contract`). False when nothing here holds it: it has no script.
    fn hold(&self, contract: Option<Contract>) -> bool;
}

/// Model and effort picked in Moe's composer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Claude's --thinking-display: summarized, highlights or omitted.
    pub thinking: Option<String>,
    /// Resume this agent session (Claude session id, Codex thread id).
    pub resume: Option<String>,
    /// Claude permission mode: default, acceptEdits, plan, bypassPermissions.
    pub permission_mode: Option<String>,
    /// Lean agent (ADR 0037): Claude opens with only Moe's MCPs, no skills, commands or plugins.
    pub lean: bool,
    /// MCP server names (from the user's Claude config) a lean agent keeps.
    pub keep_mcp: Vec<String>,
    /// It reaches Moe's own servers and no other: none of the person's and none of the project's (MOE-1590). One that only reads and comments
    /// would write elsewhere through them.
    pub alone: bool,
    /// What the agent may sign commits and PRs with (card #496). Absent means none, never the agent's own signature.
    pub attribution: moe_acp::Attribution,
    /// The agent works by one tool, `script` (MOE-1466, MOE-1480). Holds while it runs.
    pub script: bool,
    /// The person talks to this one while it works, so a script that waits for long does not hold it (MOE-1516).
    pub talks: bool,
    /// What it may change, when another agent made this one (MOE-1522): the script holds it.
    pub contract: Option<Contract>,
    /// It is the worker of a card, whose shell may commit under a contract (MOE-1537).
    pub commits: bool,
}

/// One that cannot be read lets nothing change.
fn contract_of(said: &Value) -> Option<Contract> {
    (!said.is_null()).then(|| serde_json::from_value(said.clone()).unwrap_or_default())
}

impl Choice {
    /// From `params._meta.moe`.
    pub fn from_meta(params: &Value) -> Self {
        let m = &params["_meta"]["moe"];
        let s = |k: &str| m[k].as_str().filter(|s| !s.is_empty() && *s != "default").map(str::to_string);
        Choice { model: s("model"), effort: s("effort"), thinking: s("thinking"), resume: s("resume"), permission_mode: s("permission_mode"), lean: m["lean"].as_bool().unwrap_or(false), keep_mcp: m["keep_mcp"].as_array().map_or_default(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()), alone: m["alone"] == true, attribution: moe_acp::Attribution::from_meta(&m["attribution"]), script: m["script"] == true, talks: m["talks"] == true, contract: contract_of(&m["contract"]), commits: m["commits"] == true }
    }
}

type Callback = Box<dyn FnOnce(Value) + Send>;

/// The ACP side: writes to the client and routes its answers to our requests.
#[derive(Clone)]
pub struct Acp {
    out: Arc<Mutex<std::io::Stdout>>,
    next: Arc<AtomicU64>,
    waiting: Arc<Mutex<HashMap<u64, Callback>>>,
}

impl Acp {
    fn new() -> Self {
        Acp { out: Arc::new(Mutex::new(std::io::stdout())), next: Arc::new(AtomicU64::new(1)), waiting: Arc::new(Mutex::new(HashMap::new())) }
    }

    fn send(&self, v: &Value) {
        let mut o = self.out.lock().unwrap();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    }

    /// Tells Moe how to resume this session after a restart.
    pub fn resume_token(&self, session: &str, token: &str) {
        self.update(session, json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"resume": token}}}));
    }

    /// `session/update` for `session`.
    pub fn update(&self, session: &str, update: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}));
    }

    /// Asks the client to pick a permission option; `cb` gets the chosen option id (None if
    /// cancelled) and the whole result (`AskUserQuestion` answers ride in its `_meta.moe.answers`).
    pub fn ask_permission(&self, session: &str, tool_call: Value, options: Value, cb: impl FnOnce(Option<String>, &Value) + Send + 'static) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.waiting.lock().unwrap().insert(
            id,
            Box::new(move |result: Value| {
                let chosen = (result["outcome"]["outcome"] == "selected").then(|| result["outcome"]["optionId"].as_str().unwrap_or_default().to_string());
                cb(chosen, &result);
            }),
        );
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {"sessionId": session, "toolCall": tool_call, "options": options}}));
    }

    fn reply(&self, id: &Value, r: std::result::Result<Value, String>) {
        match r {
            Ok(v) => self.send(&json!({"jsonrpc": "2.0", "id": id, "result": v})),
            Err(e) => self.send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": e}})),
        }
    }
}

/// Standard allow/always/reject options.
pub fn permission_options() -> Value {
    json!([
        {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
        {"optionId": "always", "name": "Always allow", "kind": "allow_always"},
        {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
    ])
}

/// ACP `McpServer` stdio entries → `(name, command, args, env)`.
pub fn mcp_entries(servers: &Value) -> Vec<(String, String, Vec<String>, Vec<(String, String)>)> {
    servers
        .as_array()
        .map_or_default(|a| {
            a.iter()
                .filter(|s| s["command"].is_string())
                .map(|s| {
                    let strs = |v: &Value| v.as_array().map_or_default(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
                    let env = s["env"].as_array().map_or_default(|a| a.iter().map(|e| (e["name"].as_str().unwrap_or_default().to_string(), e["value"].as_str().unwrap_or_default().to_string())).collect());
                    (s["name"].as_str().unwrap_or("mcp").to_string(), s["command"].as_str().unwrap_or_default().to_string(), strs(&s["args"]), env)
                })
                .collect()
        })
}

/// Runs an adapter until stdin closes.
pub fn serve(kind: &str) -> Result<()> {
    if !matches!(kind, "claude" | "codex" | "agy") {
        return Err(AdapterError::Unknown(kind.into()));
    }
    tracing::info!(kind, "adapter starting");
    let acp = Acp::new();
    let mut sessions: HashMap<String, Arc<dyn Backend>> = HashMap::new();
    let mut n = 0u64;
    for line in moe_acp::lines(std::io::stdin().lock()) {
        let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else { continue };
        let method = msg["method"].as_str().unwrap_or_default();
        let id = msg.get("id").cloned();
        let p = &msg["params"];
        match (method, id) {
            ("initialize", Some(id)) => acp.reply(&id, Ok(json!({
                "protocolVersion": 1,
                "agentCapabilities": {"loadSession": false, "promptCapabilities": {"image": true, "audio": false, "embeddedContext": true}},
                "agentInfo": {"name": format!("moe-{kind}"), "version": moe_core::version::short()},
                "authMethods": []
            }))),
            ("session/new", Some(id)) => {
                n += 1;
                let sid = format!("{kind}-{n}");
                let cwd = PathBuf::from(p["cwd"].as_str().unwrap_or("."));
                let mcp = mcp_entries(&p["mcpServers"]);
                let choice = Choice::from_meta(p);
                tracing::info!(?choice, "session/new");
                let made: Result<Arc<dyn Backend>> = match kind {
                    "claude" => claude::Claude::start(acp.clone(), sid.clone(), &cwd, &mcp, &choice).map(|b| b as Arc<dyn Backend>),
                    "agy" => agy::Agy::start(acp.clone(), sid.clone(), &cwd, &mcp, &choice).map(|b| b as Arc<dyn Backend>),
                    _ => codex::Codex::start(acp.clone(), sid.clone(), &cwd, &mcp, &choice).map(|b| b as Arc<dyn Backend>),
                };
                match made {
                    Ok(b) => {
                        let models = b.models();
                        sessions.insert(sid.clone(), b);
                        acp.reply(&id, Ok(json!({"sessionId": sid, "models": models})));
                        OPEN.store(true, Ordering::SeqCst);
                        leave();
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "backend failed to start");
                        acp.reply(&id, Err(e.to_string()));
                    }
                }
            }
            ("session/prompt", Some(id)) => {
                let sid = p["sessionId"].as_str().unwrap_or_default();
                match sessions.get(sid) {
                    Some(b) => {
                        let acp2 = acp.clone();
                        let blocks = p["prompt"].as_array().cloned().unwrap_or_default();
                        b.prompt(&blocks, &Choice::from_meta(p), Box::new(move |r| acp2.reply(&id, r)));
                    }
                    None => acp.reply(&id, Err(format!("unknown session {sid}"))),
                }
            }
            ("session/set_config_option", Some(id)) => match sessions.get(p["sessionId"].as_str().unwrap_or_default()) {
                Some(b) => {
                    let acp2 = acp.clone();
                    b.configure(p, Box::new(move |r| acp2.reply(&id, r)));
                }
                None => acp.reply(&id, Err("unknown session".into())),
            },
            // Moe extension: a message for the turn in progress.
            ("_moe/steer", Some(id)) => {
                let sid = p["sessionId"].as_str().unwrap_or_default();
                match sessions.get(sid) {
                    Some(b) => {
                        let acp2 = acp.clone();
                        let blocks = p["prompt"].as_array().cloned().unwrap_or_default();
                        b.steer(&blocks, p["messageId"].as_u64(), p["now"] == true, Box::new(move |r| acp2.reply(&id, r)));
                    }
                    None => acp.reply(&id, Err(format!("unknown session {sid}"))),
                }
            }
            ("_moe/change_steer", Some(id)) => {
                match (sessions.get(p["sessionId"].as_str().unwrap_or_default()), p["messageId"].as_u64()) {
                    (Some(b), Some(message)) => {
                        let acp2 = acp.clone();
                        b.change_steer(message, p["now"] == true, Box::new(move |r| acp2.reply(&id, r)));
                    }
                    _ => acp.reply(&id, Err("unknown session or missing messageId".into())),
                }
            }
            // Moe extension: who made this agent changed what it may change.
            ("_moe/contract", Some(id)) => {
                let held = sessions.get(p["sessionId"].as_str().unwrap_or_default()).is_some_and(|b| b.hold(contract_of(&p["contract"])));
                acp.reply(&id, if held { Ok(json!({})) } else { Err("nothing holds a contract here: unknown session, or one that has no script".into()) });
            }
            // Moe extension: a plugin band's button was pressed.
            ("_moe/ui_press", None) => {
                if let Some(b) = sessions.get(p["sessionId"].as_str().unwrap_or_default()) {
                    b.ui_press(p["plugin"].as_str().unwrap_or_default(), p["handle"].as_u64().unwrap_or_default());
                }
            }
            ("session/cancel", None) => {
                if let Some(b) = sessions.get(p["sessionId"].as_str().unwrap_or_default()) {
                    b.cancel();
                }
            }
            // Answers to our permission requests.
            ("", Some(id)) => {
                if let Some(cb) = id.as_u64().and_then(|i| acp.waiting.lock().unwrap().remove(&i)) {
                    cb(msg.get("result").cloned().unwrap_or(json!({"outcome": {"outcome": "cancelled"}})));
                }
            }
            (m, Some(id)) => acp.reply(&id, Err(format!("method not supported: {m}"))),
            (m, None) => tracing::debug!(method = m, "notification ignored"),
        }
    }
    tracing::info!(kind, "client closed stdin; adapter exiting");
    Ok(())
}

pub use moe_core::text::display_command;
pub use script::relay;

/// `@/abs/path` for a `file://` link (what Claude and Codex both resolve as a path mention); any other
/// URI is mentioned as is. Quoted when the path has a space, so the mention stays one token.
fn link_mention(uri: &str) -> String {
    let Some(rest) = uri.strip_prefix("file://") else { return format!("@{uri}") };
    let (bytes, mut path) = (rest.as_bytes(), Vec::with_capacity(rest.len()));
    let mut i = 0;
    while i < bytes.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                path.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                path.push(c);
                i += 1;
            }
        }
    }
    let path = String::from_utf8_lossy(&path);
    if path.contains(char::is_whitespace) { format!("@\"{path}\"") } else { format!("@{path}") }
}

/// Text of an ACP prompt block, for backends without rich input.
pub fn block_text(b: &Value) -> Option<String> {
    match b["type"].as_str()? {
        "text" => b["text"].as_str().map(str::to_string),
        "resource_link" => b["uri"].as_str().map(link_mention),
        "resource" => b["resource"]["text"].as_str().map(str::to_string),
        _ => None,
    }
}

/// "server: tool" for an MCP call, as Claude Desktop labels it: the server's own title for the tool
/// when it says more than the wire name, else the wire name made readable (`list_tasks` → "list tasks").
pub(crate) fn mcp_label(server: &str, tool: &str, display: Option<&str>) -> String {
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let display = display.map(|d| d.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|d| !d.is_empty() && squash(d) != squash(tool));
    let name = display.unwrap_or_else(|| humanize(tool));
    let prefix = format!("{}: ", server.split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    // A title that already starts with the server does not repeat it.
    let name = match name.get(prefix.len()..) {
        Some(rest) if !rest.is_empty() && name[..prefix.len()].eq_ignore_ascii_case(&prefix) => rest.to_string(),
        _ => name,
    };
    prefix + &name
}

/// Desktop's humanizer: split on `_ . - : space` (or camelCase when there are none), lower-case
/// every word but those with inner capitals ("GitHub").
fn humanize(tool: &str) -> String {
    let seps = ['_', '.', '-', ':', ' '];
    let t = if tool.chars().any(char::is_lowercase) { tool.to_string() } else { tool.to_lowercase() };
    let t = if t.contains(seps) {
        t
    } else {
        let mut out = String::new();
        let mut prev_low = false;
        for c in t.chars() {
            if c.is_uppercase() && prev_low {
                out.push(' ');
            }
            prev_low = c.is_lowercase() || c.is_ascii_digit();
            out.push(c);
        }
        out
    };
    let words: Vec<String> = t.split(seps).filter(|w| !w.is_empty()).map(|w| if w.chars().skip(1).any(char::is_uppercase) { w.to_string() } else { w.to_lowercase() }).collect();
    if words.is_empty() { tool.to_string() } else { words.join(" ") }
}

/// Reads JSON lines from a child's stdout until it closes.
pub(crate) fn read_lines(r: impl std::io::Read + Send + 'static, mut f: impl FnMut(Value) + Send + 'static, on_end: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().name("moe-adapter-read".into()).spawn(move || {
        for line in moe_acp::lines(std::io::BufReader::new(r)) {
            if let Ok(v) = serde_json::from_str::<Value>(line.trim()) { f(v) } else { tracing::debug!(%line, "non-JSON backend line") }
        }
        on_end();
        GONE.store(true, Ordering::SeqCst);
        leave();
    }).expect("thread spawn");
}

/// A session was opened here, and its engine ended.
static OPEN: AtomicBool = AtomicBool::new(false);
static GONE: AtomicBool = AtomicBool::new(false);

/// With no engine there is nothing to serve: Moe hears that the agent ended, and its next message starts another that goes on from this one
/// (MOE-1555). One that ends before its session is open is told in the answer to `session/new`.
fn leave() {
    if OPEN.load(Ordering::SeqCst) && GONE.load(Ordering::SeqCst) {
        tracing::warn!("the engine ended: the adapter ends too");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Card #493: a file attached in the composer reaches both engines as a `resource_link`, which both
    /// adapters (Claude `content`, Codex `user_input`) turn into the `@/path` mention, never into content.
    #[test]
    fn a_resource_link_becomes_a_path_mention_for_claude_and_codex() {
        let link = json!({"type": "resource_link", "uri": "file:///Users/a/My%20Docs/r%C3%A9sum%C3%A9.pdf", "name": "résumé.pdf"});
        assert_eq!(block_text(&link).as_deref(), Some("@\"/Users/a/My Docs/résumé.pdf\""));
        let plain = json!({"type": "resource_link", "uri": "file:///tmp/a.rs", "name": "a.rs"});
        assert_eq!(block_text(&plain).as_deref(), Some("@/tmp/a.rs"));
        assert_eq!(claude::content_for_test(std::slice::from_ref(&plain))[0]["text"], "@/tmp/a.rs");
        assert_eq!(codex::user_input_for_test(std::slice::from_ref(&plain))[0]["text"], "@/tmp/a.rs");
        assert_eq!(block_text(&json!({"type": "resource_link", "uri": "https://x.dev/a"})).as_deref(), Some("@https://x.dev/a"));
    }

    /// The adapter of the test below, in a process of its own.
    #[cfg(unix)]
    #[test]
    fn an_adapter_of_its_own() {
        if std::env::var_os("MOE_TEST_ADAPTER").is_some() {
            serve("claude").unwrap();
        }
    }

    /// MOE-1555: it stayed, and every message after that failed.
    #[cfg(unix)]
    #[test]
    fn an_adapter_ends_with_its_engine_after_it_answers() {
        use std::io::BufReader;
        use std::os::unix::fs::PermissionsExt as _;
        use std::process::{Command, Stdio};
        let dir = moe_tmp::TempPath::dir("moe-1555-engine");
        let claude = dir.join("claude");
        std::fs::write(&claude, "#!/bin/sh\nwhile read -r line; do case \"$line\" in *'\"type\":\"user\"'*) exit 3;; esac; done\n").unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::an_adapter_of_its_own", "--nocapture"])
            .env("MOE_TEST_ADAPTER", "1")
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut said = moe_acp::lines(BufReader::new(child.stdout.take().unwrap())).filter_map(|l| serde_json::from_str::<Value>(&l).ok());
        writeln!(stdin, "{}", json!({"id": 1, "method": "session/new", "params": {"cwd": dir.display().to_string()}})).unwrap();
        let sid = said.find(|v| v["id"] == 1).unwrap()["result"]["sessionId"].clone();
        writeln!(stdin, "{}", json!({"id": 2, "method": "session/prompt", "params": {"sessionId": sid, "prompt": [{"type": "text", "text": "oi"}]}})).unwrap();
        assert_eq!(said.find(|v| v["id"] == 2).unwrap()["error"]["message"], "claude exited");
        // Its input is still open, and it ends.
        assert_eq!(said.count(), 0);
        assert!(!child.wait().unwrap().success());
        drop(stdin);
    }

    #[test]
    fn lean_choice_reads_meta_and_defaults_off() {
        let c = Choice::from_meta(&json!({"_meta": {"moe": {"lean": true, "keep_mcp": ["figcraft"]}}}));
        assert!(c.lean && c.keep_mcp == ["figcraft"]);
        assert!(!Choice::from_meta(&json!({})).lean);
    }

    /// MOE-1522: one that cannot be read lets nothing change.
    #[test]
    fn a_contract_reaches_the_agent_and_a_broken_one_is_the_strictest() {
        let of = |v: Value| Choice::from_meta(&json!({"_meta": {"moe": {"contract": v}}})).contract;
        assert_eq!(of(json!({"files": ["docs"], "never": ["Bash(git stash*)"]})), Some(Contract { files: vec!["docs".into()], never: vec!["Bash(git stash*)".into()] }));
        assert_eq!((of(Value::Null), Choice::from_meta(&json!({})).contract), (None, None));
        assert!(Choice::from_meta(&json!({"_meta": {"moe": {"commits": true}}})).commits && !Choice::from_meta(&json!({})).commits, "only the worker of a card commits");
        assert_eq!([of(json!({"files": "docs"})), of(json!({"never": []})), of(json!(true))], [const { Some(Contract { files: vec![], never: vec![] }) }; 3]);
    }

    #[test]
    fn mcp_entries_flatten_env() {
        let v = json!([{"name": "backboard", "command": "/bin/bb", "args": ["mcp"], "env": [{"name": "A", "value": "1"}]}, {"name": "http", "type": "http", "url": "x"}]);
        let e = mcp_entries(&v);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0], ("backboard".into(), "/bin/bb".into(), vec!["mcp".into()], vec![("A".into(), "1".into())]));
    }

    #[test]
    fn mcp_labels() {
        assert_eq!(mcp_label("backboard", "list_tasks", None), "backboard: list tasks");
        assert_eq!(mcp_label("acme-orders", "get_order_by_id", None), "acme-orders: get order by id");
        assert_eq!(mcp_label("claude_ai_Linear", "list_issues", None), "claude ai Linear: list issues");
        assert_eq!(mcp_label("gh", "search_GitHub_repos", None), "gh: search GitHub repos");
        assert_eq!(mcp_label("x", "getIssue", None), "x: get issue");
        assert_eq!(mcp_label("x", "LIST_ALL", None), "x: list all");
        // The server's title wins only when it says more than the wire name.
        assert_eq!(mcp_label("backboard", "list_tasks", Some("List tasks")), "backboard: list tasks");
        assert_eq!(mcp_label("backboard", "add_task", Some("Add a  task\n")), "backboard: Add a task");
        assert_eq!(mcp_label("backboard", "add_task", Some("Backboard: Create task")), "backboard: Create task");
        assert_eq!(mcp_label("backboard", "add_task", Some("  ")), "backboard: add task");
    }
}
