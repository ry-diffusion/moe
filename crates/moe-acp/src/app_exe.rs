//! The binary new Moe processes start from: a holder, the sessions MCP server and a task runner all run `current_exe` again. When a
//! rebuild left that file cut, macOS refuses it with a bare "os error 88", or launchd with an exit code: it is checked first, so the
//! error says what to do (card #1164).

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use crate::{AcpError, Result};

/// This process's executable, checked. A broken one is logged here, once per attempt to start something from it.
pub fn current() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    check(&exe)?;
    Ok(exe)
}

/// Whether macOS would start `exe`. Other systems have no `dist/Moe.app`: nothing is checked there.
pub fn check(exe: &Path) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    inspect(exe).map_err(|why| {
        let e = AcpError::BrokenApp { exe: exe.to_path_buf(), why };
        tracing::error!(error = %e, "nothing new can start from this binary");
        e
    })
}

/// What is wrong with a Mach-O executable, read from its header only: a segment past the end of the file (what the kernel calls
/// malformed), or a signature that is not there (a file of the right size whose end was never written).
fn inspect(exe: &Path) -> std::result::Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let mut f = File::open(exe).map_err(io)?;
    let meta = f.metadata().map_err(io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if !meta.is_file() || meta.permissions().mode() & 0o111 == 0 {
            return Err("not executable".into());
        }
    }
    let mut head = [0u8; 32];
    f.read_exact(&mut head).map_err(|_| "cut in its header".to_string())?;
    match head[..4] {
        [0xcf, 0xfa, 0xed, 0xfe] => {}
        // A universal binary (Moe builds none): the header of each half is elsewhere, so only its presence is checked.
        [0xca, 0xfe, 0xba, 0xbe] => return Ok(()),
        _ => return Err("not a Mach-O executable".into()),
    }
    let (count, size) = (u32_at(&head, 16), u32_at(&head, 20));
    let mut cmds = Vec::new();
    (&f).take(u64::from(size)).read_to_end(&mut cmds).map_err(io)?;
    let mut rest = cmds.as_slice();
    for _ in 0..count {
        let len = if rest.len() < 8 { 0 } else { u32_at(rest, 4) as usize };
        if len < 8 || len > rest.len() {
            return Err("cut in its load commands".into());
        }
        let (cmd, next) = rest.split_at(len);
        rest = next;
        let end = match u32_at(cmd, 0) {
            LC_SEGMENT_64 if len >= 56 => u64_at(cmd, 40).saturating_add(u64_at(cmd, 48)),
            LC_CODE_SIGNATURE if len >= 16 => {
                let at = u64::from(u32_at(cmd, 8));
                let mut magic = [0u8; 4];
                f.seek(SeekFrom::Start(at)).and_then(|_| f.read_exact(&mut magic)).map_err(|_| "cut before its signature".to_string())?;
                if magic != SIGNATURE {
                    return Err("its signature is missing".into());
                }
                at + u64::from(u32_at(cmd, 12))
            }
            _ => 0,
        };
        if end > meta.len() {
            return Err(format!("cut: {} bytes of at least {end}", meta.len()));
        }
    }
    Ok(())
}

const LC_SEGMENT_64: u32 = 0x19;
const LC_CODE_SIGNATURE: u32 = 0x1d;
/// The embedded signature's magic, big-endian in the file.
const SIGNATURE: [u8; 4] = [0xfa, 0xde, 0x0c, 0xc0];

fn u32_at(b: &[u8], at: usize) -> u32 {
    b[at..at + 4].iter().rev().fold(0, |n, x| (n << 8) | u32::from(*x))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from(u32_at(b, at)) | (u64::from(u32_at(b, at + 4)) << 32)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A Mach-O of 256 bytes: one segment over the whole file and a signature at 200.
    fn macho() -> Vec<u8> {
        let mut b = vec![0u8; 256];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0xfeed_facf);
        put(16, 2); // commands
        put(20, 72 + 16); // their size
        put(32, LC_SEGMENT_64);
        put(36, 72);
        put(32 + 48, 256);
        put(104, LC_CODE_SIGNATURE);
        put(108, 16);
        put(112, 200);
        put(116, 56);
        b[200..204].copy_from_slice(&SIGNATURE);
        b
    }

    fn verdict(name: &str, bytes: &[u8], mode: u32) -> std::result::Result<(), String> {
        use std::os::unix::fs::PermissionsExt as _;
        let p = moe_tmp::TempPath::new(&format!("moe-app-exe-{name}"), "");
        std::fs::write(p.path(), bytes).unwrap();
        std::fs::set_permissions(p.path(), std::fs::Permissions::from_mode(mode)).unwrap();
        inspect(p.path())
    }

    #[test]
    fn a_whole_binary_passes_and_a_cut_one_says_why() {
        let whole = macho();
        assert_eq!(verdict("whole", &whole, 0o755), Ok(()));
        assert_eq!(verdict("mode", &whole, 0o644), Err("not executable".into()));
        assert_eq!(verdict("cut", &whole[..230], 0o755), Err("cut: 230 bytes of at least 256".into()));
        assert_eq!(verdict("cmds", &whole[..60], 0o755), Err("cut in its load commands".into()));
        assert_eq!(verdict("empty", &[], 0o755), Err("cut in its header".into()));
        // The right size, but the end was never written.
        let mut zeros = whole;
        zeros[180..].fill(0);
        assert_eq!(verdict("zeros", &zeros, 0o755), Err("its signature is missing".into()));
        assert!(inspect(Path::new("/nonexistent/Moe")).is_err());
    }

    #[test]
    fn the_running_binary_passes_and_the_error_says_what_to_do() {
        assert_eq!(current().unwrap(), std::env::current_exe().unwrap());
        let e = AcpError::BrokenApp { exe: "/x/dist/Moe.app/Contents/MacOS/Moe".into(), why: "cut".into() };
        assert!(e.to_string().starts_with("o app em dist está quebrado; rode a task bundle"), "{e}");
    }
}
