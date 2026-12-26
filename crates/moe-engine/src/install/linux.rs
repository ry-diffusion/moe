//! On Linux CEF wants its files and the programs in one folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{Error, KEPT, PROGRAMS};

pub(super) const FRAMEWORK: &str = "libcef.so";

pub(super) fn engine_dir(version: &Path) -> PathBuf {
    version.join("Engine")
}

/// Where the archive is unpacked.
pub(super) fn contents(app: &Path) -> PathBuf {
    app.to_path_buf()
}

pub(super) fn installed_in(app: &Path) -> Option<PathBuf> {
    app.join(FRAMEWORK).is_file().then(|| app.join(PROGRAMS[0]))
}

/// Where an entry goes: the engine's folder, and the path in it. `None`: it is not kept.
pub(super) fn kept(path: &Path) -> Option<(&'static str, PathBuf)> {
    let mut parts = path.components();
    parts.next()?;
    let rest = parts.as_path();
    if KEPT.iter().any(|k| rest == Path::new(k)) {
        return Some(("", rest.to_path_buf()));
    }
    let below = rest
        .strip_prefix("Release")
        .or_else(|_| rest.strip_prefix("Resources"))
        .ok()?;
    // The sandbox is the kernel's user namespaces: nothing of ours is ever setuid.
    let kept = !below.as_os_str().is_empty() && below != Path::new("chrome-sandbox");
    kept.then(|| ("", below.to_path_buf()))
}

pub(super) fn assemble(app: &Path, programs: &Path) -> Result<(), Error> {
    put_programs(app, programs)?;
    // The official library carries 1.2 GB of debug information. Where there is no `strip` it stays as it came.
    let _ = Command::new("/usr/bin/strip")
        .arg("--strip-unneeded")
        .arg(app.join(FRAMEWORK))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

pub(super) fn put_programs(app: &Path, programs: &Path) -> Result<(), Error> {
    if PROGRAMS.iter().any(|p| !programs.join(p).is_file()) {
        return Err(Error::NoPrograms);
    }
    for program in PROGRAMS {
        let to = app.join(program);
        // One that runs cannot be written over, only taken away.
        let _ = fs::remove_file(&to);
        fs::copy(programs.join(program), &to)?;
    }
    Ok(())
}
