//! What a client reads and changes about devices and connections (card MOE-1224): the listener, the pairing, the devices' history, the
//! addresses of the web client and the other Moes this computer has a token for. The Host knows nothing of them, so they are answered here,
//! through the one [`Remote`] of the process. A command may wait for the person at the prompt, for threads or for the network: the server
//! gives each a thread of its own. Who may send which is [`crate::policy`].

use std::time::{Duration, Instant};

use moe_host::token_store::StoreError;
use moe_host::ws_client::{Link, Refusal as LinkRefusal, Secret, WsClient, WsConfig};
use moe_proto::{Command, ConnectionEdit, ConnectionInfo, Connections, DeviceAction, DeviceHistory, ErrorCode, PairingCode, Peers, ProtoError, Reason, RemoteAccess, Reply, WebAccess};

use crate::auth::{Actor, AdminError};
use crate::browser::{self, WebPolicy};
use crate::policy::Scope;
use crate::remote::{EnableError, Remote};

/// The setting with the addresses of [`Command::ListConnections`]: a JSON list. The tokens are in the token store.
const CONNECTIONS: &str = "remote.connections";
/// How long a test of a connection may take in all.
const TEST_LIMIT: Duration = Duration::from_secs(10);
const HISTORY: u32 = 100;
const HISTORY_MAX: u32 = 500;

pub(crate) fn is_admin_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::GetRemoteAccess
            | Command::SetRemoteAccess { .. }
            | Command::PairDevice { .. }
            | Command::StopPairing
            | Command::RevokeAllDevices
            | Command::ListDeviceHistory { .. }
            | Command::SetWebAccess { .. }
            | Command::ListConnections
            | Command::EditConnections { .. }
            | Command::TestConnection { .. }
            | Command::ListPeers
            | Command::OfferThrough { .. }
    ) || crate::machines::is_machine_command(cmd)
        || crate::design::is_design_command(cmd)
}

fn refuse(code: ErrorCode, reason: Reason, message: impl Into<String>) -> ProtoError {
    ProtoError::because(code, reason, message)
}

fn failed(e: impl std::fmt::Display) -> ProtoError {
    refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string())
}

fn secs(ms: u64) -> i64 {
    i64::try_from(ms / 1000).unwrap_or(i64::MAX)
}

