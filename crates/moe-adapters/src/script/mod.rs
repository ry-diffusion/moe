//! `script`, the only tool of a conversation (MOE-1466): JavaScript whose functions are what the agent may do. Each function called is a step
//! of the conversation, so the person sees what a shell line would hide.
//!
//! The adapter itself serves it, where the conversation's steps, its permissions and its Stop are: to Claude by the protocol of the Agent
//! SDK for tools of the host (`mcp_message`), to Codex as a server it starts, by a socket ([`door`]).

mod door;
mod engine;
mod hands;
mod held_shell;
mod servers;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

pub use door::relay;
use moe_acp::AgentKind;
use moe_core::contract::Contract;
use moe_core::permrules::{PermRule, Verdict};
use serde_json::{Map, Value, json};
use servers::Server;

/// The server's name for the agent, and the tool's: `mcp__moe__script`.
pub(crate) const SERVER: &str = "moe";
pub(crate) const TOOL: &str = "mcp__moe__script";

pub(crate) type Entry = (String, String, Vec<String>, Vec<(String, String)>);
type Answered = Box<dyn FnOnce(Option<String>, &Value) + Send>;

/// A server whose tools are functions of the script.
struct Slot {
    entry: Entry,
    /// Moe's own: its tools are in the tool's words. Another one starts when a script first uses it.
    own: bool,
    on: OnceLock<Result<Server, String>>,
}

impl Slot {
    fn new(mut entry: Entry, own: bool) -> Self {
        entry.0 = entry.0.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
        Self { entry, own, on: OnceLock::new() }
    }

    fn server(&self, cwd: &Path) -> Result<&Server, String> {
        let (name, cmd, args, env) = &self.entry;
        let on = self.on.get_or_init(|| Server::start(name, cmd, args, env, cwd).inspect_err(|e| tracing::warn!(server = %name, error = %e, "a server of the script did not start")));
        on.as_ref().map_err(|e| format!("{name} did not start: {e}"))
    }
}

/// What a script can reach.
pub(crate) struct World {
    pub agent: AgentKind,
    /// The conversation's folder, links followed.
    pub cwd: PathBuf,
    /// Whether tasks of the project and edits by hand are refused in a shell.
    pub guard: bool,
    /// What the person's own settings of the agent refuse, which would hold for its built-in tools only.
    pub denied: Vec<PermRule>,
    pub mode: Arc<Mutex<Option<String>>>,
    /// What it may change, when another agent made this one (MOE-1522). Each step looks at it as it is then.
    pub contract: Mutex<Option<Contract>>,
    /// It is the worker of a card: its shell may commit, with a contract too (MOE-1537).
    pub commits: AtomicBool,
    /// The tools allowed for the whole conversation.
    pub always: Arc<Mutex<HashSet<String>>>,
    /// A `session/update` of the conversation.
    pub up: Box<dyn Fn(Value) + Send + Sync>,
    /// A request for permission, or a question.
    pub ask: Box<dyn Fn(Value, Value, Answered) + Send + Sync>,
    servers: Vec<Slot>,
    /// Set where somebody talks to this agent while it works: a script that waits for this long goes on without its call, and what it gives
    /// comes to the agent as a message (MOE-1516).
    talks: OnceLock<Duration>,
    /// Who waits for each script that runs, by its call.
    replies: Mutex<HashMap<String, Arc<Mutex<Reply>>>>,
    /// The scripts that went on without their call ([`World::leave`]), by number, and what each gave once it ended.
    left: Mutex<HashMap<u32, Option<Result<String, String>>>>,
    /// The shells of the scripts that run.
    commands: Mutex<Vec<Arc<hands::Shell>>>,
}

/// How long a script holds an agent the person talks to.
const HOLDS: Duration = Duration::from_secs(30);

/// The most of what a script gives that goes in a message; all of it is there by its number.
const TOLD: usize = 6_000;

fn cut(text: &str) -> (&str, bool) {
    text.char_indices().nth(TOLD).map_or((text, false), |(at, _)| (&text[..at], true))
}

