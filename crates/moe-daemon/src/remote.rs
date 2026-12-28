//! The one owner of the protocol listener, for the headless daemon and for the desktop app (card #546, ADR 0064 item 4).
//!
//! `open_listener` is the only place that checks "a device is paired", builds the [`net::Config`] and calls [`net::start`] (loopback only:
//! [`net::start`] has no address parameter). `moe-daemon run --listen` calls it at start through [`Remote::listen`]; the desktop's Settings
//! action through [`Remote::enable`], after the macOS prompt. [`Remote`] adds what only a person at the keyboard needs: an off-by-default switch whose state
//! is in memory (it is off at every start, whatever the stored preference says), a local-authentication step that comes *before* anything
//! binds, and revoke that closes the revoked device's sockets in the same step as it deletes its hash.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use moe_host::hub::Hub;
use moe_host::token_store::TokenStore;

use crate::ask::Ask as _;
use crate::audit::{AuditEntry, AuditResult};
use crate::auth::{Actor, AdminError, Auth, DeviceView};
use crate::cli::PairingWindow;
use crate::links::{Links, Offer};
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

/// Opens the `/v1` server on `127.0.0.1:port` (0 = a free port), only when at least one device is paired. `streams` is what the server
/// serves (the daemon's `--forward-ports` passes forwarded ports here); with no `bundle` of the web app (card #723) every static path is a
/// 404. The commands about devices are answered by `remote`.
fn open_listener(remote: &Arc<Remote>, port: u16, streams: crate::streams::StreamsConfig, bundle: Option<Arc<crate::web::Bundle>>) -> Result<Server, Refusal> {
    if remote.auth.device_count() == 0 {
        return Err(Refusal::NoDevice);
    }
    let mut cfg = config(remote);
    cfg.streams = streams;
    cfg.bundle = bundle;
    cfg.web = crate::browser::configured(remote.data_dir.clone());
    net::start(remote.hub.clone(), port, cfg).map_err(|e| Refusal::Bind(e.to_string()))
}

/// What a connection of a device needs of this Moe.
pub(crate) fn config(remote: &Arc<Remote>) -> Config {
    let mut cfg = Config::new(remote.auth.clone(), Role::Main);
    cfg.project_roots = Some(remote.roots.clone());
    cfg.remote = Arc::downgrade(remote);
    cfg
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

/// The setting with the name of the machine this Moe is opened through, kept between two starts.
pub(crate) const THROUGH: &str = "open_through";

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
    /// The pairing a client opened (`PairDevice`), with the devices there were before it. The screen of the current app holds its own.
    pairing: Mutex<Option<(PairingWindow, Vec<String>)>>,
    /// The code of another machine that is on screen.
    there: std::sync::Mutex<Option<crate::devbox::CodeThere>>,
    data_dir: PathBuf,
    /// The program that reaches the machines that run tasks.
    ssh: Mutex<String>,
    /// The Moes that are opened through this one, and the one this Moe is opened through (ADR 0192).
    links: Links,
    offer: Mutex<Option<Offer>>,
    /// The designs open in the web editor (ADR 0196).
    designs: Arc<crate::design::Designs>,
    /// The pages of this Host's engine (ADR 0197).
    views: std::sync::OnceLock<Arc<crate::views::Views>>,
}

impl Remote {
    /// `available` is whether this build may open the listener at all: the desktop passes `true` since the token is kept in the
    /// Keychain (#542) and the browser path is closed by default (#543). `port` 0 picks a free one.
    pub fn new(auth: Arc<Auth>, hub: Hub, roots: RootsFn, port: u16, local: Arc<dyn LocalAuth>, available: bool) -> Arc<Self> {
        Self::new_in(moe_host::settings::data_dir(), auth, hub, roots, port, local, available)
    }

