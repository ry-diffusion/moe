//! `FigCraft`'s published release, downloaded at the person's press (ADR 0196). Each archive is checked against the size and SHA-256 written
//! here, and only the entries named here are written, to places chosen here: no path of an archive is ever used.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};

use flate2::read::{DeflateDecoder, GzDecoder};
use sha2::{Digest, Sha256};

pub const VERSION: &str = "0.21.0";

/// The files of the page, as the release names them.
pub const WEB_FILES: [&str; 4] = ["index.html", "figcraft-web-46858eec654a3805.js", "figcraft-web-7c2672a1fabf0e32_bg.wasm.bin", "snippets/eframe-d31a8450ea12dfc1/inline0.js"];
pub const SERVER: &str = "figcraft-server";
pub const CLI: &str = "figcraft-cli";

pub struct Pin {
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub const WEB: Pin = Pin { url: "https://github.com/storytold/figcraft/releases/download/v0.21.0/figcraft-web-0.21.0.zip", bytes: 14_905_529, sha256: "d67f3efca648206a0c986edb2a23f1fecb8cab4ec7539682abadf1acdad20be9" };

/// The server. `FigCraft`'s release has it for Linux; the one for an Apple silicon Mac is its v{VERSION} built with no change by a fork.
/// An Intel Mac has none.
pub const SERVER_PIN: Option<Pin> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(Pin { url: "https://github.com/storytold/figcraft/releases/download/v0.21.0/figcraft-server-0.21.0-linux-x86_64.tar.gz", bytes: 7_249_706, sha256: "d230a13172be97f50bbc8f9324f81b5a0162c6ad52b9f18d35be052a0eb61469" })
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some(Pin { url: "https://github.com/storytold/figcraft/releases/download/v0.21.0/figcraft-server-0.21.0-linux-aarch64.tar.gz", bytes: 6_616_699, sha256: "92f32026f94d6c948eb83111d92d155d9d32d796568e4d35f532b482485002bb" })
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(Pin { url: "https://github.com/ry-diffusion/figcraft/releases/download/figcraft-server-macos-0.21.0/figcraft-server-0.21.0-macos-aarch64.tar.gz", bytes: 6_959_833, sha256: "9748d64d1ca98b0469ddca4c56cc1b4321649e1af0affd39c0eae03cf946bd4f" })
} else {
    None
};

/// The command line program, which is what writes a design to a file. On Linux it comes only inside the app's archive.
pub const CLI_PIN: Option<Pin> = if cfg!(target_os = "macos") {
    Some(Pin { url: "https://github.com/storytold/figcraft/releases/download/v0.21.0/figcraft-cli-0.21.0-macos-universal.zip", bytes: 122_560_796, sha256: "e07575ec28a6d822f2233983c6024c3457c151a453e27b486255443e1289a21f" })
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(Pin { url: "https://github.com/storytold/figcraft/releases/download/v0.21.0/figcraft-0.21.0-linux-x86_64.tar.gz", bytes: 144_344_396, sha256: "89efe1ee3cfdd1db99afe319428045041509a1dec1e64addcdd3e06662e567b7" })
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some(Pin { url: "https://github.com/storytold/figcraft/releases/download/v0.21.0/figcraft-0.21.0-linux-aarch64.tar.gz", bytes: 137_446_385, sha256: "f289aa79c0720b2979a54aa8b8886fe1a7b86017c3d3ad086c16c6a6ca5fcd75" })
} else {
    None
};

fn refused(why: impl Into<String>) -> io::Error {
    io::Error::other(why.into())
}

