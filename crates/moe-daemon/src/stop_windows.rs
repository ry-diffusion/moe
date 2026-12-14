//! Windows: Ctrl+C, Ctrl+Break, console close, logoff and shutdown reach a console control handler, which wakes the waiting thread.
//! (There is no SIGHUP or SIGTERM on Windows; these are their equivalents.)

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::BOOL;
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

static TX: OnceLock<Mutex<Sender<i32>>> = OnceLock::new();

pub struct StopSignals(Receiver<i32>);

#[allow(unsafe_code)]
unsafe extern "system" fn handler(ctrl_type: u32) -> BOOL {
    if let Some(tx) = TX.get()
        && let Ok(tx) = tx.lock()
    {
        let _ = tx.send(i32::try_from(ctrl_type).unwrap_or(0));
    }
    1
}

impl StopSignals {
    pub fn install() -> std::io::Result<Self> {
        let (tx, rx) = channel();
        if TX.set(Mutex::new(tx)).is_err() {
            return Err(std::io::Error::other("the console control handler is already installed"));
        }
        // SAFETY: `handler` is a valid `extern "system"` function that lives for the whole process and only touches a static.
        #[allow(unsafe_code)]
        let ok = unsafe { SetConsoleCtrlHandler(Some(handler), 1) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(rx))
    }

    /// Blocks until a console control event arrives; returns its number.
    pub fn wait(&mut self) -> Option<i32> {
        self.0.recv().ok()
    }
}