    /// With its own files in `data_dir`: two of them in one process are two computers.
    pub fn new_in(data_dir: PathBuf, auth: Arc<Auth>, hub: Hub, roots: RootsFn, port: u16, local: Arc<dyn LocalAuth>, available: bool) -> Arc<Self> {
        // A test reaches no machine: it gives a script of its own.
        let ssh = if moe_host::IN_MEMORY_STORE { "/nonexistent/ssh" } else { "ssh" };
        let designs = crate::design::Designs::new(&data_dir);
        Arc::new(Self { auth, hub, roots, port, local, available, enabling: Mutex::new(()), server: Mutex::new(None), pairing: Mutex::new(None), there: std::sync::Mutex::default(), data_dir, ssh: Mutex::new(ssh.into()), links: Links::default(), offer: Mutex::new(None), designs, views: std::sync::OnceLock::new() })
    }

    /// Before a connection is served: what its view commands and streams reach.
    pub fn set_views(&self, views: Arc<crate::views::Views>) {
        let _ = self.views.set(views);
    }

    pub fn views(&self) -> Option<Arc<crate::views::Views>> {
        self.views.get().cloned()
    }

    /// The one of a Moe with no window: the prompt is of the desktop, so only [`Remote::listen`] opens the listener (ADR 0049 section 7.1).
    pub fn headless(auth: Arc<Auth>, hub: Hub, roots: RootsFn) -> Arc<Self> {
        struct NoPrompt;
        impl LocalAuth for NoPrompt {
            fn confirm(&self, _: &str) -> LocalAuthResult {
                LocalAuthResult::Failed("no one to ask".into())
            }
        }
        Self::new(auth, hub, roots, 0, Arc::new(NoPrompt), false)
    }

    /// Opens the listener at the start of a daemon that was asked to (`--listen`): the command line is the person's word.
    pub fn listen(self: &Arc<Self>, port: u16, streams: crate::streams::StreamsConfig, bundle: Option<Arc<crate::web::Bundle>>) -> Result<SocketAddr, Refusal> {
        let server = open_listener(self, port, streams, bundle)?;
        let addr = server.addr();
        *self.slot() = Some(server);
        Ok(addr)
    }

    /// Closes the listener because the process ends: nobody turned it off.
    pub fn stop(&self) {
        self.hang_up();
        let server = self.slot().take();
        drop(server);
        self.designs.stop();
    }

    pub fn designs(&self) -> &Arc<crate::design::Designs> {
        &self.designs
    }

    pub fn links(&self) -> &Links {
        &self.links
    }

    fn offer_slot(&self) -> std::sync::MutexGuard<'_, Option<Offer>> {
        self.offer.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Lets the devices of the Moe at `machine` open this one through it, once the person here confirms. It lasts until it is turned off, also
    /// when Moe is closed and opened ([`Remote::resume`]). Blocks while the prompt is up.
    pub fn offer(self: &Arc<Self>, machine: &str, reach: crate::links::Reach) -> Result<(), EnableError> {
        let _one_at_a_time = self.enabling.try_lock().map_err(|_| EnableError::AlreadyOn)?;
        if !self.available {
            return Err(EnableError::Unavailable);
        }
        self.confirmed("Let the devices of another computer's Moe open this one", "offer_through")?;
        self.hang_up();
        self.is_of(None);
        self.go_through(machine, reach, machine.into())?;
        moe_host::store::set_setting("keep the machine this Moe opens through", THROUGH, machine);
        Ok(())
    }

    fn go_through(self: &Arc<Self>, machine: &str, reach: crate::links::Reach, said: String) -> Result<(), EnableError> {
        let offer = Offer::start(Arc::downgrade(self), machine.into(), reach).map_err(|e| EnableError::Bind(e.to_string()))?;
        *self.offer_slot() = Some(offer);
        self.audit("offer_through", AuditResult::Ok, Some(said));
        Ok(())
    }

