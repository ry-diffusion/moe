//! The process that owns the store (ADR 0062, 0177): what the daemon and the new app start and stop alike. The Host, its timers, the pump, the
//! sessions MCP socket, the devices and the local channel are the same for both; what only a person's app does is its [`App`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::hub::Hub;
use moe_host::ownership::Ownership;
use moe_i18n::Lang;
use moe_proto::client::Client;

use crate::ask::Ask as _;
use crate::pump::Pump;
use crate::remote::{LocalAuth, Remote};
use crate::views::{Installed, Views};
use crate::window::{Waker, WindowClient};
use crate::{DaemonError, auth, cli, mcp, ports, pump, remote};

/// What an app with a person in front of it does of what the Host decides and cannot do itself. Called from the owner's own threads, never
/// from the actor's.
pub trait App: Send + Sync {
    /// Something to show, or a restart.
    fn effect(&self, host: &HostHandle, effect: moe_host::agent_event::UiEffect);
    /// An account reached its limit, or went to sleep for it.
    fn sleep(&self, host: &HostHandle, effect: moe_host::sleep_host::SleepEffect);
    /// A plugin asks for the clipboard, a file to be opened or a view of its own.
    fn plugin(&self, command: moe_plugins::Command);
    /// The computer is on battery and its lid must stay open for the agents to go on.
    fn lid(&self);
    /// An agent asked for a restart: saves, opens this program again and ends this one.
    fn restart(&self);
    /// An agent's browser tool (ADR 0190), for the session with this key.
    fn browser(&self, _session: String, _tool: String, _args: serde_json::Value, answer: Answer) {
        answer(Err("this Moe has no window with a browser".into()));
    }
    /// How long an agent's restart waits for a moment that interrupts nobody, before it is given up.
    fn restart_waits(&self) -> std::time::Duration {
        std::time::Duration::from_mins(10)
    }
}

/// The answer of a tool the window serves, called once, from any thread.
pub type Answer = Box<dyn FnOnce(Result<String, String>) + Send>;

/// Who is starting.
pub enum As {
    /// No window and nobody watching.
    Daemon,
    /// A person's app: what it does itself, how it asks who is at the keyboard, and the language of a store with none chosen.
    App { app: Arc<dyn App>, auth: Arc<dyn LocalAuth>, lang: Lang },
}

/// A running owner. Dropping it without [`Running::stop`] loses what was not saved yet.
pub struct Running {
    // In the order they end.
    #[cfg(unix)]
    local: Result<crate::local::LocalServer, String>,
    remote: Result<Arc<Remote>, String>,
    views: Arc<Views>,
    pump: Pump,
    sock: PathBuf,
    hub: Hub,
    actor: HostActor,
    _owner: Ownership,
}

/// Starts all of it on the store `owner` holds. A program refuses [`moe_host::IN_MEMORY_STORE`] before this: only a test may start on one.
pub fn start(owner: Ownership, who: As) -> Result<Running, DaemonError> {
    let data_dir = owner.dir().to_path_buf();
    let sock = moe_mcp::socket_path();
    if moe_mcp::socket_answers(&sock) {
        return Err(DaemonError::SocketInUse(sock));
    }
    tracing::info!(version = moe_core::version::full(), data_dir = %data_dir.display(), app = matches!(who, As::App { .. }), "starting as the owner of the store");
    let (app, local_auth, default_lang) = match who {
        As::Daemon => (None, None, Lang::En),
        As::App { app, auth, lang } => (Some(app), Some(auth), lang),
    };

    // The Host, booted as the desktop boots it.
    moe_host::store::prefill_settings();
    let settings = moe_host::settings::Settings::load();
    let lang = settings.lang.as_deref().and_then(Lang::from_code).unwrap_or(default_lang);
    let plugins = moe_plugins::Host::start(&moe_host::plugin_glue::builtin_plugins_dir(), &moe_plugins::plugins_dir(), &settings.plugins, &settings.plugin_approved, lang.code());
    let mut host = moe_host::lifecycle::boot_host(&settings, lang, plugins, moe_host::board::load_board_snapshot());
    // No window and no person watching: Autopilot starts workers only where a project turned it on by name (ADR 0062, card #559).
    host.headless = app.is_none();
    host.closes_tabs = true;
    host.new_session = new_session(&settings, app.is_some());
    if app.is_some() {
        host.auto_archive = settings.auto_archive.unwrap_or(true);
    }
    let on: Vec<String> = host.projects.iter().filter(|p| host.autopilot_on(p)).map(|p| p.display().to_string()).collect();
    tracing::info!(autopilot_projects = ?on, "Autopilot is on for the projects listed");

    let actor = HostActor::start(host);
    let handle = actor.handle();
    // The hub: the one handler of the protocol. The Host serves it on its own thread after every message; a connection is a client of it.
    let hub = Hub::default();
    let shell = Arc::new(std::sync::Mutex::new(Vec::new()));
    {
        let (hub, shell) = (hub.clone(), shell.clone());
        handle.set_hook(move |host| host.serve_hub_headless(&hub, &shell));
    }
    let waker = handle.clone();
    hub.set_waker(move || waker.wake());
    let pump = pump::start(&handle, hub.clone(), app.clone());
    // The GitHub watchers (ADR 0022) are polled by the Host's own timer, as in the app (card #562).
    handle.post_named("start_check_timer", |host| host.start_check_timer());
    // Card #824: the run_task monitor, as in the app.
    handle.post_named("start_run_tasks", |host| host.start_run_tasks());
    // The saved sessions are in the Host before the socket opens: a caller's proof is checked against them, so a call that came first would
    // be treated as untrusted. (The transcripts load after, in the background; the pump applies them.)
    handle.call("startup", Host::startup).ok_or(DaemonError::Mcp("the Host actor did not start".into()))?;
    // Before a client asks for the projects: their icons are looked for on a thread of their own (MOE-1179).
    handle.post_named("discover_icons", Host::discover_icons);
    let views = Views::new(Box::new(Installed::new(&data_dir, app.is_none())));

    // Without the devices or the local channel the Host still does its work, so a failure is only told.
    // In a test build the rest of the store is in memory, and so is this.
    let devices = if moe_host::IN_MEMORY_STORE { moe_db::Db::memory() } else { moe_db::Db::open_default() };
    let auth = devices
        .map(|db| auth::Auth::new(db, auth::system_clock(), auth::AuthConfig::default(), Some(cli::audit_file(&data_dir))))
        .map_err(|e| format!("the device store did not open: {e}"));
    let remote = auth.map(|auth| {
        let roots = remote::roots_of(&handle);
        match local_auth {
            Some(ask) => {
                let remote = Remote::new(auth, hub.clone(), roots, crate::service::DEFAULT_LISTEN_PORT, ask, true);
                // Before it dials: the first thing the account says is where the links of a view lead.
                remote.set_views(views.clone());
                if crate::admin::may_connect().is_ok() {
                    crate::links::resume(&remote);
                }
                remote
            }
            None => {
                let remote = Remote::headless(auth, hub.clone(), roots);
                remote.set_views(views.clone());
                // Only an account, which who has a shell here put it in (`moe-daemon account`).
                crate::links::resume(&remote);
                remote
            }
        }
    });
    mcp::listen(&sock, handle.clone(), hub.clone(), app, views.clone(), remote.as_ref().ok().map(Arc::downgrade))?;
    crate::served::watch(&views, ports::Ports::announced(ports::of_host(&handle)), crate::served::written(&handle));
    #[cfg(unix)]
    let local = remote
        .clone()
        .and_then(|remote| crate::local::open_with(&owner, &remote, ports::Ports::announced(ports::of_host(&handle))).map_err(|e| e.to_string()))
        .inspect_err(|why| tracing::warn!(%why, "the local channel is not open"));
    Ok(Running {
        #[cfg(unix)]
        local,
        remote,
        views,
        pump,
        sock,
        hub,
        actor,
        _owner: owner,
    })
}

