//! The way in for an agent that starts its servers itself, as Codex does (MOE-1480): it starts [`relay`], a process with nothing but the way
//! to a socket of the adapter, where the conversation's steps, permissions and Stop are.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use moe_acp::{UnixListener, UnixStream, restrict_dir_permissions};
use serde_json::Value;

use super::Scripts;

/// The body of `moe acp script <socket>`: carries each side's lines to the other until one of them ends.
pub fn relay(door: &Path) -> std::io::Result<()> {
    let mut from = UnixStream::connect(door)?;
    let mut to = from.try_clone()?;
    std::thread::Builder::new().name("moe-script-relay".into()).spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut to);
        let _ = to.shutdown(Shutdown::Both);
    })?;
    std::io::copy(&mut from, &mut std::io::stdout().lock())?;
    Ok(())
}

impl Scripts {
    /// Opens the door in `dir`, which only the person reads: its socket, that goes away with the scripts.
    pub fn listen(self: &Arc<Self>, dir: &Path) -> std::io::Result<PathBuf> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        std::fs::create_dir_all(dir)?;
        restrict_dir_permissions(dir)?;
        sweep(dir);
        let door = dir.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_file(&door);
        let listener = UnixListener::bind(&door)?;
        let _ = self.door.set(door.clone());
        let scripts = Arc::downgrade(self);
        std::thread::Builder::new().name("moe-script-door".into()).spawn(move || {
            // Each connection has numbers of its own for its calls; 0 is Claude's, which has none.
            for (from, conn) in (1..).zip(listener.incoming()) {
                let Ok(conn) = conn else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let scripts = scripts.clone();
                if let Err(e) = std::thread::Builder::new().name("moe-script-in".into()).spawn(move || attend(&scripts, conn, from)) {
                    tracing::error!(error = %e, "no thread for the agent's calls");
                }
            }
        })?;
        Ok(door)
    }
}

fn attend(scripts: &Weak<Scripts>, conn: UnixStream, from: u32) {
    let Ok(out) = conn.try_clone() else { return };
    let out = Arc::new(Mutex::new(out));
    tracing::info!(from, "the agent reached its scripts");
    for line in BufReader::new(conn).lines().map_while(Result::ok) {
        let Some(scripts) = scripts.upgrade() else { return };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let (out, asks) = (out.clone(), msg.get("id").is_some());
        scripts.on(from, &msg, move |said| {
            if asks && let Err(e) = writeln!(out.lock().unwrap_or_else(PoisonError::into_inner), "{said}") {
                tracing::warn!(error = %e, "the agent left before its answer");
            }
        });
    }
}

/// What an adapter that was killed left behind. A minute old: another one may be opening its own right now.
fn sweep(dir: &Path) {
    let old = |p: &Path| p.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_mins(1)));
    for at in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| old(p)) {
        if UnixStream::connect(&at).is_err() {
            let _ = std::fs::remove_file(&at);
        }
    }
}
