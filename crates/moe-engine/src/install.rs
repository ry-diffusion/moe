//! Downloads the official CEF archive, checks it, unpacks it and puts the engine's programs beside it (ADR 0194).
//!
//! `<root>/<version>/Engine` (`Engine.app` on a Mac) is whole or it is not there: everything is made in a temporary folder and
//! renamed at the end. `curl`, `bzip2`, `codesign` and `strip` are the system's, by their own paths; the tar is read here, so that no entry is written
//! before it was looked at. How the folder is laid out is each system's own file.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write as _};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

#[cfg_attr(target_os = "linux", path = "install/linux.rs")]
#[cfg_attr(not(target_os = "linux"), path = "install/macos.rs")]
mod system;

use system::{assemble, contents, engine_dir, installed_in, kept, put_programs};

/// One build of CEF. A newer one is a reviewed change to this.
#[derive(Debug, Clone, Copy)]
pub struct Pin {
    pub version: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    /// About what it takes on the disk, for the person before they download.
    pub unpacked: u64,
}

pub const CEF_MACOS_ARM64: Pin = Pin {
    version: "158.0.7",
    url: "https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_macosarm64_minimal.tar.bz2",
    bytes: 140_860_980,
    sha256: "45a375d112040bd5b1aa38df1dedb6152b5bc44fd5cf5ee5fca85a3050aa7647",
    unpacked: 359_000_000,
};

pub const CEF_LINUX_X86_64: Pin = Pin {
    version: "158.0.7",
    url: "https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_linux64_minimal.tar.bz2",
    bytes: 339_832_832,
    sha256: "c3000d1c405d083ecc8607908a1c211a1ea069c208a129de32d1fdf462381085",
    // As unpacked; far less where `strip` is there.
    unpacked: 1_600_000_000,
};

/// The build for this computer; `None`: there is none yet.
pub const fn pin() -> Option<Pin> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(CEF_MACOS_ARM64)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(CEF_LINUX_X86_64)
    } else {
        None
    }
}

/// The two programs built from `engine/`, as they are named in the folder that carries them.
pub const PROGRAMS: [&str; 2] = ["moe-engine", "moe-engine-helper"];

