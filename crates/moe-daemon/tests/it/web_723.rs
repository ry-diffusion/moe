//! Card #723 (ADR 0100): the daemon serves the web app's bundle with CSP, COOP/COEP and brotli, and nothing but the bundle.
//!
//! Real sockets against the real server on the in-memory store. Each test builds its own bundle directory under the temp dir (removed on
//! drop) and a "secret" file next to it that no request may reach.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use moe_daemon::auth::{Auth, AuthConfig, Clock};
use moe_daemon::net::{self, Access, Config, Role, Server};
use moe_daemon::policy::Scope;
use moe_daemon::secret::sha256_hex;
use moe_daemon::web::{Bundle, BundleError, CSP};
use moe_host::hub::Hub;
use moe_tmp::TempPath;

const INDEX: &[u8] = b"<!doctype html><script type=\"module\" src=\"/assets/boot-HASH.js\"></script>";
const JS: &[u8] = b"export const boot = 1;";
const WASM: &[u8] = b"\0asm\x01\0\0\0 pretend wasm";
const WASM_BR: &[u8] = b"pretend brotli of the wasm";
const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";

struct Out {
    status: u16,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl Out {
    fn h(&self, n: &str) -> &str {
        self.headers.get(n).map_or("", String::as_str)
    }
}

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

fn short(bytes: &[u8]) -> String {
    sha256_hex(bytes)[..16].to_string()
}

/// A bundle directory; returns the (hashed) names of the js and wasm.
struct Dir {
    tmp: TempPath,
    js: String,
    wasm: String,
}

impl Dir {
    fn new(tag: &str) -> Self {
        let tmp = TempPath::dir(&format!("moe-web723-{tag}"));
        let root = tmp.path().join("bundle");
        let (js, wasm) = (format!("assets/boot-{}.js", short(JS)), format!("assets/app_bg-{}.wasm", short(WASM)));
        put(&root, "index.html", INDEX);
        put(&root, &js, JS);
        put(&root, &wasm, WASM);
        put(&root, &format!("{wasm}.br"), WASM_BR);
        put(&root, "icons/phosphor/x.svg", SVG);
        // Next to the bundle, and inside it but not listed: nothing may serve them.
        put(tmp.path(), "secret.txt", b"TOP SECRET");
        put(&root, "unlisted.txt", b"TOP SECRET");
        let d = Self { tmp, js, wasm };
        d.manifest();
        d
    }

    fn root(&self) -> std::path::PathBuf {
        self.tmp.path().join("bundle")
    }

    fn manifest(&self) {
        let root = self.root();
        let entry = |p: &str, br: bool| {
            let bytes = std::fs::read(root.join(p)).unwrap();
            let mut e = serde_json::json!({"path": p, "sha256": sha256_hex(&bytes)});
            if br {
                e["br_sha256"] = sha256_hex(&std::fs::read(root.join(format!("{p}.br"))).unwrap()).into();
            }
            e
        };
        let files = [entry("index.html", false), entry(&self.js, false), entry(&self.wasm, true), entry("icons/phosphor/x.svg", false)];
        put(&root, "manifest.json", serde_json::json!({"files": files}).to_string().as_bytes());
    }
}

struct Rig {
    server: Server,
    auth: Arc<Auth>,
    token: String,
}

impl Rig {
    fn new(bundle: Option<&Dir>) -> Self {
        let now = Arc::new(AtomicU64::new(1_800_000_000_000));
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        let auth = Auth::new(moe_db::Db::memory().unwrap(), clock, AuthConfig::default(), None);
        let mut cfg = Config::new(auth.clone(), Role::Main);
        cfg.bundle = bundle.map(|d| Arc::new(Bundle::load(&d.root()).expect("the bundle verifies")));
        let server = net::start(Hub::default(), 0, cfg).unwrap();
        let (code, _) = auth.issue_code(Scope::Control).unwrap();
        let token = auth.pair(IpAddr::V4(Ipv4Addr::LOCALHOST), code.expose(), "t").unwrap().token.expose().to_string();
        Self { server, auth, token }
    }

