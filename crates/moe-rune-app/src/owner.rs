//! The new interface as the owner of the store (ADR 0177): only when it is told to be, and never beside another owner.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use color_eyre::eyre::{Result, bail, eyre};
use moe_app::desk::{AtDesk, Desk, Face};
use moe_app::launch::{self, Claim};
use moe_app::local_auth::NativeAuth;
use moe_daemon::owner::{As, Running, start};
use moe_i18n::{I18n, Lang};
use moe_rune::app::{Connection, State, app};
use rune::AppHandle;

use crate::{disk, open, pages};

/// Owns the store and shows it.
pub const OWNER: &str = "--owner";
/// With [`OWNER`]: no window. For the tests, which never open one on somebody's screen.
pub const NO_WINDOW: &str = "--no-window";

/// The owner of this process, until it ends.
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
static DESK: OnceLock<Desk> = OnceLock::new();

/// Saves and lets the store go. Every normal end of the interface comes through here, once.
fn finish() {
    let running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(running) = running {
        running.stop();
    }
}

/// The system ends the session and may not wait for [`finish`]: what is not on disk goes now, in a bounded time.
fn save() {
    let host = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(Running::handle);
    if let Some(host) = host {
        moe_host::lifecycle::quit_save_bounded(&host, "app quit", moe_host::lifecycle::QUIT_EXTERNAL_BOUND);
    }
}

struct Window(AppHandle<State>);

impl Face for Window {
    fn quit(&self) {
        self.0.quit();
    }

    fn copy(&self, text: String) {
        self.0.update(move |s, _| s.copy(text));
    }
}

/// Nobody's screen: it only waits to be told to end.
struct Nobody(std::sync::mpsc::Sender<()>);

impl Face for Nobody {
    fn quit(&self) {
        let _ = self.0.send(());
    }

    fn copy(&self, _: String) {}
}

/// Runs as the owner until it is closed. `args` is what follows the program's name.
pub fn run(args: &[String]) -> Result<()> {
    let window = match args {
        [a] if a == OWNER => true,
        [a, b] if a == OWNER && b == NO_WINDOW => false,
        _ => bail!("{OWNER} goes alone"),
    };
    moe_app::cli::use_login_path();
    moe_app::cli::init_tracing("info", true);
    moe_host::platform::raise_nofile();
    moe_app::cli::log_panics();
    if moe_host::IN_MEMORY_STORE {
        bail!("this binary was built with moe-host/test-support: nothing would be saved. Build it alone, with cargo build -p moe-rune-app");
    }
    let data = moe_db::data_dir();
    tracing::info!(version = moe_core::version::full(), commit = moe_app::COMMIT, "moe-rune starting as the owner");
    // Before the database, the Host or moe.sock (ADR 0152). A lock that fails is a refusal here: this one never opens a store it cannot hold.
    let owner = match launch::claim(&data, launch::HANDOVER, launch::bring_forward) {
        Ok(Claim::Open(Some(owner))) => owner,
        Ok(Claim::Open(None)) => bail!("{} could not be locked; not opening it", data.display()),
        Ok(Claim::Leave) => {
            eprintln!("Moe is already open on {}; not opening another one", data.display());
            return Ok(());
        }
        Err(e) => return Err(eyre!("{e}")),
    };
    #[cfg(target_os = "macos")]
    moe_acp::launchd::startup_cleanup();

    let again = if window { vec![OWNER] } else { vec![OWNER, NO_WINDOW] };
    let desk = DESK.get_or_init(|| Desk::new(again));
    let detected = Lang::detect();
    let running = start(owner, As::App { app: Arc::new(AtDesk(desk)), auth: Arc::new(NativeAuth), lang: detected })?;
    let host = running.handle();
    let connect = running.clients();
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some(running);
    desk.serves(host.clone());
    #[cfg(unix)]
    moe_host::lifecycle::watch_stop_signals(host, |code| std::process::exit(code))?;

    if !window {
        let (tx, ended) = std::sync::mpsc::channel();
        desk.shows(Nobody(tx));
        let _ = ended.recv();
        finish();
        return Ok(());
    }
    let lang = moe_host::settings::Settings::load().lang.as_deref().and_then(Lang::from_code).unwrap_or(detected);
    let here = Connection {
        name: I18n::new(lang).t("rune-this-computer"),
        connect: Box::new(connect),
        // It is this process: there is nothing to open, but the connection is to this computer.
        open_host: Some(Box::new(|| ())),
    };
    let mut state = State::new(lang, vec![here]);
    state.disk = disk(open);
    state.browser.opens = pages();
    let app = app(state).args([]).on_quit(|_, _| save());
    desk.shows(Window(app.handle()));
    rune::fast_exit(finish);
    // The save is bounded by itself; past this something is stuck, and the system takes the process.
    app.on_quit_cleanup(Duration::from_secs(40), |_, done, _| {
        let ends = std::thread::Builder::new().name("moe-rune-ends".into()).spawn(move || {
            finish();
            done.finish();
        });
        if let Err(error) = ends {
            tracing::error!(%error, "no thread to end on; ending at once");
        }
    })
    .run();
    Ok(())
}
