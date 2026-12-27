//! Card MOE-1224: the commands about devices and connections over the local channel, as the user's own app sends them, each once done and
//! once refused with its reason. The store is in memory and the folders are the test's own; the prompt of the system is a fake.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::local::{LocalServer, open_with};
use moe_daemon::policy::Scope;
use moe_daemon::remote::{LocalAuth, LocalAuthResult, Remote};
use moe_host::hub::{Client as _, Hub};
use moe_host::local::socket_path;
use moe_host::ownership::{Owner, Ownership, acquire};
use moe_host::ws_client::{WsClient, WsConfig};
use moe_proto::{Command, ConnectionEdit, ConnectionInfo, ErrorCode, Event, PairingCode, ProtoError, Reason, RemoteAccess, Reply, SecretText, WebAccess};

struct Prompt(Mutex<LocalAuthResult>);

impl LocalAuth for Prompt {
    fn confirm(&self, _: &str) -> LocalAuthResult {
        self.0.lock().unwrap().clone()
    }
}

pub(crate) struct Rig {
    app: WsClient,
    auth: Arc<Auth>,
    pub(crate) remote: Arc<Remote>,
    prompt: Arc<Prompt>,
    // Before the owner, and the folder last.
    _server: LocalServer,
    _owner: Ownership,
    dir: moe_tmp::TempPath,
}

