//! What the interface does not know: how to reach a Moe and prove who asks (ADR 0138).
//!
//! The Moe of this computer is reached by its local channel, with no pairing (ADR 0139). Another machine's is paired
//! with a one-time code, so the device token stays in this process's memory: never on disk, in the environment or on screen.

mod engine;
pub mod owner;
#[cfg(target_os = "macos")]
mod person;
pub mod system;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod web;

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use color_eyre::eyre::{Result, WrapErr, bail};
use moe_core::present::{check, copy_checked, free_name};
use moe_host::ws_client::{Secret, WsClient, WsConfig};
use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
use moe_rune::acts::{Disk, Job, To};
use moe_rune::app::Connection;
use moe_rune::browser::Opens;
use tungstenite::Message;

const WAIT: Duration = Duration::from_secs(10);

/// A Moe the window can show, named by its address.
pub fn connection(cfg: WsConfig) -> Connection {
    Connection {
        name: cfg.addr.clone(),
        connect: Box::new(move |waker| Box::new(WsClient::connect(cfg.clone(), Some(waker)))),
        open_host: None,
    }
}

/// The Moe that owns the store on this computer, by its local channel.
pub fn this_computer(name: String, socket: PathBuf) -> Connection {
    Connection {
        name,
        open_host: Some(Box::new(open_moe)),
        ..connection(WsConfig::local(socket))
    }
}

/// Opens the current app. Only the person's press leads here. It waits on a thread of its own, so nothing is left behind and a failure is told.
fn open_moe() {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut open = Command::new("/usr/bin/open");
        open.args(["-b", "br.com.zesmoi.moe"]);
        open
    } else {
        let name = format!("moe{}", std::env::consts::EXE_SUFFIX);
        let beside = std::env::current_exe().map(|exe| exe.with_file_name(&name));
        Command::new(beside.ok().filter(|p| p.is_file()).unwrap_or(name.into()))
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Closing this window with Ctrl+C in a terminal must not take Moe with it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let started = std::thread::Builder::new()
        .name("moe-rune-open".into())
        .spawn(move || match cmd.status() {
            Ok(done) if done.success() => {}
            Ok(done) => tracing::warn!(%done, "Moe did not open"),
            Err(error) => tracing::warn!(%error, "Moe did not open"),
        });
    if let Err(error) = started {
        tracing::warn!(%error, "no thread to open Moe on");
    }
}

/// The system's own program for this file.
pub fn open(path: &Path) -> std::io::Result<()> {
    moe_host::platform::open_path(path.as_os_str())
}

/// What the window may do with files here. The paths come from what an agent wrote, so each one passes the rule of delivered files again
/// (`moe_core::present`); a name is only ever a name.
pub fn disk(open: fn(&Path) -> std::io::Result<()>) -> Disk {
    let downloads = std::env::home_dir().map(|h| h.join("Downloads"));
    let downloads = downloads
        .filter(|d| d.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let under = downloads.clone();
    let place = move |to: To| match to {
        To::At(path) => path,
        To::Downloads(name) => free_name(&under, only_name(&name)),
    };
    let said = |e: std::io::Error| e.to_string();
    let does = move |job| match job {
        Job::Open { root, path } => {
            let (real, _) = check(&root, &path).map_err(|e| e.to_string())?;
            open(&real).map_err(said)
        }
        Job::OpenAt(target) => open(Path::new(&target)).map_err(said),
        Job::Show { name, bytes } => {
            let dir = std::env::temp_dir().join("moe-images");
            std::fs::create_dir_all(&dir).map_err(said)?;
            let path = free_name(&dir, only_name(&name));
            std::fs::write(&path, bytes).map_err(said)?;
            open(&path).map_err(said)
        }
        Job::Copy { root, files } => {
            for (path, to) in files {
                copy_checked(&root, &path, &place(to))?;
            }
            Ok(())
        }
        Job::Write { bytes, to } => std::fs::write(place(to), bytes).map_err(said),
    };
    Disk {
        downloads: Some(downloads),
        does: Arc::new(does),
    }
}

/// The pages of the browser pane, where this system can have one in the window.
pub fn pages() -> Option<Opens> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    return Some(web::opens());
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    None
}

/// The pages agents drive with no engine, where this system can have them: the system's web view. With one they are the owner's views.
fn agent_pages() -> Option<moe_rune::agent_browser::AgentOpens> {
    #[cfg(target_os = "macos")]
    return Some(web::agent_opens());
    #[cfg(not(target_os = "macos"))]
    None
}

/// The last part of it, so it never leaves the folder it is put in.
fn only_name(name: &str) -> &str {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    if matches!(last, "" | "." | "..") {
        "moe"
    } else {
        last
    }
}

/// Trades the code Moe shows for a token. A device that could also write is refused: this interface only reads, and the Host must hold it to that.
pub fn pair_to_read(addr: &str, code: &str) -> Result<Secret> {
    let tcp = TcpStream::connect(addr)
        .wrap_err("the pairing address does not answer; is the pairing panel still open?")?;
    tcp.set_read_timeout(Some(WAIT))?;
    let (mut ws, _) = tungstenite::client(format!("ws://{addr}/v1/pair"), tcp)
        .wrap_err("not a Moe pairing address")?;
    let request = PairFrame {
        pair: PairRequest {
            code: code.into(),
            name: "moe-rune (stage 0)".into(),
        },
    };
    ws.send(Message::Binary(request.to_wire()?.into()))?;
    loop {
        match ws.read()? {
            Message::Binary(answer) => {
                let Ok(PairedFrame { paired }) = PairedFrame::from_wire(&answer) else {
                    bail!("Moe refused the pairing code")
                };
                if paired.scope != "read" {
                    bail!(
                        "this code is for a device that can write; revoke \"moe-rune (stage 0)\" in Moe and pair again with Read"
                    );
                }
                return Ok(Secret::new(paired.token));
            }
            Message::Close(_) => bail!("Moe closed the pairing; the code was used or has expired"),
            _ => {}
        }
    }
}
