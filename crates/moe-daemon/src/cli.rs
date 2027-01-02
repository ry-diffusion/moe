//! The host-side commands of remote access: `moe-daemon pair`, `devices`, `revoke`, `grant` and `audit` (ADR 0049 section 7, ADR 0064).
//!
//! They run in their own process against the data directory's store, so only someone with a shell on the host can use them: that is what
//! authorizes a device. The one-time code is printed here, on the console, and nowhere else (never in a log).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use moe_host::central::Central;

use crate::auth::{Actor, AdminError, Auth, AuthConfig, DeviceView, system_clock};
use crate::net::{self, Config, Role};
use crate::policy::Scope;

/// Where the rotating audit file lives.
pub fn audit_file(data_dir: &Path) -> PathBuf {
    data_dir.join("audit").join("audit.log")
}

/// The store and audit of this host's data directory.
pub fn open_auth() -> Result<Arc<Auth>, String> {
    let db = moe_db::Db::open_default().map_err(|e| format!("open the store: {e}"))?;
    Ok(Auth::new(db, system_clock(), AuthConfig::default(), Some(audit_file(&moe_db::data_dir()))))
}

/// Puts this computer in the person's account at `address`, or takes it off (`off`). The daemon goes on the line, or leaves it, at its next start.
pub fn account(address: &str, out: &mut impl Write) -> Result<(), String> {
    let db = moe_db::Db::open_default().map_err(|e| format!("open the store: {e}"))?;
    let keep = |machine: &str| db.set_setting(crate::remote::THROUGH, machine).map_err(|e| format!("the store: {e}"));
    let tokens = moe_host::token_store::TokenStore::system(&moe_db::data_dir());
    let mut say = |words: String| writeln!(out, "{words}").and_then(|()| out.flush()).map_err(|e| e.to_string());
    if address == "off" {
        let had = db.setting(crate::remote::THROUGH).ok().flatten().unwrap_or_default();
        if let Some(central) = Central::parse(&had) {
            keep("")?;
            tokens.delete(&central.address()).map_err(|e| e.to_string())?;
        }
        return say("This computer is in no account. Restart the daemon, and take the computer off in the page of the account.".into());
    }
    let central = Central::parse(address).ok_or("the address is https:// and a host, like https://moe.example.com")?;
    say(format!("Whoever controls the account at {} will control this computer.", central.address()))?;
    crate::links::sign_in(&central, &tokens, &|page| println!("Open this in a browser that is signed in, and say yes:\n\n  {page}\n"))?;
    keep(&central.address())?;
    say("This computer is in the account. Restart the daemon for it to go on the line.".into())
}

/// Puts the switch of the moves of this computer as `on` says, or says how it is (MOE-1610). It is the one of the settings, for a computer with
/// no window: a device cannot turn it on from afar, and who has a shell here can.
pub fn moves(db: &moe_db::Db, on: Option<bool>, out: &mut impl Write) -> Result<(), String> {
    let store = |e: String| format!("the store: {e}");
    if let Some(on) = on {
        db.set_setting(moe_host::moving::SETTING, if on { "1" } else { "0" }).map_err(|e| store(e.to_string()))?;
    }
    let is = moe_host::moving::is_on(db.setting(moe_host::moving::SETTING).map_err(|e| store(e.to_string()))?.as_deref());
    let words = if is { "Conversations may move to and from this computer." } else { "Conversations do not move to or from this computer." };
    let then = if on.is_some() { " Restart the daemon for the other computers to see it." } else { "" };
    writeln!(out, "{words}{then}").map_err(|e| e.to_string())
}

/// A pairing code as a QR for a terminal: two rows of the code per text row.
pub fn qr(text: &str) -> Option<String> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    Some(code.render::<qrcode::render::unicode::Dense1x2>().quiet_zone(true).build())
}

pub struct PairOptions {
    pub scope: Scope,
    /// The port of the pairing listener; `0` picks a free one.
    pub port: u16,
}

/// A pairing window: one fresh one-time code and the loopback listener that takes it, open until it is dropped. `moe-daemon pair` and the app's
/// Settings → Remote (card #749) both open it, so the code, the listener and its rules have one owner.
pub struct PairingWindow {
    server: net::Server,
    code: String,
    expires_at_ms: u64,
    scope: Scope,
}

impl PairingWindow {
    /// Issues a code for `scope` (audited by [`Auth::issue_code`]) and starts the pairing listener on loopback; `port` 0 picks a free one.
    pub fn open(auth: &Arc<Auth>, scope: Scope, port: u16) -> Result<Self, String> {
        let (code, expires_at_ms) = auth.issue_code(scope).map_err(|e| format!("could not make a code: {e:?}"))?;
        let mut cfg = Config::new(auth.clone(), Role::Pairing);
        cfg.web = crate::browser::configured(moe_db::data_dir());
        let server = net::start(moe_host::hub::Hub::default(), port, cfg).map_err(|e| e.to_string())?;
        tracing::info!(addr = %server.addr(), scope = scope.as_str(), "pairing window open");
        Ok(Self { server, code: code.expose().to_string(), expires_at_ms, scope })
    }

    /// The code in groups of five, as the person types it on the device. Shown on the host's own screen only, never logged.
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn addr(&self) -> std::net::SocketAddr {
        self.server.addr()
    }

    /// What the QR carries: the listener's address and the code.
    pub fn uri(&self) -> String {
        format!("moe-pair://{}/#{}", self.addr(), self.code)
    }

    /// When the code stops working, on the [`Auth`] clock (ms).
    pub fn expires_at_ms(&self) -> u64 {
        self.expires_at_ms
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }
}

