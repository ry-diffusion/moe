#![cfg_attr(test, allow(clippy::disallowed_methods))] // tests may spawn unnamed threads
//! Moe: a native desktop for producing things with coding agents (Claude Code, Codex,
//! Antigravity) over ACP, with an orchestrator, Backboard sync and a sessions MCP.
//!
//! Subcommands of the same binary:
//! - `moe mcp`: the sessions MCP server agents get (forwards to the running app).
//! - `moe acp claude|codex`: Moe's own ACP adapters for those CLIs.

use moe_ui::{slow, tiles};
#[cfg(test)]
use moe_ui::spinner;
mod app;
mod assets;
mod design_ref;
mod board_shell;
mod create;
mod client;
mod mention;
mod native_platform;
mod notify;
mod orchestra;
mod platform;
mod panels;
mod push;
mod toast;
mod toast_wit;
mod tray;
mod search;
mod slash;
mod suggest;
mod local_auth;
mod local_channel;
mod launch;
mod settings_push;
mod settings_remote;
mod settings_machines;
mod machines_file;
#[cfg(debug_assertions)]
mod settings_connect;
mod settings_bots;
mod settings_signature;
mod settings_rules;
mod theme;
mod view;

use std::borrow::Cow;

use color_eyre::eyre::{Result, WrapErr as _, eyre};
use gpui::{App, AppContext as _, Bounds, KeyBinding, Menu, MenuItem, OsAction, WindowBounds, WindowOptions, px, size};
use gpui::component::{Root, TitleBar, input};
use moe_i18n::I18n;
use tracing_subscriber::prelude::*;

use app::{OpenSettings, RestartMoe, Hide, HideOthers, ShowAll, Quit, NewSession, NewProject, OpenFolder, AttachImage, Stop, CopyLast, GoBack, GoForward, OpenBoard, ToggleSidebar, ToggleInspector, ShowChanges, ShowDesign, ShowResources, ShowTerminal, ShowBrowser, ShowSide, FocusComposer, ToggleLang, Minimize, Zoom, OpenLogs, OpenPluginsDir, Moe, ClearSelection, AskPick, AskUp, AskDown, AskEnter, AskSubmit};

fn init_tracing(to_stderr: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_env("MOE_LOG").unwrap_or_else(|_| "info,gpui=warn,gpui_component=warn".into());
    let dir = moe_db::logs_dir();
    let file = std::fs::create_dir_all(&dir).and_then(|()| std::fs::OpenOptions::new().create(true).append(true).open(dir.join("moe.log"))).ok();
    let reg = tracing_subscriber::registry().with(filter).with(tracing_error::ErrorLayer::default());
    let file_layer = file.map(|f| tracing_subscriber::fmt::layer().with_ansi(false).with_writer(std::sync::Mutex::new(f)));
    // Subcommands own stdout (JSON-RPC), so they log to the file and stderr only.
    let stderr_layer = to_stderr.then(|| tracing_subscriber::fmt::layer().with_writer(std::io::stderr));
    reg.with(file_layer).with(stderr_layer).init();
}

