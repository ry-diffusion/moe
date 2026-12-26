//! Card #543 (ADR 0064 item 11, ADR 0049 sections 4 and 7.8): the browser's way into `/v1`: an allowed Origin and Host, the token in an
//! `HttpOnly` cookie, and a CSRF token that belongs to it. Everything is refused by default; each negative test changes one thing from a
//! request that is accepted. The cookie is minted by the pairing page of `moe-daemon pair`, here a `Role::Pairing` server on the same store.
//! No sleeps; no real hostnames (`moe.test` is a reserved name).

#![allow(clippy::result_large_err)]

use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use moe_daemon::auth::{Auth, AuthConfig, Clock};
use moe_daemon::browser::{self, WebPolicy};
use moe_daemon::net::{self, Config, Role, Server};
use moe_daemon::policy::Scope;
use moe_host::hub::Hub;
use moe_proto::{ClientKind, Hello, HelloFrame, PROTOCOL, ProtoVersion, WelcomeFrame};
use tungstenite::client::IntoClientRequest as _;

const ORIGIN: &str = "https://moe.test";
const HOST: &str = "moe.test";

struct Rig {
    main: Server,
    pairing: Server,
    auth: Arc<Auth>,
    policy: Arc<Mutex<WebPolicy>>,
    token: String,
    hub: Hub,
    woken: std::sync::mpsc::Receiver<()>,
    now: Arc<std::sync::atomic::AtomicU64>,
}

fn allowed() -> WebPolicy {
    WebPolicy { origins: vec![ORIGIN.into()], hosts: vec![HOST.into()], disabled: false }
}

impl Rig {
    fn new() -> Self {
        let now = Arc::new(std::sync::atomic::AtomicU64::new(1_800_000_000_000));
        let n = now.clone();
        let clock: Clock = Arc::new(move || n.load(std::sync::atomic::Ordering::SeqCst));
        let hub = Hub::default();
        let (tx, woken) = std::sync::mpsc::channel();
        hub.set_waker(move || {
            let _ = tx.send(());
        });
        let auth = Auth::new(moe_db::Db::memory().unwrap(), clock, AuthConfig::default(), None);
        let policy = Arc::new(Mutex::new(allowed()));
        let serve = |role| {
            let p = policy.clone();
            let mut cfg = Config::new(auth.clone(), role);
            cfg.web = Arc::new(move || p.lock().unwrap().clone());
            net::start(hub.clone(), 0, cfg).unwrap()
        };
        let (main, pairing) = (serve(Role::Main), serve(Role::Pairing));
        let token = Self::pair_native(&auth);
        Self { main, pairing, auth, policy, token, hub, woken, now }
    }

    fn pair_native(auth: &Arc<Auth>) -> String {
        let (code, _) = auth.issue_code(Scope::Control).unwrap();
        auth.pair(IpAddr::V4(Ipv4Addr::LOCALHOST), &code.expose(), "native").unwrap().token.expose().to_string()
    }

