//! The one owner of the protocol listener, for the headless daemon and for the desktop app (card #546, ADR 0064 item 4).
//!
//! [`open_listener`] is the only place that checks "a device is paired", builds the [`net::Config`] and calls [`net::start`] (loopback only:
//! [`net::start`] has no address parameter). `moe-daemon run --listen` calls it at start; the desktop's Settings action calls it through
//! [`Remote::enable`], after the macOS prompt. [`Remote`] adds what only a person at the keyboard needs: an off-by-default switch whose state
//! is in memory (it is off at every start, whatever the stored preference says), a local-authentication step that comes *before* anything
//! binds, and revoke that closes the revoked device's sockets in the same step as it deletes its hash.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use moe_host::hub::Hub;

use crate::ask::Ask as _;
use crate::audit::{AuditEntry, AuditResult};
use crate::auth::{Actor, AdminError, Auth, DeviceView};
use crate::net::{self, Config, Role, RootsFn, Server};
use crate::policy::Scope;

/// Why [`open_listener`] opened nothing. `Display` is the text the daemon logs and prints on its ready line.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// With no device every token would be refused anyway, and a listener nobody can use is a surface for nothing.
    NoDevice,
    Bind(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NoDevice => f.write_str("no device is paired; run `moe-daemon pair` first"),
            Refusal::Bind(e) => write!(f, "bind: {e}"),
        }
    }
}

/// Opens the `/v1` server on `127.0.0.1:port` (0 = a free port), only when at least one device is paired.
pub fn open_listener(hub: &Hub, roots: RootsFn, port: u16, auth: &Arc<Auth>) -> Result<Server, Refusal> {
    open_listener_with(hub, roots, port, auth, crate::streams::StreamsConfig::default())
}

/// [`open_listener`] with the streams the server serves (the daemon's `--forward-ports` passes forwarded ports here).
pub fn open_listener_with(hub: &Hub, roots: RootsFn, port: u16, auth: &Arc<Auth>, streams: crate::streams::StreamsConfig) -> Result<Server, Refusal> {
    open_listener_web(hub, roots, port, auth, streams, None)
}

/// [`open_listener_with`] plus the web app's verified bundle (card #723): with `None` every static path is a 404.
pub fn open_listener_web(hub: &Hub, roots: RootsFn, port: u16, auth: &Arc<Auth>, streams: crate::streams::StreamsConfig, bundle: Option<Arc<crate::web::Bundle>>) -> Result<Server, Refusal> {
    if auth.device_count() == 0 {
        return Err(Refusal::NoDevice);
    }
    let mut cfg = Config::new(auth.clone(), Role::Main);
    cfg.streams = streams;
    cfg.project_roots = Some(roots);
    cfg.bundle = bundle;
    cfg.web = crate::browser::configured(moe_db::data_dir());
    net::start(hub.clone(), port, cfg).map_err(|e| Refusal::Bind(e.to_string()))
}

/// The project folders of the Host, asked on the Host's thread each time a remote command names a working directory (ADR 0064 item 2). It
/// waits for the actor, so it runs on a connection's thread, never on a UI thread.
pub fn roots_of(handle: &moe_host::actor::HostHandle) -> RootsFn {
    let h = handle.clone();
    Arc::new(move || h.read("project_roots", |host| host.projects.clone()).unwrap_or_default())
}

/// What the person at the keyboard answered to the operating system's prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalAuthResult {
    Approved,
    /// They dismissed it (or the system did).
    Cancelled,
    /// The prompt could not be shown or did not pass (no passcode set, too many tries, an unsupported platform...). The text is for the log and the screen.
    Failed(String),
}

/// The local authentication step (Touch ID or the account password on macOS), behind one small function so tests swap it for a fake.
/// It blocks until the person answers, so callers run it off the UI thread.
pub trait LocalAuth: Send + Sync {
    fn confirm(&self, reason: &str) -> LocalAuthResult;
}

/// Why [`Remote::enable`] did not turn the listener on. In every case nothing is bound.
#[derive(Debug, PartialEq, Eq)]
pub enum EnableError {
    /// This build does not offer the action (see [`Remote::new`]).
    Unavailable,
    AlreadyOn,
    NoDevice,
    Cancelled,
    AuthFailed(String),
    Bind(String),
}

pub struct Remote {
    auth: Arc<Auth>,
    hub: Hub,
    roots: RootsFn,
    port: u16,
    local: Arc<dyn LocalAuth>,
    available: bool,
    /// Held for the whole of `enable` (prompt included), so two clicks cannot open two prompts or two listeners. Nothing else takes it.
    enabling: Mutex<()>,
    /// The running server. Held only for an instant, never across the prompt: the screen reads `addr` while the prompt is up.
    server: Mutex<Option<Server>>,
}