impl std::fmt::Debug for PairingWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingWindow").field("addr", &self.addr()).field("scope", &self.scope).field("code", &"<redacted>").finish_non_exhaustive()
    }
}

/// A pairing code's QR as a square of dark (`true`) and light modules, quiet zone not included: the app draws it.
pub fn qr_modules(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let width = code.width();
    Some((width, code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

/// `moe-daemon pair`: prints a one-time code (text and QR), serves the pairing handshake on loopback until the code is used or expires
/// (2 minutes), and says who paired. Returns the device when one did.
pub fn pair(auth: &Arc<Auth>, opts: &PairOptions, out: &mut dyn Write) -> Result<Option<DeviceView>, String> {
    let window = PairingWindow::open(auth, opts.scope, opts.port)?;
    let addr = window.addr();
    let text = window.code();
    let uri = window.uri();
    let w = |e: std::io::Error| e.to_string();
    writeln!(out, "Pairing code (valid {} s, works once):\n\n    {text}\n", auth.config().code_ttl_ms / 1000).map_err(w)?;
    if let Some(art) = qr(&uri) {
        writeln!(out, "{art}").map_err(w)?;
    }
    writeln!(out, "A browser opens http://{addr}/pair instead (only when its origin and host are allowed in web.conf or MOE_WEB_ORIGINS and MOE_WEB_HOSTS).").map_err(w)?;
    writeln!(out, "The device connects to ws://{addr}{} (through an SSH tunnel or your mesh) and sends this code.", net::PAIR_PATH).map_err(w)?;
    match opts.scope {
        Scope::Control => writeln!(out, "The device paired with this code can run commands on this machine. Use --read for a device that only watches."),
        Scope::Read => writeln!(out, "The device paired with this code can read sessions and the board, and cannot send commands."),
    }
    .map_err(w)?;
    out.flush().map_err(w)?;
    let paired = auth.wait_paired(Duration::from_millis(auth.config().code_ttl_ms));
    drop(window);
    match &paired {
        Some(d) => writeln!(out, "Paired: {} ({}), scope {}.", d.name, d.id, d.scope.as_str()),
        None => writeln!(out, "The code expired; nothing was paired."),
    }
    .map_err(w)?;
    Ok(paired)
}

fn ago(now: i64, at: i64) -> String {
    let s = (now - at).max(0);
    match s {
        0..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=86_399 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86_400),
    }
}

/// `moe-daemon devices`.
pub fn devices(auth: &Auth, out: &mut dyn Write) -> std::io::Result<()> {
    let list = auth.devices();
    if list.is_empty() {
        return writeln!(out, "No device is paired.");
    }
    let now = i64::try_from(auth.now() / 1000).unwrap_or(0);
    writeln!(out, "{:<20} {:<24} {:<8} {:<10} ADDRESS", "ID", "NAME", "SCOPE", "LAST SEEN")?;
    for d in list {
        writeln!(out, "{:<20} {:<24} {:<8} {:<10} {}", d.id, d.name, d.scope.as_str(), ago(now, d.last_seen), d.last_addr.unwrap_or_default())?;
    }
    Ok(())
}

fn admin_text(e: AdminError, reference: &str) -> String {
    match e {
        AdminError::NotFound => format!("no device named or numbered {reference}; `moe-daemon devices` lists them"),
        AdminError::Ambiguous => format!("more than one device fits {reference}; use its full id"),
        AdminError::SelfGrant => "a device cannot change its own scope".into(),
        AdminError::BadScope => "the scope is `read` or `control`".into(),
        AdminError::Internal => "the device store failed".into(),
    }
}

/// `moe-daemon revoke <device>`. Sockets of a running daemon close within a second.
pub fn revoke(auth: &Auth, reference: &str, out: &mut dyn Write) -> Result<(), String> {
    let d = auth.revoke(reference, &Actor::Host).map_err(|e| admin_text(e, reference))?;
    writeln!(out, "Revoked {} ({}). Its connections close within a second.", d.name, d.id).map_err(|e| e.to_string())
}

/// `moe-daemon revoke all`.
pub fn revoke_all(auth: &Auth, out: &mut dyn Write) -> Result<(), String> {
    let n = auth.revoke_all(&Actor::Host);
    writeln!(out, "Revoked {n} device(s).").map_err(|e| e.to_string())
}

/// `moe-daemon grant <device> read|control`.
pub fn grant(auth: &Auth, reference: &str, scope: &str, out: &mut dyn Write) -> Result<(), String> {
    let d = auth.grant(reference, scope, &Actor::Host).map_err(|e| admin_text(e, reference))?;
    writeln!(out, "{} ({}) now has the {} scope.", d.name, d.id, d.scope.as_str()).map_err(|e| e.to_string())
}

/// `moe-daemon audit [n]`: the newest lines, oldest first. No payload text is in them.
pub fn audit(auth: &Auth, limit: usize, out: &mut dyn Write) -> std::io::Result<()> {
    for l in auth.audit_lines(limit) {
        writeln!(
            out,
            "{} {:<18} {:<10} dev={} addr={} target={} digest={}",
            l.at,
            l.kind,
            l.result,
            l.device_name.or(l.device_id).unwrap_or_else(|| "-".into()),
            l.addr.unwrap_or_else(|| "-".into()),
            l.target.unwrap_or_else(|| "-".into()),
            l.digest.map_or_else(|| "-".to_string(), |d| d.chars().take(12).collect::<String>()),
        )?;
    }
    Ok(())
}