pub fn menus(i: &I18n) -> Vec<Menu> {
    let m = |name: String, items: Vec<MenuItem>| Menu { name: name.into(), items, disabled: false };
    vec![
        m("Moe".into(), vec![
            MenuItem::action(i.t("m-settings"), OpenSettings),
            MenuItem::action(i.t("m-restart"), RestartMoe),
            MenuItem::separator(),
            MenuItem::action(i.t("m-hide"), Hide),
            MenuItem::action(i.t("m-hide-others"), HideOthers),
            MenuItem::action(i.t("m-show-all"), ShowAll),
            MenuItem::separator(),
            MenuItem::action(i.t("m-quit"), Quit),
        ]),
        m(i.t("m-file"), vec![
            MenuItem::action(i.t("m-new"), NewSession),
            MenuItem::action(i.t("m-new-project"), NewProject),
            MenuItem::action(i.t("m-open-folder"), OpenFolder),
            MenuItem::action(i.t("m-attach"), AttachImage),
            MenuItem::separator(),
            MenuItem::action(i.t("m-stop"), Stop),
        ]),
        m(i.t("m-edit"), vec![
            MenuItem::os_action(i.t("m-undo"), input::Undo, OsAction::Undo),
            MenuItem::os_action(i.t("m-redo"), input::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(i.t("m-cut"), input::Cut, OsAction::Cut),
            MenuItem::os_action(i.t("m-copy"), input::Copy, OsAction::Copy),
            MenuItem::os_action(i.t("m-paste"), input::Paste, OsAction::Paste),
            MenuItem::os_action(i.t("m-select-all"), input::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action(i.t("m-copy-last"), CopyLast),
        ]),
        m(i.t("m-go"), vec![
            MenuItem::action(i.t("m-back"), GoBack),
            MenuItem::action(i.t("m-forward"), GoForward),
            MenuItem::separator(),
            MenuItem::action(i.t("m-board"), OpenBoard),
            MenuItem::action(i.t("m-new"), NewSession),
        ]),
        m(i.t("m-view"), vec![
            MenuItem::action(i.t("sidebar"), ToggleSidebar),
            MenuItem::action(i.t("overview"), ToggleInspector),
            MenuItem::action(i.t("changes"), ShowChanges),
            MenuItem::action(i.t("panel-terminal"), ShowTerminal),
            MenuItem::action(i.t("panel-browser"), ShowBrowser),
            MenuItem::action(i.t("panel-side"), ShowSide),
            MenuItem::action(i.t("panel-design"), ShowDesign),
            MenuItem::action(i.t("panel-resources"), ShowResources),
            MenuItem::action(i.t("m-focus"), FocusComposer),
            MenuItem::separator(),
            MenuItem::action(i.t("m-lang"), ToggleLang),
        ]),
        m(i.t("m-window"), vec![MenuItem::action(i.t("m-minimize"), Minimize), MenuItem::action(i.t("m-zoom"), Zoom)]),
        m(i.t("m-help"), vec![MenuItem::action(i.t("m-logs"), OpenLogs), MenuItem::action(i.t("m-plugins-dir"), OpenPluginsDir)]),
    ]
}

/// Saves every session: a session is otherwise saved only when a turn ends, so quitting would lose the rest.
pub fn save_sessions(cx: &mut App) {
    // The window is going: its published state (card #817) goes with it.
    moe_host::window_state::clear();
    let Some(handle) = cx.try_global::<tray::CurrentMoe>().and_then(|g| g.0.upgrade()).map(|m| m.read(cx).host_handle()) else { return };
    let (stats, took) = moe_host::lifecycle::quit_save(&handle);
    tracing::info!(ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX), ?stats, "quit save done");
}

/// The save for a quit that never went through our Quit action (card #671): loginwindow's logout sweep, `osascript`, the Dock's Quit
/// and Activity Monitor's Quit send `AppKit` a terminate, which ends the process without `Action Quit`. Runs from gpui's `on_app_quit`
/// (so after the explicit paths too: the save is idempotent and the writer skips what it already wrote), bounded so a shutdown never hangs.
fn save_on_app_quit(cx: &mut App) {
    let Some(handle) = cx.try_global::<tray::CurrentMoe>().and_then(|g| g.0.upgrade()).map(|m| m.read(cx).host_handle()) else {
        tracing::warn!("app is quitting before a window existed: nothing to save");
        return;
    };
    moe_host::lifecycle::quit_save_bounded(&handle, "app quit (AppKit terminate)", moe_host::lifecycle::QUIT_EXTERNAL_BOUND);
}

/// Once per process: the system-quit save, and (Unix) the stop-signal watcher. Both need the Host, so they start with the first window.
fn install_quit_paths(cx: &mut App) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        cx.on_app_quit(|cx| {
            save_on_app_quit(cx);
            async {}
        })
        .detach();
        #[cfg(unix)]
        if let Some(handle) = cx.try_global::<tray::CurrentMoe>().and_then(|g| g.0.upgrade()).map(|m| m.read(cx).host_handle())
            && let Err(e) = moe_host::lifecycle::watch_stop_signals(handle, |code| std::process::exit(code))
        {
            tracing::error!(error = %e, "could not install the stop-signal handlers: a SIGTERM would kill Moe unsaved");
        }
    });
}

/// Relaunches Moe (after it rebuilt itself): a detached launcher reopens the app once
/// this process is gone. Agents survive because each runs under its own `moe hold`.
pub fn restart(cx: &mut App) {
    let exe = std::env::current_exe().unwrap_or_default();
    // Save (and drain the writer, bounded at 30 s) BEFORE the relauncher starts: it reopens
    // Moe after ~1 s, and a new instance must not read the DB while this one is still writing.
    save_sessions(cx);
    // Keep the Mac awake across the gap before the new Moe holds its own guard (card #456).
    if let Some(moe) = cx.try_global::<tray::CurrentMoe>().and_then(|g| g.0.upgrade()) {
        moe.read(cx).door_keep_awake_bridge();
    }
    match moe_host::platform::relaunch(&exe) {
        Ok(()) => {
            platform::shutdown_tray();
            cx.quit();
        }
        Err(e) => tracing::error!(error = %e, "restart failed; Moe keeps running"),
    }
}

