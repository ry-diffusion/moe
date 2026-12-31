//! Antigravity through `agy acp`, which speaks ACP by itself (MOE-1550, ADR 0225). What it says goes on to Moe as it came, but for the calls of
//! `script`, which are told as the ones of the other agents.
//!
//! In a conversation by scripts it is a custom agent of agy that has no tool of its own (`tools: []`) and still has the rules and the skills of the
//! project. agy takes one only from the folders it knows, says nothing when it is not there, and a conversation keeps the one it began with.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};

use crate::rpc::Rpc;
use crate::script::{self, Entry, Scripts};
use crate::{Acp, AdapterError, Backend, Choice, Done, Result};

/// The custom agent, in the person's own folder of them.
const AGENT: &str = "moe-script";
const AGENT_FILE: &str = include_str!("script/agy-agent.md");
/// The tools of agy that change something or run something. With the custom agent none of them is there.
const NATIVE: [&str; 5] = ["run_command", "write_file", "edit_file", "invoke_subagent", "run_workflow"];

pub struct Agy {
    rpc: Rpc,
    child: Mutex<Child>,
    /// agy's own id of the conversation.
    session: OnceLock<String>,
    models: OnceLock<Value>,
    /// What is told while an old conversation is read is its history, which Moe has.
    reading: AtomicBool,
    script: OnceLock<Arc<Scripts>>,
    /// The permission mode, for the steps of a script.
    mode: Arc<Mutex<Option<String>>>,
}

/// The call of `script` this update is about: its code and the rest of what was asked.
fn script_call(update: &Value) -> Option<&Value> {
    let asked = &update["rawInput"];
    (asked["ServerName"] == script::SERVER && asked["ToolName"] == "script").then(|| &asked["Arguments"])
}