    /// An upgrade request to the main server; `headers` are (name, value) pairs added on top of nothing else but the upgrade itself.
    fn upgrade(&self, host: &str, headers: &[(&str, &str)]) -> Result<tungstenite::WebSocket<TcpStream>, u16> {
        let tcp = TcpStream::connect(self.main.addr()).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut req = format!("ws://{host}/v1").into_client_request().unwrap();
        for (n, v) in headers {
            req.headers_mut().insert(tungstenite::http::HeaderName::from_bytes(n.as_bytes()).unwrap(), v.parse().unwrap());
        }
        match tungstenite::client(req, tcp) {
            Ok((ws, _)) => Ok(ws),
            Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r))) => Err(r.status().as_u16()),
            Err(other) => panic!("{other:?}"),
        }
    }

    /// The accepted request: allowed origin and host, the cookie and the CSRF subprotocol of `token`.
    fn good(&self, token: &str) -> Vec<(&'static str, String)> {
        vec![("Origin", ORIGIN.into()), ("Cookie", format!("moe_token={token}")), ("Sec-WebSocket-Protocol", format!("moe.csrf.{}", browser::csrf_of(token)))]
    }

    fn try_with(&self, host: &str, headers: &[(&'static str, String)]) -> Result<tungstenite::WebSocket<TcpStream>, u16> {
        let h: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
        self.upgrade(host, &h)
    }
}

#[test]
fn the_accepted_request_upgrades_and_speaks_the_protocol() {
    let rig = Rig::new();
    let mut ws = rig.try_with(HOST, &rig.good(&rig.token)).expect("an allowed browser upgrades");
    ws.send(tungstenite::Message::Binary(HelloFrame { hello: Hello { protocol: ProtoVersion(1), client: ClientKind::Desktop, resume_from: None } }.to_wire().unwrap().into())).unwrap();
    loop {
        if let tungstenite::Message::Binary(b) = ws.read().unwrap() {
            assert_eq!(WelcomeFrame::from_wire(&b).unwrap().welcome.protocol_max, PROTOCOL);
            break;
        }
    }
}

#[test]
fn the_server_echoes_the_csrf_subprotocol_so_the_browser_accepts_the_socket() {
    let rig = Rig::new();
    let tcp = TcpStream::connect(rig.main.addr()).unwrap();
    let mut req = format!("ws://{HOST}/v1").into_client_request().unwrap();
    for (n, v) in rig.good(&rig.token) {
        req.headers_mut().insert(tungstenite::http::HeaderName::from_bytes(n.as_bytes()).unwrap(), v.parse().unwrap());
    }
    let (_ws, resp) = tungstenite::client(req, tcp).unwrap();
    assert_eq!(resp.headers().get("sec-websocket-protocol").unwrap().to_str().unwrap(), format!("moe.csrf.{}", browser::csrf_of(&rig.token)));
}

#[test]
fn closed_by_default_a_browser_with_everything_right_is_a_403() {
    let rig = Rig::new();
    *rig.policy.lock().unwrap() = WebPolicy::default();
    assert_eq!(rig.try_with(HOST, &rig.good(&rig.token)).err(), Some(403));
    // The plain Config::new policy is the environment's: unset here, so closed too.
    let plain = net::start(Hub::default(), 0, Config::new(rig.auth.clone(), Role::Main)).unwrap();
    let tcp = TcpStream::connect(plain.addr()).unwrap();
    let mut req = format!("ws://{HOST}/v1").into_client_request().unwrap();
    req.headers_mut().insert("Origin", ORIGIN.parse().unwrap());
    assert!(matches!(tungstenite::client(req, tcp), Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r))) if r.status() == 403));
}

#[test]
fn a_strange_origin_is_refused() {
    let rig = Rig::new();
    for bad in ["https://evil.test", "null", "http://moe.test", "https://moe.test.evil.test", "https://moe.test:444"] {
        let mut h = rig.good(&rig.token);
        h[0].1 = bad.into();
        assert_eq!(rig.try_with(HOST, &h).err(), Some(403), "{bad}");
    }
}

#[test]
fn a_strange_host_is_refused_against_dns_rebinding() {
    let rig = Rig::new();
    // A rebinding page reaches loopback under its own name: the Origin is the attacker's, or the Host is.
    for bad in ["evil.test", "127.0.0.1", "moe.test.evil.test"] {
        assert_eq!(rig.try_with(bad, &rig.good(&rig.token)).err(), Some(403), "{bad}");
    }
    // Even an allowed Origin with a foreign Host is refused: the two lists are independent checks.
    let mut p = allowed();
    p.hosts = vec!["other.test".into()];
    *rig.policy.lock().unwrap() = p;
    assert_eq!(rig.try_with(HOST, &rig.good(&rig.token)).err(), Some(403));
}

#[test]
fn an_upgrade_without_the_cookie_is_refused() {
    let rig = Rig::new();
    let proto = format!("moe.csrf.{}", browser::csrf_of(&rig.token));
    let no_cookie = [("Origin", ORIGIN.to_string()), ("Sec-WebSocket-Protocol", proto.clone())];
    assert_eq!(rig.try_with(HOST, &no_cookie).err(), Some(401));
    // The bearer header is not a browser's credential: with an Origin it is ignored.
    let bearer = [("Origin", ORIGIN.to_string()), ("Authorization", format!("Bearer {}", rig.token)), ("Sec-WebSocket-Protocol", proto)];
    assert_eq!(rig.try_with(HOST, &bearer).err(), Some(401));
    // So is the development subprotocol that carries the token itself: production never accepts it.
    let sub = [("Origin", ORIGIN.to_string()), ("Sec-WebSocket-Protocol", format!("moe.bearer.{}", rig.token))];
    assert_eq!(rig.try_with(HOST, &sub).err(), Some(401));
    // A cookie that is not a device's token.
    let bad = [("Origin", ORIGIN.to_string()), ("Cookie", format!("moe_token={}", "A".repeat(43))), ("Sec-WebSocket-Protocol", format!("moe.csrf.{}", browser::csrf_of(&"A".repeat(43))))];
    assert_eq!(rig.try_with(HOST, &bad).err(), Some(401));
}

