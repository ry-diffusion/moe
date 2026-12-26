//! Connects the new interface to the running Moe that owns the store: the one on this computer by its local channel (ADR 0139), others by their
//! WebSocket listener (ADR 0138). It opens the database only with `--owner` (ADR 0177).

use color_eyre::eyre::{Result, eyre};
use moe_app::launch::{HELP, opens_app};
use moe_host::orchestra::autopilot::in_rune_bundle;
use moe_host::ws_client::WsConfig;
use moe_i18n::{I18n, Lang};
use moe_rune::app::{State, app, limit_pictures, see_through};
use moe_rune_app::owner::{OWNER, run};
use moe_rune_app::{connection, disk, open, pages, pair_to_read, this_computer};

const USAGE: &str = "usage: moe-rune [<listener address> <pairing address> <pairing code>]...
       moe-rune --owner
With no arguments it connects to the Moe on this computer. Each group of three adds the Moe of another machine: there, Settings, Remote, Pair device (Read), then Accept connections. Each start pairs a new device; revoke it there afterwards.
With --owner it is the Moe of this computer: it opens the store itself, and does not start while another Moe has it.";

/// Opens the previous interface, on the same store.
const CLASSIC: &str = "--classic";

/// Becomes the program beside this one. The same process: the system still shows one Moe.
#[cfg(unix)]
fn classic(exe: &std::path::Path) -> Result<()> {
    use std::os::unix::process::CommandExt as _;
    let program = exe.with_file_name("Moe-classic");
    let error = std::process::Command::new(&program).exec();
    Err(eyre!("{}: {error}", program.display()))
}

#[cfg(not(unix))]
fn classic(_: &std::path::Path) -> Result<()> {
    Err(eyre!("{CLASSIC} is for the bundle of the Mac"))
}

fn main() -> Result<()> {
    color_eyre::install()?;
    let args: Vec<String> = std::env::args().collect();
    // What Moe runs itself with, when this program is its owner.
    if let Some(done) = moe_app::cli::subcommand(&args) {
        return done;
    }
    let args = &args[1..];
    if args.first().is_some_and(|a| a == OWNER) {
        return run(args);
    }
    // In a bundle where it is the app, it is Moe with no option at all, and the previous one is a program beside it.
    let bundled = std::env::current_exe()
        .ok()
        .filter(|exe| in_rune_bundle(exe));
    if let Some(exe) = bundled {
        match args.first().map(String::as_str) {
            Some(CLASSIC) if args.len() == 1 => return classic(&exe),
            first if opens_app(first) => return run(&[OWNER.into()]),
            _ => return Err(eyre!("{HELP}\n\n{CLASSIC} opens the previous interface")),
        }
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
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
    see_through(limit_pictures(app(state))).run();
    Ok(())
}
