//! `moe-daemon run`: Moe's core with no window (ADR 0049 phase 2, ADR 0062).

use color_eyre::eyre::{Result, eyre};

const USAGE: &str = "usage: moe-daemon run [--expect-data-dir-under <dir>]";

fn main() -> Result<()> {
    color_eyre::install()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("moe-daemon {}", moe_core::version::full());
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