#[test]
fn a_missing_or_wrong_csrf_token_is_refused() {
    let rig = Rig::new();
    let cookie = format!("moe_token={}", rig.token);
    let none = [("Origin", ORIGIN.to_string()), ("Cookie", cookie.clone())];
    assert_eq!(rig.try_with(HOST, &none).err(), Some(403));
    let wrong = [("Origin", ORIGIN.to_string()), ("Cookie", cookie.clone()), ("Sec-WebSocket-Protocol", format!("moe.csrf.{}", browser::csrf_of("someone else")))];
    assert_eq!(rig.try_with(HOST, &wrong).err(), Some(403));
    // The token itself is not its own CSRF token.
    let raw = [("Origin", ORIGIN.to_string()), ("Cookie", cookie), ("Sec-WebSocket-Protocol", format!("moe.csrf.{}", rig.token))];
    assert_eq!(rig.try_with(HOST, &raw).err(), Some(403));
}

#[test]
fn the_switch_and_a_revoke_close_the_browser_path() {
    let rig = Rig::new();
    assert!(rig.try_with(HOST, &rig.good(&rig.token)).is_ok());
    // The web client is turned off with no restart: the next upgrade is refused.
    rig.policy.lock().unwrap().disabled = true;
    assert_eq!(rig.try_with(HOST, &rig.good(&rig.token)).err(), Some(403));
    rig.policy.lock().unwrap().disabled = false;
    assert!(rig.try_with(HOST, &rig.good(&rig.token)).is_ok());
    rig.auth.revoke("native", &moe_daemon::auth::Actor::Host).unwrap();
    assert_eq!(rig.try_with(HOST, &rig.good(&rig.token)).err(), Some(401));
}

// ---- the pairing page ----

fn http(addr: std::net::SocketAddr, request: &str) -> (u16, Vec<(String, String)>, String) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").expect("an HTTP answer");
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    (status, lines.filter_map(|l| l.split_once(": ")).map(|(n, v)| (n.to_ascii_lowercase(), v.to_string())).collect(), body.to_string())
}

fn post(rig: &Rig, host: &str, origin: Option<&str>, body: &str) -> (u16, Vec<(String, String)>, String) {
    let origin = origin.map_or_default(|o| format!("Origin: {o}\r\n"));
    http(rig.pairing.addr(), &format!("POST /pair HTTP/1.1\r\nHost: {host}\r\n{origin}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}", body.len()))
}

fn cookies(h: &[(String, String)]) -> Vec<String> {
    h.iter().filter(|(n, _)| n == "set-cookie").map(|(_, v)| v.clone()).collect()
}

#[test]
fn the_pairing_page_is_a_scriptless_form() {
    let rig = Rig::new();
    let (status, h, body) = http(rig.pairing.addr(), "GET /pair HTTP/1.1\r\nHost: moe.test\r\n\r\n");
    let policy = |name: &str| h.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone()).collect::<Vec<_>>();
    assert_eq!(policy("referrer-policy"), ["same-origin"], "with none at all the form comes with `Origin: null`, which is refused");
    assert_eq!(status, 200);
    assert!(body.contains("<form") && !body.contains("<script"));
    let csp = &h.iter().find(|(n, _)| n == "content-security-policy").unwrap().1;
    assert!(csp.contains("form-action 'self'") && !csp.contains("script-src") && !csp.contains("unsafe-inline"), "{csp}");
    // Only the pairing server serves it, and nothing else on it.
    assert_eq!(http(rig.main.addr(), "GET /pair HTTP/1.1\r\nHost: moe.test\r\n\r\n").0, 404);
    assert_eq!(http(rig.pairing.addr(), "GET /other HTTP/1.1\r\nHost: moe.test\r\n\r\n").0, 404);
}

