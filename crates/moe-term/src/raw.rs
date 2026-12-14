//! A PTY with a shell and no terminal emulator: the raw bytes in and out (card #608, ADR 0049 section 6).
//!
//! [`crate::Term`] parses the shell's output into a grid for the local panel. A remote terminal wants the bytes themselves (the client's
//! emulator draws them), so this opens the same kind of PTY with the same login shell and hands the master side over, non-blocking.
//! Unix only: off Unix [`RawPty::spawn`] is refused.

#[cfg(unix)]
#[allow(unsafe_code)] // ioctl, waitpid and killpg on the PTY and its child; each block says why it is sound.
mod imp {
    use std::collections::HashMap;
    use std::io::{self, Read, Write};
    use std::os::fd::AsRawFd;
    use std::path::Path;

    use alacritty_terminal::event::WindowSize;
    use alacritty_terminal::tty::{self, Options, Shell};

    /// A shell on a PTY. Dropping it kills the shell and everything in its process group (no orphan is left behind).
    pub struct RawPty {
        pty: tty::Pty,
        pid: u32,
    }

    fn size(rows: u16, cols: u16) -> WindowSize {
        WindowSize {
            num_lines: rows,
            num_cols: cols,
            cell_width: 0,
            cell_height: 0,
        }
    }

    impl RawPty {
        /// Starts `$SHELL -l` (`/bin/sh` when unset) in `cwd`.
        pub fn spawn(cwd: &Path, rows: u16, cols: u16) -> io::Result<Self> {
            let bin = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
            Self::spawn_with(cwd, rows, cols, &bin, &["-l".into()], &[])
        }

        /// Starts `program` with `args` (and `extra_env` on top of `TERM`) instead of the login shell.
        pub fn spawn_with(
            cwd: &Path,
            rows: u16,
            cols: u16,
            program: &str,
            args: &[String],
            extra_env: &[(String, String)],
        ) -> io::Result<Self> {
            let (rows, cols) = (rows.max(1), cols.max(1));
            let mut env = HashMap::new();
            env.insert("TERM".to_owned(), "xterm-256color".to_owned());
            env.insert("COLORTERM".to_owned(), "truecolor".to_owned());
            env.extend(extra_env.iter().cloned());
            let opts = Options {
                shell: Some(Shell::new(program.to_owned(), args.to_vec())),
                working_directory: Some(cwd.to_path_buf()),
                env,
                ..Options::default()
            };
            tracing::debug!(?cwd, rows, cols, "spawning a raw pty");
            let pty = tty::new(&opts, size(rows, cols), 0)?;
            let pid = pty.child().id();
            Ok(Self { pty, pid })
        }

        pub fn pid(&self) -> u32 {
            self.pid
        }

        /// Bytes the shell wrote, if any: `Ok(0)` is none right now. `Err` of kind `UnexpectedEof` once the shell side is closed.
        pub fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.pty.file().read(buf) {
                Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => Ok(n),
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::Interrupted =>
                {
                    Ok(0)
                }
                // Linux reports a closed slave side as EIO.
                Err(e) if e.raw_os_error() == Some(libc::EIO) => {
                    Err(io::ErrorKind::UnexpectedEof.into())
                }
                Err(e) => Err(e),
            }
        }

        /// Writes as much of `data` as the PTY takes now; how many bytes went.
        pub fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            match self.pty.file().write(data) {
                Ok(n) => Ok(n),
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::Interrupted =>
                {
                    Ok(0)
                }
                Err(e) => Err(e),
            }
        }

        pub fn resize(&mut self, rows: u16, cols: u16) -> io::Result<()> {
            let win = libc::winsize {
                ws_row: rows.max(1),
                ws_col: cols.max(1),
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            // SAFETY: the fd is the PTY master this struct owns; TIOCSWINSZ reads a `winsize`.
            let r = unsafe {
                libc::ioctl(
                    self.pty.file().as_raw_fd(),
                    libc::TIOCSWINSZ,
                    &raw const win,
                )
            };
            if r < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }

        /// True once the shell has exited.
        pub fn exited(&mut self) -> bool {
            let mut status = 0;
            // SAFETY: waitpid on our own child with WNOHANG; 0 means still running, an error (already reaped) means gone.
            let r = unsafe { libc::waitpid(self.pid as i32, &raw mut status, libc::WNOHANG) };
            r != 0
        }
    }

    impl Drop for RawPty {
        fn drop(&mut self) {
            // The shell is its session's leader (the PTY layer calls setsid): its pid is its process group. The foreground job (another
            // group) is killed outright; the shell first gets a hangup so it passes one to the background jobs it keeps, a moment to do
            // so, then SIGKILL: a shell may ignore the hangup, and the `wait` in the PTY's own drop would then hang forever.
            let pid = self.pid as i32;
            // SAFETY: plain signals to our own child and its groups; the fd is the PTY master this struct owns.
            unsafe {
                let fg = libc::tcgetpgrp(self.pty.file().as_raw_fd());
                if fg > 1 && fg != pid {
                    libc::killpg(fg, libc::SIGKILL);
                }
                libc::killpg(pid, libc::SIGHUP);
                let end = std::time::Instant::now() + std::time::Duration::from_millis(300);
                let mut status = 0;
                while std::time::Instant::now() < end
                    && libc::waitpid(pid, &raw mut status, libc::WNOHANG) == 0
                {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                libc::killpg(pid, libc::SIGKILL);
                libc::kill(pid, libc::SIGKILL);
            }
        }
    }
}

#[cfg(unix)]
pub use imp::RawPty;

/// Not available off Unix.
#[cfg(not(unix))]
pub struct RawPty;

#[cfg(not(unix))]
impl RawPty {
    pub fn spawn(_: &std::path::Path, _: u16, _: u16) -> std::io::Result<Self> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "a raw terminal needs Unix",
        ))
    }
    pub fn spawn_with(
        _: &std::path::Path,
        _: u16,
        _: u16,
        _: &str,
        _: &[String],
        _: &[(String, String)],
    ) -> std::io::Result<Self> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "a raw terminal needs Unix",
        ))
    }
    pub fn pid(&self) -> u32 {
        0
    }
    pub fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub fn resize(&mut self, _: u16, _: u16) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub fn exited(&mut self) -> bool {
        true
    }
}