/// Of the archive only this is kept, with the licences.
const KEPT: [&str; 2] = ["LICENSE.txt", "CREDITS.html"];
const PARTIAL: &str = ".partial";
const POLL: Duration = Duration::from_millis(100);
/// No archive of CEF unpacks to more than this; one that does is not ours.
const MOST: u64 = 2_000_000_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("there is no browser engine for this system yet")]
    Unsupported,
    #[error("canceled")]
    Canceled,
    #[error("the download failed: {0}")]
    Download(String),
    #[error("the download is not the expected file (got {actual})")]
    Hash { actual: String },
    #[error("the archive was refused: {0}")]
    Refused(String),
    #[error("this Moe does not carry the engine's programs")]
    NoPrograms,
    #[error("signing the engine failed: {0}")]
    Sign(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// No preference (or the old opt-in marker) means on. Removing CEF keeps the choice.
pub fn enabled(data: &Path) -> bool {
    matches!(data.join("browser-engine-off").try_exists(), Ok(false))
}

/// Changes only the preference. Installing the framework is a separate action.
pub fn set_enabled(data: &Path, enabled: bool) -> io::Result<()> {
    let off = data.join("browser-engine-off");
    if !enabled {
        return fs::write(off, "");
    }
    match fs::remove_file(off) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Where the engine lives: `<data dir>/browser-engine`.
pub fn root(data: &Path) -> PathBuf {
    data.join("browser-engine")
}

fn app(root: &Path, pin: &Pin) -> PathBuf {
    engine_dir(&root.join(pin.version))
}

/// The engine's program, when the framework of this version is there.
pub fn installed(root: &Path, pin: &Pin) -> Option<PathBuf> {
    installed_in(&app(root, pin))
}

pub fn remove(root: &Path) -> Result<(), Error> {
    match fs::remove_dir_all(root) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Downloads and installs. `progress` gets the bytes downloaded so far; `cancel` stops it at any point, leaving nothing.
pub fn install(
    root: &Path,
    pin: &Pin,
    programs: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64),
) -> Result<PathBuf, Error> {
    if PROGRAMS.iter().any(|p| !programs.join(p).is_file()) {
        return Err(Error::NoPrograms);
    }
    let partial = root.join(PARTIAL);
    remove(&partial)?;
    fs::create_dir_all(&partial)?;
    let done = build(&partial, pin, programs, cancel, progress);
    let done = done.and_then(|()| {
        let whole = root.join(pin.version);
        remove(&whole)?;
        fs::rename(partial.join(pin.version), &whole)?;
        Ok(())
    });
    remove(&partial)?;
    done?;
    // One version is kept.
    // Only folders, and best effort: a stray file says nothing about the install.
    for other in fs::read_dir(root).into_iter().flatten().flatten() {
        if other.file_type().is_ok_and(|t| t.is_dir()) && other.file_name() != pin.version {
            let _ = remove(&other.path());
        }
    }
    installed(root, pin).ok_or_else(|| Error::Refused("it has no framework".into()))
}

fn build(
    partial: &Path,
    pin: &Pin,
    programs: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64),
) -> Result<(), Error> {
    let archive = partial.join("archive");
    fetch(pin, &archive, cancel, progress)?;
    // Read once: what is unpacked is what was hashed, whatever happens to the file.
    let bytes = fs::read(&archive)?;
    fs::remove_file(&archive)?;
    let actual = sha256(&bytes);
    if actual != pin.sha256 {
        return Err(Error::Hash { actual });
    }
    let app = app(partial, pin);
    let contents = contents(&app);
    fs::create_dir_all(&contents)?;
    unpack(&bytes, &contents, cancel)?;
    if installed_in(&app).is_none() {
        return Err(Error::Refused("it has no framework".into()));
    }
    assemble(&app, programs)
}

fn stop(cancel: &AtomicBool) -> Result<(), Error> {
    if cancel.load(Ordering::Relaxed) {
        Err(Error::Canceled)
    } else {
        Ok(())
    }
}

pub(crate) fn fetch(
    pin: &Pin,
    to: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64),
) -> Result<(), Error> {
    let proto = if cfg!(test) { "=https,file" } else { "=https" };
    let mut curl = Command::new("/usr/bin/curl")
        .args([
            // First, or `~/.curlrc` is read.
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
        ])
        .args([proto, "--max-filesize", &pin.bytes.to_string(), "--output"])
        .arg(to)
        .args(["--", pin.url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let status = loop {
        if let Some(status) = curl.try_wait()? {
            break status;
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = curl.kill();
            let _ = curl.wait();
            return Err(Error::Canceled);
        }
        progress(fs::metadata(to).map_or(0, |m| m.len()));
        std::thread::sleep(POLL);
    };
    if !status.success() {
        let mut why = String::new();
        if let Some(mut err) = curl.stderr.take() {
            let _ = err.read_to_string(&mut why);
        }
        return Err(Error::Download(why.trim().to_string()));
    }
    let got = fs::metadata(to)?.len();
    if got != pin.bytes {
        return Err(Error::Download(format!("{got} of {} bytes", pin.bytes)));
    }
    progress(got);
    Ok(())
}

pub(crate) fn sha256(bytes: &[u8]) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(bytes) {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Writes what of the archive is kept into `into`. Every entry is looked at, kept or not, and one that is not plain refuses it all.
fn unpack(archive: &[u8], into: &Path, cancel: &AtomicBool) -> Result<(), Error> {
    let mut bzip2 = Command::new("/usr/bin/bzip2")
        .arg("-dc")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let (Some(mut fed), Some(out)) = (bzip2.stdin.take(), bzip2.stdout.take()) else {
        return Err(io::Error::other("no pipe").into());
    };
    let done = std::thread::scope(|threads| {
        // A pipe that closes early is told by the status below.
        std::thread::Builder::new()
            .name("moe-engine-unpack".into())
            .spawn_scoped(threads, move || {
                let _ = fed.write_all(archive);
            })?;
        let done = untar(out, into, cancel);
        if done.is_err() {
            let _ = bzip2.kill();
        }
        done
    });
    let status = bzip2.wait()?;
    done?;
    if !status.success() {
        return Err(Error::Refused("it does not decompress".into()));
    }
    Ok(())
}

fn text(field: &[u8]) -> Result<&str, Error> {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end]).map_err(|_| Error::Refused("a name is not text".into()))
}

fn number(field: &[u8]) -> Result<u64, Error> {
    let digits = text(field)?.trim();
    u64::from_str_radix(if digits.is_empty() { "0" } else { digits }, 8)
        .map_err(|_| Error::Refused("a size is not a number".into()))
}

/// `name` below the folder, or why not: nothing absolute and no `..`.
fn inside(name: &str) -> Result<PathBuf, Error> {
    let mut to = PathBuf::new();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(part) => to.push(part),
            Component::CurDir => {}
            _ => return Err(Error::Refused(format!("the path {name:?}"))),
        }
    }
    Ok(to)
}

/// Whether a link at `at` to `to` stays below the folder.
fn stays(at: &Path, to: &str) -> bool {
    let mut depth = at.components().count().saturating_sub(1);
    Path::new(to).components().all(|part| match part {
        Component::Normal(_) => {
            depth += 1;
            true
        }
        Component::CurDir => true,
        Component::ParentDir => depth.checked_sub(1).map(|d| depth = d).is_some(),
        _ => false,
    })
}