    /// One raw HTTP request (`extra` headers are full lines, each ending in CRLF).
    fn raw(&self, method: &str, target: &str, extra: &str) -> Out {
        let mut s = TcpStream::connect(self.server.addr()).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
        write!(s, "{method} {target} HTTP/1.1\r\nHost: moe.test\r\n{extra}\r\n").unwrap();
        let mut buf = Vec::new();
        let _ = s.read_to_end(&mut buf);
        let split = buf.windows(4).position(|w| w == b"\r\n\r\n").expect("an HTTP answer with a head");
        let head = std::str::from_utf8(&buf[..split]).unwrap();
        let mut lines = head.split("\r\n");
        let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        let headers = lines.map(|l| l.split_once(": ").unwrap()).map(|(n, v)| (n.to_ascii_lowercase(), v.to_string())).collect();
        Out { status, headers, body: buf[split + 4..].to_vec() }
    }

    fn get(&self, target: &str) -> Out {
        self.raw("GET", target, "")
    }
}

fn isolation_headers(o: &Out, what: &str) {
    assert_eq!(o.h("content-security-policy"), CSP, "{what}");
    assert_eq!(o.h("cross-origin-opener-policy"), "same-origin", "{what}");
    assert_eq!(o.h("cross-origin-embedder-policy"), "require-corp", "{what}");
    assert_eq!(o.h("cross-origin-resource-policy"), "same-origin", "{what}");
    assert_eq!(o.h("x-content-type-options"), "nosniff", "{what}");
    assert_eq!(o.h("referrer-policy"), "no-referrer", "{what}");
}

#[test]
fn the_csp_has_no_inline_script_and_connects_only_to_itself() {
    let csp: HashMap<&str, &str> = CSP.split("; ").map(|d| d.split_once(' ').unwrap()).collect();
    assert_eq!(csp["default-src"], "'none'");
    assert_eq!(csp["script-src"], "'self' 'wasm-unsafe-eval'", "no 'unsafe-inline', no host list");
    assert_eq!(csp["connect-src"], "'self'", "the page's own origin, hence its /v1, and nowhere else");
    assert!(!CSP.contains("unsafe-inline") && !CSP.contains('*') && !CSP.contains("http"), "{CSP}");
    assert_eq!((csp["frame-ancestors"], csp["object-src"], csp["base-uri"]), ("'none'", "'none'", "'none'"));
}

#[test]
fn every_static_route_is_public_and_carries_the_headers() {
    let dir = Dir::new("headers");
    let rig = Rig::new(Some(&dir));
    // The page, at both names; the hashed files; an icon.
    let cases = [
        ("/", "text/html; charset=utf-8", "no-cache"),
        ("/index.html", "text/html; charset=utf-8", "no-cache"),
        (&format!("/{}", dir.js), "text/javascript; charset=utf-8", "public, max-age=31536000, immutable"),
        (&format!("/{}", dir.wasm), "application/wasm", "public, max-age=31536000, immutable"),
        ("/icons/phosphor/x.svg", "image/svg+xml", "no-cache"),
    ];
    for (path, ctype, cache) in cases {
        let o = rig.get(path); // no Authorization header at all
        assert_eq!(o.status, 200, "{path}");
        assert_eq!(o.h("content-type"), ctype, "{path}");
        assert_eq!(o.h("cache-control"), cache, "{path}");
        assert!(o.h("etag").starts_with('"') && o.h("etag").len() == 66, "{path}: {}", o.h("etag"));
        assert_eq!(o.h("content-length"), o.body.len().to_string(), "{path}");
        isolation_headers(&o, path);
    }
    // The bytes are the bundle's.
    assert_eq!(rig.get("/").body, INDEX);
    assert_eq!(rig.get(&format!("/{}", dir.js)).body, JS);
    // A query string does not change what is served.
    assert_eq!(rig.get("/?x=1").status, 200);
    // The page is public even to a browser's request (an Origin), since it is only the bundle.
    assert_eq!(rig.raw("GET", "/", "Origin: https://moe.test\r\n").status, 200);
}

#[test]
fn head_and_conditional_requests() {
    let dir = Dir::new("cond");
    let rig = Rig::new(Some(&dir));
    let full = rig.get("/");
    let head = rig.raw("HEAD", "/", "");
    assert_eq!((head.status, head.body.len()), (200, 0));
    assert_eq!(head.h("content-length"), full.h("content-length"));
    isolation_headers(&head, "HEAD");
    let again = rig.raw("GET", "/", &format!("If-None-Match: {}\r\n", full.h("etag")));
    assert_eq!((again.status, again.body.len()), (304, 0));
    assert_eq!(again.h("etag"), full.h("etag"));
    isolation_headers(&again, "304");
    assert_eq!(rig.raw("GET", "/", "If-None-Match: \"other\"\r\n").status, 200);
}

#[test]
fn brotli_is_sent_only_to_a_client_that_accepts_it() {
    let dir = Dir::new("br");
    let rig = Rig::new(Some(&dir));
    let path = format!("/{}", dir.wasm);
    let br = rig.raw("GET", &path, "Accept-Encoding: gzip, br\r\n");
    assert_eq!((br.status, br.h("content-encoding"), br.h("vary")), (200, "br", "Accept-Encoding"));
    assert_eq!(br.body, WASM_BR);
    assert_eq!(br.h("content-type"), "application/wasm", "the type is the file's, not the encoding's");
    let plain = rig.raw("GET", &path, "Accept-Encoding: gzip\r\n");
    assert_eq!((plain.h("content-encoding"), plain.body.as_slice()), ("", WASM));
    assert_eq!(rig.raw("GET", &path, "Accept-Encoding: br;q=0\r\n").body, WASM, "q=0 refuses it");
    assert_eq!(rig.get(&path).body, WASM);
    // A file with no brotli sibling is always plain.
    assert_eq!(rig.raw("GET", "/", "Accept-Encoding: br\r\n").h("content-encoding"), "");
}

#[test]
fn traversal_is_refused_and_nothing_but_the_bundle_is_served() {
    let dir = Dir::new("trav");
    let rig = Rig::new(Some(&dir));
    let hostile = [
        "/assets/../secret.txt",
        "/assets/../../secret.txt",
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/assets/%2e%2e/%2e%2e/secret.txt",
        "/assets/..%2fsecret.txt",
        "/assets/..%5csecret.txt",
        "//secret.txt",
        "/assets//../secret.txt",
        "/./index.html/../secret.txt",
        "/assets/%00",
        "/etc/passwd",
        "/unlisted.txt",
        "/manifest.json",
        "/icons/../manifest.json",
        "/icons/phosphor/",
        "/icons/",
        "/icons",
        "/assets/",
        "/assets",
        "/index.html/",
        "/health",
        "/v1/pair",
        "/robots.txt",
    ];
    for p in hostile {
        let o = rig.get(p);
        assert_eq!(o.status, 404, "{p}");
        assert!(!o.body.windows(10).any(|w| w == b"TOP SECRET"), "{p} leaked");
        assert!(o.body.is_empty(), "{p}: a 404 carries no body (no listing, no hint)");
        isolation_headers(&o, p);
        assert_eq!(o.h("cache-control"), "no-store", "{p}");
    }
}

#[test]
fn other_methods_and_broken_requests_are_refused() {
    let dir = Dir::new("meth");
    let rig = Rig::new(Some(&dir));
    for m in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS"] {
        let o = rig.raw(m, "/", "");
        assert_eq!((o.status, o.h("allow")), (405, "GET, HEAD"), "{m}");
        isolation_headers(&o, m);
    }
    // /v1 over plain HTTP is not a page: it is a 404, and `/v1` is never served as a file.
    assert_eq!(rig.get("/v1").status, 404);
    // An absolute-form target is not served.
    assert_eq!(rig.get("http://evil.test/").status, 400);
}