fn load_fonts(cx: &mut App) {
    // Atkinson Hyperlegible Next (OFL, assets/fonts/AtkinsonHyperlegibleNext-OFL.txt).
    let r = cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf").as_slice()),
    ]);
    if let Err(e) = r {
        tracing::warn!(error = %e, "bundled fonts not loaded; falling back to system font");
    }
}

/// Opens Moe's window, or brings the open one forward (also from the menu bar item).
fn open_main_window(cx: &mut App) {
    // open_window is async: until the task finishes cx.windows() is still empty, so a second call
    // (a fast double click on the tray item) would open a second window. Set and cleared on the UI thread.
    static OPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if cx.windows().is_empty() && !OPENING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let bounds = Bounds::centered(None, size(px(1280.), px(840.)), cx);
        // Glass on macOS unless "Reduce transparency" is on; opaque elsewhere (card #732).
        let window_background = platform::glass_pref::initial(cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(860.), px(560.))),
                window_background,
                // Center the traffic lights on the 54pt bar (z(BAR_H) = 45*1.2 = 54pt → center 27pt, button_h/2 ≈ 7pt → y = 20pt); 21pt from the edge.
                #[cfg(target_os = "macos")]
                titlebar: Some(gpui::TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(gpui::point(px(21.), px(20.))) }),
                #[cfg(not(target_os = "macos"))]
                titlebar: Some(gpui::TitlebarOptions { title: Some("Moe".into()), appears_transparent: true, traffic_light_position: None }),
                ..TitleBar::window_options()
            },
            |window, cx| {
                theme::apply_theme(Some(window), cx);
                // gpui-component sizes are in rems: scale them with Claude's zoom.
                window.set_rem_size(px(16. * theme::ZOOM));
                let view = cx.new(|cx| Moe::new(window, cx));
                platform::motion_pref::install(&view, window, cx);
                platform::glass_pref::install(&view, window, cx);
                cx.set_global(tray::CurrentMoe(view.downgrade()));
                install_quit_paths(cx);
                cx.new(|cx| Root::new(view, window, cx))
            },
        );
        // open_window is async since gpui-pre 0.3.16 and dropping the task cancels it: await it detached.
        cx.spawn(async move |cx| {
            let result = opened.await;
            OPENING.store(false, std::sync::atomic::Ordering::SeqCst);
            if let Err(e) = result {
                tracing::error!(error = %e, "could not open the window");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    }
    cx.activate(true);
}

/// Opened from the Dock, Moe gets a minimal PATH: every child (git and the gpg it signs with,
/// cargo in gates, agents) needs the user's login-shell one. Resolving it runs that shell (up to 3 s),
/// so only the paths that spawn such children call this; `mcp`, `acp` and `hold` do not (the agent
/// spawns and `which` pass `moe_acp::search_path()` themselves), which keeps holders quick to start.
fn use_login_path() {
    // SAFETY: called from main before any thread exists, so nothing reads the env concurrently.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("PATH", moe_acp::search_path());
    }
}

