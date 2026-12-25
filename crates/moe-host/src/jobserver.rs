//! The machine-wide GNU make jobserver (card #822, ADR 0114). Moe keeps a fifo with N tokens open for its whole life and hands
//! `CARGO_MAKEFLAGS="-jN --jobserver-auth=fifo:<path>"` to every worker, gate and bundle. Cargo and rustc take a token per job, so
//! the rustc processes of every cargo on the machine share N tokens (plus one implicit token per cargo process: that part is bounded
//! by the heavy queue's slots, which every cargo of a worker or gate goes through).
//!
//! Measured on this Mac (cargo 1.100.1, 2026-12-20): a workspace of 4 crates whose build scripts sleep 1.5 s ran 4 at once with -j4,
//! 2 with a 1-token fifo, 1 with an empty one; two cargos on a 1-token fifo ran 3 at once. Only `CARGO_MAKEFLAGS` is set, never
//! `MAKEFLAGS`, but cargo passes it on to build scripts and those that run `make` hand it to make: so the jobserver is on only when the
//! `make` those cargos find is GNU Make 4.4 or later (the make 3.81 of macOS stops on a fifo jobserver; it broke vendored OpenSSL on 2026-12-20). The path must not contain whitespace (cargo splits on it and
//! falls back to its own -j with a warning), so the fifo lives in the queues' directory under the temp dir.
//!
//! Homebrew installs GNU Make as `gmake`, with a `make` in its `gnubin` directory (card #977). That directory goes first on PATH only
//! where the jobserver goes too ([`env`] and the cargo shim), so the user's own `make` stays what it was.
//!
//! A killed cargo never returns its tokens: [`top_up`] puts them back whenever no heavy slot is held.

use std::path::{Path, PathBuf};

/// The fifo's path.
pub fn fifo_path() -> PathBuf {
    crate::task_queue::base().join("jobserver.fifo")
}

/// Tokens when the user set nothing: the cores minus two (the UI and the agents keep some room), at least 1.
pub fn default_tokens(cores: usize) -> usize {
    cores.saturating_sub(2).max(1)
}

/// The setting with how many cores the builds share.
pub const TOKENS_KEY: &str = "jobserver_tokens";
pub const MAX_TOKENS: usize = 1024;

/// Tokens from the `jobserver_tokens` setting: unset is the default, `0` turns the jobserver off.
pub fn tokens_from(setting: Option<&str>, cores: usize) -> Option<usize> {
    match setting.and_then(|v| v.trim().parse::<usize>().ok()) {
        Some(0) => None,
        Some(n) => Some(n.min(MAX_TOKENS)),
        None => Some(default_tokens(cores)),
    }
}

/// The value of `CARGO_MAKEFLAGS` for a fifo at `path` with `tokens` tokens; None when the path has whitespace.
pub fn makeflags(path: &Path, tokens: usize) -> Option<String> {
    let p = path.to_str()?;
    (!p.chars().any(char::is_whitespace)).then(|| format!("-j{tokens} --jobserver-auth=fifo:{p}"))
}

/// The open fifo and its value, kept for the life of the process (closing it would drop the tokens).
#[cfg(unix)]
static OPEN: std::sync::Mutex<Option<(std::fs::File, String)>> = std::sync::Mutex::new(None);

/// Creates (or reuses) the fifo at `path` and fills it with `tokens` tokens. A fifo left by an earlier Moe keeps its path, so agents that
/// outlived it stay on the same jobserver; the tokens it still holds are drained first, so the count starts at `tokens` (a token a
/// running cargo returns later adds one until it is taken again: a transient overshoot of at most what was running at the restart).
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn open_at(path: &Path, tokens: usize) -> std::io::Result<(std::fs::File, String)> {
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::fs::{FileTypeExt as _, OpenOptionsExt as _};
    let flags = makeflags(path, tokens).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "the jobserver path has whitespace"))?;
    if let Some(dir) = path.parent() {
        if dir == crate::task_queue::base() {
            crate::task_queue::ensure_private(dir)?;
        }
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_fifo()) {
        std::fs::remove_file(path)?;
    }
    if std::fs::symlink_metadata(path).is_err() {
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "nul in path"))?;
        // SAFETY: mkfifo with a valid C string.
        if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    // Read and write: opening never blocks waiting for the other end, and the fifo stays alive while Moe runs.
    let mut file = std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(path)?;
    reset(&mut file, tokens)?;
    Ok((file, flags))
}

