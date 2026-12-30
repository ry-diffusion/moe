//! The MCP servers of a conversation, for the script: their tools are functions of it, so the agent sees one tool only.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

/// How long a server has to say what it offers. A call has no limit: some wait for the person.
const START: Duration = Duration::from_secs(20);

type Waiting = Arc<Mutex<HashMap<u64, Sender<Value>>>>;

pub(super) struct Server {
    /// As the script writes it.
    pub name: String,
    pub instructions: String,
    pub tools: Vec<Value>,
    child: Child,
    stdin: Mutex<ChildStdin>,
    waiting: Waiting,
}

impl Server {
    pub fn start(name: &str, cmd: &str, args: &[String], env: &[(String, String)], cwd: &Path) -> Result<Self, String> {
        let mut c = Command::new(moe_acp::which(cmd).unwrap_or_else(|| cmd.into()));
        c.args(args).envs(env.iter().map(|(k, v)| (k, v))).env("PATH", moe_acp::search_path()).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        moe_acp::configure_child(&mut c, false);
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { return Err("no pipes".into()) };
        let waiting = Waiting::default();
        let answers = waiting.clone();
        let listen = move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if let Some(tx) = v["id"].as_u64().and_then(|id| answers.lock().unwrap_or_else(PoisonError::into_inner).remove(&id)) {
                    let _ = tx.send(v);
                }
            }
            // It is gone: whoever waits hears it now.
            answers.lock().unwrap_or_else(PoisonError::into_inner).clear();
        };
        std::thread::Builder::new().name("moe-script-server".into()).spawn(listen).map_err(|e| e.to_string())?;
        let mut me = Self { name: name.into(), instructions: String::new(), tools: vec![], child, stdin: Mutex::new(stdin), waiting };
        let hello = json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "moe-script", "version": moe_core::version::short()}});
        me.instructions = me.ask("initialize", &hello, Some(START))?["instructions"].as_str().unwrap_or_default().to_string();
        me.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        me.tools = me.ask("tools/list", &json!({}), Some(START))?["tools"].as_array().cloned().unwrap_or_default();
        Ok(me)
    }

    fn write(&self, v: &Value) -> Result<(), String> {
        let mut w = self.stdin.lock().unwrap_or_else(PoisonError::into_inner);
        writeln!(w, "{v}").and_then(|()| w.flush()).map_err(|e| format!("{} does not answer any more ({e})", self.name))
    }

    fn ask(&self, method: &str, params: &Value, limit: Option<Duration>) -> Result<Value, String> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = channel();
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner).insert(id, tx);
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let gone = || format!("{} does not answer any more", self.name);
        let mut v = match limit {
            Some(limit) => rx.recv_timeout(limit).map_err(|_| gone()),
            None => rx.recv().map_err(|_| gone()),
        }?;
        match v.get("error") {
            Some(e) => Err(e["message"].as_str().unwrap_or("error").to_string()),
            None => Ok(v["result"].take()),
        }
    }

    /// The tool's text and its pictures.
    pub fn call(&self, tool: &str, args: &Value) -> Result<(String, Vec<Value>), String> {
        let r = self.ask("tools/call", &json!({"name": tool, "arguments": args}), None)?;
        let blocks = r["content"].as_array().map_or(&[][..], Vec::as_slice);
        let text = blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
        if r["isError"] == true { Err(text) } else { Ok((text, blocks.iter().filter(|b| b["type"] == "image").cloned().collect())) }
    }

    /// `board_move({card, lane, note?})` for each tool.
    pub fn signatures(&self) -> Vec<String> {
        self.tools.iter().map(|t| format!("{}.{}", self.name, signature(t))).collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn signature(tool: &Value) -> String {
    let schema = &tool["inputSchema"];
    let must: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let may = schema["properties"].as_object().into_iter().flatten().map(|(k, _)| k.as_str()).filter(|k| !must.contains(k)).map(|k| format!("{k}?"));
    let all: Vec<String> = must.iter().map(ToString::to_string).chain(may).collect();
    let name = tool["name"].as_str().unwrap_or_default();
    if all.is_empty() { format!("{name}()") } else { format!("{name}({{{}}})", all.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_has_what_is_needed_first() {
        let t = json!({"name": "board_move", "inputSchema": {"properties": {"note": {}, "card": {}, "lane": {}}, "required": ["card", "lane"]}});
        assert_eq!(signature(&t), "board_move({card, lane, note?})");
        assert_eq!(signature(&json!({"name": "list", "inputSchema": {"type": "object"}})), "list()");
    }
}
