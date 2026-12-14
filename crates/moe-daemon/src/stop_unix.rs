//! Unix: SIGTERM, SIGINT and SIGHUP are caught and read by the thread that waits.

pub struct StopSignals(signal_hook::iterator::Signals);

impl StopSignals {
    pub fn install() -> std::io::Result<Self> {
        signal_hook::iterator::Signals::new([signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT, signal_hook::consts::SIGHUP]).map(Self)
    }

    /// Blocks until a stop signal arrives; returns its number.
    pub fn wait(&mut self) -> Option<i32> {
        self.0.forever().next()
    }
}
