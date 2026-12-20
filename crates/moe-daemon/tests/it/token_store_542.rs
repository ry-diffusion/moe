//! Card #542: the device token lives in the client's secret store, never in SQLite, a log, `Debug` or an error message. Everything runs in
//! a temporary directory on the file backend; the real Keychain is never touched. One test per binary: the `tracing` subscriber is global.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::policy::Scope;
use moe_host::token_store::{FileBackend, TokenStore};
use moe_host::ws_client::{Secret, WsConfig};
use tracing_subscriber::fmt::MakeWriter;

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

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn the_token_is_in_the_secret_store_only_and_revoking_deletes_it() {
    let sink = Sink::default();
    tracing_subscriber::fmt().with_env_filter(moe_daemon::log_filter("trace")).with_writer(sink.clone()).with_ansi(false).init();

    // A temporary HOME: the database, the secret store and everything else live in here.
    let home = moe_tmp::TempPath::dir("token-store-542");
    let db_path = home.path().join("moe.db");
    let auth = Auth::new(moe_db::Db::open(&db_path).unwrap(), system_clock(), AuthConfig::default(), None);
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let (code, _) = auth.issue_code(Scope::Control).unwrap();
    let paired = auth.pair(lo, code.expose().as_str(), "laptop").unwrap();
    let token = paired.token.expose().to_string();

    // The client keeps it.
    let secrets = home.path().join("secrets");
    let store = TokenStore::new(vec![Box::new(FileBackend::new(&secrets))]);
    assert_eq!(store.set("devbox", &Secret::new(token.as_str())).unwrap(), "file");
    assert_eq!(store.get("devbox").unwrap().unwrap().expose(), token);

    // SQLite: not in the database file, its write-ahead log or shared memory.
    let mut checked = 0;
    for entry in std::fs::read_dir(home.path()).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("moe.db") {
            assert!(!contains(&std::fs::read(entry.path()).unwrap(), &token), "the token is in {name}");
            checked += 1;
        }
    }
    assert!(checked >= 1, "the database file was looked at");
    // The host keeps the hash; the client's file is the one place the token is.
    assert!(!auth.devices().is_empty(), "the host still lists the paired device");

    // Debug and errors.
    let cfg = WsConfig::new("127.0.0.1:1", Secret::new(token.as_str()));
    let shown = format!("{cfg:?} {:?} {store:?} {:?}", Secret::new(token.as_str()), store.get("devbox"));
    assert!(!shown.contains(&token), "{shown}");
    let broken = TokenStore::file_only(home.path().join("moe.db/not-a-dir"));
    let err = broken.set("devbox", &Secret::new(token.as_str())).unwrap_err();
    assert!(!format!("{err} {err:?}").contains(&token));

    // Logs: everything the store said while it worked.
    store.delete("devbox").unwrap();
    let logged = sink.0.lock().unwrap().clone();
    assert!(contains(&logged, "a device token was saved"), "the store logs that it saved, not what: {}", String::from_utf8_lossy(&logged));
    assert!(!contains(&logged, &token), "the token is in the log");

    // Revoke on the host, delete on the client: nothing of the token is left anywhere in the temporary HOME.
    auth.revoke("laptop", &moe_daemon::auth::Actor::Host).unwrap();
    assert!(store.get("devbox").unwrap().is_none());
    for entry in walk(home.path()) {
        assert!(!contains(&std::fs::read(&entry).unwrap_or_default(), &token), "the token is still in {}", entry.display());
    }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}