impl Remote {
    /// `available` is whether this build may open the listener at all: the desktop passes `true` since the token is kept in the
    /// Keychain (#542) and the browser path is closed by default (#543). `port` 0 picks a free one.
    pub fn new(auth: Arc<Auth>, hub: Hub, roots: RootsFn, port: u16, local: Arc<dyn LocalAuth>, available: bool) -> Arc<Self> {
        Arc::new(Self { auth, hub, roots, port, local, available, enabling: Mutex::new(()), server: Mutex::new(None) })
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<Server>> {
        self.server.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn available(&self) -> bool {
        self.available
    }

    /// The address of the open listener, if any.
    pub fn addr(&self) -> Option<SocketAddr> {
        self.slot().as_ref().map(Server::addr)
    }

    /// The paired devices (the same store as `moe-daemon devices`).
    pub fn devices(&self) -> Vec<DeviceView> {
        self.auth.devices()
    }

    fn audit(&self, kind: &str, result: AuditResult, target: Option<String>) {
        let mut e = AuditEntry::new(kind, result);
        Actor::Host.stamp(&mut e);
        e.target = target;
        self.auth.audit(e);
    }

    /// Turns the listener on: available build, a device paired, the local prompt approved (in that order, and the prompt only when the rest can
    /// succeed), then the bind. A cancelled or failed prompt binds nothing. Blocks while the prompt is up.
    pub fn enable(&self) -> Result<SocketAddr, EnableError> {
        let _one_at_a_time = self.enabling.try_lock().map_err(|_| EnableError::AlreadyOn)?;
        if !self.available {
            tracing::info!("remote listener refused: not available in this build");
            return Err(EnableError::Unavailable);
        }
        if let Some(addr) = self.addr() {
            tracing::debug!(%addr, "remote listener is already on");
            return Err(EnableError::AlreadyOn);
        }
        if self.auth.device_count() == 0 {
            tracing::info!("remote listener refused: no device is paired");
            return Err(EnableError::NoDevice);
        }
        tracing::info!("asking the system to confirm turning the remote listener on");
        match self.local.confirm("Turn on remote access to Moe") {
            LocalAuthResult::Approved => {}
            LocalAuthResult::Cancelled => {
                tracing::info!("local authentication cancelled; the listener stays off");
                self.audit("remote_enable", AuditResult::Denied, Some("local auth cancelled".into()));
                return Err(EnableError::Cancelled);
            }
            LocalAuthResult::Failed(why) => {
                tracing::warn!(%why, "local authentication failed; the listener stays off");
                self.audit("remote_enable", AuditResult::Denied, Some("local auth failed".into()));
                return Err(EnableError::AuthFailed(why));
            }
        }
        // `open_listener` checks the devices again: the prompt can take a while and a device may have been revoked meanwhile.
        match open_listener(&self.hub, self.roots.clone(), self.port, &self.auth) {
            Ok(server) => {
                let addr = server.addr();
                *self.slot() = Some(server);
                tracing::info!(%addr, "remote listener on (loopback only)");
                self.audit("remote_enable", AuditResult::Ok, Some(addr.to_string()));
                Ok(addr)
            }
            Err(Refusal::NoDevice) => Err(EnableError::NoDevice),
            Err(Refusal::Bind(e)) => {
                tracing::warn!(error = %e, "remote listener did not open");
                self.audit("remote_enable", AuditResult::Error, None);
                Err(EnableError::Bind(e))
            }
        }
    }

    /// Closes the listener and every open socket now (dropping the server joins its threads). No prompt: turning off never needs proof.
    pub fn disable(&self) {
        let server = self.slot().take();
        if server.is_some() {
            tracing::info!("remote listener off; open connections closed");
            drop(server);
            self.audit("remote_disable", AuditResult::Ok, None);
        }
    }

    /// Revokes a device (id, prefix or name): its hash is deleted from the store and its open sockets close in the same step. When it was the
    /// last device the listener is closed too, since a listener needs a paired device.
    pub fn revoke(&self, reference: &str) -> Result<DeviceView, AdminError> {
        let d = self.auth.revoke(reference, &Actor::Host)?;
        tracing::info!(device = %d.id, "device revoked from the app");
        if self.auth.device_count() == 0 && self.addr().is_some() {
            tracing::info!("the last device was revoked; closing the remote listener");
            self.disable();
        }
        Ok(d)
    }

    /// Changes a paired device's scope as the host (`moe-daemon grant`, ADR 0064): audited by [`Auth::grant`], and a live session of the
    /// device reads the new scope at its next command.
    pub fn grant(&self, reference: &str, scope: Scope) -> Result<DeviceView, AdminError> {
        let d = self.auth.grant(reference, scope.as_str(), &Actor::Host)?;
        tracing::info!(device = %d.id, scope = scope.as_str(), "device scope changed from the app");
        Ok(d)
    }

    /// Opens a pairing window (card #749): the same code and loopback listener as `moe-daemon pair`, open until the window is dropped.
    pub fn open_pairing(&self, scope: Scope) -> Result<crate::cli::PairingWindow, String> {
        crate::cli::PairingWindow::open(&self.auth, scope, 0)
    }

    /// The [`Auth`] clock, in ms: what a pairing window's expiry is measured against.
    pub fn now_ms(&self) -> u64 {
        self.auth.now()
    }

    /// How long a device may stay unused before it is removed, in days (for the screen's hint).
    pub fn idle_days(&self) -> u64 {
        self.auth.config().idle_ms / (24 * 60 * 60 * 1000)
    }
}