/// Sets the fifo to exactly `tokens` tokens and returns how many it held. It drains and refills, because FIONREAD answers 0 on a macOS fifo.
#[cfg(unix)]
fn reset(file: &mut std::fs::File, tokens: usize) -> std::io::Result<usize> {
    use std::io::{Read as _, Write as _};
    let (mut had, mut buf) = (0, [0u8; 256]);
    while let Ok(n @ 1..) = file.read(&mut buf) {
        had += n;
    }
    file.write_all(&vec![b'+'; tokens])?;
    Ok(had)
}

/// Puts back the tokens killed cargos took. Call it only while no heavy slot is held (every cargo with the jobserver holds one).
#[cfg(unix)]
pub fn top_up() {
    let mut g = OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((file, flags)) = g.as_mut() else { return };
    let Some(tokens) = tokens_of(flags) else { return };
    match reset(file, tokens) {
        Ok(had) if had != tokens => tracing::info!(had, tokens, "jobserver tokens were off (a killed cargo takes its own); reset"),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "could not refill the jobserver"),
    }
}

#[cfg(not(unix))]
pub fn top_up() {}

/// The token count in a value of [`makeflags`].
pub fn tokens_of(flags: &str) -> Option<usize> {
    flags.strip_prefix("-j")?.split_whitespace().next()?.parse().ok()
}

/// Starts the machine's jobserver from the settings (once per process; later calls return the same value). None when it is off or
/// could not be made: then nothing is exported and cargo uses its own -j.
#[cfg(unix)]
pub fn ensure() -> Option<String> {
    if !make_knows_fifo() {
        return None;
    }
    let mut g = OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, flags)) = g.as_ref() {
        return Some(flags.clone());
    }
    let tokens = tokens_from(crate::store::setting(TOKENS_KEY).as_deref(), crate::task_queue::cores())?;
    match open_at(&fifo_path(), tokens) {
        Ok((file, flags)) => {
            tracing::info!(tokens, path = %fifo_path().display(), "machine jobserver ready");
            *g = Some((file, flags.clone()));
            Some(flags)
        }
        Err(e) => {
            tracing::warn!(error = %e, "could not start the machine jobserver; cargo uses its own -j");
            None
        }
    }
}

/// Whether this process holds the fifo open, without opening it.
#[cfg(all(test, unix))]
pub(crate) fn is_open() -> bool {
    OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some()
}

/// Homebrew's directory with GNU Make under the name `make` (Apple silicon, then Intel).
fn gnu_make_dir() -> Option<&'static Path> {
    ["/opt/homebrew/opt/make/libexec/gnubin", "/usr/local/opt/make/libexec/gnubin"].into_iter().map(Path::new).find(|d| d.join("make").is_file())
}

/// `path` with Homebrew's GNU Make first, when it is installed.
pub fn make_first(path: &str) -> String {
    gnu_make_dir().map_or_else(|| path.to_owned(), |d| format!("{}:{path}", d.display()))
}

/// The start of a script for a login shell. That shell puts /usr/bin first again after it reads our PATH, so the script sets it once more.
/// Empty when the jobserver is off.
pub fn login_prefix() -> String {
    match (ensure(), gnu_make_dir()) {
        (Some(_), Some(d)) => format!("export PATH=\"{}:$PATH\"; ", d.display()),
        _ => String::new(),
    }
}

/// Whether the `make` a cargo with the jobserver finds (Homebrew's, else the one on PATH) understands a fifo jobserver (GNU Make 4.4 or later). Cargo hands its jobserver to build scripts, and
/// those that run `make` (openssl-src, any vendored C library) pass it on: the make 3.81 of macOS stops with "invalid --jobserver-fds
/// string 'fifo:…'". So with an older make, or none, there is no machine jobserver; the heavy queue's slots and the job budget still cap the
/// load. Checked once per process.
#[cfg(unix)]
pub(crate) fn make_knows_fifo() -> bool {
    static KNOWS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KNOWS.get_or_init(|| {
        let out = std::process::Command::new(gnu_make_dir().map_or_else(|| "make".into(), |d| d.join("make"))).arg("--version").output();
        let first = out.ok().map_or_else(String::new, |o| String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or_default().to_owned());
        let knows = gnu_make_has_fifo(&first);
        tracing::info!(make = %first, knows, "fifo jobserver needs GNU Make 4.4 or later on PATH");
        knows
    })
}