/// What a session starts with when nothing else says: what the person last picked, in an app.
fn new_session(s: &moe_host::settings::Settings, app: bool) -> moe_host::orchestra::spawn::NewSessionDefaults {
    let mut d = moe_host::orchestra::spawn::NewSessionDefaults::default();
    if let Some(cwd) = s.cwd.clone().filter(|p| p.is_dir()) {
        d.cwd = cwd;
    }
    if app {
        d.agent = s.agent.as_deref().and_then(moe_acp::AgentKind::from_code).unwrap_or(d.agent);
        d.level = s.level.as_deref().and_then(|l| moe_core::Level::ALL.into_iter().find(|x| x.code() == l)).unwrap_or(d.level);
        d.perm_mode = s.perm_mode.clone().unwrap_or(d.perm_mode);
    }
    d
}

impl Running {
    pub fn handle(&self) -> HostHandle {
        self.actor.handle()
    }

    pub fn socket(&self) -> &Path {
        &self.sock
    }

    pub fn remote(&self) -> &Result<Arc<Remote>, String> {
        &self.remote
    }

    /// The local channel's socket, when it is open.
    pub fn local_socket(&self) -> Option<PathBuf> {
        #[cfg(unix)]
        return self.local.as_ref().ok().map(|l| l.path().to_path_buf());
        #[cfg(not(unix))]
        None
    }

    /// The pages of this owner's engine.
    pub fn views(&self) -> Arc<Views> {
        self.views.clone()
    }

    /// Makes clients for a window of this process. It holds nothing of the owner that would keep it from ending.
    pub fn clients(&self) -> impl Fn(Waker) -> Box<dyn Client + Send> + Send + Sync + 'static {
        let (handle, hub) = (self.handle(), self.hub.clone());
        let remote = self.remote.as_ref().ok().cloned();
        let ports = ports::Ports::announced(ports::of_host(&handle));
        let views = self.views.clone();
        move |waker| Box::new(WindowClient::open(&handle, &hub, remote.as_ref(), views.clone(), ports.clone(), waker))
    }

    /// Closes the doors, saves and ends. The agents go on under their holders (ADR 0003), and the store is free when this returns.
    pub fn stop(self) -> (moe_host::store::QuitStats, std::time::Duration) {
        if let Ok(remote) = &self.remote {
            remote.stop();
        }
        #[cfg(unix)]
        drop(self.local);
        self.pump.stop();
        self.views.shutdown();
        let saved = moe_host::lifecycle::quit_save(&self.actor.handle());
        tracing::info!(ms = u64::try_from(saved.1.as_millis()).unwrap_or(u64::MAX), stats = ?saved.0, "quit save done");
        let _ = std::fs::remove_file(&self.sock);
        // The Host's thread and the plugin host stop with the actor; holders are not touched.
        drop(self.actor);
        saved
    }
}