impl World {
    /// Who called this script stops waiting for it, and it goes on by itself.
    fn leave(&self, reply: &Mutex<Reply>, why: &str) {
        let mut reply = reply.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*reply, Reply::Left(_)) {
            return;
        }
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        let n = left.len() as u32 + 1;
        left.insert(n, None);
        drop(left);
        tracing::info!(n, why, "a script goes on without its call");
        let then = if self.talks.get().is_some() {
            "What it gives comes to you as a message: never wait for it. Do what does not need it, or end your turn.".to_string()
        } else {
            format!("When you need what it gives, wait for it in another script: await result({n})")
        };
        if let Reply::Now(answer) = std::mem::replace(&mut *reply, Reply::Left(n)) {
            answer(said(&format!("[{why} The script goes on by itself as number {n}. {then}]"), false));
        }
    }

    /// The script of `call` has waited for long, and the person may want to talk.
    fn leave_call(&self, call: &str) {
        let reply = self.replies.lock().unwrap_or_else(PoisonError::into_inner).get(call).cloned();
        if let Some(reply) = reply {
            self.leave(&reply, "This script waits for something that takes long, and the person may want to talk to you.");
        }
    }

    /// Moe's own servers, started together the first time.
    fn own(&self) -> Vec<&Server> {
        let own = || self.servers.iter().filter(|s| s.own);
        std::thread::scope(|scope| own().for_each(|s| drop(scope.spawn(|| s.server(&self.cwd).is_ok()))));
        own().filter_map(|s| s.server(&self.cwd).ok()).collect()
    }

    fn server(&self, name: &str) -> Result<&Server, String> {
        self.servers.iter().find(|s| s.entry.0 == name).ok_or_else(|| format!("{name} is not here"))?.server(&self.cwd)
    }

    /// The tools of each server; null for one that did not have to start yet.
    fn names(&self) -> String {
        let own = self.own();
        let tools = |s: &Slot| own.iter().find(|o| o.name == s.entry.0).map_or(Value::Null, |o| o.tools.iter().map(|t| t["name"].clone()).collect());
        Value::Object(self.servers.iter().map(|s| (s.entry.0.clone(), tools(s))).collect()).to_string()
    }

    fn tool(&self, server: &str, tool: &str, args: &Value) -> Result<(String, Vec<Value>), String> {
        self.server(server)?.call(tool, args)
    }

    /// The words and the schema of a tool, `moe.board_move` or only its name; or every tool of a server, `figcraft`.
    fn help(&self, name: &str) -> Result<String, String> {
        let name = name.trim_end_matches("()");
        if self.servers.iter().any(|s| s.entry.0 == name) {
            let s = self.server(name)?;
            return Ok(format!("{}\n\n{}", s.signatures().join("\n"), s.instructions).trim_end().to_string());
        }
        let (all, short) = match name.split_once('.') {
            Some((server, tool)) => (vec![self.server(server)?], tool),
            None => (self.own(), name),
        };
        let found: Vec<String> = all.iter().flat_map(|s| s.tools.iter().filter(|t| t["name"] == short).map(|t| format!("{}.{short}: {}\n{:#}", s.name, t["description"].as_str().unwrap_or_default(), t["inputSchema"]))).collect();
        if found.is_empty() { Err(format!("no tool {name}")) } else { Ok(found.join("\n\n")) }
    }
}

fn read(file: &Path) -> Value {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn config_dir() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map_or_else(|| moe_acp::home_dir().join(".claude"), PathBuf::from)
}

/// The refusals of Claude's settings files as rules: `Bash(find ~ *)`, `Read(./.env)`.
fn denied(files: &[PathBuf]) -> Vec<PermRule> {
    let home = moe_acp::home_dir().display().to_string();
    let rule = |r: &str| {
        let r = PermRule::deny(r)?;
        // Claude's `git:*` is any `git …`; `//x` is `/x`, and `./x` is from the project.
        let pattern = r.pattern.as_deref().map(|p| match p.strip_suffix(":*") {
            Some(p) => format!("{p}*"),
            None if r.tool == "Bash" => p.to_string(),
            None => p.strip_prefix("~/").map(|p| format!("{home}/{p}")).or_else(|| p.strip_prefix("//").map(|p| format!("/{p}"))).unwrap_or_else(|| p.trim_start_matches("./").to_string()),
        });
        PermRule { pattern, ..r }.cleaned()
    };
    files.iter().map(|f| read(f)).flat_map(|v| v["permissions"]["deny"].as_array().cloned().unwrap_or_default()).filter_map(|r| rule(r.as_str()?)).collect()
}