/// From the first line of `make --version`: GNU Make 4.4 or later.
fn gnu_make_has_fifo(first_line: &str) -> bool {
    let Some(v) = first_line.strip_prefix("GNU Make ") else { return false };
    let mut parts = v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse::<u32>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    (major, minor) >= (4, 4)
}

#[cfg(not(unix))]
pub fn ensure() -> Option<String> {
    None
}

/// The environment for a cargo run, when the jobserver is on: its value, and a PATH whose `make` understands it.
pub fn env() -> Vec<(&'static str, String)> {
    ensure().map_or_else(Vec::new, |v| vec![("CARGO_MAKEFLAGS", v), ("PATH", make_first(&moe_acp::search_path()))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_gnu_make_4_4_or_later_takes_a_fifo_jobserver() {
        assert!(!gnu_make_has_fifo("GNU Make 3.81"));
        assert!(!gnu_make_has_fifo("GNU Make 4.3"));
        assert!(gnu_make_has_fifo("GNU Make 4.4"));
        assert!(gnu_make_has_fifo("GNU Make 4.4.1"));
        assert!(gnu_make_has_fifo("GNU Make 5.0"));
        assert!(!gnu_make_has_fifo("bmake 20240711"));
        assert!(!gnu_make_has_fifo(""));
    }

    #[test]
    fn tokens_default_to_cores_minus_two_and_zero_turns_it_off() {
        assert_eq!(tokens_from(None, 10), Some(8));
        assert_eq!(tokens_from(Some("0"), 10), None);
        assert_eq!(tokens_from(Some(" 4 "), 10), Some(4));
        assert_eq!(tokens_from(Some("x"), 2), Some(1));
    }

    #[test]
    fn a_path_with_a_space_is_refused_because_cargo_splits_it() {
        assert_eq!(makeflags(Path::new("/var/folders/x/T/moe/jobserver.fifo"), 8).as_deref(), Some("-j8 --jobserver-auth=fifo:/var/folders/x/T/moe/jobserver.fifo"));
        assert_eq!(makeflags(Path::new("/Users/me/Library/Application Support/Moe/f"), 8), None);
    }

    #[cfg(unix)]
    #[test]
    fn tokens_a_killed_cargo_took_are_put_back() {
        use std::io::{Read as _, Write as _};
        let path = std::env::temp_dir().join(format!("moe-js-topup-{}.fifo", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (mut f, flags) = open_at(&path, 5).unwrap();
        assert_eq!(tokens_of(&flags), Some(5));
        let mut buf = [0u8; 64];
        f.read_exact(&mut buf[..3]).unwrap();
        reset(&mut f, 5).unwrap();
        assert_eq!(f.read(&mut buf).unwrap(), 5, "the three lost tokens are back");
        reset(&mut f, 5).unwrap();
        f.write_all(b"++").unwrap();
        reset(&mut f, 5).unwrap();
        assert_eq!(f.read(&mut buf).unwrap(), 5, "extra tokens are removed");
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    #[test]
    fn the_fifo_holds_exactly_the_tokens_even_when_reopened() {
        use std::io::Read as _;
        let path = std::env::temp_dir().join(format!("moe-js-test-{}.fifo", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (first, _) = open_at(&path, 3).unwrap();
        // A second Moe (a restart) on the same path: the old tokens are drained, the count is not doubled.
        let (mut f, flags) = open_at(&path, 5).unwrap();
        assert!(flags.starts_with("-j5 --jobserver-auth=fifo:"));
        let mut buf = [0u8; 64];
        let n = f.read(&mut buf).unwrap();
        assert_eq!(n, 5, "five tokens, not eight");
        drop((first, f));
        let _ = std::fs::remove_file(&path);
    }
}
