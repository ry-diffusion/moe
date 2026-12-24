//! Connects the new interface to the running Moe that owns the store, over its WebSocket listener (ADR 0138). It never opens the database.

use color_eyre::eyre::{Result, eyre};
use moe_host::ws_client::WsConfig;
use moe_i18n::Lang;
use moe_rune::app::{State, app};
use moe_rune_app::{connection, pair_to_read};

const USAGE: &str = "usage: moe-rune <listener address> <pairing address> <pairing code> [the same three for another Moe]...
In Moe: Settings, Remote, Pair device (Read), then Accept connections. Each start pairs a new device; revoke it there afterwards.";

fn main() -> Result<()> {
    color_eyre::install()?;
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || !args.len().is_multiple_of(3) {
        return Err(eyre!(USAGE));
    }
    let mut connections = Vec::new();
    for host in args.chunks_exact(3) {
        let cfg = WsConfig::new(&host[0], pair_to_read(&host[1], &host[2])?);
        connections.push(connection(cfg));
    }
    app(State::new(Lang::detect(), connections)).run();
    Ok(())
}