/// The commands Codex's own rules forbid, of the person and of the project: `prefix_rule(pattern = ["git", ["push", "pull"]], decision =
/// "forbidden")` is `Bash(git push*)` and `Bash(git pull*)`.
fn forbidden(dirs: &[PathBuf]) -> Vec<PermRule> {
    let files = dirs.iter().filter_map(|d| std::fs::read_dir(d.join("rules")).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "rules"));
    let text: String = files.filter_map(|f| std::fs::read_to_string(f).ok()).flat_map(|t| t.lines().filter(|l| !l.trim_start().starts_with('#')).map(|l| format!("{l}\n")).collect::<Vec<_>>()).collect();
    let pattern = |rule: &str| {
        let words = &rule[rule.find("pattern")?..];
        serde_json::Deserializer::from_str(&words[words.find('[')?..]).into_iter::<Vec<Value>>().next()?.ok()
    };
    let lines = |words: Vec<Value>| {
        words.into_iter().fold(vec![String::new()], |all, word| {
            let any = if let Value::Array(any) = word { any } else { vec![word] };
            all.iter().flat_map(|line| any.iter().filter_map(Value::as_str).map(move |w| format!("{line} {w}"))).collect()
        })
    };
    let rule = |line: String| PermRule { verdict: Verdict::Deny, tool: "Bash".into(), pattern: Some(format!("{}*", line.trim())), project: None }.cleaned();
    text.split("prefix_rule(").skip(1).filter(|r| r.contains("\"forbidden\"")).filter_map(pattern).flat_map(lines).filter_map(rule).collect()
}

/// The refusals of agy's settings: `command(git push)` is any command that starts so. One by a regular expression has no rule here that says
/// the same, and is only in the log.
fn refused_by_agy(settings: &Value) -> Vec<PermRule> {
    let rules = |said: &str| {
        let (action, target) = said.strip_suffix(')').and_then(|s| s.split_once('(')).unwrap_or((said, ""));
        let rules: &[String] = &match action {
            _ if target.starts_with("regex:") => vec![],
            "command" => vec![format!("Bash({target}*)")],
            "read_file" => vec![format!("Read({target})")],
            "write_file" => vec![format!("Edit({target})"), format!("Write({target})")],
            _ => vec![],
        };
        if rules.is_empty() {
            tracing::warn!(rule = said, "a refusal of agy's settings that the script cannot hold");
        }
        rules.iter().filter_map(|r| PermRule::deny(r)).collect::<Vec<_>>()
    };
    settings["permissions"]["deny"].as_array().into_iter().flatten().filter_map(Value::as_str).flat_map(rules).collect()
}

/// Adds the person's own servers for this folder to `servers`, as Claude would start them: theirs, the folder's and, of the project's
/// `.mcp.json`, the ones they approved. `mine` is their `.claude.json`.
pub(crate) fn connectors(servers: &mut Map<String, Value>, cwd: &Path, mine: &Path, settings: &Path) {
    let all = read(mine);
    let here = &all["projects"][cwd.display().to_string()];
    let mut says = vec![read(settings)];
    // A project that came from somebody else does not approve itself.
    if here["hasTrustDialogAccepted"] == true {
        says.push(read(&cwd.join(".claude/settings.local.json")));
    }
    let has = |v: &Value, key: &str, name: &str| v[key].as_array().is_some_and(|a| a.iter().any(|n| n == name));
    let off = |name: &str| has(here, "disabledMcpServers", name) || says.iter().chain([here]).any(|v| has(v, "disabledMcpjsonServers", name));
    let approved = |name: &str| says.iter().any(|v| v["enableAllProjectMcpServers"] == true) || says.iter().chain([here]).any(|v| has(v, "enabledMcpjsonServers", name));
    let project = read(&cwd.join(".mcp.json"));
    let theirs = [&here["mcpServers"], &all["mcpServers"]].into_iter().filter_map(Value::as_object).flatten();
    let shared = project["mcpServers"].as_object().into_iter().flatten().filter(|(n, _)| approved(n));
    for (name, def) in theirs.chain(shared).filter(|(n, _)| !off(n)) {
        servers.entry(name.clone()).or_insert_with(|| def.clone());
    }
}