pub(crate) fn rig(name: &str, headless: bool) -> Rig {
    let dir = moe_tmp::TempPath::dir(name);
    let end = Instant::now() + Duration::from_secs(5);
    let owner = loop {
        match acquire(&dir, Owner::Desktop) {
            Ok(o) => break o,
            Err(e) => assert!(Instant::now() < end, "{e}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), AuthConfig::default(), None);
    let prompt = Arc::new(Prompt(Mutex::new(LocalAuthResult::Approved)));
    let roots: moe_daemon::net::RootsFn = Arc::new(|| vec!["/work/demo".into()]);
    let remote = if headless { Remote::headless(auth.clone(), Hub::default(), roots) } else { Remote::new(auth.clone(), Hub::default(), roots, 0, prompt.clone(), true) };
    let server = open_with(&owner, &remote, moe_daemon::ports::Ports::off()).unwrap();
    let app = WsClient::connect(WsConfig::local(socket_path(&dir)), None);
    let end = Instant::now() + Duration::from_secs(20);
    while !app.is_connected() {
        assert!(Instant::now() < end, "never connected");
        std::thread::sleep(Duration::from_millis(5));
    }
    Rig { app, auth, remote, prompt, _server: server, _owner: owner, dir }
}

impl Rig {
    pub(crate) fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub(crate) fn ask(&mut self, cmd: Command) -> Result<Reply, ProtoError> {
        let id = self.app.send(cmd);
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            for e in self.app.poll() {
                match e.event {
                    Event::Reply { id: i, reply } if i == id => return Ok(reply),
                    Event::Error { id: Some(i), error } if i == id => return Err(error),
                    _ => {}
                }
            }
            assert!(Instant::now() < end, "no answer for {id}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn ok(&mut self, cmd: Command) {
        assert_eq!(self.ask(cmd), Ok(Reply::Ack));
    }

    pub(crate) fn refused(&mut self, cmd: Command, code: ErrorCode, reason: Reason) {
        let e = self.ask(cmd.clone()).expect_err(cmd.kind());
        assert_eq!((e.code, e.reason), (code, Some(reason)), "{}: {e}", cmd.kind());
    }

    fn access(&mut self) -> RemoteAccess {
        match self.ask(Command::GetRemoteAccess) {
            Ok(Reply::RemoteAccess(a)) => a,
            other => panic!("{other:?}"),
        }
    }

    fn code(&mut self, scope: &str) -> PairingCode {
        match self.ask(Command::PairDevice { scope: scope.into(), machine: None }) {
            Ok(Reply::PairingCode(p)) => p,
            other => panic!("{other:?}"),
        }
    }

    /// A device paired straight at the store; its token.
    fn device(&self, name: &str) -> String {
        let (code, _) = self.auth.issue_code(Scope::Control).unwrap();
        self.auth.pair(std::net::Ipv4Addr::LOCALHOST.into(), code.expose(), name).unwrap().token.expose().to_string()
    }

    fn connections(&mut self) -> Vec<ConnectionInfo> {
        match self.ask(Command::ListConnections) {
            Ok(Reply::Connections(c)) => c.connections,
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn remote_access_goes_on_only_with_a_device_and_the_persons_word() {
    let mut r = rig("1224-remote", false);
    let on = Command::SetRemoteAccess { on: true };
    let a = r.access();
    assert!(a.available && a.address.is_none() && a.pairing.is_none() && a.idle_days == 30, "{a:?}");
    r.refused(on.clone(), ErrorCode::Conflict, Reason::NoDevicePaired);
    r.device("Phone");
    *r.prompt.0.lock().unwrap() = LocalAuthResult::Cancelled;
    r.refused(on.clone(), ErrorCode::Forbidden, Reason::NotConfirmed);
    assert_eq!(r.access().address, None);
    *r.prompt.0.lock().unwrap() = LocalAuthResult::Approved;
    r.ok(on.clone());
    assert_eq!(r.access().address, r.remote.addr().map(|a| a.to_string()));
    assert!(r.remote.addr().is_some_and(|a| a.ip().is_loopback()));
    r.ok(on.clone());
    r.ok(Command::SetRemoteAccess { on: false });
    assert_eq!(r.access().address, None);
    // Taking every device off closes the door too.
    r.ok(on);
    r.device("Tablet");
    r.ok(Command::RevokeAllDevices);
    assert_eq!((r.auth.device_count(), r.access().address), (0, None));
    // One by one, the last does.
    r.device("Phone");
    r.ok(Command::SetRemoteAccess { on: true });
    let id = r.auth.devices()[0].id.clone();
    r.ok(Command::RevokeDevice { device_id: id });
    assert_eq!(r.access().address, None);
    assert_eq!(r.ask(Command::RevokeDevice { device_id: "nobody".into() }).unwrap_err().code, ErrorCode::NotFound);
}

#[test]
fn a_moe_with_no_window_is_only_opened_from_its_command_line() {
    let mut r = rig("1224-headless", true);
    r.device("Phone");
    assert!(!r.access().available);
    r.refused(Command::SetRemoteAccess { on: true }, ErrorCode::NotAvailable, Reason::RemoteUnavailable);
    r.remote.listen(0, Default::default(), None).unwrap();
    assert!(r.access().address.is_some(), "the one of --listen is told");
    r.ok(Command::SetRemoteAccess { on: false });
    assert!(r.remote.addr().is_none());
}

#[test]
fn a_pairing_code_is_in_its_own_answer_and_nowhere_else() {
    let mut r = rig("1224-pair", false);
    r.refused(Command::PairDevice { scope: "owner".into(), machine: None }, ErrorCode::BadRequest, Reason::ValueInvalid);
    let first = r.code("read");
    assert!(first.uri.contains(&first.code) && first.uri.contains(&first.address) && !format!("{first:?}").contains(&first.code), "{first:?}");
    let open = r.access().pairing.unwrap();
    assert_eq!((open.address.as_str(), open.scope.as_str(), open.expires_at), (first.address.as_str(), "read", first.expires_at));
    let code = r.code("control");
    assert_eq!(r.access().pairing.unwrap().address, code.address, "a new one takes the place of the old");

    r.auth.pair(std::net::Ipv4Addr::LOCALHOST.into(), &code.code, "Phone").unwrap();
    assert_eq!(r.access().pairing, None, "it was used");
    r.code("read");
    r.ok(Command::StopPairing);
    let (after, history) = (r.access(), r.ask(Command::ListDeviceHistory { limit: None }).unwrap());
    assert_eq!(after.pairing, None);
    for answer in [format!("{after:?}"), serde_json::to_string(&history).unwrap()] {
        assert!(!answer.contains(&code.code) && !answer.contains(&first.code), "{answer}");
    }
}

#[test]
fn the_history_says_what_was_done_newest_first_and_no_text() {
    let mut r = rig("1224-history", false);
    let token = r.device("Phone");
    r.ok(Command::SetWebAccess { access: WebAccess { enabled: true, ..WebAccess::default() } });
    r.refused(Command::EditConnections { edit: ConnectionEdit::Save { address: "bad".into(), token: SecretText(token.clone()) } }, ErrorCode::BadRequest, Reason::AddressInvalid);
    let Ok(Reply::DeviceHistory(h)) = r.ask(Command::ListDeviceHistory { limit: Some(2) }) else { panic!("the history") };
    let lines: Vec<_> = h.actions.iter().map(|a| (a.action.as_str(), a.result.as_str(), a.target.as_deref())).collect();
    assert_eq!(lines, [("edit_connections", "error", Some("connection:bad")), ("set_web_access", "ok", None)]);
    assert!(!serde_json::to_string(&h).unwrap().contains(&token));
}

#[test]
fn the_addresses_of_the_web_client_are_checked_before_they_are_kept() {
    let mut r = rig("1224-web", false);
    let access = |origin: &str, host: &str| Command::SetWebAccess { access: WebAccess { enabled: true, origins: vec![origin.into()], hosts: vec![host.into()] } };
    r.ok(access("https://moe.example.com", "moe.example.com:443"));
    let kept = r.access().web;
    assert_eq!(kept, WebAccess { enabled: true, origins: vec!["https://moe.example.com".into()], hosts: vec!["moe.example.com:443".into()] });
    for (o, h) in [("*", "moe.example.com"), ("https://moe.example.com/x", "moe.example.com"), ("https://moe.example.com\nenabled=true", "moe.example.com"), ("https://moe.example.com", "a,b")] {
        r.refused(access(o, h), ErrorCode::BadRequest, Reason::AddressInvalid);
    }
    assert_eq!(r.access().web, kept);
}

#[test]
fn another_moe_is_kept_tested_and_forgotten_and_its_token_never_comes_back() {
    let mut r = rig("1224-connect", false);
    let token = r.device("This computer");
    r.device("Phone");
    r.ok(Command::SetRemoteAccess { on: true });
    let address = r.remote.addr().unwrap().to_string();
    let save = |address: &str, token: &str| Command::EditConnections { edit: ConnectionEdit::Save { address: address.into(), token: SecretText(token.into()) } };
    let test = Command::TestConnection { address: address.clone() };
    r.refused(test.clone(), ErrorCode::NotFound, Reason::ConnectionNotFound);
    for bad in ["-oProxyCommand=x:1", "user@box:1", "box", "http://box:1"] {
        r.refused(save(bad, &token), ErrorCode::BadRequest, Reason::AddressInvalid);
    }
    r.refused(save(&address, " "), ErrorCode::BadRequest, Reason::ValueInvalid);
    r.ok(save(&address, &token));
    r.ok(test.clone());
    let list = r.ask(Command::ListConnections).unwrap();
    assert!(!serde_json::to_string(&list).unwrap().contains(&token));
    assert_eq!(r.connections(), [ConnectionInfo { address: address.clone(), token: true }]);
    // The other Moe takes this device off: the token is good for nothing and goes.
    let me = r.auth.devices().into_iter().find(|d| d.name == "This computer").unwrap();
    r.auth.revoke(&me.id, &moe_daemon::auth::Actor::Host).unwrap();
    r.refused(test.clone(), ErrorCode::Conflict, Reason::TokenRefused);
    assert_eq!(r.connections(), [ConnectionInfo { address: address.clone(), token: false }]);
    r.ok(save(&address, &token));
    r.ok(Command::SetRemoteAccess { on: false });
    r.refused(test, ErrorCode::NotAvailable, Reason::Unreachable);
    r.ok(Command::EditConnections { edit: ConnectionEdit::Remove { address: address.clone() } });
    assert!(r.connections().is_empty());
    r.refused(Command::EditConnections { edit: ConnectionEdit::Remove { address } }, ErrorCode::NotFound, Reason::ConnectionNotFound);
}
