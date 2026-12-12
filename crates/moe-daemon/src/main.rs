//! `moe-daemon run`: Moe's core with no window (ADR 0049 phase 2, ADR 0062).

use color_eyre::eyre::{Result, eyre};

const USAGE: &str = "usage: moe-daemon run [--expect-data-dir-under <dir>]
       moe-daemon install [--dry-run] [--no-start] [--unit-dir <dir>]   (Linux: a systemd --user service, Restart=on-failure)

Runs Moe's core with no window: the Host, the store, plugins and the sessions MCP socket. No network listener is opened.
Stops on SIGTERM or SIGINT after saving; agent holders keep running.

  --expect-data-dir-under <dir>  exit before opening anything if the data directory is not inside <dir>

WARNING: do not turn Autopilot on for any project while a daemon runs, until card #541 lands. The daemon applies only part of what the
Host parks (card moves, integrate follow-ups, plugin commands, sleep and retry effects), so Autopilot would run workers it cannot finish.
The MCP socket serves list_sessions, get_session and start_session only (#541).";

fn main() -> Result<()> {
    color_eyre::install()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("moe-daemon {}", moe_core::version::full());
            Ok(())
        }
        Some("install") => {
            let mut opts = moe_daemon::service::InstallOptions::default();
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                match a.as_str() {
                    "--dry-run" => opts.dry_run = true,
                    "--no-start" => opts.no_start = true,
                    "--unit-dir" => opts.unit_dir = Some(rest.next().ok_or_else(|| eyre!(USAGE))?.into()),
                    _ => return Err(eyre!("unknown argument {a}\n{USAGE}")),
                }
            }
            print!("{}", moe_daemon::service::install(&opts).map_err(|e| eyre!("{e}"))?);
            Ok(())
        }
        Some("run") => {
            let mut opts = moe_daemon::Options::default();
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                match a.as_str() {
                    "--expect-data-dir-under" => opts.expect_data_dir_under = Some(rest.next().ok_or_else(|| eyre!(USAGE))?.into()),
                    _ => return Err(eyre!("unknown argument {a}\n{USAGE}")),
                }
            }
            init_tracing();
            moe_daemon::run(&opts).map_err(|e| eyre!("{e}"))
        }
        _ => Err(eyre!(USAGE)),
    }
}

/// Logs to stderr (a service manager collects it); `RUST_LOG` filters.
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
}