/// A server of a config of Claude or Codex. One on the network has no command, and is not for the script yet.
/// shortcut: a `${VAR}` in it stays as it is; expand it when somebody has one.
pub(crate) fn entry((name, def): (&String, &Value)) -> Option<Entry> {
    let word = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
    let args = def["args"].as_array().into_iter().flatten().map(word).collect();
    let env = def["env"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), word(v))).collect();
    Some((name.clone(), def["command"].as_str()?.to_string(), args, env))
}

/// Who gets what a script gives: the agent, or whoever asks for it later by its number.
enum Reply {
    Now(Box<dyn FnOnce(Value) + Send>),
    Left(u32),
}

struct Run {
    stop: Arc<AtomicBool>,
    reply: Arc<Mutex<Reply>>,
}

/// The scripts of one conversation.
pub(crate) struct Scripts {
    world: Arc<World>,
    /// The ones that run, by the request that called them.
    running: Arc<Mutex<HashMap<String, Run>>>,
    /// The calls Claude asked about.
    asked: Mutex<HashSet<String>>,
    /// The socket of [`Scripts::listen`].
    door: OnceLock<PathBuf>,
    /// The calls agy told of, each with its code: what comes by the door says neither which one it is.
    told_of: Mutex<Vec<(String, String)>>,
}

impl Scripts {
    /// `servers`: each one, and whether it is Moe's own.
    #[allow(clippy::too_many_arguments)]
    pub fn new(agent: AgentKind, cwd: &Path, servers: Vec<(Entry, bool)>, guard: bool, mode: Arc<Mutex<Option<String>>>, always: Arc<Mutex<HashSet<String>>>, up: Box<dyn Fn(Value) + Send + Sync>, ask: Box<dyn Fn(Value, Value, Answered) + Send + Sync>) -> Self {
        let denied = if agent == AgentKind::Agy {
            refused_by_agy(&read(&moe_acp::home_dir().join(".gemini/antigravity-cli/settings.json")))
        } else if agent == AgentKind::Codex {
            let own = std::env::var_os("CODEX_HOME").map_or_else(|| moe_acp::home_dir().join(".codex"), PathBuf::from);
            forbidden(&[own, cwd.join(".codex")])
        } else {
            denied(&[settings(), cwd.join(".claude/settings.json"), cwd.join(".claude/settings.local.json")])
        };
        let cwd = hands::real(cwd).unwrap_or_else(|| cwd.to_path_buf());
        tracing::info!(cwd = %cwd.display(), denied = denied.len(), servers = servers.len(), ?agent, "this conversation works by scripts");
        let servers = servers.into_iter().map(|(e, own)| Slot::new(e, own)).collect();
        Self { world: Arc::new(World { agent, cwd, guard, denied, mode, contract: Mutex::default(), commits: AtomicBool::default(), always, up, ask, servers, talks: OnceLock::new(), replies: Mutex::default(), left: Mutex::default(), commands: Mutex::default() }), running: Arc::default(), asked: Mutex::default(), door: OnceLock::new(), told_of: Mutex::default() }
    }

    /// The person talks to this agent while it works.
    pub fn talk(&self) {
        let _ = self.world.talks.set(HOLDS);
    }

    /// It has a branch of its own to commit on.
    pub fn commits(&self) {
        self.world.commits.store(true, Ordering::Relaxed);
    }

    /// What it may change, from the next step on.
    pub fn hold(&self, contract: Option<Contract>) {
        tracing::info!(?contract, "the contract of this agent");
        *self.world.contract.lock().unwrap_or_else(PoisonError::into_inner) = contract;
    }