fn main() -> Result<()> {
    color_eyre::install()?;
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--version" | "-V") => {
            println!("Moe {} ({})", moe_core::version::full(), env!("MOE_GIT"));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!("{}", launch::HELP);
            return Ok(());
        }
        // The `cargo` on a worker's PATH (card #822): waits for a heavy slot of the machine, then execs the real cargo. Nothing else starts.
        Some("cargo-shim") => std::process::exit(moe_host::cargo_shim::main(&args[2..])),
        // Card #824: the detached runner of a run_task, the Terminal tab that follows it, Claude's Bash hook and the npm/pnpm/yarn/bun shims.
        Some("task-run") => std::process::exit(moe_host::run_task::runner::main(&args[2..])),
        Some("task-attach") => std::process::exit(moe_host::run_task::runner::attach_main(&args[2..])),
        Some("task-guard") => std::process::exit(moe_host::run_task::guard::hook_main()),
        Some("tool-shim") => std::process::exit(moe_host::run_task::guard::shim_main(&args[2..])),
        Some("mcp") => {
            init_tracing(true);
            moe_host::platform::raise_nofile();
            return moe_mcp::serve_stdio().wrap_err("sessions MCP failed");
        }
        // Benchmark of agent setups on real tasks (bench/tasks); see crates/moe-bench.
        Some("bench") => {
            use_login_path();
            init_tracing(false);
            return moe_bench::run(&args[2..]).wrap_err("benchmark failed");
        }
        // bundle.sh: compile the bundled plugins into the wasm cache so the first launch of this build starts fast.
        Some("warm-plugins") => {
            init_tracing(false);
            let n = moe_plugins::warm_compile_cache(&moe_host::plugin_glue::builtin_plugins_dir());
            println!("warmed {n} plugin(s)");
            return Ok(());
        }
        Some("acp") => {
            init_tracing(true);
            moe_host::platform::raise_nofile();
            let kind = args.get(2).ok_or_else(|| eyre!("usage: moe acp <claude|codex>"))?;
            return moe_adapters::serve(kind).wrap_err_with(|| format!("{kind} adapter failed"));
        }
        Some("hold") => {
            init_tracing(true);
            moe_host::platform::raise_nofile();
            return moe_acp::hold::run_cli(&args[2..]).wrap_err("agent holder failed");
        }
        // Never open the app for something it does not know (card MOE-1181, ADR 0152).
        other if !launch::opens_app(other) => return Err(eyre!("unknown argument {} (see moe --help)", other.unwrap_or_default())),
        _ => {}
    }
    use_login_path();
    init_tracing(true);
    moe_host::platform::raise_nofile();
    // A panic in the UI (or across a native callback) must leave a trace in moe.log.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, backtrace = %std::backtrace::Backtrace::force_capture(), "panic");
        previous(info);
    }));
    tracing::info!(version = moe_core::version::full(), commit = env!("MOE_GIT"), "moe starting");
    // One owner of the store (ADR 0062, 0152), before the database, the Host or moe.sock: with another Moe on this data directory, a daemon
    // is an error and a desktop is brought to the front instead of opening a second one.
    let store_owner = match launch::claim(&moe_db::data_dir(), launch::HANDOVER, launch::bring_forward) {
        Ok(launch::Claim::Open(owner)) => owner,
        Ok(launch::Claim::Leave) => {
            // Said whatever MOE_LOG filters: on Linux and Windows nothing else shows why no window opened.
            eprintln!("Moe is already open on {}; not opening another one", moe_db::data_dir().display());
            return Ok(());
        }
        Err(e) => {
            tracing::error!(error = %e, "not starting: the daemon owns the store");
            return Err(eyre!("{e}"));
        }
    };
    // Leftover launchd plists (they can carry tokens) and the finished relauncher job.
    #[cfg(target_os = "macos")]
    moe_acp::launchd::startup_cleanup();
    local_channel::keep(store_owner);
    // The boot read of the settings runs on its own thread while gpui starts (card #822): the UI thread only waits for what is left.
    moe_host::store::start_settings_prefill();

    gpui::application().with_assets(assets::Assets).run(|cx: &mut App| {
        moe_ui::platform::install(cx, native_platform::Native);
        gpui::component::init(cx);
        moe_ui::theme::set_caret_policy(cx);
        cx.set_app_identity("br.com.zesmoi.moe", "Moe");
        load_fonts(cx);
        #[cfg(target_os = "macos")]
        cx.bind_keys([
            KeyBinding::new("cmd-n", NewSession, None),
            KeyBinding::new("shift-cmd-n", NewProject, None),
            KeyBinding::new("cmd-.", Stop, None),
            KeyBinding::new("escape", Stop, Some("Composer > Input")),
            KeyBinding::new("escape", ClearSelection, Some("Moe && !Input")),
            KeyBinding::new("ctrl-cmd-s", ToggleSidebar, None),
            KeyBinding::new("shift-cmd-l", ToggleLang, None),
            KeyBinding::new("cmd-o", OpenFolder, None),
            KeyBinding::new("shift-cmd-a", AttachImage, None),
            KeyBinding::new("shift-cmd-c", CopyLast, None),
            KeyBinding::new("cmd-l", FocusComposer, None),
            KeyBinding::new("cmd-f", app::FindInChat, None),
            KeyBinding::new("cmd-g", app::FindNext, None),
            KeyBinding::new("shift-cmd-g", app::FindPrev, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
            KeyBinding::new("alt-cmd-i", ToggleInspector, None),
            KeyBinding::new("cmd-[", GoBack, None),
            KeyBinding::new("cmd-b", OpenBoard, None),
            KeyBinding::new("cmd-j", ShowTerminal, None),
            KeyBinding::new("shift-cmd-b", ShowBrowser, None),
            KeyBinding::new("cmd-;", ShowSide, None),
            KeyBinding::new("shift-cmd-d", ShowChanges, None),
            KeyBinding::new("shift-cmd-e", ShowDesign, None),
            KeyBinding::new("cmd-m", Minimize, None),
            KeyBinding::new("cmd-]", GoForward, None),
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("alt-cmd-h", HideOthers, None),
        ]);
        #[cfg(not(target_os = "macos"))]
        cx.bind_keys([
            KeyBinding::new("ctrl-n", NewSession, None),
            KeyBinding::new("ctrl-shift-n", NewProject, None),
            KeyBinding::new("ctrl-.", Stop, None),
            KeyBinding::new("escape", Stop, Some("Composer > Input")),
            KeyBinding::new("escape", ClearSelection, Some("Moe && !Input")),
            KeyBinding::new("ctrl-alt-s", ToggleSidebar, None),
            KeyBinding::new("ctrl-shift-l", ToggleLang, None),
            KeyBinding::new("ctrl-o", OpenFolder, None),
            KeyBinding::new("ctrl-shift-a", AttachImage, None),
            KeyBinding::new("ctrl-shift-c", CopyLast, None),
            KeyBinding::new("ctrl-l", FocusComposer, None),
            KeyBinding::new("ctrl-,", OpenSettings, None),
            KeyBinding::new("ctrl-alt-i", ToggleInspector, None),
            KeyBinding::new("ctrl-[", GoBack, None),
            KeyBinding::new("ctrl-b", OpenBoard, None),
            KeyBinding::new("ctrl-j", ShowTerminal, None),
            KeyBinding::new("ctrl-shift-b", ShowBrowser, None),
            KeyBinding::new("ctrl-;", ShowSide, None),
            KeyBinding::new("ctrl-shift-d", ShowChanges, None),
            KeyBinding::new("ctrl-shift-e", ShowDesign, None),
            KeyBinding::new("ctrl-m", Minimize, None),
            KeyBinding::new("ctrl-]", GoForward, None),
            KeyBinding::new("ctrl-q", Quit, None),
        ]);
        // The question card's keys, as in Claude Desktop; never while typing in its "Other" field.
        let ask = Some("AskCard && !Input");
        cx.bind_keys(["1", "2", "3", "4", "5", "6", "7", "8", "9"].into_iter().enumerate().map(|(n, k)| KeyBinding::new(k, AskPick(n), ask)));
        #[cfg(target_os = "macos")]
        cx.bind_keys([KeyBinding::new("up", AskUp, ask), KeyBinding::new("down", AskDown, ask), KeyBinding::new("enter", AskEnter, ask), KeyBinding::new("cmd-enter", AskSubmit, ask)]);
        #[cfg(not(target_os = "macos"))]
        cx.bind_keys([KeyBinding::new("up", AskUp, ask), KeyBinding::new("down", AskDown, ask), KeyBinding::new("enter", AskEnter, ask), KeyBinding::new("ctrl-enter", AskSubmit, ask)]);
        let lang = moe_host::settings::Settings::load().lang.as_deref().and_then(moe_i18n::Lang::from_code).unwrap_or_else(moe_i18n::Lang::detect);
        cx.set_menus(menus(&I18n::new(lang)));
        cx.on_action(|_: &Quit, cx| {
            save_sessions(cx);
            platform::shutdown_tray();
            cx.quit();
        });
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
        cx.on_action(|_: &RestartMoe, cx| restart(cx));
        cx.on_action(|_: &OpenLogs, _| {
            let logs = moe_db::logs_dir().join("moe.log");
            let _ = moe_host::platform::open_path(logs.as_os_str());
        });
        cx.on_action(|_: &OpenPluginsDir, _| {
            let dir = moe_plugins::plugins_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = moe_host::platform::open_path(dir.as_os_str());
        });

        open_main_window(cx);
        tray::install(cx);
        notify::install(cx);
    });
    Ok(())
}

/// The shell's tests must never touch the user's real data dir (card #350: a leak made once).
/// `cfg(test)` does not cross crates, so these prove the `test-support` wiring of moe-host and moe-db.
#[cfg(test)]
mod real_data_guard {
    #[test]
    fn the_host_data_dir_is_not_the_real_one() {
        let dir = moe_host::settings::data_dir();
        assert!(!dir.starts_with(moe_db::data_dir()), "{}", dir.display());
        assert!(dir.starts_with(std::env::temp_dir()), "{}", dir.display());
    }

    #[test]
    #[should_panic(expected = "real data dir")]
    fn opening_the_real_database_panics() {
        let _ = moe_db::Db::open_default();
    }
}
