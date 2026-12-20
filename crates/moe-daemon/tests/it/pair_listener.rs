//! Card #489: the listener of `moe-daemon pair` binds 127.0.0.1 only, and it is closed once the code is used or has expired.
//! Waits are on the pair command's own result and on a channel, never on a sleep.

use std::net::TcpStream;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use moe_daemon::auth::{Auth, AuthConfig, DeviceView, system_clock};
use moe_daemon::cli::{self, PairOptions};
use moe_daemon::policy::Scope;
use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
use std::sync::Arc;

struct Lines(Sender<Vec<u8>>);

impl std::io::Write for Lines {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let _ = self.0.send(b.to_vec());
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs `pair`; returns its thread and what it printed up to the address line: (code, address).
fn start(auth: &Arc<Auth>) -> (JoinHandle<Option<DeviceView>>, String, String) {
    let (tx, rx) = channel();
    let a = auth.clone();
    let t = std::thread::Builder::new().name("moe-test-pair".into()).spawn(move || cli::pair(&a, &PairOptions { scope: Scope::Control, port: 0 }, &mut Lines(tx)).unwrap()).unwrap();
    let mut text = String::new();
    while !text.contains("ws://") || !text.contains('\n') || text.rfind("ws://").is_some_and(|i| !text[i..].contains('\n')) {
        text.push_str(&String::from_utf8_lossy(&rx.recv_timeout(Duration::from_secs(20)).expect("pair prints its code and address")));
    }
    let code = text.lines().find_map(|l| l.strip_prefix("    ").filter(|c| c.trim().len() == 31)).unwrap().trim().to_string();
    let addr = text.split("ws://").nth(1).unwrap().split('/').next().unwrap().to_string();
    (t, code, addr)
}

#[test]
fn the_pair_listener_is_loopback_only_and_closes_after_the_code_is_used() {
    let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), AuthConfig::default(), None);
    let (t, code, addr) = start(&auth);
    assert!(addr.starts_with("127.0.0.1:"), "{addr}");
    let tcp = TcpStream::connect(&addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let (mut ws, _) = tungstenite::client(format!("ws://{addr}/v1/pair"), tcp).unwrap();
    ws.send(tungstenite::Message::Binary(PairFrame { pair: PairRequest { code, name: "p".into() } }.to_wire().unwrap().into())).unwrap();
    loop {
        if let tungstenite::Message::Binary(b) = ws.read().unwrap() {
            PairedFrame::from_wire(&b).unwrap();
            break;
        }
    }
    assert!(t.join().unwrap().is_some(), "pair reports the device");
    assert!(TcpStream::connect(&addr).is_err(), "the pairing listener is closed after the code is used");
}

#[test]
fn the_pair_listener_closes_when_the_code_expires() {
    let cfg = AuthConfig { code_ttl_ms: 300, ..AuthConfig::default() };
    let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), cfg, None);
    let (t, _code, addr) = start(&auth);
    assert!(addr.starts_with("127.0.0.1:"), "{addr}");
    assert!(t.join().unwrap().is_none(), "nobody paired");
    assert!(TcpStream::connect(&addr).is_err(), "the pairing listener is closed after the code expires");
    assert_eq!(auth.device_count(), 0);
}
