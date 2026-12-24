//! The current app's half of the local channel (card #1133, ADR 0139): the app that owns the store serves the user's other Moe windows on this
//! computer. Everything happens on a thread of its own; nothing of it shows on this app's screen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use moe_daemon::net::RootsFn;
use moe_host::hub::Hub;
use moe_host::ownership::{Owner, Ownership, acquire};

/// The store's ownership, kept until the process ends. Empty while another process has it: right after a restart the old Moe may still be quitting.
static OWNER: Mutex<Option<Ownership>> = Mutex::new(None);

const RETRY: Duration = Duration::from_secs(1);

/// What `main` got when it asked for the store.
pub fn keep(owner: Option<Ownership>) {
    *OWNER.lock().unwrap_or_else(PoisonError::into_inner) = owner;
}

/// Serves until dropped. The drop only says so and does not wait: it runs on the interface's thread.
pub struct LocalChannel(Arc<AtomicBool>, Option<std::thread::Thread>);

impl Drop for LocalChannel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        if let Some(t) = &self.1 {
            t.unpark();
        }
    }
}

impl LocalChannel {
    /// `roots` lists the project folders. Starts nothing in a test: it would be on the user's real data directory.
    pub fn start(hub: Hub, roots: RootsFn) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        if cfg!(test) || cfg!(not(unix)) {
            return Self(stop, None);
        }
        let stopped = stop.clone();
        let thread = std::thread::Builder::new().name("moe-local-channel".into()).spawn(move || serve(&hub, &roots, &stopped));
        match thread {
            Ok(t) => Self(stop, Some(t.thread().clone())),
            Err(e) => {
                tracing::error!(error = %e, "no thread for the local channel");
                Self(stop, None)
            }
        }
    }
}

#[cfg(not(unix))]
fn serve(_: &Hub, _: &RootsFn, _: &AtomicBool) {
    let _ = (RETRY, acquire, Owner::Desktop);
}

/// Tries until the channel is open, then keeps it open until told to stop.
#[cfg(unix)]
fn serve(hub: &Hub, roots: &RootsFn, stop: &AtomicBool) {
    let mut open = None;
    let mut told = String::new();
    while !stop.load(Ordering::Acquire) {
        if open.is_none() {
            match try_open(hub, roots) {
                Ok(server) => open = Some(server),
                Err(why) if why != told => {
                    tracing::warn!(%why, "the local channel is not open yet; trying again");
                    told = why;
                }
                Err(_) => {}
            }
        }
        if open.is_some() { std::thread::park() } else { std::thread::park_timeout(RETRY) }
    }
}

#[cfg(unix)]
fn try_open(hub: &Hub, roots: &RootsFn) -> Result<moe_daemon::local::LocalServer, String> {
    let data_dir = moe_db::data_dir();
    let mut owner = OWNER.lock().unwrap_or_else(PoisonError::into_inner);
    if owner.is_none() {
        *owner = Some(acquire(&data_dir, Owner::Desktop).map_err(|e| e.to_string())?);
    }
    let Some(owner) = owner.as_ref() else { return Err("the store has another owner".into()) };
    let db = moe_db::Db::open_default().map_err(|e| format!("the device store did not open: {e}"))?;
    let auth = moe_daemon::auth::Auth::new(db, moe_daemon::auth::system_clock(), moe_daemon::auth::AuthConfig::default(), Some(moe_daemon::cli::audit_file(&data_dir)));
    moe_daemon::local::open(owner, hub, roots.clone(), &auth).map_err(|e| e.to_string())
}
