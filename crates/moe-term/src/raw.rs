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
    use std::mem::ManuallyDrop;
    use std::os::fd::AsRawFd;
    use std::path::Path;

    use alacritty_terminal::event::WindowSize;
    use alacritty_terminal::tty::{self, Options, Shell};

    /// A shell on a PTY. Dropping it kills the shell and everything in its process group (no orphan is left behind).
    pub struct RawPty {
        pty: ManuallyDrop<tty::Pty>,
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
            Ok(Self { pty: ManuallyDrop::new(pty), pid })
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
        /// Never blocks: SIGKILL goes out here, the draining and the reaping on a thread of their own (card #640).
        ///
        /// The PTY layer's own drop `wait`s for the shell while still holding the master. A shell killed with unread output queued on
        /// the tty sits in `exit` until that output drains, and nobody reads the master any more: a deadlock that froze the daemon's
        /// connection thread. So the order is: signal the groups, then keep reading the master (on the reaper) until the shell is
        /// really gone, and only then let the PTY layer drop, when its `wait` returns at once.
        fn drop(&mut self) {
            let pid = self.pid as i32;
            // SAFETY: the field is taken once, here, and never used again.
            let pty = unsafe { ManuallyDrop::take(&mut self.pty) };
            // SAFETY: the fd is the PTY master `pty` owns.
            let fg = unsafe { libc::tcgetpgrp(pty.file().as_raw_fd()) };
            freeze(pid, fg);
            kill_tree(pid);
            let reaper = std::thread::Builder::new()
                .name("moe-term-reaper".into())
                .spawn(move || reap(pty, pid));
            if let Err(e) = reaper {
                tracing::warn!(pid, error = %e, "no thread to reap the shell");
            }
        }
    }

    /// SIGKILL to the shell's group (it is its session's leader: the PTY layer calls setsid), to the foreground job's group when that
    /// is another one, and to the shell itself. Nothing is left to block on the tty or to outlive the terminal.
    pub(crate) fn kill_all(pid: i32, fg: i32) {
        // SAFETY: plain signals to our own child and its groups.
        unsafe {
            if fg > 1 && fg != pid {
                libc::killpg(fg, libc::SIGKILL);
            }
            libc::killpg(pid, libc::SIGKILL);
            libc::kill(pid, libc::SIGKILL);
        }
    }

    /// Stops the shell where it stands (it cannot start or hang up jobs now) and kills the foreground job's group: instant, no wait.
    /// [`kill_tree`] then finishes; nothing in between can run.
    pub(crate) fn freeze(pid: i32, fg: i32) {
        // SAFETY: plain signals to our own child and a group of its session.
        unsafe {
            if fg > 1 && fg != pid {
                libc::killpg(fg, libc::SIGKILL);
            }
            libc::kill(pid, libc::SIGSTOP);
        }
    }

    /// The processes `pid` started and that are still its own.
    #[cfg(target_os = "macos")]
    fn children(pid: i32) -> Vec<i32> {
        let mut found = [0i32; 1024];
        // SAFETY: the kernel writes at most the given number of bytes, all in `found`.
        unsafe { libc::proc_listchildpids(pid, found.as_mut_ptr().cast(), size_of_val(&found) as i32) };
        found.into_iter().filter(|c| *c > 0).collect()
    }

    #[cfg(not(target_os = "macos"))]
    fn children(pid: i32) -> Vec<i32> {
        let threads = std::fs::read_dir(format!("/proc/{pid}/task"));
        let lists = threads.into_iter().flatten().flatten().filter_map(|t| std::fs::read_to_string(t.path().join("children")).ok());
        lists.flat_map(|l| l.split_whitespace().filter_map(|c| c.parse().ok()).collect::<Vec<_>>()).collect()
    }

    /// SIGKILL to every descendant of the (frozen) shell, then to its group and the shell itself. Jobs a job-controlling shell put in
    /// groups of their own are in no group `kill_all` signals, and a killed shell cannot hang them up; they are found by parentage,
    /// which only holds while the shell lives. It waits for nothing, so the drop itself does it: left to a thread, a Moe that quits right
    /// then leaves the shell frozen for good (card #1250).
    pub(crate) fn kill_tree(pid: i32) {
        let mut found = vec![pid];
        let mut i = 0;
        while i < found.len() {
            for c in children(found[i]) {
                if !found.contains(&c) {
                    // SAFETY: a descendant of our own child. Stopped first, so that it starts nothing after it is listed.
                    unsafe { libc::kill(c, libc::SIGSTOP) };
                    found.push(c);
                }
            }
            i += 1;
        }
        for p in found.into_iter().skip(1) {
            // SAFETY: SIGKILL to a descendant of our own child.
            unsafe { libc::kill(p, libc::SIGKILL) };
        }
        kill_all(pid, -1);
    }

    /// True once the child is gone or a zombie, without reaping it (so the PTY layer's `wait` still owns the reaping).
    pub(crate) fn gone(pid: i32) -> bool {
        // SAFETY: waitid on our own child with WNOHANG | WNOWAIT: it only reports. A zeroed `siginfo_t` is a valid out value.
        unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            let r = libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &raw mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            );
            // An error (already reaped) means gone; success with `si_signo` still 0 (zeroed above) means nothing to report yet.
            r != 0 || info.si_signo != 0
        }
    }

    /// Reads the master dry until the shell is gone, then drops the PTY (its `wait` returns).
    fn reap(pty: tty::Pty, pid: i32) {
        let mut buf = [0u8; 16 * 1024];
        loop {
            if gone(pid) {
                break;
            }
            match pty.file().read(&mut buf) {
                Ok(n) if n > 0 => {}
                // Nothing right now (the master is non-blocking), or closed/EIO: wait a moment and look again.
                _ => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
        drop(pty);
        tracing::debug!(pid, "shell reaped");
    }
}

#[cfg(unix)]
pub use imp::RawPty;
#[cfg(unix)]
pub(crate) use imp::{freeze, gone, kill_tree};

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

#[cfg(all(test, unix))]
#[allow(unsafe_code)] // a signal-0 probe
mod tests {
    use super::RawPty;
    use std::time::{Duration, Instant};

    /// A shell flooding the tty with nobody reading used to hang the drop forever (card #640).
    #[test]
    fn dropping_a_pty_whose_shell_floods_the_tty_returns_at_once() {
        let mut pty = RawPty::spawn_with(
            std::path::Path::new("/"),
            24,
            80,
            "/bin/sh",
            &["-c".into(), "yes".into()],
            &[],
        )
        .expect("spawn");
        let pid = pty.pid() as i32;
        std::thread::sleep(Duration::from_millis(300)); // let the buffer fill
        let _ = pty.exited();
        let t = Instant::now();
        drop(pty);
        assert!(t.elapsed() < Duration::from_secs(2), "drop took {:?}", t.elapsed());
        // The reaper finishes the job off-thread: the shell is gone soon after.
        let end = Instant::now() + Duration::from_secs(10);
        // SAFETY: signal 0 only probes.
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(Instant::now() < end, "shell {pid} outlived the drop");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A line typed before the shell is up waits in the tty and runs once the shell reads (card #1141). A shell that does not redraw its
    /// input prints the prompt right before the answer, on the same line: `$ pid=1`, not `pid=1`.
    #[test]
    fn a_line_typed_before_the_shell_is_ready_is_not_lost() {
        for shell in ["/bin/sh", "/bin/bash"] {
            if !std::path::Path::new(shell).exists() {
                continue;
            }
            let mut pty = RawPty::spawn_with(
                std::path::Path::new("/"),
                24,
                80,
                "/bin/sh",
                &["-c".into(), format!("sleep 0.5; exec {shell} -i")],
                &[
                    ("HOME".into(), "/nonexistent".into()),
                    ("ENV".into(), String::new()),
                    ("PS1".into(), "$ ".into()),
                ],
            )
            .expect("spawn");
            let line = b"echo pid=$$\n";
            assert_eq!(pty.write(line).expect("write"), line.len());
            let want = format!("pid={}", pty.pid());
            let (mut seen, mut buf) = (String::new(), [0u8; 4096]);
            let end = Instant::now() + Duration::from_secs(10);
            while !seen.contains(&want) {
                assert!(Instant::now() < end, "{shell} never answered; the terminal gave {seen:?}");
                let n = pty.read(&mut buf).expect("read");
                seen.push_str(&String::from_utf8_lossy(&buf[..n]));
                std::thread::sleep(Duration::from_millis(5));
            }
            eprintln!("{shell}: {seen:?}");
        }
    }
}
