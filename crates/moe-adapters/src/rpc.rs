//! JSON-RPC with the program an adapter runs: what it is asked, and who waits for each answer.

use std::collections::HashMap;
use std::io::Write as _;
use std::process::ChildStdin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use serde_json::{Value, json};

use crate::{AdapterError, Result};

pub(crate) type Reply = Box<dyn FnOnce(std::result::Result<Value, String>) + Send>;

pub(crate) struct Rpc {
    /// What the program is called in an error.
    name: &'static str,
    stdin: Mutex<ChildStdin>,
    next: AtomicU64,
    pub waiting: Mutex<HashMap<u64, Reply>>,
}

impl Rpc {
    pub fn new(name: &'static str, stdin: ChildStdin) -> Self {
        Self { name, stdin: Mutex::new(stdin), next: AtomicU64::new(1), waiting: Mutex::default() }
    }

    fn try_send(&self, v: &Value) -> std::io::Result<()> {
        let mut w = self.stdin.lock().unwrap();
        writeln!(w, "{v}").and_then(|()| w.flush())
    }

    pub fn send(&self, v: &Value) {
        if let Err(e) = self.try_send(v) {
            tracing::warn!(error = %e, to = self.name, "write failed");
        }
    }

    pub fn request(&self, method: &str, params: Value, reply: Reply) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.waiting.lock().unwrap().insert(id, reply);
        if let Err(e) = self.try_send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})) {
            // Nothing will ever answer: fail the request now instead of leaving it waiting.
            tracing::warn!(error = %e, method, to = self.name, "write failed");
            let reply = self.waiting.lock().unwrap().remove(&id);
            if let Some(reply) = reply {
                reply(Err(e.to_string()));
            }
        }
    }

    /// Blocking request, for setup on the adapter's main thread.
    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        let (tx, rx) = mpsc::channel();
        self.request(method, params, Box::new(move |r| drop(tx.send(r))));
        rx.recv_timeout(Duration::from_secs(60)).map_err(|_| AdapterError::Backend(format!("{} did not answer {method}", self.name)))?.map_err(AdapterError::Backend)
    }

    /// The program is gone. Callbacks run unlocked: one that re-enters the adapter must not deadlock.
    pub fn end(&self) {
        let waiting: Vec<Reply> = self.waiting.lock().unwrap().drain().map(|(_, r)| r).collect();
        for r in waiting {
            r(Err(format!("{} exited", self.name)));
        }
    }
}
