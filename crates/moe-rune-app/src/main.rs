//! Connects the new interface to the running Moe that owns the store: the one on this computer by its local channel (ADR 0139), others by their
//! WebSocket listener (ADR 0138). It never opens the database.

use color_eyre::eyre::{Result, eyre};
use moe_host::ws_client::WsConfig;
use moe_i18n::{I18n, Lang};
use moe_rune::app::{State, app, limit_pictures};
use moe_rune_app::{connection, disk, open, pages, pair_to_read, this_computer};

const USAGE: &str = "usage: moe-rune [<listener address> <pairing address> <pairing code>]...
With no arguments it connects to the Moe on this computer. Each group of three adds the Moe of another machine: there, Settings, Remote, Pair device (Read), then Accept connections. Each start pairs a new device; revoke it there afterwards.";

fn main() -> Result<()> {
    color_eyre::install()?;
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.len().is_multiple_of(3) {
        return Err(eyre!(USAGE));
    }
    let lang = Lang::detect();
    let here = I18n::new(lang).t("rune-this-computer");
    let mut connections = vec![this_computer(here, moe_host::local::my_socket())];
    for host in args.chunks_exact(3) {
        let cfg = WsConfig::new(&host[0], pair_to_read(&host[1], &host[2])?);
        connections.push(connection(cfg));
    }
    let mut state = State::new(lang, connections);
    state.disk = disk(open);
    state.browser.opens = pages();
    limit_pictures(app(state)).run();
    Ok(())
}
