//! Moe's core with no window (ADR 0049 phase 2, ADR 0062, card #487).
//!
//! [`run`] starts what a desktop launch starts, minus the UI: the store, the plugin host, the [`moe_host::actor::HostActor`] with the
//! Host's own timers, a pump for what the Host parks in `Done`, and the sessions MCP socket. The network server of card #488 ([`net`]) exists only
//! in test builds until authentication lands (card #489); a shipped daemon binds nothing. It stops on
//! SIGTERM or SIGINT with the quit routine of the app (`lifecycle::quit_save`); holders keep running (ADR 0003).

mod mcp;
pub mod net;
mod pump;
pub mod service;

use std::path::PathBuf;

use moe_host::actor::HostActor;
use moe_host::ownership::{self, Owner};

/// What the command line gives `run`.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Refuse to start unless the data directory resolved from the environment is inside this one. The tests always pass a temporary
    /// HOME here, so no run of them can open the user's real `moe.db`.
    pub expect_data_dir_under: Option<PathBuf>,
}

#[derive(Debug)]
pub enum DaemonError {
    /// The guard of `--expect-data-dir-under`.
    DataDir { resolved: PathBuf, expected: PathBuf },
    /// Built with `moe-host/test-support` (Cargo unifies it into every binary of a `cargo test --workspace`): the store would be in memory and nothing would be saved.
    InMemoryStore,
    Ownership(ownership::OwnershipError),
    /// Something already answers on the sessions socket: a desktop of an older build that takes no lock, or another daemon.
    SocketInUse(PathBuf),
    Mcp(String),
    Signals(std::io::Error),
}

impl std::fmt::Display for DaemonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DaemonError::DataDir { resolved, expected } => write!(f, "the data directory {} is not inside {}; nothing was opened", resolved.display(), expected.display()),
            DaemonError::InMemoryStore => write!(f, "this binary was built with moe-host/test-support, so its store is in memory and nothing would be saved; build it with `cargo build -p moe-daemon`"),
            DaemonError::Ownership(e) => write!(f, "{e}"),
            DaemonError::SocketInUse(p) => write!(f, "something already answers on {}: a Moe is running on this data directory", p.display()),
            DaemonError::Mcp(e) => write!(f, "sessions MCP socket: {e}"),
            DaemonError::Signals(e) => write!(f, "signal handlers: {e}"),
        }
    }
}

impl std::error::Error for DaemonError {}

/// The setting that turns the network server on (off by default). Even when it is `true`, a build without the `test-listener` feature opens no
/// listener (see [`net`]); it logs why and carries on.
pub const REMOTE_SETTING: &str = "remote.enabled";
/// The port of the server, when it is on: `0` (the default) picks a free one. The address is always `127.0.0.1`.
pub const REMOTE_PORT_SETTING: &str = "remote.port";