    /// At the start of Moe: opens through the machine the person left on, without asking again. `reach` is the way there, and `None` when this
    /// Moe has no token of that machine: only what was confirmed and paired before comes back by itself.
    pub fn resume(self: &Arc<Self>, reach: impl FnOnce(&str) -> Option<crate::links::Reach>) {
        let may = |m: &String| !m.is_empty() && (self.available || moe_host::central::Central::parse(m).is_some());
        let Some(machine) = moe_host::store::setting(THROUGH).filter(may) else { return };
        let Ok(_one_at_a_time) = self.enabling.try_lock() else { return };
        if self.offer_slot().is_some() {
            return;
        }
        match reach(&machine) {
            Some(reach) => {
                if let Err(error) = self.go_through(&machine, reach, format!("{machine} (at the start)")) {
                    tracing::warn!(?error, %machine, "could not open through the other machine again");
                }
            }
            None => {
                tracing::info!(%machine, "not paired with the machine this Moe opened through; it stays off");
                self.forget_through(&machine);
            }
        }
    }

    /// Whose account this computer is in, for every client to show. In none, no link of a view leads here either.
    pub(crate) fn is_of(&self, whose: Option<moe_host::central::Whose>) {
        if whose.is_none()
            && let Some(views) = self.views()
        {
            views.set_door(None);
        }
        if moe_host::central::Whose::keep(whose) {
            self.hub.account_changed(self.now_ms());
        }
    }

    /// The next start does not go through `machine` by itself.
    pub(crate) fn forget_through(&self, machine: &str) {
        self.is_of(None);
        if moe_host::store::setting(THROUGH).as_deref() == Some(machine) {
            moe_host::store::set_setting("forget the machine this Moe opens through", THROUGH, "");
        }
    }

    /// Turns it off for good. No prompt, as with the listener.
    pub fn withdraw(&self) {
        moe_host::store::set_setting("forget the machine this Moe opens through", THROUGH, "");
        self.hang_up();
        self.is_of(None);
    }

    /// Hangs up, and closes what came through.
    fn hang_up(&self) {
        let offer = self.offer_slot().take();
        if offer.is_some() {
            drop(offer);
            self.audit("offer_through", AuditResult::Ok, Some("off".into()));
        }
    }

    /// Another Moe of the list ([`Remote::peers`]), for the window here to open it.
    pub fn way_to(&self, id: &str) -> Option<moe_host::ws_client::WsConfig> {
        self.offer_slot().as_ref().and_then(|o| o.way_to(id))
    }

    /// Who `by` can open from here, and who it could when they were on the line. A device of another Moe is not told of that one: it came
    /// from there.
    pub(crate) fn peers(&self, by: &Actor) -> Vec<moe_proto::Peer> {
        let mut all = self.on_the_line(by);
        for p in &mut all {
            p.name = moe_host::run_task::remote::title_of(&p.id).unwrap_or_else(|| moe_host::run_task::remote::called(&p.name));
        }
        all
    }

    /// Gives a computer of the account a name, there.
    pub(crate) fn name(&self, id: &str, name: &str) -> Result<(), String> {
        self.offer_slot().as_ref().ok_or("this Moe is in no account")?.name(id, name)
    }

    fn on_the_line(&self, by: &Actor) -> Vec<moe_proto::Peer> {
        // In an account, the computers are the ones of it: a Moe that was paired with this one before is there too, or is not the person's any
        // more. A device that came straight here, and not by the account, opens only the ones that dial this computer.
        let by_account = matches!(by, Actor::Local) || matches!(by, Actor::Device { id, .. } if id.starts_with("through-"));
        let hub = match self.offer_slot().as_ref().map(|o| (o.is_of_account(), o.others())) {
            Some((true, others)) if by_account => return others,
            // A device of the hub is not told of it: it came from there.
            Some((false, others)) if matches!(by, Actor::Local) => others,
            _ => Vec::new(),
        };
        let mut all = self.links.peers();
        for (d, kind) in self.auth.moes() {
            let name = crate::links::called(&d.name);
            // A computer that paired again is the same one, under another id.
            if !all.iter().any(|p| p.id == d.id || p.name == name) {
                all.push(moe_proto::Peer { id: d.id, name, since: d.last_seen, away: true, kind });
            }
        }
        all.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        hub.into_iter().chain(all).collect()
    }

