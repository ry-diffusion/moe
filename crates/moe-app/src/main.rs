//! Connects the window to the running Moe that owns the store: the one on this computer by its local channel (ADR 0139), others by their
//! WebSocket listener (ADR 0138). It opens the database only with `--owner` (ADR 0177).

use color_eyre::eyre::{Result, eyre};
use moe_app::launch::{HELP, opens_app};
use moe_app::owner::{OWNER, run};
use moe_app::{connection, disk, open, pages, pair_to_read, this_computer};
use moe_host::orchestra::autopilot::in_app_bundle;
use moe_host::ws_client::WsConfig;
use moe_i18n::{I18n, Lang};
use moe_ui::app::{State, limit_pictures, see_through};
use moe_ui::menu_bar::app_with_bar;

const USAGE: &str = "usage: moe-app [<listener address> <pairing address> <pairing code>]...
       moe-app --owner
With no arguments it connects to the Moe on this computer; where there is no bundle (Linux, Windows) and none is open, it is that Moe. Each group of three adds the Moe of another machine: there, Settings, Remote, Pair device (Read), then Accept connections. Each start pairs a new device; revoke it there afterwards.
With --owner it is the Moe of this computer: it opens the store itself, and does not start while another Moe has it.";

fn main() -> Result<()> {
    color_eyre::install()?;
    let args: Vec<String> = std::env::args().collect();
    // What Moe runs itself with, when this program is its owner.
    if let Some(done) = moe_app::cli::subcommand(&args) {
        return done;
    }
    // SAFETY: no thread exists yet.
    #[allow(unsafe_code)]
    unsafe {
        moe_host::inherited_env::strip();
    }
    let args = &args[1..];
    if args.first().is_some_and(|a| a == OWNER) {
        return run(args);
    }
    // In a bundle where it is the app, it is Moe with no option at all.
    let bundled = std::env::current_exe().is_ok_and(|exe| in_app_bundle(&exe));
    if bundled {
        if opens_app(args.first().map(String::as_str)) {
            return run(&[OWNER.into()]);
        }
        return Err(eyre!(HELP));
    }
    // On a Mac the app is the bundle, and with no option this is a window beside it. Elsewhere this program is all there is: with no Moe here
    // to show, it is the one (ADR 0177 had this only for the bundle).
    let here = moe_host::local::my_socket();
    if args.is_empty() && !cfg!(target_os = "macos") && !moe_host::local::answers(&here) {
        return run(&[OWNER.into()]);
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    if !args.len().is_multiple_of(3) {
        return Err(eyre!(USAGE));
    }
    let lang = Lang::detect();
    let name = I18n::new(lang).t("ui-this-computer");
    let mut connections = vec![this_computer(name, here)];
    for host in args.as_chunks::<3>().0 {
        let cfg = WsConfig::new(&host[0], pair_to_read(&host[1], &host[2])?);
        connections.push(connection(cfg));
    }
    let mut state = State::new(lang, connections);
    state.disk = disk(open);
    state.browser.opens = pages();
    see_through(limit_pictures(app_with_bar(state))).run();
    Ok(())
}
