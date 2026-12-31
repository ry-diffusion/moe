//! The subcommands both programs answer to: Moe starts each of its children from its own executable, so whichever program owns the store must
//! know all of them.

use color_eyre::eyre::{Result, WrapErr as _, eyre};
use tracing_subscriber::prelude::*;

use crate::launch;

/// The log: `moe.log`, and stderr with `to_stderr`. `filter` is what applies without `MOE_LOG`.
pub fn init_tracing(filter: &str, to_stderr: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_env("MOE_LOG").unwrap_or_else(|_| filter.into());
    let dir = moe_db::logs_dir();
    let file = std::fs::create_dir_all(&dir).and_then(|()| std::fs::OpenOptions::new().create(true).append(true).open(dir.join("moe.log"))).ok();
    let reg = tracing_subscriber::registry().with(filter).with(tracing_error::ErrorLayer::default());
    let file_layer = file.map(|f| tracing_subscriber::fmt::layer().with_ansi(false).with_writer(std::sync::Mutex::new(f)));
    // Subcommands own stdout (JSON-RPC), so they log to the file and stderr only.
    let stderr_layer = to_stderr.then(|| tracing_subscriber::fmt::layer().with_writer(std::io::stderr));
    reg.with(file_layer).with(stderr_layer).init();
}

/// Opened from the Dock, Moe gets a minimal PATH: every child (git and the gpg it signs with,
/// cargo in gates, agents) needs the user's login-shell one. Resolving it runs that shell (up to 3 s),
/// so only the paths that spawn such children call this; `mcp`, `acp` and `hold` do not (the agent
/// spawns and `which` pass `moe_acp::search_path()` themselves), which keeps holders quick to start.
///
/// Call it from `main`, before any thread exists.
pub fn use_login_path() {
    // SAFETY: called from main before any thread exists, so nothing reads the env concurrently.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("PATH", moe_acp::search_path());
    }
}

/// A panic in the interface (or across a native callback) must leave a trace in moe.log.
pub fn log_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, backtrace = %std::backtrace::Backtrace::force_capture(), "panic");
        previous(info);
    }));
}

/// Runs the subcommand `args` (program name first) name, and says how it ended. `None`: they name none, so the caller decides.
pub fn subcommand(args: &[String]) -> Option<Result<()>> {
    let rest = args.get(2..).unwrap_or_default();
    Some(match args.get(1).map(String::as_str)? {
        "--version" | "-V" => {
            println!("Moe {} ({})", moe_core::version::full(), crate::COMMIT);
            Ok(())
        }
        "--help" | "-h" => {
            println!("{}", launch::HELP);
            Ok(())
        }
        // The `cargo` on a worker's PATH (card #822): waits for a heavy slot of the machine, then execs the real cargo. Nothing else starts.
        "cargo-shim" => std::process::exit(moe_host::cargo_shim::main(rest)),
        // Card #824: the detached runner of a run_task, the Terminal tab that follows it, Claude's Bash hook and the npm/pnpm/yarn/bun shims.
        "task-run" => std::process::exit(moe_host::run_task::runner::main(rest)),
        "task-attach" => std::process::exit(moe_host::run_task::runner::attach_main(rest)),
        "task-guard" => std::process::exit(moe_host::run_task::guard::hook_main()),
        // In the place of `ssh`, for a computer of the account (ADR 0206).
        #[cfg(unix)]
        "task-line" => std::process::exit(moe_host::run_task::line::main(rest)),
        "tool-shim" => std::process::exit(moe_host::run_task::guard::shim_main(rest)),
        "mcp" => {
            init_tracing("info", true);
            moe_host::platform::raise_nofile();
            moe_mcp::serve_stdio().wrap_err("sessions MCP failed")
        }
        // Benchmark of agent setups on real tasks (bench/tasks); see crates/moe-bench.
        "bench" => {
            use_login_path();
            init_tracing("info", false);
            moe_bench::run(rest).wrap_err("benchmark failed")
        }
        "browser" => match std::env::current_dir() {
            Ok(here) => std::process::exit(moe_engine::playwright::run(rest, &here, &moe_db::data_dir())),
            Err(e) => Err(e.into()),
        },
        // bundle.sh: compile the bundled plugins into the wasm cache so the first launch of this build starts fast.
        "warm-plugins" => {
            init_tracing("info", false);
            let n = moe_plugins::warm_compile_cache(&moe_host::plugin_glue::builtin_plugins_dir());
            println!("warmed {n} plugin(s)");
            Ok(())
        }
        "acp" => {
            init_tracing("info", true);
            moe_host::platform::raise_nofile();
            match rest {
                [kind] => moe_adapters::serve(kind).wrap_err_with(|| format!("{kind} adapter failed")),
                // What Codex starts as its server: the way to the adapter's scripts.
                [relay, door] if relay == "script" => moe_adapters::relay(door.as_ref()).wrap_err("the way to the scripts failed"),
                _ => Err(eyre!("usage: moe acp <claude|codex|agy>")),
            }
        }
        "hold" => {
            init_tracing("info", true);
            moe_host::platform::raise_nofile();
            moe_acp::hold::run_cli(rest).wrap_err("agent holder failed")
        }
        _ => return None,
    })
}