    pub fn through(&self) -> Option<moe_proto::Through> {
        self.offer_slot().as_ref().map(Offer::through)
    }

    /// The person's word at the system's prompt; what they were asked for `what` is in the log.
    fn confirmed(&self, reason: &str, what: &'static str) -> Result<(), EnableError> {
        match self.local.confirm(reason) {
            LocalAuthResult::Approved => Ok(()),
            LocalAuthResult::Cancelled => {
                tracing::info!(what, "local authentication cancelled; nothing opens");
                self.audit(what, AuditResult::Denied, Some("local auth cancelled".into()));
                Err(EnableError::Cancelled)
            }
            LocalAuthResult::Failed(why) => {
                tracing::warn!(what, %why, "local authentication failed; nothing opens");
                self.audit(what, AuditResult::Denied, Some("local auth failed".into()));
                Err(EnableError::AuthFailed(why))
            }
        }
    }

    pub fn auth(&self) -> &Arc<Auth> {
        &self.auth
    }

    pub(crate) fn hub(&self) -> &Hub {
        &self.hub
    }

    pub(crate) fn roots(&self) -> &RootsFn {
        &self.roots
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub(crate) fn ssh(&self) -> String {
        self.ssh.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// For tests: a script in place of `ssh`.
    #[doc(hidden)]
    pub fn set_ssh(&self, program: &str) {
        *self.ssh.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = program.into();
    }

    /// Where the tokens of the other Moes are kept; the tests' store is a file of their own, never the user's keychain.
    pub(crate) fn tokens(&self) -> TokenStore {
        if moe_host::IN_MEMORY_STORE { TokenStore::file_only(self.data_dir.join("secrets")) } else { TokenStore::system(&self.data_dir) }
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
    pub fn enable(self: &Arc<Self>) -> Result<SocketAddr, EnableError> {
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
        self.confirmed("Turn on remote access to Moe", "remote_enable")?;
        // `open_listener` checks the devices again: the prompt can take a while and a device may have been revoked meanwhile.
        match self.listen(self.port, crate::streams::StreamsConfig::default(), crate::web::of_this_app()) {
            Ok(addr) => {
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
        self.revoke_by(reference, &Actor::Host)
    }

    pub(crate) fn revoke_by(&self, reference: &str, by: &Actor) -> Result<DeviceView, AdminError> {
        let d = self.auth.revoke(reference, by)?;
        tracing::info!(device = %d.id, "device revoked from the app");
        self.close_without_devices();
        Ok(d)
    }

    /// Takes every device off, and closes the listener nobody can use any more.
    pub(crate) fn revoke_all(&self, by: &Actor) {
        let n = self.auth.revoke_all(by);
        tracing::info!(devices = n, "every device revoked from the app");
        self.close_without_devices();
    }

    fn close_without_devices(&self) {
        if self.auth.device_count() == 0 && self.addr().is_some() {
            tracing::info!("the last device was revoked; closing the remote listener");
            self.disable();
        }
    }

    /// Changes a paired device's scope as the host (`moe-daemon grant`, ADR 0064): audited by [`Auth::grant`], and a live session of the
    /// device reads the new scope at its next command.
    pub fn grant(&self, reference: &str, scope: Scope) -> Result<DeviceView, AdminError> {
        let d = self.auth.grant(reference, scope.as_str(), &Actor::Host)?;
        tracing::info!(device = %d.id, scope = scope.as_str(), "device scope changed from the app");
        Ok(d)
    }

    /// The port after the server's own, so a tunnel is told once where the pairing page is; any free one while another program has it.
    fn pairing_port(&self) -> u16 {
        let next = self.port.checked_add(1).filter(|_| self.port > 0);
        next.filter(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok()).unwrap_or(0)
    }

    /// Opens a pairing window (card #749): the same code and loopback listener as `moe-daemon pair`, open until the window is dropped.
    pub fn open_pairing(&self, scope: Scope) -> Result<PairingWindow, String> {
        PairingWindow::open(&self.auth, scope, self.pairing_port())
    }

    fn pairing_slot(&self) -> std::sync::MutexGuard<'_, Option<(PairingWindow, Vec<String>)>> {
        self.pairing.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Opens the pairing of a client, in place of the one that was open. It closes by itself once a device paired or the code expired.
    pub(crate) fn pair(self: &Arc<Self>, scope: Scope) -> Result<PairingCodeView, String> {
        let known = self.devices().into_iter().map(|d| d.id).collect();
        // The old one has the port.
        self.stop_pairing();
        let window = self.open_pairing(scope)?;
        let view = PairingCodeView { code: window.code().to_string(), uri: window.uri(), addr: window.addr(), expires_at_ms: window.expires_at_ms() };
        let old = self.pairing_slot().replace((window, known));
        drop(old);
        let (remote, addr) = (Arc::downgrade(self), view.addr);
        std::thread::Builder::new()
            .name("moe-pairing".into())
            .spawn(move || while remote.upgrade().is_some_and(|r| r.pairing().is_some_and(|p| p.address == addr.to_string())) { std::thread::sleep(Duration::from_millis(500)) })
            .map_err(|e| e.to_string())?;
        Ok(view)
    }

    /// The client's pairing while its code still works.
    pub(crate) fn pairing(&self) -> Option<moe_proto::PairingState> {
        let devices = self.devices();
        let mut slot = self.pairing_slot();
        let over = |(w, known): &(PairingWindow, Vec<String>)| self.now_ms() >= w.expires_at_ms() || devices.iter().any(|d| !known.contains(&d.id));
        if slot.as_ref().is_some_and(over) {
            let old = slot.take();
            drop(slot);
            drop(old);
            return None;
        }
        slot.as_ref().map(|(w, _)| moe_proto::PairingState { address: w.addr().to_string(), scope: w.scope().as_str().into(), expires_at: i64::try_from(w.expires_at_ms() / 1000).unwrap_or(i64::MAX) })
    }

    /// The same with a code of `host`, the Moe that opens this one for its devices.
    pub(crate) fn pair_there(&self, host: &str, scope: Scope) -> Result<moe_proto::PairingCode, String> {
        self.stop_pairing();
        let setup = crate::devbox::Setup::to_reach(&self.ssh(), host, Arc::new(self.tokens()), self.data_dir().to_path_buf()).map_err(|e| e.to_string())?;
        let of = crate::devbox::code_there(&setup, scope == Scope::Read).map_err(|e| e.to_string())?;
        let until = self.now_ms() + self.auth.config().code_ttl_ms;
        let view = moe_proto::PairingCode { code: of.code().into(), uri: String::new(), address: String::new(), scope: scope.as_str().into(), expires_at: i64::try_from(until / 1000).unwrap_or(i64::MAX) };
        *self.there() = Some(of);
        Ok(view)
    }

    fn there(&self) -> std::sync::MutexGuard<'_, Option<crate::devbox::CodeThere>> {
        self.there.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn paired_there(&self) -> Option<String> {
        self.there().as_ref()?.paired()
    }

    pub(crate) fn stop_pairing(&self) {
        let old = self.pairing_slot().take();
        drop(old);
        let there = self.there().take();
        drop(there);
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

/// What the client that opened a pairing is told, once.
pub(crate) struct PairingCodeView {
    pub(crate) code: String,
    pub(crate) uri: String,
    pub(crate) addr: SocketAddr,
    pub(crate) expires_at_ms: u64,
}

/// How a [`Config`] reaches the [`Remote`] that owns its server, without keeping it alive.
pub type RemoteRef = Weak<Remote>;