fn untar(mut from: impl Read, into: &Path, cancel: &AtomicBool) -> Result<(), Error> {
    let mut header = [0u8; 512];
    let mut long: Option<String> = None;
    let mut written = 0u64;
    // Made last, so that nothing is ever written through one.
    let mut links: Vec<(PathBuf, String)> = Vec::new();
    loop {
        stop(cancel)?;
        from.read_exact(&mut header)
            .map_err(|_| Error::Refused("it ends in the middle".into()))?;
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let size = number(&header[124..136])?;
        written = written.saturating_add(size);
        if written > MOST {
            return Err(Error::Refused("it is too large".into()));
        }
        let padding = size.next_multiple_of(512) - size;
        let kind = header[156];
        let mut body = (&mut from).take(size);
        // GNU ('L') and POSIX ('x') ways to give the next entry a long name.
        if matches!(kind, b'L' | b'x') {
            let mut words = Vec::new();
            body.by_ref().take(65_536).read_to_end(&mut words)?;
            let words = String::from_utf8_lossy(&words);
            if kind == b'L' {
                long = Some(words.trim_end_matches('\0').to_string());
            } else {
                for line in words.lines() {
                    let Some((_, pair)) = line.split_once(' ') else {
                        continue;
                    };
                    match pair.split_once('=') {
                        Some(("path", path)) => long = Some(path.to_string()),
                        Some(("linkpath" | "size", _)) => {
                            return Err(Error::Refused("an extended link or size".into()));
                        }
                        _ => {}
                    }
                }
            }
        } else if kind != b'g' {
            let name = if let Some(name) = long.take() {
                name
            } else {
                let (name, prefix) = (text(&header[..100])?, text(&header[345..500])?);
                if prefix.is_empty() {
                    name.to_string()
                } else {
                    format!("{prefix}/{name}")
                }
            };
            let path = inside(&name)?;
            let to = kept(&path).map(|(folder, p)| (into.join(folder).join(&p), p));
            match kind {
                b'0' | 0 => {
                    if let Some((to, _)) = to {
                        if let Some(parent) = to.parent() {
                            fs::create_dir_all(parent)?;
                        }
                        let mut file = File::options().write(true).create_new(true).open(&to)?;
                        if io::copy(&mut body, &mut file)? != size {
                            return Err(Error::Refused("it ends in the middle".into()));
                        }
                        set_mode(&file, number(&header[100..108])?)?;
                    }
                }
                b'5' => {
                    if let Some((to, _)) = to {
                        fs::create_dir_all(to)?;
                    }
                }
                b'2' => {
                    let target = text(&header[157..257])?;
                    if !stays(&path, target) {
                        return Err(Error::Refused(format!("the link {name:?}")));
                    }
                    if let Some((to, at)) = to {
                        if !stays(&at, target) {
                            return Err(Error::Refused(format!("the link {name:?}")));
                        }
                        links.push((to, target.to_string()));
                    }
                }
                _ => return Err(Error::Refused(format!("the kind of {name:?}"))),
            }
        }
        io::copy(&mut body, &mut io::sink())?;
        io::copy(&mut (&mut from).take(padding), &mut io::sink())?;
    }
    link(into, links)
}

/// Makes the links. `stays` looks only at the words: a chain of links can still lead out, so each is followed in the real tree,
/// before anything is made through it and once all are there.
#[cfg(unix)]
fn link(into: &Path, links: Vec<(PathBuf, String)>) -> Result<(), Error> {
    if links.is_empty() {
        return Ok(());
    }
    let root = into.canonicalize()?;
    let inside = |path: &Path| match path.canonicalize() {
        Ok(real) if real.starts_with(&root) => Ok(()),
        _ => Err(Error::Refused(format!("the link {}", path.display()))),
    };
    for (at, target) in &links {
        inside(at.parent().unwrap_or(into))?;
        std::os::unix::fs::symlink(target, at)?;
    }
    links.iter().try_for_each(|(at, _)| inside(at))
}

#[cfg(not(unix))]
fn link(_: &Path, links: Vec<(PathBuf, String)>) -> Result<(), Error> {
    links.is_empty().then_some(()).ok_or(Error::Unsupported)
}

#[cfg(unix)]
fn set_mode(file: &File, mode: u64) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if mode & 0o111 == 0 { 0o644 } else { 0o755 };
    file.set_permissions(fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_: &File, _: u64) -> io::Result<()> {
    Ok(())
}

/// Copies this Moe's programs into the installed engine again (and signs them, on a Mac), so that what runs is what this Moe
/// carries. The library of CEF is not looked at again: it was checked when it was installed.
pub fn refresh(root: &Path, pin: &Pin, programs: &Path) -> Result<(), Error> {
    put_programs(&app(root, pin), programs)
}

// There is an engine for these two alone.
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests;
