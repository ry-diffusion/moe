//! What is left when the app ends by itself (MOE-1286, ADR 0186). It aborted one night with nothing in the log, stayed closed until the morning,
//! and the system's own report was gone by then. So each run leaves a mark while it is open; a fatal signal writes where it was; what is printed
//! goes to a file; and a shell that waits for the end opens the app again after a fall, never after a quit.

use std::ffi::{c_int, c_void};
use std::io::Write as _;
use std::os::fd::{AsRawFd as _, IntoRawFd as _};
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// While the app is open: what it is and since when.
const OPEN: &str = "open.mark";
/// Empty until it falls: then the signal and where it was.
const FELL: &str = "fell.mark";
const PRINTED: &str = "stderr.log";
/// A larger one is put aside when the app opens.
const PRINTED_MAX: u64 = 4 << 20;
/// One that falls sooner than this is not opened again: it would fall for ever.
const STAYED: u64 = 120;
/// The system takes most of a minute to write its report.
const REPORT_WITHIN: Duration = Duration::from_secs(180);

const SIGNALS: [c_int; 5] = [libc::SIGABRT, libc::SIGTRAP, libc::SIGILL, libc::SIGSEGV, libc::SIGBUS];

static MARK: AtomicI32 = AtomicI32::new(-1);
static BEFORE: OnceLock<[libc::sigaction; 5]> = OnceLock::new();

/// What is printed goes to a file when nobody reads it: from the Dock it goes nowhere, and native code says why it aborts only there. Whether
/// somebody reads it.
pub fn keep_printed(dir: &Path) -> bool {
    use std::io::IsTerminal as _;
    let stderr = std::io::stderr();
    if stderr.is_terminal() {
        return true;
    }
    let path = dir.join(PRINTED);
    if std::fs::metadata(&path).is_ok_and(|m| m.size() > PRINTED_MAX) {
        let _ = std::fs::rename(&path, dir.join("stderr.old.log"));
    }
    let _ = std::fs::create_dir_all(dir);
    if let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        // SAFETY: both are open descriptors of this process.
        #[allow(unsafe_code)]
        unsafe {
            libc::dup2(file.as_raw_fd(), stderr.as_raw_fd());
        }
    }
    false
}

/// When the last run fell, if it did. What it left goes to a file of its own in `dir`, with the system's report beside it once that is written.
/// One that was killed, or that a power cut took, is only logged.
pub fn last(dir: &Path) -> Option<SystemTime> {
    let (open, fell) = (dir.join(OPEN), dir.join(FELL));
    let was = std::fs::read_to_string(&open).ok()?;
    let since = std::fs::metadata(&open).and_then(|m| m.modified()).ok()?;
    let left = std::fs::read_to_string(&fell).unwrap_or_default();
    let _ = std::fs::remove_file(&open);
    if left.is_empty() {
        tracing::warn!(run = was.trim(), "the last run ended without a quit");
        return None;
    }
    let at = std::fs::metadata(&fell).and_then(|m| m.modified()).ok()?;
    let stamp = seconds(at);
    let told = dir.join(format!("fall-{stamp}.txt"));
    if let Err(error) = std::fs::write(&told, format!("{was}{left}")) {
        tracing::warn!(%error, "what the last run left was not kept");
    }
    let _ = std::fs::remove_file(&fell);
    tracing::error!(run = was.trim(), kept = %told.display(), "the last run fell");
    let to = dir.join(format!("fall-{stamp}.ips"));
    let copy = std::thread::Builder::new().name("moe-fall-report".into());
    let _ = copy.spawn(move || keep_report(since, &to));
    Some(at)
}