#[test]
fn pairing_by_form_sets_the_cookies_and_the_cookie_opens_the_socket() {
    let rig = Rig::new();
    let (code, _) = rig.auth.issue_code(Scope::Read).unwrap();
    let (status, h, body) = post(&rig, HOST, Some(ORIGIN), &format!("code={}&name=my+phone", code.expose()));
    assert_eq!(status, 200, "{body}");
    let set = cookies(&h);
    assert_eq!(set.len(), 2, "{set:?}");
    let token_cookie = set.iter().find(|c| c.starts_with("moe_token=")).unwrap();
    for flag in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/v1;"] {
        assert!(token_cookie.contains(flag), "{flag}: {token_cookie}");
    }
    let csrf_cookie = set.iter().find(|c| c.starts_with("moe_csrf=")).unwrap();
    assert!(!csrf_cookie.contains("HttpOnly") && csrf_cookie.contains("Path=/;") && csrf_cookie.contains("Secure") && csrf_cookie.contains("SameSite=Strict"), "{csrf_cookie}");
    let token = token_cookie.trim_start_matches("moe_token=").split(';').next().unwrap();
    let csrf = csrf_cookie.trim_start_matches("moe_csrf=").split(';').next().unwrap();
    assert_eq!(csrf, browser::csrf_of(token));
    assert!(!body.contains(token) && !h.iter().any(|(n, v)| n != "set-cookie" && v.contains(token)), "the token appears only in the cookie");
    // The browser sends both back to the main listener, which now upgrades it, as a read device.
    let upgraded = rig.try_with(HOST, &[("Origin", ORIGIN.into()), ("Cookie", format!("moe_token={token}; moe_csrf={csrf}")), ("Sec-WebSocket-Protocol", format!("moe.csrf.{csrf}"))]);
    assert!(upgraded.is_ok());
    assert!(rig.auth.devices().iter().any(|d| d.name == "my phone" && d.scope == Scope::Read));
}

#[test]
fn the_pairing_form_refuses_a_foreign_origin_a_foreign_host_and_no_origin() {
    let rig = Rig::new();
    let (code, _) = rig.auth.issue_code(Scope::Control).unwrap();
    let body = format!("code={}&name=x", code.expose());
    assert_eq!(post(&rig, HOST, Some("https://evil.test"), &body).0, 403);
    assert_eq!(post(&rig, "evil.test", Some(ORIGIN), &body).0, 403);
    assert_eq!(post(&rig, HOST, None, &body).0, 403, "a missing Origin is refused for the browser path");
    // None of those spent the code: it still works from an allowed page.
    assert_eq!(post(&rig, HOST, Some(ORIGIN), &body).0, 200);
    // Closed by default and by the switch.
    let (code, _) = rig.auth.issue_code(Scope::Control).unwrap();
    rig.policy.lock().unwrap().disabled = true;
    assert_eq!(post(&rig, HOST, Some(ORIGIN), &format!("code={}&name=y", code.expose())).0, 403);
}

#[test]
fn the_pairing_form_refuses_a_wrong_code_and_an_oversized_body() {
    let rig = Rig::new();
    let (status, h, _) = post(&rig, HOST, Some(ORIGIN), "code=WRONG&name=x");
    assert_eq!(status, 401);
    assert_eq!(cookies(&h).len(), 0);
    assert_eq!(post(&rig, HOST, Some(ORIGIN), &"a".repeat(5000)).0, 413);
}

// ---- the served address, expiry, traversal and the whole story ----

#[test]
fn the_served_address_is_a_host_with_nothing_configured_but_an_origin_still_has_to_be_allowed() {
    let rig = Rig::new();
    let port = rig.main.addr().port();
    let served = format!("127.0.0.1:{port}");
    let own_origin = format!("http://{served}");
    // No host list at all: the address the page was loaded from is its own host.
    *rig.policy.lock().unwrap() = WebPolicy { origins: vec![own_origin.clone()], hosts: vec![], disabled: false };
    let mut h = rig.good(&rig.token);
    h[0].1 = own_origin;
    assert!(rig.try_with(&served, &h).is_ok(), "the served address is accepted");
    assert_eq!(rig.try_with(&format!("127.0.0.1:{}", port.wrapping_add(1)), &h).err(), Some(403), "another port is not the served address");
    assert_eq!(rig.try_with("127.0.0.1", &h).err(), Some(403));
    // And with no allowed origin the served address opens nothing.
    *rig.policy.lock().unwrap() = WebPolicy::default();
    assert_eq!(rig.try_with(&served, &h).err(), Some(403));
}