/// Runs one of the commands of [`is_admin_command`] for `by`, and waits for it.
pub fn answer(remote: &std::sync::Arc<Remote>, by: &Actor, cmd: &Command) -> Result<Reply, ProtoError> {
    if crate::design::is_design_command(cmd) {
        return crate::design::answer(remote, by, cmd);
    }
    match cmd {
        Command::GetRemoteAccess => Ok(access(remote).into()),
        Command::SetRemoteAccess { on: false } => {
            remote.disable();
            Ok(Reply::Ack)
        }
        Command::SetRemoteAccess { on: true } => match remote.enable() {
            Ok(_) => Ok(Reply::Ack),
            Err(EnableError::AlreadyOn) if remote.addr().is_some() => Ok(Reply::Ack),
            Err(e) => Err(not_enabled(e)),
        },
        Command::ListPeers => {
            use moe_host::run_task::remote::{called, places};
            let names = places().unwrap_or_default().into_keys().map(|place| (called(&place), place));
            let names = names.filter(|(name, place)| name != place).map(|(name, place)| (place, name)).collect();
            Ok(Peers { peers: remote.peers(by), here: Some(crate::links::kind_here().into()), names }.into())
        }
        Command::OfferThrough { machine: None } => {
            remote.withdraw();
            Ok(Reply::Ack)
        }
        Command::OfferThrough { machine: Some(machine) } => {
            may_connect()?;
            if machine.contains("://") {
                let central = moe_host::central::Central::parse(machine).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::AddressInvalid, "the address of an account is https:// and a host"))?;
                let reach = crate::links::by_account(&std::sync::Arc::downgrade(remote), central.clone());
                return remote.offer(&central.address(), reach).map(|()| Reply::Ack).map_err(not_enabled);
            }
            let host = crate::machines::address(machine)?;
            let reach = crate::links::by_ssh(&std::sync::Arc::downgrade(remote), host);
            remote.offer(machine, reach).map(|()| Reply::Ack).map_err(not_enabled)
        }
        Command::PairDevice { scope, machine } => {
            let scope = Scope::parse(scope).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::ValueInvalid, "the scope is read or control"))?;
            if let Some(machine) = machine {
                let host = crate::machines::address(machine)?;
                return remote.pair_there(&host, scope).map(Into::into).map_err(|e| refuse(ErrorCode::NotAvailable, Reason::Unreachable, e));
            }
            let p = remote.pair(scope).map_err(failed)?;
            Ok(PairingCode { code: p.code, uri: p.uri, address: p.addr.to_string(), scope: scope.as_str().into(), expires_at: secs(p.expires_at_ms) }.into())
        }
        Command::StopPairing => {
            remote.stop_pairing();
            Ok(Reply::Ack)
        }
        Command::RevokeDevice { device_id } => remote.revoke_by(device_id, by).map(|_| Reply::Ack).map_err(admin_error),
        Command::RevokeAllDevices => {
            remote.revoke_all(by);
            Ok(Reply::Ack)
        }
        Command::ListDeviceHistory { limit } => {
            let limit = limit.unwrap_or(HISTORY).min(HISTORY_MAX);
            let row = |r: moe_db::AuditRow| DeviceAction { at: r.at, action: r.kind, result: r.result, device_id: r.device_id, device: r.device_name, target: r.target };
            let mut actions: Vec<_> = remote.auth().audit_lines(limit as usize).into_iter().map(row).collect();
            actions.reverse();
            Ok(DeviceHistory { actions }.into())
        }
        Command::SetWebAccess { access } => {
            let bad = |what: &str| refuse(ErrorCode::BadRequest, Reason::AddressInvalid, format!("{what:?} is not an address of a page or a host"));
            if let Some(o) = access.origins.iter().find(|o| !browser::is_origin(o)) {
                return Err(bad(o));
            }
            if let Some(h) = access.hosts.iter().find(|h| !browser::is_host(h)) {
                return Err(bad(h));
            }
            browser::save(remote.data_dir(), access).map_err(failed)?;
            Ok(Reply::Ack)
        }
        Command::ListConnections => {
            let tokens = remote.tokens();
            Ok(Connections { connections: addresses().into_iter().map(|address| ConnectionInfo { token: tokens.where_is(&address).is_some(), address }).collect() }.into())
        }
        Command::EditConnections { edit: ConnectionEdit::Save { address, token } } => {
            may_connect()?;
            if !is_address(address) {
                return Err(refuse(ErrorCode::BadRequest, Reason::AddressInvalid, "the address is a name and a port, like 127.0.0.1:7777"));
            }
            if token.0.trim().is_empty() || token.0.trim().contains(|c: char| !c.is_ascii_graphic()) {
                return Err(refuse(ErrorCode::BadRequest, Reason::ValueInvalid, "that is not the token of a device"));
            }
            remote.tokens().set(address, &Secret::new(token.0.trim())).map_err(kept)?;
            let mut all = addresses();
            if !all.contains(address) {
                all.push(address.clone());
                save_addresses(&all);
            }
            Ok(Reply::Ack)
        }
        Command::EditConnections { edit: ConnectionEdit::Remove { address } } => {
            let mut all = addresses();
            all.remove(all.iter().position(|a| a == address).ok_or_else(no_connection)?);
            remote.tokens().delete(address).map_err(kept)?;
            save_addresses(&all);
            Ok(Reply::Ack)
        }
        Command::TestConnection { address } => {
            may_connect()?;
            if !addresses().contains(address) {
                return Err(no_connection());
            }
            let tokens = remote.tokens();
            let token = tokens.get(address).map_err(kept)?.ok_or_else(pair_again)?;
            let r = try_link(address, token);
            if r.as_ref().is_err_and(|e| e.reason == Some(Reason::TokenRefused)) {
                // The host will not take it again: pairing is the only way back, as the current app does.
                tokens.delete(address).map_err(kept)?;
            }
            r.map(|()| Reply::Ack)
        }
        cmd if crate::machines::is_machine_command(cmd) => crate::machines::answer(remote, cmd),
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not about devices", other.kind()))),
    }
}

pub(crate) fn admin_error(e: AdminError) -> ProtoError {
    match e {
        AdminError::NotFound => ProtoError::new(ErrorCode::NotFound, "no such device"),
        AdminError::Ambiguous => ProtoError::new(ErrorCode::BadRequest, "more than one device fits"),
        AdminError::SelfGrant => ProtoError::new(ErrorCode::Forbidden, "a device cannot change its own scope"),
        AdminError::BadScope => ProtoError::new(ErrorCode::BadRequest, "the scope is read or control"),
        AdminError::Internal => ProtoError::new(ErrorCode::Internal, "the device store failed"),
    }
}