#[test]
fn with_no_bundle_every_path_is_a_404() {
    let rig = Rig::new(None);
    for p in ["/", "/index.html", "/assets/x.js", "/icons/a.svg", "/v1"] {
        let o = rig.get(p);
        assert_eq!(o.status, 404, "{p}");
        isolation_headers(&o, p);
    }
}

/// The route enumeration of ADR 0049 section 7.9, extended to the static rows (ADR 0100): the only rows without a token are the pairing
/// handshake and the bundle; every token row refuses an unauthenticated upgrade; no row serves anything it does not list.
#[test]
fn route_enumeration_covers_the_static_routes() {
    let dir = Dir::new("enum");
    let rig = Rig::new(Some(&dir));
    let open: Vec<_> = net::ROUTES.iter().filter(|r| r.access != Access::Token).collect();
    for r in &open {
        assert!(matches!(r.access, Access::PairingCode | Access::PairingPage | Access::Static | Access::Ticket), "{r:?}");
        assert!(matches!(r.access, Access::Static | Access::Ticket) || r.path == net::PAIR_PATH || r.path == net::BROWSER_PAIR_PATH, "{r:?}");
    }
    assert!(open.iter().filter(|r| r.access == Access::Static).count() >= 3, "/, /assets/, /icons/");
    for r in net::ROUTES {
        match r.access {
            Access::Ticket => assert_eq!(rig.get(r.path).status, 403, "{}: nothing without the sandboxed page's upgrade", r.path),
            Access::Static => {
                assert!(r.path == "/" || r.path.ends_with('/'), "a static row is the page or a prefix: {r:?}");
                // Not upgradable, with or without a token.
                for token in [None, Some(rig.token.as_str())] {
                    let tcp = TcpStream::connect(rig.server.addr()).unwrap();
                    let mut req = tungstenite::client::IntoClientRequest::into_client_request(format!("ws://{}{}", rig.server.addr(), r.path)).unwrap();
                    if let Some(t) = token {
                        req.headers_mut().insert("Authorization", format!("Bearer {t}").parse().unwrap());
                    }
                    match tungstenite::client(req, tcp) {
                        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(resp))) => assert_eq!(resp.status().as_u16(), 404, "{}", r.path),
                        Err(other) => panic!("{}: {other:?}", r.path),
                        Ok(_) => panic!("{} upgraded to a WebSocket", r.path),
                    }
                }
            }
            Access::Token => {
                assert_eq!(rig.get(r.path).status, 404, "{}: plain HTTP on the protocol route serves nothing", r.path);
            }
            Access::PairingCode | Access::PairingPage => assert_eq!(rig.get(r.path).status, 404, "the main server does not serve the pairing routes"),
        }
    }
    // The device token still gates the protocol: the upgrade without it is a 401, even though the page is public.
    let tcp = TcpStream::connect(rig.server.addr()).unwrap();
    let req = tungstenite::client::IntoClientRequest::into_client_request(format!("ws://{}/v1", rig.server.addr())).unwrap();
    match tungstenite::client(req, tcp) {
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r))) => assert_eq!(r.status().as_u16(), 401),
        other => panic!("{:?}", other.err()),
    }
    // A browser's upgrade (an Origin) is refused with a token when no origin is allowed (card #543: closed by default).
    let tcp = TcpStream::connect(rig.server.addr()).unwrap();
    let mut req = tungstenite::client::IntoClientRequest::into_client_request(format!("ws://{}/v1", rig.server.addr())).unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {}", rig.token).parse().unwrap());
    req.headers_mut().insert("Origin", "https://moe.test".parse().unwrap());
    match tungstenite::client(req, tcp) {
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r))) => assert_eq!(r.status().as_u16(), 403),
        other => panic!("{:?}", other.err()),
    }
    drop(rig.auth);
}

