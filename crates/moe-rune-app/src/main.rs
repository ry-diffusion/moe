//! Connects the new interface to a running Moe over its WebSocket listener (ADR 0063, 0077, 0087). It never opens the database.

use color_eyre::eyre::{Result, eyre};
use moe_host::ws_client::{WsClient, WsConfig};
use moe_i18n::Lang;
use moe_rune::app::{State, app};

const USAGE: &str = "usage: moe-rune <listener address> <pairing address> <pairing code>
In Moe: Settings, Remote, Pair device (Read), then Accept connections. Each start pairs a new device; revoke it there afterwards.";

fn main() -> Result<()> {
    color_eyre::install()?;
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [listener, pairing, code] = args.as_slice() else {
        return Err(eyre!(USAGE));
    };
    let cfg = WsConfig::new(listener, moe_rune_app::pair_to_read(pairing, code)?);
    let connect = Box::new(move |waker| {
        Box::new(WsClient::connect(cfg, Some(waker))) as Box<dyn moe_proto::client::Client>
    });
    app(State::new(Lang::detect(), connect)).run();
    Ok(())
}