fn not_enabled(e: EnableError) -> ProtoError {
    match e {
        EnableError::AlreadyOn => ProtoError::new(ErrorCode::Busy, "the computer is already asking for the confirmation"),
        EnableError::Unavailable => refuse(ErrorCode::NotAvailable, Reason::RemoteUnavailable, "this Moe opens remote access only when it is started with --listen"),
        EnableError::NoDevice => refuse(ErrorCode::Conflict, Reason::NoDevicePaired, "no device is paired; pair one first"),
        EnableError::Cancelled | EnableError::AuthFailed(_) => refuse(ErrorCode::Forbidden, Reason::NotConfirmed, "the person at the computer did not confirm"),
        EnableError::Bind(e) => failed(e),
    }
}

fn access(remote: &Remote) -> RemoteAccess {
    let env = |name: &str| std::env::var(name).ok();
    let fixed = WebPolicy::read(env("MOE_WEB_ORIGINS").as_deref(), env("MOE_WEB_HOSTS").as_deref(), None);
    let file = browser::file(remote.data_dir());
    RemoteAccess {
        available: remote.available(),
        address: remote.addr().map(|a| a.to_string()),
        idle_days: u32::try_from(remote.idle_days()).unwrap_or(u32::MAX),
        pairing: remote.pairing(),
        web: WebAccess { enabled: !file.disabled, origins: file.origins, hosts: file.hosts },
        fixed_origins: fixed.origins,
        fixed_hosts: fixed.hosts,
        through: remote.through(),
        paired_there: remote.paired_there(),
    }
}

// ---- the other Moes ----------------------------------------------------------------------------------------------------------

/// The client half of a remote Moe is in debug builds only until its security review (ADR 0049 phase D), here as on the current screen.
pub(crate) fn may_connect() -> Result<(), ProtoError> {
    if cfg!(debug_assertions) { Ok(()) } else { Err(refuse(ErrorCode::NotAvailable, Reason::RemoteUnavailable, "connecting to another Moe is not in this version yet")) }
}

fn addresses() -> Vec<String> {
    moe_host::store::setting(CONNECTIONS).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_addresses(all: &[String]) {
    moe_host::store::set_setting("save the connections", CONNECTIONS, &serde_json::json!(all).to_string());
}

/// `name:port`, with nothing a URL would read as something else.
fn is_address(a: &str) -> bool {
    a.rsplit_once(':').is_some_and(|(host, port)| browser::is_name(host) && port.parse::<u16>().is_ok_and(|p| p > 0))
}

fn no_connection() -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::ConnectionNotFound, "no such connection")
}

fn pair_again() -> ProtoError {
    refuse(ErrorCode::Conflict, Reason::TokenRefused, "that Moe does not know this device any more; pair it again")
}

/// The texts of [`StoreError`] are fixed: they hold no token.
#[allow(clippy::needless_pass_by_value)] // for map_err
fn kept(e: StoreError) -> ProtoError {
    failed(e)
}

/// Connects, says hello and hangs up.
fn try_link(address: &str, token: Secret) -> Result<(), ProtoError> {
    let client = WsClient::connect(WsConfig::new(address, token), None);
    let end = Instant::now() + TEST_LIMIT;
    loop {
        match client.link() {
            Link::Connected { .. } => return Ok(()),
            Link::Refused(LinkRefusal::Token) => return Err(pair_again()),
            Link::Refused(LinkRefusal::Protocol(why) | LinkRefusal::Other(why)) => return Err(refuse(ErrorCode::NotAvailable, Reason::Unreachable, why)),
            Link::Reconnecting { reason, .. } => return Err(refuse(ErrorCode::NotAvailable, Reason::Unreachable, reason)),
            _ if Instant::now() >= end => return Err(refuse(ErrorCode::NotAvailable, Reason::Unreachable, "it took too long to answer")),
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_a_name_and_a_port() {
        for ok in ["127.0.0.1:7777", "moe.example.com:443", "[::1]:1", "box:65535"] {
            assert!(is_address(ok), "{ok}");
        }
        for bad in ["", "box", "box:0", "box:99999", ":1", "http://box:1", "user@box:1", "box/x:1", "-box:1", "box:1 ", "a b:1", "box\n:1"] {
            assert!(!is_address(bad), "{bad:?}");
        }
    }
}