/// What an MCP tool gave, out of the blocks of an ACP update.
fn given(update: &Value) -> Value {
    let blocks = update["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "content");
    let all: Vec<Value> = blocks.map(|c| c["content"].clone()).collect();
    if all.is_empty() { update["rawOutput"].clone() } else { all.into() }
}

/// The servers of the person's own agy, for the script: the custom agent does not start them.
fn servers_of_theirs(config: &Value) -> Vec<Entry> {
    let all = config["mcpServers"].as_object().into_iter().flatten();
    all.filter(|(_, def)| def["disabled"] != true).filter_map(script::entry).collect()
}

/// Puts the custom agent where agy finds it, unless it is there as it is.
fn put_agent(home: &Path) -> std::io::Result<()> {
    let at = home.join(".gemini/config/agents").join(format!("{AGENT}.md"));
    if std::fs::read_to_string(&at).is_ok_and(|now| now == AGENT_FILE) {
        return Ok(());
    }
    std::fs::create_dir_all(at.parent().unwrap_or(home))?;
    std::fs::write(at, AGENT_FILE)
}

impl Agy {
    pub fn start(acp: Acp, sid: String, cwd: &Path, mcp: &[Entry], choice: &Choice) -> Result<Arc<Self>> {
        let bin = moe_acp::which("agy").ok_or(AdapterError::NotFound("agy"))?;
        let mut cmd = Command::new(&bin);
        cmd.arg("acp").current_dir(cwd).env("PATH", moe_acp::search_path()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        if choice.script {
            put_agent(&moe_acp::home_dir())?;
            cmd.arg(format!("--agent={AGENT}"));
        }
        moe_acp::configure_background_command(&mut cmd);
        let mut child = cmd.spawn()?;
        tracing::info!(bin = %bin.display(), cwd = %cwd.display(), script = choice.script, "agy acp started");
        let stdin = child.stdin.take().ok_or(AdapterError::Backend("agy has no stdin".into()))?;
        let stdout = child.stdout.take().ok_or(AdapterError::Backend("agy has no stdout".into()))?;
        let me = Arc::new(Self { rpc: Rpc::new("agy", stdin), child: Mutex::new(child), session: OnceLock::new(), models: OnceLock::new(), reading: AtomicBool::new(choice.resume.is_some()), script: OnceLock::new(), mode: Arc::new(Mutex::new(choice.permission_mode.clone())) });
        let (weak, ended) = (Arc::downgrade(&me), Arc::downgrade(&me));
        let to = (acp.clone(), sid.clone());
        crate::read_lines(
            stdout,
            move |v| {
                if let Some(me) = weak.upgrade() {
                    me.on(&to.0, &to.1, &v);
                }
            },
            move || {
                tracing::warn!("agy exited");
                if let Some(me) = ended.upgrade() {
                    me.rpc.end();
                }
            },
        );
        let caps = json!({"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false});
        me.rpc.call("initialize", json!({"protocolVersion": 1, "clientCapabilities": caps, "clientInfo": {"name": "moe", "title": "Moe", "version": moe_core::version::short()}}))?;
        let mut params = json!({"cwd": cwd});
        if choice.script {
            let (server, words) = me.open_scripts(&acp, &sid, cwd, mcp, choice)?;
            params["mcpServers"] = json!([server]);
            params["_meta"] = json!({"antigravity": {"systemPrompt": {"append": words}}});
        } else {
            let env = |all: &[(String, String)]| all.iter().map(|(name, value)| json!({"name": name, "value": value})).collect::<Vec<_>>();
            params["mcpServers"] = mcp.iter().map(|(name, command, args, vars)| json!({"name": name, "command": command, "args": args, "env": env(vars)})).collect();
        }
        let opened = if let Some(id) = &choice.resume {
            tracing::info!(session = %id, "session/load");
            params["sessionId"] = json!(id);
            me.rpc.call("session/load", params)?
        } else {
            me.rpc.call("session/new", params)?
        };
        me.reading.store(false, Ordering::Relaxed);
        let id = choice.resume.clone().or_else(|| opened["sessionId"].as_str().map(str::to_string)).ok_or(AdapterError::Backend("session/new gave no sessionId".into()))?;
        tracing::info!(session = %id, "agy session ready");
        acp.resume_token(&sid, &id);
        let _ = me.session.set(id);
        let _ = me.models.set(opened["models"].clone());
        Ok(me)
    }

    /// Opens the scripts of the conversation: the server agy starts to reach them, and the words about it.
    fn open_scripts(&self, acp: &Acp, sid: &str, cwd: &Path, mcp: &[Entry], choice: &Choice) -> Result<(Value, String)> {
        let config = std::fs::read_to_string(moe_acp::home_dir().join(".gemini/config/mcp_config.json")).unwrap_or_default();
        let theirs = servers_of_theirs(&serde_json::from_str(&config).unwrap_or_default());
        let theirs = theirs.into_iter().filter(|t| !mcp.iter().any(|m| m.0 == t.0));
        let servers = mcp.iter().map(|m| (m.clone(), true)).chain(theirs.map(|t| (t, false))).collect();
        let exe = moe_acp::app_exe::current().map_err(|e| AdapterError::Backend(e.to_string()))?;
        let (up, ask) = ((acp.clone(), sid.to_string()), (acp.clone(), sid.to_string()));
        let scripts = Arc::new(Scripts::new(moe_acp::AgentKind::Agy, cwd, servers, moe_core::tasks::load::guard_on(), self.mode.clone(), Arc::default(), Box::new(move |u| up.0.update(&up.1, u)), Box::new(move |call, options, then| ask.0.ask_permission(&ask.1, call, options, then))));
        if choice.talks {
            scripts.talk();
        }
        if choice.commits {
            scripts.commits();
        }
        scripts.hold(choice.contract.clone());
        let door = scripts.listen(&moe_acp::hold::run_dir().join("scripts"))?;
        let words = scripts.words();
        let _ = self.script.set(scripts);
        Ok((json!({"name": script::SERVER, "command": exe, "args": ["acp", "script", door], "env": []}), words))
    }

    fn on(self: &Arc<Self>, acp: &Acp, sid: &str, v: &Value) {
        let (method, id) = (v["method"].as_str(), v.get("id").cloned());
        match (method, id) {
            (None, Some(id)) => {
                let waits = id.as_u64().and_then(|id| self.rpc.waiting.lock().unwrap().remove(&id));
                if let Some(reply) = waits {
                    reply(match v.get("error") {
                        Some(e) => Err(e["message"].as_str().map_or_else(|| e.to_string(), str::to_string)),
                        None => Ok(v["result"].clone()),
                    });
                }
            }
            (Some("session/request_permission"), Some(id)) => self.asks(acp, sid, id, &v["params"]),
            (Some(other), Some(id)) => self.rpc.send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("moe does not handle {other}")}})),
            (Some("session/update"), None) if !self.reading.load(Ordering::Relaxed) => self.told(acp, sid, &v["params"]["update"]),
            _ => {}
        }
    }

    /// A script goes on at once: each step of it asks for itself.
    fn asks(self: &Arc<Self>, acp: &Acp, sid: &str, id: Value, params: &Value) {
        let (call, options) = (&params["toolCall"], &params["options"]);
        let pick = |kind: &str| options.as_array().into_iter().flatten().find(|o| o["kind"] == kind).map(|o| json!({"outcome": {"outcome": "selected", "optionId": o["optionId"]}}));
        let answer = |result: Value| json!({"jsonrpc": "2.0", "id": id, "result": result});
        if self.script.get().is_some() {
            let kind = if script_call(call).is_some() { "allow_once" } else { "reject_once" };
            return self.rpc.send(&answer(pick(kind).unwrap_or_else(|| json!({"outcome": {"outcome": "cancelled"}}))));
        }
        let me = self.clone();
        acp.ask_permission(sid, call.clone(), options.clone(), move |_, result| me.rpc.send(&json!({"jsonrpc": "2.0", "id": id, "result": result})));
    }

    fn told(&self, acp: &Acp, sid: &str, update: &Value) {
        let Some(scripts) = self.script.get() else { return acp.update(sid, update.clone()) };
        if let Some(asked) = script_call(update) {
            let id = &update["toolCallId"];
            if update["sessionUpdate"] == "tool_call" {
                scripts.told_of(id.as_str().unwrap_or_default(), asked["code"].as_str().unwrap_or_default());
                acp.update(sid, script::told(id, asked));
            } else if matches!(update["status"].as_str(), Some("completed" | "failed")) {
                acp.update(sid, crate::claude::tool_result(id, update["status"] == "failed", &given(update)));
            }
            return;
        }
        let native = update["name"].as_str().is_some_and(|name| NATIVE.contains(&name));
        if native && update["sessionUpdate"] == "tool_call" {
            // Its own tools obey no contract and no mode of Moe.
            tracing::error!(tool = %update["name"], "agy works with its own tools and not by the script: its turn ends");
            self.cancel();
            let why = "Antigravity did not take the agent of Moe and used a tool of its own, so its turn was stopped. Start another conversation; if it happens again, turn the script off in Settings.";
            return acp.update(sid, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": why}}));
        }
        acp.update(sid, update.clone());
    }
}

impl Backend for Agy {
    fn hold(&self, contract: Option<moe_core::contract::Contract>) -> bool {
        self.script.get().map(|s| s.hold(contract)).is_some()
    }

    fn models(&self) -> Value {
        self.models.get().cloned().unwrap_or_default()
    }

    /// agy takes its model by a request of its own, and nothing about it with a prompt.
    fn configure(&self, params: &Value, done: Done) {
        let mut params = params.clone();
        params["sessionId"] = json!(self.session.get());
        self.rpc.request("session/set_config_option", params, done);
    }

    fn prompt(&self, blocks: &[Value], choice: &Choice, done: Done) {
        if let Some(mode) = &choice.permission_mode {
            *self.mode.lock().unwrap() = Some(mode.clone());
        }
        self.rpc.request("session/prompt", json!({"sessionId": self.session.get(), "prompt": blocks}), done);
    }

    fn cancel(&self) {
        if let Some(scripts) = self.script.get() {
            scripts.stop();
        }
        self.rpc.send(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session.get()}}));
    }
}