/// Runs until SIGTERM or SIGINT. Prints one JSON line on stdout when ready (`{"event":"ready",...}`) and one when it has saved and is stopping.
pub fn run(opts: &Options) -> Result<(), DaemonError> {
    // 1. Nothing is opened before the data directory is the one the caller expects.
    let data_dir = moe_db::data_dir();
    if let Some(expected) = &opts.expect_data_dir_under
        && !data_dir.starts_with(expected)
    {
        return Err(DaemonError::DataDir { resolved: data_dir, expected: expected.clone() });
    }
    if moe_host::IN_MEMORY_STORE {
        return Err(DaemonError::InMemoryStore);
    }
    // 2. SIGTERM, SIGINT and SIGHUP are caught from here on and read by this thread at the end; the default action (dying unsaved) is gone.
    let mut signals = signal_hook::iterator::Signals::new([signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT, signal_hook::consts::SIGHUP]).map_err(DaemonError::Signals)?;
    // 3. One owner of the store; and nobody else on the sessions socket.
    let _owner = ownership::acquire(&data_dir, Owner::Daemon).map_err(DaemonError::Ownership)?;
    let sock = moe_mcp::socket_path();
    if std::os::unix::net::UnixStream::connect(&sock).is_ok() {
        return Err(DaemonError::SocketInUse(sock));
    }
    tracing::info!(version = moe_core::version::full(), data_dir = %data_dir.display(), "moe-daemon starting");

    // 4. The Host, booted as the desktop boots it.
    moe_host::store::prefill_settings();
    let settings = moe_host::settings::Settings::load();
    let lang = settings.lang.as_deref().and_then(moe_i18n::Lang::from_code).unwrap_or(moe_i18n::Lang::En);
    let remote = moe_host::store::setting(REMOTE_SETTING).is_some_and(|v| v == "true");
    let plugins = moe_plugins::Host::start(&moe_host::plugin_glue::builtin_plugins_dir(), &moe_plugins::plugins_dir(), &settings.plugins, &settings.plugin_approved, lang.code());
    let host = moe_host::lifecycle::boot_host(&settings, lang, plugins, moe_host::board::load_board_snapshot());
    let default_cwd = settings.cwd.clone().filter(|p| p.is_dir()).unwrap_or_else(moe_db::home_dir);
    let actor = HostActor::start(host);
    let handle = actor.handle();
    // The hub: the one handler of the protocol. The Host serves it on its own thread after every message; a WebSocket connection is a client of it.
    let hub = moe_host::hub::Hub::default();
    let shell = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    {
        let (hub, shell) = (hub.clone(), shell.clone());
        handle.set_hook(move |host| host.serve_hub_headless(&hub, &shell));
    }
    let waker = handle.clone();
    hub.set_waker(move || waker.wake());
    let pump = pump::start(&handle);
    // The saved sessions are in the Host before the socket opens: a caller's proof is checked against them, so a call that came first would
    // be treated as untrusted. (The transcripts load after, in the background; the pump applies them.)
    handle.call("startup", moe_host::host::Host::startup).ok_or(DaemonError::Mcp("the Host actor did not start".into()))?;

    // 5. The sessions MCP socket.
    mcp::listen(&sock, handle.clone(), default_cwd)?;
    // 5b. The network server: only when asked for, and only in a build that has one (test builds, until card #489).
    let server = if remote {
        let port = moe_host::store::setting(REMOTE_PORT_SETTING).and_then(|p| p.parse::<u16>().ok()).unwrap_or(0);
        start_server(&hub, port)
    } else {
        None
    };
    println!("{}", serde_json::json!({"event": "ready", "pid": std::process::id(), "data_dir": data_dir, "socket": sock, "remote_enabled": server.is_some(), "remote_addr": server_addr(server.as_ref())}));

    // 6. Until a signal.
    let signal = signals.forever().next();
    tracing::info!(?signal, "stop requested; saving");
    drop(server);
    pump.stop();
    let (stats, took) = moe_host::lifecycle::quit_save(&handle);
    tracing::info!(ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX), ?stats, "quit save done");
    println!("{}", serde_json::json!({"event": "stopped", "save_ms": u64::try_from(took.as_millis()).unwrap_or(u64::MAX)}));
    let _ = std::fs::remove_file(&sock);
    // The Host's thread and the plugin host stop with the actor; holders are not touched.
    drop(actor);
    Ok(())
}

#[cfg(feature = "test-listener")]
fn start_server(hub: &moe_host::hub::Hub, port: u16) -> Option<net::Server> {
    match net::start(hub.clone(), port, net::Config::default()) {
        Ok(s) => Some(s),
        Err(e) => {
            tracing::warn!(error = %e, "remote.enabled is set but the network server did not start");
            None
        }
    }
}

#[cfg(not(feature = "test-listener"))]
fn start_server(hub: &moe_host::hub::Hub, port: u16) -> Option<net::Server> {
    if let Err(e) = net::start(hub.clone(), port) {
        tracing::warn!(error = %e, "remote.enabled is set, but no listener is opened");
    }
    None
}

fn server_addr(server: Option<&net::Server>) -> Option<String> {
    server.map(|s| s.addr().to_string())
}