#[test]
fn an_idle_expired_device_is_refused_by_its_cookie() {
    let rig = Rig::new();
    assert!(rig.try_with(HOST, &rig.good(&rig.token)).is_ok());
    // A cookie outlives the device's idle expiry (30 days): the next use finds the device gone.
    let idle = rig.auth.config().idle_ms;
    rig.now.fetch_add(idle + 1000, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(rig.try_with(HOST, &rig.good(&rig.token)).err(), Some(401));
    assert_eq!(rig.try_with(HOST, &rig.good(&rig.token)).err(), Some(401), "and the device stays deleted");
}

#[test]
fn a_path_that_is_not_exactly_v1_never_upgrades() {
    let rig = Rig::new();
    for path in ["/v1/", "/v1/../v1", "/v1/%2e%2e/v1", "/v1%2f", "/V1", "/v1/ws", "/pair/../v1", "/v1/./"] {
        let tcp = TcpStream::connect(rig.main.addr()).unwrap();
        let mut req = format!("ws://{HOST}/v1").into_client_request().unwrap();
        *req.uri_mut() = format!("ws://{HOST}{path}").parse().unwrap();
        for (n, v) in rig.good(&rig.token) {
            req.headers_mut().insert(tungstenite::http::HeaderName::from_bytes(n.as_bytes()).unwrap(), v.parse().unwrap());
        }
        match tungstenite::client(req, tcp) {
            Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r))) => assert_eq!(r.status().as_u16(), 404, "{path}"),
            Err(other) => panic!("{path}: {other:?}"),
            Ok(_) => panic!("{path} upgraded"),
        }
    }
    // The pairing page: only the exact path.
    for path in ["/pair/", "/pair/../v1", "/pair%2f", "/PAIR", "//pair", "/v1/pair/cookie"] {
        assert_eq!(http(rig.pairing.addr(), &format!("GET {path} HTTP/1.1\r\nHost: {HOST}\r\n\r\n")).0, 404, "{path}");
    }
}

#[test]
fn the_whole_story_pair_connect_read_sessions() {
    use moe_proto::{Command, CommandFrame, Event, RequestId, Reply, SessionInfo, SessionStatus, SessionsReply};
    let rig = Rig::new();
    // 1. The host prints a code; the browser's form pairs with it. A plain `moe-daemon pair` gives control (ADR 0064 item 1); this device is read.
    let (code, _) = rig.auth.issue_code(Scope::Read).unwrap();
    let (status, h, _) = post(&rig, HOST, Some(ORIGIN), &format!("code={}&name=browser", code.expose()));
    assert_eq!(status, 200);
    let set = cookies(&h);
    let value = |name: &str| set.iter().find(|c| c.starts_with(name)).unwrap().split(';').next().unwrap().split_once('=').unwrap().1.to_string();
    let (token, csrf) = (value("moe_token="), value("moe_csrf="));
    // 2. The page connects with what the browser would send: the cookies and the CSRF subprotocol read from `moe_csrf`.
    let mut ws = rig.try_with(HOST, &[("Origin", ORIGIN.into()), ("Cookie", format!("moe_token={token}; moe_csrf={csrf}")), ("Sec-WebSocket-Protocol", format!("moe.csrf.{csrf}"))]).expect("upgrade");
    let send = |ws: &mut tungstenite::WebSocket<TcpStream>, bytes: Vec<u8>| ws.send(tungstenite::Message::Binary(bytes.into())).unwrap();
    let read = |ws: &mut tungstenite::WebSocket<TcpStream>| loop {
        if let tungstenite::Message::Binary(b) = ws.read().unwrap() {
            return b.to_vec();
        }
    };
    send(&mut ws, HelloFrame { hello: Hello { protocol: ProtoVersion(1), client: ClientKind::Desktop, resume_from: None } }.to_wire().unwrap());
    WelcomeFrame::from_wire(&read(&mut ws)).unwrap();
    // 3. It reads the sessions: the host answers, the reply comes back under the page's own id.
    send(&mut ws, CommandFrame { v: PROTOCOL, id: RequestId(5), command: Command::ListSessions { all: Some(true), status: None, project: None, session_id: None } }.to_wire().unwrap());
    let info = SessionInfo { session_id: "s1".into(), title: "Hello web".into(), agent: "claude".into(), cwd: "/work".into(), status: SessionStatus::Idle, parent: None, plan: vec![], last_message: None, turns: 1, tokens: 2, place: None };
    loop {
        rig.woken.recv_timeout(Duration::from_secs(20)).expect("the command reached the host");
        if let Some((cid, id, _)) = rig.hub.take_commands().into_iter().next() {
            rig.hub.reply(cid, id, Ok(Reply::Sessions(SessionsReply { note: None, sessions: vec![info] })), 1);
            break;
        }
    }
    let env = moe_proto::Envelope::from_wire(&read(&mut ws)).unwrap();
    assert!(matches!(&env.event, Event::Reply { id: RequestId(5), reply: Reply::Sessions(r) } if r.sessions[0].title == "Hello web"), "{:?}", env.event);
    // 4. The device is the read one the code made, and the audit names the browser.
    assert!(rig.auth.devices().iter().any(|d| d.name == "browser" && d.scope == Scope::Read));
}