/// `pin`, downloaded to `to` and checked.
fn fetch(pin: &Pin, to: &Path) -> io::Result<()> {
    let out = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--connect-timeout", "30", "--speed-limit", "1000", "--speed-time", "60", "--max-filesize"])
        .arg(pin.bytes.to_string())
        .arg("--output")
        .arg(to)
        .args(["--", pin.url])
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Err(refused(format!("the download failed: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    check(pin, to)
}

fn check(pin: &Pin, file: &Path) -> io::Result<()> {
    let mut hash = Sha256::new();
    let got = io::copy(&mut File::open(file)?, &mut hash)?;
    let sha = super::hex(&hash.finalize());
    if got != pin.bytes || sha != pin.sha256 {
        return Err(refused(format!("{} is not the expected file", pin.url)));
    }
    Ok(())
}

fn write(from: &mut impl Read, to: &Path, program: bool) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    io::copy(from, &mut File::create(to)?)?;
    #[cfg(unix)]
    if program {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(to, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// What an entry is written as: `None` for one that is not wanted.
type Wanted<'a> = &'a dyn Fn(&str) -> Option<std::path::PathBuf>;

/// A zip without the 64 bit extension, stored or deflated: what the release's are. Returns how many entries were written.
pub fn unzip(archive: &Path, wanted: Wanted, program: bool) -> io::Result<usize> {
    let mut f = File::open(archive)?;
    let len = f.metadata()?.len();
    let tail_at = len.saturating_sub(65_557);
    f.seek(SeekFrom::Start(tail_at))?;
    let mut tail = Vec::new();
    f.read_to_end(&mut tail)?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06").filter(|i| i + 22 <= tail.len()).ok_or_else(|| refused("not a zip"))?;
    let le16 = |b: &[u8], at: usize| u64::from(u16::from_le_bytes([b[at], b[at + 1]]));
    let le32 = |b: &[u8], at: usize| u64::from(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]));
    let (count, mut at) = (le16(&tail, end + 10), le32(&tail, end + 16));
    let mut written = 0;
    for _ in 0..count {
        let mut head = [0; 46];
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut head)?;
        if &head[..4] != b"PK\x01\x02" {
            return Err(refused("a broken zip"));
        }
        let (method, size, name_len) = (le16(&head, 10), le32(&head, 20), le16(&head, 28));
        let local = le32(&head, 42);
        let mut name = vec![0; name_len as usize];
        f.read_exact(&mut name)?;
        at += 46 + name_len + le16(&head, 30) + le16(&head, 32);
        let Some(to) = std::str::from_utf8(&name).ok().and_then(wanted) else { continue };
        let mut head = [0; 30];
        f.seek(SeekFrom::Start(local))?;
        f.read_exact(&mut head)?;
        f.seek(SeekFrom::Current((le16(&head, 26) + le16(&head, 28)) as i64))?;
        let mut body = (&mut f).take(size);
        match method {
            0 => write(&mut body, &to, program)?,
            8 => write(&mut DeflateDecoder::new(body), &to, program)?,
            _ => return Err(refused("a way of packing that is not read")),
        }
        written += 1;
    }
    Ok(written)
}

/// The plain files of a `.tar.gz` with names of up to 100 bytes, as the release's are. Returns how many were written.
pub fn untar_gz(archive: &Path, wanted: Wanted) -> io::Result<usize> {
    let mut tar = GzDecoder::new(File::open(archive)?);
    let mut header = [0; 512];
    let mut written = 0;
    loop {
        tar.read_exact(&mut header)?;
        if header[0] == 0 {
            return Ok(written);
        }
        let text = |b: &[u8]| std::str::from_utf8(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]).ok().map(str::to_owned);
        let size = text(&header[124..136]).and_then(|s| u64::from_str_radix(s.trim(), 8).ok()).ok_or_else(|| refused("a broken tar"))?;
        let to = text(&header[..100]).filter(|_| matches!(header[156], b'0' | 0)).and_then(|n| wanted(&n));
        let mut body = (&mut tar).take(size);
        if let Some(to) = to {
            write(&mut body, &to, true)?;
            written += 1;
        }
        io::copy(&mut body, &mut io::sink())?;
        io::copy(&mut (&mut tar).take(size.next_multiple_of(512) - size), &mut io::sink())?;
    }
}

/// Downloads what is missing into `<root>/<VERSION>`: each part is made aside and renamed, so it is whole or not there.
pub fn install(root: &Path) -> io::Result<()> {
    let (Some(server), Some(cli)) = (SERVER_PIN, CLI_PIN) else { return Err(refused("FigCraft has no server for this system")) };
    let version = root.join(VERSION);
    let partial = root.join(".partial");
    let _ = fs::remove_dir_all(&partial);
    fs::create_dir_all(&partial)?;
    fs::create_dir_all(&version)?;
    let archive = partial.join("archive");
    let done = (|| {
        if !version.join("web").is_dir() {
            fetch(&WEB, &archive)?;
            let web = partial.join("web");
            unzip(&archive, &|name| {
                let name = name.split_once('/')?.1;
                // The licences and notices go with what they are of.
                let notice = !name.contains('/') && ["LICENSE", "NOTICE", "OFL-"].iter().any(|p| name.starts_with(p));
                (WEB_FILES.contains(&name) || notice).then(|| web.join(name))
            }, false)?;
            if WEB_FILES.iter().any(|f| !web.join(f).is_file()) {
                return Err(refused("the page is not whole"));
            }
            fs::rename(&web, version.join("web"))?;
        }
        for (pin, name) in [(server, SERVER), (cli, CLI)] {
            if version.join(name).is_file() {
                continue;
            }
            fetch(&pin, &archive)?;
            let to = partial.join(name);
            let wanted = |entry: &str| entry.ends_with(&format!("/{name}")).then(|| to.clone());
            let n = if pin.url.ends_with(".zip") { unzip(&archive, &wanted, true)? } else { untar_gz(&archive, &wanted)? };
            if n != 1 {
                return Err(refused(format!("{} has no {name}", pin.url)));
            }
            fs::rename(&to, version.join(name))?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&partial);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip and a tar.gz made by the system's own programs, with an entry that climbs out: only what was asked is written, where asked.
    #[cfg(unix)]
    #[test]
    fn only_the_named_entries_are_written_and_a_file_that_is_not_the_pin_is_refused() {
        let tmp = moe_tmp::TempPath::dir("moe-design-unpack");
        let dir = tmp.path();
        fs::create_dir_all(dir.join("in/top/bin")).unwrap();
        fs::write(dir.join("in/top/bin/figcraft-cli"), vec![7u8; 100_000]).unwrap();
        fs::write(dir.join("in/top/other"), "no").unwrap();
        let run = |program: &str, args: &[&str]| assert!(Command::new(program).args(args).current_dir(dir.join("in")).output().unwrap().status.success(), "{program}");
        run("zip", &["-qr", "../a.zip", "top"]);
        run("tar", &["--format", "ustar", "-czf", "../a.tar.gz", "top"]);
        let to = dir.join("out/cli");
        let wanted = |n: &str| n.ends_with("/figcraft-cli").then(|| to.clone());
        for n in [unzip(&dir.join("a.zip"), &wanted, true).unwrap(), untar_gz(&dir.join("a.tar.gz"), &wanted).unwrap()] {
            assert_eq!(n, 1);
            assert_eq!(fs::read(&to).unwrap(), vec![7u8; 100_000]);
            assert_eq!(fs::read_dir(dir.join("out")).unwrap().count(), 1);
        }
        let pin = Pin { url: "a.zip", bytes: fs::metadata(dir.join("a.zip")).unwrap().len(), sha256: WEB.sha256 };
        assert!(check(&pin, &dir.join("a.zip")).is_err());
    }
}