    /// Claude asked whether the call `id` may go on: it may, and its steps ask for themselves.
    pub fn asked(&self, id: &str) {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).insert(id.into());
    }

    /// agy told of the call `id`, which runs this code.
    pub fn told_of(&self, id: &str, code: &str) {
        self.told_of.lock().unwrap_or_else(PoisonError::into_inner).push((id.into(), code.into()));
    }

    /// All the words about the tool, for an agent that is not shown the ones of its servers' tools.
    pub fn words(&self) -> String {
        format!("{}\n\n{}", instructions(&self.world), tool(&self.world)["description"].as_str().unwrap_or_default())
    }

    /// The commands end here and not when each script sees its flag: the adapter may close right after.
    pub fn stop(&self) {
        self.running.lock().unwrap_or_else(PoisonError::into_inner).values().for_each(|r| r.stop.store(true, Ordering::Relaxed));
        self.world.commands.lock().unwrap_or_else(PoisonError::into_inner).iter().for_each(|c| c.kill());
    }

    /// The person wrote. The agent reads nothing until its call is answered, so the scripts that run answer now, and go on without it.
    pub fn let_go(&self) {
        for run in self.running.lock().unwrap_or_else(PoisonError::into_inner).values() {
            self.world.leave(&run.reply, "The person wrote to you while this script runs: read it first.");
        }
    }

    /// A message of the MCP protocol from the agent. `from`: which of its connections, as each numbers its own requests. `answer` gets the
    /// reply, on another thread; a notification has none.
    pub fn on(&self, from: u32, msg: &Value, answer: impl FnOnce(Value) + Send + 'static) {
        let Some(id) = msg.get("id").cloned() else {
            if msg["method"] == "notifications/cancelled"
                && let Some(r) = self.running.lock().unwrap_or_else(PoisonError::into_inner).get(&format!("{from}:{}", msg["params"]["requestId"]))
            {
                r.stop.store(true, Ordering::Relaxed);
            }
            return answer(json!({"jsonrpc": "2.0", "result": {}}));
        };
        let world = self.world.clone();
        let method = msg["method"].as_str().unwrap_or_default().to_string();
        let params = msg["params"].clone();
        let key = format!("{from}:{id}");
        let answer = move |r: Result<Value, String>| {
            answer(match r {
                Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
                Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": e}}),
            });
        };
        let work: Box<dyn FnOnce() + Send> = if method == "tools/call" {
            let codex = params["_meta"]["callId"].as_str();
            let agy = || {
                let mut all = self.told_of.lock().unwrap_or_else(PoisonError::into_inner);
                let at = all.iter().position(|(_, code)| params["arguments"]["code"] == **code)?;
                Some(all.remove(at).0)
            };
            let call = params["_meta"]["claudecode/toolUseId"].as_str().or(codex).map(str::to_string).or_else(agy).unwrap_or_else(|| format!("script-{key}"));
            if codex.is_some() {
                // Codex tells of the call by its own way, which may be later than the first step.
                (self.world.up)(told(&json!(call), &params["arguments"]));
            }
            let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner).remove(&call);
            let (stop, reply) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Reply::Now(Box::new(move |r| answer(Ok(r)))))));
            self.running.lock().unwrap_or_else(PoisonError::into_inner).insert(key.clone(), Run { stop: stop.clone(), reply: reply.clone() });
            world.replies.lock().unwrap_or_else(PoisonError::into_inner).insert(call.clone(), reply.clone());
            let running = self.running.clone();
            Box::new(move || {
                let from = std::time::Instant::now();
                let a = engine::run(&world, &call, params["arguments"]["code"].as_str().unwrap_or_default(), asked, &stop, engine::LIMIT);
                tracing::info!(call, ms = from.elapsed().as_millis() as u64, failed = a.failed, chars = a.text.len(), "script ended");
                running.lock().unwrap_or_else(PoisonError::into_inner).remove(&key);
                world.replies.lock().unwrap_or_else(PoisonError::into_inner).remove(&call);
                let reply = std::mem::replace(&mut *reply.lock().unwrap_or_else(PoisonError::into_inner), Reply::Left(0));
                match reply {
                    Reply::Now(answer) => {
                        let mut r = said(&a.text, a.failed);
                        r["content"].as_array_mut().into_iter().for_each(|c| c.extend(a.images.iter().cloned()));
                        answer(r);
                    }
                    Reply::Left(n) => {
                        // One the person stopped has nothing to tell.
                        if world.talks.get().is_some() && !stop.load(Ordering::Relaxed) {
                            let (text, more) = cut(&a.text);
                            (world.up)(json!({"sessionUpdate": "session_info_update", "_meta": {"moe": {"script": {"n": n, "failed": a.failed, "text": text, "more": more}}}}));
                        }
                        world.left.lock().unwrap_or_else(PoisonError::into_inner).insert(n, Some(if a.failed { Err(a.text) } else { Ok(a.text) }));
                    }
                }
            })
        } else {
            Box::new(move || {
                answer(match method.as_str() {
                    "initialize" => Ok(json!({
                        "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": SERVER, "version": moe_core::version::short()},
                        "instructions": instructions(&world),
                    })),
                    "ping" => Ok(json!({})),
                    "tools/list" => Ok(json!({"tools": [tool(&world)]})),
                    m => Err(format!("unknown method {m}")),
                });
            })
        };
        // QuickJS uses the thread's own stack: more than its limit, so a deep script is its error and not ours.
        if let Err(e) = std::thread::Builder::new().name("moe-script".into()).stack_size(8 << 20).spawn(work) {
            tracing::error!(error = %e, "no thread for a script");
        }
    }
}