impl Drop for Agy {
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_script_of_moe_is_a_script() {
        let of = |server: &str, tool: &str| json!({"rawInput": {"ServerName": server, "ToolName": tool, "Arguments": {"code": "1"}}});
        assert_eq!(script_call(&of("moe", "script")), Some(&json!({"code": "1"})));
        assert_eq!((script_call(&of("other", "script")), script_call(&of("moe", "x")), script_call(&json!({}))), (None, None, None));
    }

    #[test]
    fn what_a_script_gave_keeps_its_pictures() {
        let text = json!({"type": "text", "text": "4217"});
        let image = json!({"type": "image", "data": "aGk=", "mimeType": "image/png"});
        let blocks = json!({"content": [{"type": "content", "content": text}, {"type": "content", "content": image}], "rawOutput": "4217"});
        assert_eq!(given(&blocks), json!([text, image]));
        assert_eq!(given(&json!({"rawOutput": "4217"})), "4217");
    }

    #[test]
    fn their_servers_are_functions_of_the_script_but_the_ones_that_are_off() {
        let config = json!({"mcpServers": {"a": {"command": "/bin/a", "args": ["x"], "env": {"K": "v"}}, "off": {"command": "/bin/b", "disabled": true}, "far": {"url": "https://exemplo.invalid/mcp"}}});
        assert_eq!(servers_of_theirs(&config), [("a".to_string(), "/bin/a".to_string(), vec!["x".to_string()], vec![("K".to_string(), "v".to_string())])]);
        assert_eq!(servers_of_theirs(&Value::Null), []);
    }

    #[test]
    fn the_agent_of_moe_is_put_where_agy_looks_and_mended() {
        let home = moe_tmp::TempPath::dir("moe-agy-home");
        let at = home.join(".gemini/config/agents/moe-script.md");
        put_agent(&home).unwrap();
        assert!(std::fs::read_to_string(&at).unwrap().contains("tools: []"));
        std::fs::write(&at, "old").unwrap();
        put_agent(&home).unwrap();
        assert_eq!(std::fs::read_to_string(&at).unwrap(), AGENT_FILE);
    }
}