#[test]
fn the_pairing_server_serves_no_static_file() {
    let dir = Dir::new("pairsrv");
    let rig = Rig::new(Some(&dir));
    let mut cfg = Config::new(rig.auth.clone(), Role::Pairing);
    cfg.bundle = Some(Arc::new(Bundle::load(&dir.root()).unwrap()));
    let pairing = net::start(Hub::default(), 0, cfg).unwrap();
    let mut s = TcpStream::connect(pairing.addr()).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    write!(s, "GET / HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    assert!(!buf.windows(9).any(|w| w == b"<!doctype"), "the pairing listener must not serve the page");
}

// ---- the loader ----

#[test]
fn the_loader_verifies_every_file() {
    let dir = Dir::new("load");
    assert!(Bundle::load(&dir.root()).is_ok());

    // A byte changed after the manifest was written.
    put(&dir.root(), &dir.js, b"export const boot = 2;");
    assert_eq!(Bundle::load(&dir.root()).unwrap_err(), BundleError::Hash(dir.js.clone()));
    put(&dir.root(), &dir.js, JS);

    // A brotli sibling that is not the one in the manifest.
    put(&dir.root(), &format!("{}.br", dir.wasm), b"tampered");
    assert_eq!(Bundle::load(&dir.root()).unwrap_err(), BundleError::Hash(format!("{}.br", dir.wasm)));
    put(&dir.root(), &format!("{}.br", dir.wasm), WASM_BR);

    // A listed file that is gone.
    std::fs::remove_file(dir.root().join("icons/phosphor/x.svg")).unwrap();
    assert_eq!(Bundle::load(&dir.root()).unwrap_err(), BundleError::Missing("icons/phosphor/x.svg".into()));
    put(&dir.root(), "icons/phosphor/x.svg", SVG);

    // No directory, no manifest.
    assert!(matches!(Bundle::load(&dir.tmp.path().join("nope")), Err(BundleError::Dir(_))));
    assert!(matches!(Bundle::load(dir.tmp.path()), Err(BundleError::Manifest(_))));
}

#[test]
fn the_loader_refuses_names_that_could_leave_the_bundle() {
    let dir = Dir::new("names");
    let secret = sha256_hex(b"TOP SECRET");
    for bad in ["../secret.txt", "/etc/passwd", "assets/../../secret.txt", "a/./b", ".hidden", "manifest.json", "x.br", "a\\b", "a%2e%2e/b"] {
        put(&dir.root(), "manifest.json", serde_json::json!({"files": [{"path": "index.html", "sha256": sha256_hex(INDEX)}, {"path": bad, "sha256": secret}]}).to_string().as_bytes());
        assert_eq!(Bundle::load(&dir.root()).unwrap_err(), BundleError::BadName(bad.into()), "{bad}");
    }
    // A manifest with no page is not a bundle.
    put(&dir.root(), "manifest.json", serde_json::json!({"files": [{"path": "unlisted.txt", "sha256": secret}]}).to_string().as_bytes());
    assert_eq!(Bundle::load(&dir.root()).unwrap_err(), BundleError::NoIndex);
}

#[cfg(unix)]
#[test]
fn the_loader_refuses_a_symlink_out_of_the_directory() {
    let dir = Dir::new("link");
    std::os::unix::fs::symlink(dir.tmp.path().join("secret.txt"), dir.root().join("link.txt")).unwrap();
    put(&dir.root(), "manifest.json", serde_json::json!({"files": [{"path": "index.html", "sha256": sha256_hex(INDEX)}, {"path": "link.txt", "sha256": sha256_hex(b"TOP SECRET")}]}).to_string().as_bytes());
    assert_eq!(Bundle::load(&dir.root()).unwrap_err(), BundleError::Escapes("link.txt".into()));
}

#[test]
fn a_name_is_immutable_only_when_it_carries_its_own_hash() {
    let dir = Dir::new("imm");
    // A file under assets/ whose name carries a hash that is not its own is revalidated, never `immutable`.
    put(&dir.root(), "assets/stale-0000000000000000.js", JS);
    let mut m: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.root().join("manifest.json")).unwrap()).unwrap();
    m["files"].as_array_mut().unwrap().push(serde_json::json!({"path": "assets/stale-0000000000000000.js", "sha256": sha256_hex(JS)}));
    put(&dir.root(), "manifest.json", m.to_string().as_bytes());
    let rig = Rig::new(Some(&dir));
    assert_eq!(rig.get("/assets/stale-0000000000000000.js").h("cache-control"), "no-cache");
    assert_eq!(rig.get(&format!("/{}", dir.js)).h("cache-control"), "public, max-age=31536000, immutable");
}
