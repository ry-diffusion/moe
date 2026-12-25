//! What an app whose window is only a client does for its Host (ADR 0177): the restart, and what a plugin or the Host asks of the computer.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use moe_daemon::owner::App;
use moe_host::actor::HostHandle;
use moe_host::agent_event::UiEffect;
use moe_host::sleep_host::SleepEffect;

/// What the desk needs of the interface.
pub trait Face: Send + Sync {
    /// Ends the interface, and with it the process: every way out saves.
    fn quit(&self);
    fn copy(&self, text: String);
}

pub struct Desk {
    /// What this program is opened again with.
    args: Vec<&'static str>,
    face: OnceLock<Box<dyn Face>>,
    host: OnceLock<HostHandle>,
    restarting: AtomicBool,
}

impl Desk {
    pub fn new(args: Vec<&'static str>) -> Self {
        Self { args, face: OnceLock::new(), host: OnceLock::new(), restarting: AtomicBool::new(false) }
    }

    /// The Host started; until then nothing can restart.
    pub fn serves(&self, host: HostHandle) {
        let _ = self.host.set(host);
    }

    /// The interface is up.
    pub fn shows(&self, face: impl Face + 'static) {
        let _ = self.face.set(Box::new(face));
    }

    /// Saves, opens this program again and ends this one. The agents go on under their holders and the new one reattaches them. When the new
    /// one cannot be opened, this one goes on. Blocking: never on the interface's thread, nor on the owner's own.
    fn restart_now(&self) {
        let (Some(host), Some(face)) = (self.host.get(), self.face.get()) else {
            tracing::warn!("asked to restart before the app was up; ignored");
            return;
        };
        if self.restarting.swap(true, Ordering::SeqCst) {
            return;
        }
        // Saved (and drained) before the new one is on its way: it waits for this one's lock, but not for ever.
        let (stats, took) = moe_host::lifecycle::quit_save(host);
        tracing::info!(ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX), ?stats, "saved for the restart");
        // Keep the computer awake until the new one holds its own guard (card #456).
        host.post_named("keep_awake_bridge", |h| {
            h.keep_awake_bridge();
        });
        let opened = std::env::current_exe().and_then(|exe| moe_host::platform::relaunch(&exe, &self.args));
        match opened {
            Ok(()) => face.quit(),
            Err(e) => {
                tracing::error!(error = %e, "restart failed; Moe keeps running");
                self.restarting.store(false, Ordering::SeqCst);
            }
        }
    }
}

/// The desk as the owner holds it.
pub struct AtDesk(pub &'static Desk);

impl App for AtDesk {
    fn effect(&self, _: &HostHandle, effect: UiEffect) {
        match effect {
            UiEffect::Restart => self.restart(),
            effect => tracing::debug!(?effect, "not shown yet"),
        }
    }

    fn sleep(&self, _: &HostHandle, effect: SleepEffect) {
        tracing::debug!(?effect, "not shown yet");
    }

    fn plugin(&self, command: moe_plugins::Command) {
        match command {
            moe_plugins::Command::Copy(text) => {
                if let Some(face) = self.0.face.get() {
                    face.copy(text);
                }
            }
            moe_plugins::Command::Open(path) => {
                if let Err(e) = moe_host::platform::open_path(std::ffi::OsStr::new(&path)) {
                    tracing::warn!(path, error = %e, "open failed");
                }
            }
            // A message is the Host's to send (card #562), and a view is in the window's own list of them.
            other => tracing::debug!(?other, "left to the window"),
        }
    }

    fn lid(&self) {}

    fn restart(&self) {
        let desk = self.0;
        if let Err(e) = std::thread::Builder::new().name("moe-restarts".into()).spawn(move || desk.restart_now()) {
            tracing::error!(error = %e, "no thread to restart on; Moe keeps running");
        }
    }
}
