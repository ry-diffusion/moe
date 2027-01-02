//! `moe-daemon run`: Moe's core with no window (ADR 0049 phase 2, ADR 0062).

use color_eyre::eyre::{Result, eyre};

const USAGE: &str = "usage: moe-daemon run [--expect-data-dir-under <dir>] [--listen [<port>]] [--web-bundle <dir>]
       moe-daemon pair [--read] [--port <port>]      print a one-time pairing code (text and QR) and pair one device
       moe-daemon account [https://host|off]         put this computer in your account (of Moe, or of a central server of your own), or take it out
       moe-daemon moves [on|off]                     let conversations move to and from this computer, or not; with nothing, say how it is
       moe-daemon devices                            list paired devices
       moe-daemon revoke <device>|all                revoke a device (by id, id prefix or name), or every device
       moe-daemon grant <device> read|control        change a device's scope
       moe-daemon audit [<lines>]                    the newest lines of the remote-access audit log
       moe-daemon browser <...>                      the project's Playwright, on Moe's Chromium
       moe-daemon install [--dry-run] [--no-start] [--unit-dir <dir>] [--listen [<port>]]
                                                     (Linux: a systemd --user service, Restart=on-failure; --listen runs `run --listen <port>`,
                                                     default port 47421, needs a device paired first, loopback only)

       moe-daemon uninstall [--dry-run] [--unit-dir <dir>]   (Linux: the rollback of install: disable --now, remove the unit)

       moe-daemon devbox add <ssh-host> [--version <tag>]
                                                     (this Mac: downloads the CI-signed Linux x86_64 release, checks its SHA-256 and signature against the pinned key,
                                                     then installs and pairs the devbox over your own ssh; shows every command and asks first)
       moe-daemon devbox add <ssh-host> --binary <file> --sha256 <hex>
                                                     (fallback when the download or verification fails: a binary you built yourself, see the daemon README)

       moe-daemon devbox forget <ssh-host>
                                                     (unpair: deletes this Mac's token for that devbox from the keychain and the token file; pair again to reconnect)

       moe-daemon proto dump <file>   print a protocol frame saved as bytes (a golden fixture, a captured frame) as readable Debug text

Runs Moe's core with no window: the Host, the store, plugins and the sessions MCP socket. No network listener is opened unless you pass
--listen: then the protocol server (`/v1`, WebSocket) binds 127.0.0.1 only, and only when at least one device is paired (`moe-daemon pair`).
Every request needs a device's token. Reach it from another machine through an SSH tunnel or a mesh such as Tailscale.
Stops on SIGTERM or SIGINT after saving; agent holders keep running.

  --expect-data-dir-under <dir>  exit before opening anything if the data directory is not inside <dir>
  --listen [<port>]              open the protocol server on 127.0.0.1 (a free port when none is given)
  --web-bundle <dir>             with --listen, also serve the web app in <dir> (built by scripts/build-web-app.sh; every file is checked against
                                 its manifest at start). The files are public; the app still needs a device token for /v1
  --forward-ports                (debug builds only) offer the ports of the processes Moe started; a device forwards one only once allowed

A device paired with `pair` can run commands on this machine (scope control); `pair --read` makes a device that only watches.
The code is printed on this console and works once, for 2 minutes.

Autopilot is OFF by default and no environment variable turns it on. It runs only for a project whose explicit setting `autopilot:<project path>`
is `1` in the store (what the app's Autopilot toggle writes); the daemon logs those projects when it starts. With it on, the daemon starts the
workers, runs the gates and the reviews and applies every effect of Done itself (ADR 0076). The MCP socket serves every tool except `terminal`
and `restart_app`, which need the app's window.";

fn main() -> Result<()> {
    color_eyre::install()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        // What Moe starts this same program with for each agent: its tools, the holder that outlives the daemon, and the engine's adapter.
        Some("mcp") => {
            init_tracing();
            moe_host::platform::raise_nofile();
            moe_mcp::serve_stdio().map_err(|e| eyre!("sessions MCP failed: {e}"))
        }
        Some("hold") => {
            init_tracing();
            moe_host::platform::raise_nofile();
            moe_acp::hold::run_cli(&args[1..]).map_err(|e| eyre!("agent holder failed: {e}"))
        }
        Some("acp") => {
            init_tracing();
            moe_host::platform::raise_nofile();
            match &args[1..] {
                [kind] => moe_adapters::serve(kind).map_err(|e| eyre!("{kind} adapter failed: {e}")),
                // What Codex starts as its server: the way to the adapter's scripts.
                [relay, door] if relay == "script" => moe_adapters::relay(door.as_ref()).map_err(|e| eyre!("the way to the scripts failed: {e}")),
                _ => Err(eyre!(USAGE)),
            }
        }
        // The `cargo` on a worker's PATH when the daemon started the worker (card #822).
        Some("cargo-shim") => std::process::exit(moe_host::cargo_shim::main(&args[1..])),
        // Card #824: the detached runner of a run_task, the Terminal tab that follows it, Claude's Bash hook and the npm/pnpm/yarn/bun shims.
        Some("task-run") => std::process::exit(moe_host::run_task::runner::main(&args[1..])),
        Some("task-attach") => std::process::exit(moe_host::run_task::runner::attach_main(&args[1..])),
        Some("task-guard") => std::process::exit(moe_host::run_task::guard::hook_main()),
        #[cfg(unix)]
        Some("task-line") => std::process::exit(moe_host::run_task::line::main(&args[1..])),
        Some("tool-shim") => std::process::exit(moe_host::run_task::guard::shim_main(&args[1..])),
        Some("browser") => std::process::exit(moe_engine::playwright::run(&args[1..], &std::env::current_dir()?, &moe_db::data_dir())),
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
                    "--listen" => {
                        let next = rest.as_slice().first();
                        opts.listen = Some(match next.filter(|n| !n.starts_with("--")) {
                            Some(p) => {
                                let port = p.parse::<u16>().map_err(|_| eyre!("invalid port {p}: use 1 to 65535"))?;
                                rest.next();
                                port
                            }
                            None => moe_daemon::service::DEFAULT_LISTEN_PORT,
                        });
                    }
                    _ => return Err(eyre!("unknown argument {a}\n{USAGE}")),
                }
            }
            if opts.listen.is_some() && !opts.dry_run && cfg!(target_os = "linux") {
                opts.paired_devices = Some(moe_daemon::cli::open_auth().map_err(|e| eyre!(e))?.device_count());
            }
            print!("{}", moe_daemon::service::install(&opts).map_err(|e| eyre!("{e}"))?);
            Ok(())
        }
        Some("uninstall") => {
            let mut opts = moe_daemon::service::UninstallOptions::default();
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                match a.as_str() {
                    "--dry-run" => opts.dry_run = true,
                    "--unit-dir" => opts.unit_dir = Some(rest.next().ok_or_else(|| eyre!(USAGE))?.into()),
                    _ => return Err(eyre!("unknown argument {a}\n{USAGE}")),
                }
            }
            print!("{}", moe_daemon::service::uninstall(&opts).map_err(|e| eyre!("{e}"))?);
            Ok(())
        }
        Some("devbox") => devbox_add(&args[1..]),
        Some("proto") => match (args.get(1).map(String::as_str), args.get(2)) {
            (Some("dump"), Some(path)) => {
                let bytes = std::fs::read(path).map_err(|e| eyre!("read {path}: {e}"))?;
                println!("{}", moe_proto::wire::dump(&bytes).map_err(|e| eyre!("{path}: {e}"))?);
                Ok(())
            }
            _ => Err(eyre!(USAGE)),
        },
        Some("pair") => {
            let mut opts = moe_daemon::cli::PairOptions { scope: moe_daemon::policy::Scope::Control, port: 0 };
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                match a.as_str() {
                    "--read" => opts.scope = moe_daemon::policy::Scope::Read,
                    "--port" => opts.port = rest.next().and_then(|p| p.parse().ok()).ok_or_else(|| eyre!(USAGE))?,
                    _ => return Err(eyre!("unknown argument {a}\n{USAGE}")),
                }
            }
            let auth = moe_daemon::cli::open_auth().map_err(|e| eyre!(e))?;
            moe_daemon::cli::pair(&auth, &opts, &mut std::io::stdout()).map_err(|e| eyre!(e))?;
            Ok(())
        }
        Some("account") => moe_daemon::cli::account(args.get(1).map_or(moe_proto::ACCOUNT_SERVER, String::as_str), &mut std::io::stdout()).map_err(|e| eyre!(e)),
        Some("moves") => {
            let on = match args.get(1).map(String::as_str) {
                None => None,
                Some("on") => Some(true),
                Some("off") => Some(false),
                Some(_) => return Err(eyre!(USAGE)),
            };
            let db = moe_db::Db::open_default().map_err(|e| eyre!("open the store: {e}"))?;
            moe_daemon::cli::moves(&db, on, &mut std::io::stdout()).map_err(|e| eyre!(e))
        }
        Some("devices") => {
            let auth = moe_daemon::cli::open_auth().map_err(|e| eyre!(e))?;
            Ok(moe_daemon::cli::devices(&auth, &mut std::io::stdout())?)
        }
        Some("revoke") => {
            let auth = moe_daemon::cli::open_auth().map_err(|e| eyre!(e))?;
            match args.get(1).map(String::as_str) {
                Some("all") => moe_daemon::cli::revoke_all(&auth, &mut std::io::stdout()).map_err(|e| eyre!(e)),
                Some(device) => moe_daemon::cli::revoke(&auth, device, &mut std::io::stdout()).map_err(|e| eyre!(e)),
                None => Err(eyre!(USAGE)),
            }
        }
        Some("grant") => match (args.get(1), args.get(2)) {
            (Some(device), Some(scope)) => {
                let auth = moe_daemon::cli::open_auth().map_err(|e| eyre!(e))?;
                moe_daemon::cli::grant(&auth, device, scope, &mut std::io::stdout()).map_err(|e| eyre!(e))
            }
            _ => Err(eyre!(USAGE)),
        },
        Some("audit") => {
            let limit = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(50);
            let auth = moe_daemon::cli::open_auth().map_err(|e| eyre!(e))?;
            Ok(moe_daemon::cli::audit(&auth, limit, &mut std::io::stdout())?)
        }
        Some("run") => {
            let mut opts = moe_daemon::Options::default();
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                match a.as_str() {
                    "--expect-data-dir-under" => opts.expect_data_dir_under = Some(rest.next().ok_or_else(|| eyre!(USAGE))?.into()),
                    "--listen" => {
                        let port = rest.as_slice().first().and_then(|p| p.parse::<u16>().ok());
                        if port.is_some() {
                            rest.next();
                        }
                        opts.listen = Some(port.unwrap_or(0));
                    }
                    "--forward-ports" => opts.forward_ports = true,
                    "--web-bundle" => opts.web_bundle = Some(rest.next().ok_or_else(|| eyre!(USAGE))?.into()),
                    _ => return Err(eyre!("unknown argument {a}\n{USAGE}")),
                }
            }
            // SAFETY: no thread exists yet.
            #[allow(unsafe_code)]
            unsafe {
                moe_host::inherited_env::strip();
            }
            init_tracing();
            moe_daemon::run(&opts).map_err(|e| eyre!("{e}"))
        }
        _ => Err(eyre!(USAGE)),
    }
}

