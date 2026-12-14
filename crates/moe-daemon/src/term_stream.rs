//! The `term` stream kind (card #608, ADR 0049 section 6 and ADR 0078): a login shell on a PTY at the devbox, its bytes carried by one
//! multiplexed stream. The client's emulator draws the bytes; the daemon only moves them, within the stream's credit.
//!
//! * The shell starts in a project folder of the Host (the first root that exists), never a directory the client names.
//! * Dropping the backend kills the shell and its process group ([`moe_term::RawPty`]), and every way a stream ends drops it: the client
//!   closing, a downgrade or a revoke, the connection falling, the daemon stopping. No process is left behind.
//! * Input waits in a bounded queue until the PTY takes it; it counts as consumed (credit back to the client) only once written, so a
//!   shell that reads nothing stops the client at one window.

use std::collections::VecDeque;
use std::path::PathBuf;

use moe_proto::mux::{MAX_TERM_DIM, MIN_TERM_DIM};
use moe_proto::{ErrorCode, ProtoError};
use moe_term::RawPty;

use crate::streams::{Backend, Read};

/// The size a terminal starts with, until the client resizes it.
const START_ROWS: u16 = 24;
const START_COLS: u16 = 80;
/// Input held for a shell that is not reading. The credit window already bounds a well-behaved client to less than this.
const MAX_PENDING: usize = 256 * 1024;

/// The shells of the terminals open now: roots of port detection (card #607), so a dev server started in a terminal is offered.
static SHELLS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// The pids of the shells of the terminal streams open now.
pub fn shell_pids() -> Vec<u32> {
    SHELLS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

pub struct TermBackend {
    pty: RawPty,
    pending: VecDeque<u8>,
    consumed: usize,
    overflowed: bool,
}

/// Opens a terminal in the first of `roots` that is a folder here.
pub fn open(roots: &[PathBuf]) -> Result<Box<dyn Backend>, ProtoError> {
    start(roots, |cwd| RawPty::spawn(cwd, START_ROWS, START_COLS))
}

/// Like [`open`], with `program` and `args` instead of the login shell and `env` on top of its environment (tests use a plain shell and a
/// disposable HOME, never the user's rc files).
pub fn open_with(
    roots: &[PathBuf],
    program: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<Box<dyn Backend>, ProtoError> {
    start(roots, |cwd| {
        RawPty::spawn_with(cwd, START_ROWS, START_COLS, program, args, env)
    })
}

fn start(
    roots: &[PathBuf],
    spawn: impl FnOnce(&std::path::Path) -> std::io::Result<RawPty>,
) -> Result<Box<dyn Backend>, ProtoError> {
    let cwd = roots.iter().find(|r| r.is_dir()).ok_or_else(|| {
        ProtoError::new(
            ErrorCode::NotAvailable,
            "this host has no project folder to open a terminal in",
        )
    })?;
    let pty = spawn(cwd).map_err(|e| {
        tracing::warn!(error = %e, "could not open a terminal stream");
        ProtoError::new(ErrorCode::Internal, "the terminal could not be started")
    })?;
    tracing::info!(pid = pty.pid(), ?cwd, "terminal stream opened");
    SHELLS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(pty.pid());
    Ok(Box::new(TermBackend {
        pty,
        pending: VecDeque::new(),
        consumed: 0,
        overflowed: false,
    }))
}

impl TermBackend {
    /// Puts as much queued input into the PTY as it takes.
    fn flush(&mut self) {
        while !self.pending.is_empty() {
            let (head, _) = self.pending.as_slices();
            match self.pty.write(head) {
                Ok(0) => break,
                Ok(n) => {
                    self.pending.drain(..n);
                    self.consumed += n;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "terminal stream: write failed");
                    break;
                }
            }
        }
    }
}

impl Drop for TermBackend {
    fn drop(&mut self) {
        let pid = self.pty.pid();
        SHELLS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|p| *p != pid);
        tracing::info!(
            pid = self.pty.pid(),
            "terminal stream closed; killing its shell"
        );
    }
}

impl Backend for TermBackend {
    fn write(&mut self, data: &[u8]) {
        if self.pending.len() + data.len() > MAX_PENDING {
            self.overflowed = true;
            return;
        }
        self.pending.extend(data);
        self.flush();
    }

    fn read(&mut self, max: usize) -> Read {
        if self.overflowed {
            return Read::Done(Some("input_overflow".into()));
        }
        self.flush();
        let mut buf = vec![0u8; max];
        match self.pty.read(&mut buf) {
            Ok(0) if self.pty.exited() => Read::Done(Some("exited".into())),
            Ok(0) => Read::Idle,
            Ok(n) => {
                buf.truncate(n);
                Read::Data(buf)
            }
            Err(_) => Read::Done(Some("exited".into())),
        }
    }

    fn consumed(&mut self) -> usize {
        self.flush();
        std::mem::take(&mut self.consumed)
    }

    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), ProtoError> {
        let range = MIN_TERM_DIM..=MAX_TERM_DIM;
        if !range.contains(&cols) || !range.contains(&rows) {
            return Err(ProtoError::new(
                ErrorCode::BadRequest,
                format!(
                    "a terminal is {MIN_TERM_DIM} to {MAX_TERM_DIM} columns and rows, not {cols}x{rows}"
                ),
            ));
        }
        self.pty
            .resize(rows, cols)
            .map_err(|e| ProtoError::new(ErrorCode::Internal, format!("resize failed: {e}")))
    }
}
