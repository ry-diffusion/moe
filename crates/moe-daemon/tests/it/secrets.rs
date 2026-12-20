//! Card #489: tokens, pairing codes and auth headers never reach a log. This test installs a global `tracing` subscriber at TRACE that
//! records every line into memory, runs the whole pairing and authentication story through real sockets (good and bad), and looks for the
//! secrets in what was logged and in every `Debug` the auth types offer. One test per binary: the subscriber is global.

use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::net::{self, Config, Role};
use moe_daemon::policy::Scope;
use moe_host::hub::Hub;
use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
use tracing_subscriber::fmt::MakeWriter;
use tungstenite::client::IntoClientRequest as _;

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Sink {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Sink {
    type Writer = Sink;
    fn make_writer(&'a self) -> Sink {
        self.clone()
    }
}

#[test]
fn secrets_never_appear_in_logs_or_in_debug_output() {
    let sink = Sink::default();
    // The daemon's own filter at trace: what `moe-daemon` would print if someone asked for everything.
        tracing_subscriber::fmt().with_env_filter(moe_daemon::log_filter("trace")).with_writer(sink.clone()).with_ansi(false).init();

    let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), AuthConfig::default(), None);
    let pairing = net::start(Hub::default(), 0, Config::new(auth.clone(), Role::Pairing)).unwrap();
    let main = net::start(Hub::default(), 0, Config::new(auth.clone(), Role::Main)).unwrap();

    // Pair over the socket with a real code.
    let (code, _) = auth.issue_code(Scope::Control).unwrap();
    let code_text = code.expose();
    let tcp = TcpStream::connect(pairing.addr()).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let (mut ws, _) = tungstenite::client(format!("ws://{}/v1/pair", pairing.addr()), tcp).unwrap();
    ws.send(tungstenite::Message::Binary(PairFrame { pair: PairRequest { code: code_text.clone(), name: "phone".into() } }.to_wire().unwrap().into())).unwrap();
    let paired = loop {
        if let tungstenite::Message::Binary(b) = ws.read().unwrap() {
            break PairedFrame::from_wire(&b).unwrap().paired;
        }
    };
    // A wrong code, a wrong token, a right token, a token in a bad place.
    let tcp = TcpStream::connect(pairing.addr()).unwrap();
    let (mut bad, _) = tungstenite::client(format!("ws://{}/v1/pair", pairing.addr()), tcp).unwrap();
    bad.send(tungstenite::Message::Binary(PairFrame { pair: PairRequest { code: "WRONGWRONGWRONGWRONGWRONG".into(), name: "x".into() } }.to_wire().unwrap().into())).unwrap();
    let _ = bad.read();
    let wrong_token = "W".repeat(43);
    for token in [wrong_token.as_str(), paired.token.as_str()] {
        let tcp = TcpStream::connect(main.addr()).unwrap();
        let mut req = format!("ws://{}/v1", main.addr()).into_client_request().unwrap();
        req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
        let _ = tungstenite::client(req, tcp);
    }
    let tcp = TcpStream::connect(main.addr()).unwrap();
    let _ = tungstenite::client(format!("ws://{}/v1?token={}", main.addr(), paired.token), tcp);
    drop((pairing, main));

    // Everything that was logged, and every Debug an auth type has.
    let logged = String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned();
    assert!(logged.contains("listener open"), "the subscriber saw the servers: {logged}");
    let session = auth.authenticate(IpAddr::V4(Ipv4Addr::LOCALHOST), Some(&format!("Bearer {}", paired.token))).unwrap();
    let debugs = format!("{session:?} {:?} {:?} {:?}", auth.devices(), auth.audit_lines(100), paired);
    let hash = moe_daemon::secret::sha256_hex(paired.token.as_bytes());
    for secret in [paired.token.as_str(), wrong_token.as_str(), &code_text, &code_text.replace('-', ""), &hash] {
        assert!(!logged.contains(secret), "a secret is in the log: {secret:?}\n{logged}");
        assert!(!debugs.contains(secret), "a secret is in a Debug output: {secret:?}\n{debugs}");
    }
    // The audit log holds neither the token nor its hash either.
    for line in auth.audit_lines(1000) {
        let text = format!("{line:?}");
        assert!(!text.contains(&paired.token) && !text.contains(&hash), "{text}");
    }
}