/// Logs to stderr (a service manager collects it); `RUST_LOG` filters.
fn init_tracing() {
    tracing_subscriber::fmt().with_env_filter(moe_daemon::log_filter("info")).with_writer(std::io::stderr).init();
}

/// `moe-daemon devbox add`: shows the exact commands, asks, then runs the flow of [`moe_daemon::devbox`] (card #605).
fn devbox_add(args: &[String]) -> Result<()> {
    use moe_daemon::devbox::{self, Artifact, Setup};
    if let (Some("forget"), Some(host)) = (args.first().map(String::as_str), args.get(1)) {
        let state_dir = moe_db::data_dir();
        let host = devbox::check_host(host).map_err(|e| eyre!(e))?;
        let setup_store = devbox::system_store(&state_dir);
        devbox::forget(&setup_store, &state_dir, host).map_err(|e| eyre!(e))?;
        println!("The token for {host} is deleted from this Mac. Pair again to reconnect; on the devbox, `moe-daemon revoke` removes this device there.");
        return Ok(());
    }
    let (Some("add"), Some(host)) = (args.first().map(String::as_str), args.get(1)) else { return Err(eyre!(USAGE)) };
    let (mut binary, mut sha, mut version) = (None, None, None);
    let mut rest = args[2..].iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--binary" => binary = rest.next().cloned(),
            "--sha256" => sha = rest.next().cloned(),
            "--version" => version = rest.next().cloned(),
            _ => return Err(eyre!("unknown argument {a}\n{USAGE}")),
        }
    }
    // Download scratch: a new empty directory under the data dir, removed when this returns.
    let scratch = moe_db::data_dir().join("downloads").join(format!("devbox-{}", std::process::id()));
    let artifact = match (binary, sha) {
        (Some(binary), Some(sha256)) if version.is_none() => Artifact { path: binary.into(), sha256, signature: None },
        (None, None) => {
            std::fs::create_dir_all(&scratch)?;
            let key = moe_daemon::release::pinned_key().map_err(|e| eyre!(e))?;
            println!("Downloading and verifying {} ({})...", moe_daemon::release::LINUX_X86_64, version.as_deref().unwrap_or("latest release"));
            devbox::download_release(version.as_deref(), &scratch, &key).map_err(|e| eyre!(e))?
        }
        _ => return Err(eyre!("use --binary together with --sha256 (a local build), or neither (the signed release)\n{USAGE}")),
    };
    let _cleanup = Scratch(scratch);
    let name = std::env::var("HOSTNAME").unwrap_or_else(|_| "moe".into());
    let setup = Setup::new(host, artifact, moe_db::data_dir(), &format!("Moe on {name}")).map_err(|e| eyre!(e))?;
    let plan = devbox::plan(&setup);
    println!("Moe will run these commands with your ssh (your agent and config; no password or key is stored):\n");
    for c in &plan.commands {
        println!("  # {}\n  {}\n", c.why, c.line);
    }
    println!("The paired device can run commands on the devbox (scope control).\n{}\n", devbox::UNINSTALL_HELP);
    print!("Run them? [y/N] ");
    std::io::Write::flush(&mut std::io::stdout())?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if !matches!(answer.trim(), "y" | "Y" | "yes") {
        println!("Nothing was run.");
        return Ok(());
    }
    let added = devbox::run(&setup, &plan.confirm()).map_err(|e| eyre!(e))?;
    println!("Paired (scope {}). The device token is kept in the {}.", added.scope, if added.stored_in == "keychain" { "system keychain" } else { "private token file (no keychain found)" });
    println!("Tunnel on 127.0.0.1:{} (Ctrl-C to close). Projects on the devbox:", added.tunnel.local_port);
    for p in &added.projects {
        println!("  {p}");
    }
    let mut added = added;
    while added.tunnel.is_running() {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Ok(())
}

/// Removes the download directory when the flow ends, success or not.
struct Scratch(std::path::PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
