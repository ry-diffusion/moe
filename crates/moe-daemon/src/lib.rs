//! Moe's core with no window (ADR 0049 phase 2, ADR 0062, card #487).
//!
//! [`run`] starts what a desktop launch starts, minus the UI: the store, the plugin host, the [`moe_host::actor::HostActor`] with the
//! Host's own timers, a pump for what the Host parks in `Done`, and the sessions MCP socket. The network server ([`net`], cards #488 and
//! #489) opens only with `--listen`, on loopback, with a paired device, and every route needs a device token. The user's own apps on the same
//! computer come in by the local channel ([`local`], ADR 0139), which is no network socket. It stops on
//! SIGTERM or SIGINT with the quit routine of the app (`lifecycle::quit_save`); holders keep running (ADR 0003).
#![cfg_attr(test, allow(clippy::disallowed_methods))] // tests may spawn unnamed threads

pub mod admin;
mod ask;
mod stop;
pub mod audit;
pub mod auth;
pub mod browser;
pub mod cli;
pub mod design;
#[cfg(unix)]
pub mod exec_stream;
pub mod devbox;
pub mod limits;
pub mod links;
mod machines;
pub mod machines_file;
#[cfg(unix)]
pub mod local;
pub mod mcp;
pub mod net;
pub mod owner;
pub mod platform;
pub mod policy;
pub mod ports;
pub mod pump;
pub mod release;
pub mod remote;
mod restart;
pub mod secret;
mod served;
mod tests_live;
pub mod service;
pub mod streams;
pub mod term_stream;
pub mod uploads;
pub mod views;
pub mod web;
pub mod window;

use std::path::PathBuf;

use moe_host::ownership::{self, Owner};

/// What the command line gives `run`.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Refuse to start unless the data directory resolved from the environment is inside this one. The tests always pass a temporary
    /// HOME here, so no run of them can open the user's real `moe.db`.
    pub expect_data_dir_under: Option<PathBuf>,
    /// `--listen [port]`: open the protocol server on `127.0.0.1` (`Some(0)` picks a free port). Off by default, and with no setting or
    /// environment variable that turns it on (ADR 0049 section 7.1). It opens only when at least one device is paired.
    pub listen: Option<u16>,
    /// `--forward-ports`: offer the listening ports of the processes Moe started and forward those a device is allowed (card #607, ADR 0049
    /// section 6). Debug builds only until the security review passes: a release build refuses to start with it.
    pub forward_ports: bool,
    /// `--web-bundle <dir>`: serve the `moe-web-app` bundle in this directory (verified against its manifest) on the listener (card #723,
    /// ADR 0100). Only has an effect with `--listen`; a bundle that does not verify stops the listener from opening.
    pub web_bundle: Option<PathBuf>,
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
    /// `--forward-ports` in a release build.
    ForwardPortsDebugOnly,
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
            DaemonError::ForwardPortsDebugOnly => write!(f, "--forward-ports is available in debug builds only until its security review passes (card #607)"),
        }
    }
}

impl std::error::Error for DaemonError {}

/// The log filter of the daemon: `RUST_LOG` (or `default`), and then, whatever it says, no log lines from the WebSocket library. At `trace` it
/// prints the payload of every frame it sends and receives, which would put a device's token (the pairing reply) and the hello of every
/// client in the log (ADR 0049 section 7.5: tokens never reach a log).
pub fn log_filter(default: &str) -> tracing_subscriber::EnvFilter {
    let base = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default));
    match "tungstenite=off".parse() {
        Ok(off) => base.add_directive(off),
        Err(_) => base,
    }
}

/// Runs until SIGTERM or SIGINT. Prints one JSON line on stdout when ready (`{"event":"ready",...}`) and one when it has saved and is stopping.
pub fn run(opts: &Options) -> Result<(), DaemonError> {
    if opts.forward_ports && !cfg!(debug_assertions) {
        return Err(DaemonError::ForwardPortsDebugOnly);
    }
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
    let mut signals = stop::StopSignals::install().map_err(DaemonError::Signals)?;
    // 3. One owner of the store.
    let owner = ownership::acquire(&data_dir, Owner::Daemon).map_err(DaemonError::Ownership)?;
    // 4. The Host, the sessions MCP socket and the local channel.
    let running = owner::start(owner, owner::As::Daemon)?;
    let remote = running.remote().clone();
    // 5. The network server: only when asked for with `--listen`, only on loopback, and only when a device is paired (ADR 0049 section 7.1).
    let (addr, refused) = match opts.listen {
        None => (None, None),
        Some(port) => start_server(remote.clone(), port, opts.forward_ports, opts.web_bundle.as_deref()),
    };
    println!("{}", serde_json::json!({"event": "ready", "pid": std::process::id(), "data_dir": data_dir, "socket": running.socket(), "local_socket": running.local_socket(), "remote_enabled": addr.is_some(), "remote_addr": addr, "remote_refused": refused}));

    // 6. Until a signal.
    let signal = signals.wait();
    tracing::info!(?signal, "stop requested; saving");
    let (_, took) = running.stop();
    println!("{}", serde_json::json!({"event": "stopped", "save_ms": u64::try_from(took.as_millis()).unwrap_or(u64::MAX)}));
    Ok(())
}

/// Opens the server, or says why not (the rules live in [`remote::Remote::listen`], shared with the desktop's Settings action).
fn start_server(remote: Result<std::sync::Arc<remote::Remote>, String>, port: u16, forward_ports: bool, web_bundle: Option<&std::path::Path>) -> (Option<String>, Option<String>) {
    let refuse = |why: String| {
        tracing::warn!("--listen given, but no listener is opened: {why}");
        (None, Some(why))
    };
    let remote = match remote {
        Ok(remote) => remote,
        Err(e) => return refuse(e),
    };
    let mut streams = streams::StreamsConfig::default();
    if forward_ports {
        tracing::warn!("--forward-ports: ports of the processes Moe started can be forwarded to a device that was allowed them (debug build, security review pending)");
        streams.ports = ports::Ports::new(ports::moe_started(), ports::DEFAULT_INTERVAL);
    }
    let bundle = match web_bundle.map(web::Bundle::load).transpose() {
        Ok(b) => b.map(std::sync::Arc::new),
        Err(e) => return refuse(e.to_string()),
    };
    if let Some(b) = &bundle {
        tracing::info!(files = b.len(), "serving the verified web bundle (public static files; /v1 still needs a token)");
    }
    match remote.listen(port, streams, bundle) {
        Ok(addr) => (Some(addr.to_string()), None),
        Err(e) => refuse(e.to_string()),
    }
}