/// The system deletes its reports, sometimes in hours.
fn keep_report(since: SystemTime, to: &Path) {
    let Some(home) = std::env::home_dir() else { return };
    let reports = home.join("Library/Logs/DiagnosticReports");
    let is_ours = |p: &PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let ours = name.starts_with("Moe-") && name.ends_with(".ips");
        ours && std::fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|m| m > since)
    };
    let until = std::time::Instant::now() + REPORT_WITHIN;
    while std::time::Instant::now() < until {
        let all = std::fs::read_dir(&reports).into_iter().flatten().flatten().map(|e| e.path());
        if let Some(report) = all.filter(is_ours).max() {
            let done = std::fs::copy(&report, to);
            tracing::info!(report = %report.display(), ok = done.is_ok(), "the system's report of the fall was kept");
            return;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    tracing::warn!("the system wrote no report of the fall");
}

/// From here on a fall is noted. Only the owner of the store calls it: there is one mark.
pub fn watch(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let (pid, now) = (std::process::id(), seconds(SystemTime::now()));
    // With where the program is in memory, an address of the trace is a line of the source.
    // SAFETY: the first image is the program itself, and it stays.
    #[allow(unsafe_code)]
    let base = unsafe { _dyld_get_image_header(0) } as usize;
    let run = format!("Moe {} ({}) pid {pid} since {now} at {base:#x}\n", moe_core::version::full(), crate::COMMIT);
    let fell = std::fs::File::create(dir.join(FELL));
    let open = std::fs::File::create(dir.join(OPEN)).and_then(|mut f| f.write_all(run.as_bytes()));
    let (Ok(fell), Ok(())) = (fell, open) else {
        tracing::warn!(dir = %dir.display(), "a fall of this run would not be noted");
        return;
    };
    MARK.store(fell.into_raw_fd(), Ordering::Relaxed);
    // SAFETY: the handler only writes to an open file and gives the signal back; `sigaction` is plain data.
    #[allow(unsafe_code)]
    unsafe {
        let mut before: [libc::sigaction; 5] = std::mem::zeroed();
        for (n, signal) in SIGNALS.iter().enumerate() {
            libc::sigaction(*signal, std::ptr::null(), &raw mut before[n]);
        }
        let _ = BEFORE.set(before);
        let mut act: libc::sigaction = std::mem::zeroed();
        act.sa_sigaction = on_fall as *const () as usize;
        act.sa_flags = libc::SA_ONSTACK;
        for signal in SIGNALS {
            libc::sigaction(signal, &raw const act, std::ptr::null_mut());
        }
    }
    let app = std::env::current_exe().ok();
    let app = app.as_deref().and_then(|exe| exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")));
    if let Some(app) = app {
        reopen(pid, now, &dir.join(FELL), app);
    }
}

/// The run ends because it was asked to. What goes wrong from here on is of the end, and opens nothing again.
pub fn quits(dir: &Path) {
    MARK.store(-1, Ordering::Relaxed);
    let _ = std::fs::remove_file(dir.join(OPEN));
}

/// Waits for the end of `pid`, and opens the app again if it fell after it had stayed open a while.
fn reopen(pid: u32, since: u64, fell: &Path, app: &Path) {
    const WAITS: &str = r#"while kill -0 "$1" 2>/dev/null; do sleep 3; done
[ -s "$3" ] && [ $(($(date +%s) - $2)) -gt "$4" ] && exec open -n "$5""#;
    let mut sh = std::process::Command::new("/bin/sh");
    sh.args(["-c", WAITS, "moe-reopen"]).args([pid.to_string(), since.to_string()]);
    sh.arg(fell).arg(STAYED.to_string()).arg(app).process_group(0);
    sh.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Err(error) = sh.spawn() {
        tracing::warn!(%error, "nothing would open the app again after a fall");
    }
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

#[allow(unsafe_code)]
unsafe extern "C" {
    fn _dyld_get_image_header(n: u32) -> *const c_void;
    fn backtrace(to: *mut *mut c_void, most: c_int) -> c_int;
    fn backtrace_symbols_fd(of: *const *mut c_void, n: c_int, fd: c_int);
}

/// Runs where nothing may be asked of the program: no memory, no lock, only the file that is already open.
extern "C" fn on_fall(signal: c_int) {
    let fd = MARK.load(Ordering::Relaxed);
    let n = SIGNALS.iter().position(|s| *s == signal);
    let digits = [b"signal " as &[u8], &[b'0' + (signal / 10) as u8, b'0' + (signal % 10) as u8, b'\n']];
    // SAFETY: `write`, `sigaction` and `raise` may be called here; the arrays are of this function.
    #[allow(unsafe_code)]
    unsafe {
        for part in digits {
            libc::write(fd, part.as_ptr().cast(), part.len());
        }
        let mut frames = [std::ptr::null_mut(); 96];
        let count = backtrace(frames.as_mut_ptr(), 96);
        backtrace_symbols_fd(frames.as_ptr(), count, fd);
        if let (Some(n), Some(before)) = (n, BEFORE.get()) {
            libc::sigaction(signal, &raw const before[n], std::ptr::null_mut());
        } else {
            libc::signal(signal, libc::SIG_DFL);
        }
        // A bad address is read again on the way back, and then it is for whom it was before: Rust says there that a stack is over.
        if !matches!(signal, libc::SIGSEGV | libc::SIGBUS) {
            libc::raise(signal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = "MOE_FALL_TEST_DIR";

    /// Not a test: the program the next one runs, to fall.
    #[test]
    #[ignore = "it aborts"]
    fn falls() {
        let Some(dir) = std::env::var_os(DIR) else { return };
        assert!(!keep_printed(Path::new(&dir)));
        watch(Path::new(&dir));
        eprintln!("the last words");
        std::process::abort();
    }

    #[test]
    fn a_fall_leaves_where_it_was_and_a_quit_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("moe-fall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(last(&dir).is_none(), "the first run");
        let mut it = std::process::Command::new(std::env::current_exe().unwrap());
        it.args(["--exact", "fall::tests::falls", "--ignored", "--nocapture"]).env(DIR, &dir).stderr(std::process::Stdio::null());
        assert!(!it.status().unwrap().success());
        assert!(std::fs::read_to_string(dir.join(PRINTED)).unwrap().contains("the last words"));
        let at = seconds(last(&dir).expect("it fell"));
        let told = std::fs::read_to_string(dir.join(format!("fall-{at}.txt"))).unwrap();
        assert!(told.starts_with("Moe ") && told.contains("\nsignal 06\n") && told.lines().count() > 5, "{told}");
        assert!(last(&dir).is_none(), "it is said once");
        std::fs::write(dir.join(OPEN), "Moe").unwrap();
        quits(&dir);
        assert!(last(&dir).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