impl Drop for Scripts {
    fn drop(&mut self) {
        self.stop();
        if let Some(door) = self.door.get() {
            let _ = std::fs::remove_file(door);
        }
    }
}

/// The person's own Claude settings.
pub(crate) fn settings() -> PathBuf {
    config_dir().join("settings.json")
}

/// The step of a script itself, as it starts.
pub(crate) fn told(id: &Value, arguments: &Value) -> Value {
    crate::claude::tool_call(&Value::Null, &json!({"id": id, "name": TOOL, "input": arguments}))
}

fn said(text: &str, failed: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": failed})
}

/// What the servers say of themselves; how to change files is in the tool's own words.
fn instructions(world: &World) -> String {
    let said = world.own().iter().map(|s| s.instructions.as_str()).filter(|i| !i.is_empty()).collect::<Vec<_>>().join("\n\n");
    let only = if world.agent == AgentKind::Codex { "`script` is how you work: there is no shell and no apply_patch" } else { "`script` is your only tool: there is no Bash, Read, Edit or Write" };
    format!("{only}. Where a text says to call a tool of Moe such as board_move, call moe.board_move({{…}}) in a script; mcp__figcraft__export is figcraft.export({{…}}).\n\n{said}")
}

/// What a script that takes long does: where the person talks to the agent, and where nobody does.
const LEAVES: &str = "A script that waits for more than 30 seconds answers by itself and goes on with a number, and so does one that runs when the person writes to you: what it gives comes to you as a message. Never wait for it with result(number), which is for what one gave before: do what does not need it, or end your turn, so that the person can talk to you.";
const STAYS: &str = "If the person writes to you while one runs, it answers at once and goes on with a number: await result(number) in a later script gives what it gave.";

fn tool(world: &World) -> Value {
    let tasks = moe_core::tasks::names(&moe_core::tasks::load::project_tasks(&world.cwd).tasks).join(", ");
    let known = world.own().iter().flat_map(|s| s.signatures()).collect::<Vec<_>>().join("\n");
    let others = world.servers.iter().filter(|s| !s.own).map(|s| s.entry.0.as_str()).collect::<Vec<_>>().join(", ");
    // Codex looks on the web by itself, and is told where its skills are, as agy is.
    let (only, web, skills) = match world.agent {
        AgentKind::Codex => ("You have no shell and no apply_patch: this is how you read, change and run things.", "", ""),
        AgentKind::Agy => ("It is your only tool, and it is of the MCP server `moe`: call_mcp_tool with ServerName \"moe\", ToolName \"script\" and Arguments {\"code\": …, \"description\": …}. No other name of a tool exists here, whatever a skill says.", "", ""),
        AgentKind::Claude => ("It is your only tool.", include_str!("web.md"), " The skills the person names are in ~/.claude/skills/<name>/SKILL.md."),
    };
    let words = include_str!("tool.md").replace("{only}", only).replace("{web}", web).replace("{skills}", skills).replace("{leaves}", if world.talks.get().is_some() { LEAVES } else { STAYS }).replace("{tasks}", if tasks.is_empty() { "none" } else { &tasks }).replace("{others}", if others.is_empty() { "none" } else { &others }).replace("{known}", &known);
    json!({
        "name": "script",
        "description": words.trim_end(),
        "inputSchema": {"type": "object", "properties": {
            "code": {"type": "string", "description": "The JavaScript to run"},
            "description": {"type": "string", "description": "What it does, in a few words, in the language of the conversation"},
        }, "required": ["code", "description"]},
    })
}
