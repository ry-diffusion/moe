//! The static side of the listener: the `moe-web-app` bundle, served to a browser (ADR 0049 section 4, ADR 0100, card #723).
//!
//! **What is served is a closed set, built before the first request.** [`Bundle::load`] reads a directory named by `--web-bundle <dir>`,
//! once, at start: the directory holds a `manifest.json` that lists every file with its SHA-256, and a file that is missing, differs from its
//! hash, is a symlink out of the directory or has an odd name stops the load (the listener then does not open, and the ready line says why).
//! The bytes are kept in memory. A request is answered from a map keyed by the exact URL path, so there is no file-system lookup at request
//! time: `..`, encoded dots, a directory path or a name that is not in the manifest are simply keys that are not in the map, a 404. There is
//! no listing, because there is no directory to list, and `manifest.json` itself is not an asset.
//!
//! Headers on every answer, 404 included: a CSP with no inline script and `connect-src 'self'` (the page's own origin, hence its `/v1`),
//! `Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Embedder-Policy: require-corp`, `Cross-Origin-Resource-Policy: same-origin`,
//! `nosniff`, no referrer. Files under `/assets/` whose name carries the first 16 hex digits of their own SHA-256 (`name-<hash>.ext`) are
//! `immutable` for a year; the page and the icons are revalidated with an `ETag`. A file with a brotli sibling (`name.ext.br`, also listed
//! with its hash) is sent compressed to a client that accepts `br`.
//!
//! Nothing here opens a socket or decides who may connect: `net` calls [`respond`] for a plain HTTP request on the main role's listener,
//! which exists only behind `--listen` (ADR 0064 item 4).

use std::collections::HashMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::secret::sha256_hex;

/// The content security policy of every answer. No inline script or style (`script-src 'self'`; `'wasm-unsafe-eval'` is what lets the
/// browser compile the wasm), connections only to the page's own origin, nothing framed, no plugins, no `<base>`, no forms.
pub const CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; manifest-src 'self'; \
                       base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'";
/// The largest request head read; a bigger one is closed without an answer.
pub const MAX_HEAD: usize = 8 * 1024;
const IMMUTABLE: &str = "public, max-age=31536000, immutable";
const REVALIDATE: &str = "no-cache";

/// Why a bundle directory was refused. `Display` is what the daemon prints.
#[derive(Debug, PartialEq, Eq)]
pub enum BundleError {
    Dir(String),
    Manifest(String),
    /// The manifest names a path that could leave the bundle or is not a plain name.
    BadName(String),
    Missing(String),
    /// The file's bytes are not the SHA-256 the manifest gave.
    Hash(String),
    /// The file resolves outside the bundle directory (a symlink).
    Escapes(String),
    NoIndex,
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BundleError::Dir(e) => write!(f, "web bundle directory: {e}"),
            BundleError::Manifest(e) => write!(f, "web bundle manifest.json: {e}"),
            BundleError::BadName(p) => write!(f, "web bundle: {p:?} is not a plain relative file name"),
            BundleError::Missing(p) => write!(f, "web bundle: {p} is listed and cannot be read"),
            BundleError::Hash(p) => write!(f, "web bundle: {p} does not match its SHA-256 in the manifest"),
            BundleError::Escapes(p) => write!(f, "web bundle: {p} resolves outside the bundle directory"),
            BundleError::NoIndex => f.write_str("web bundle: index.html is not in the manifest"),
        }
    }
}

impl std::error::Error for BundleError {}

#[derive(Debug)]
struct Asset {
    content_type: &'static str,
    cache_control: &'static str,
    etag: String,
    plain: Vec<u8>,
    br: Option<Vec<u8>>,
}

/// The files of a verified bundle, by URL path. Immutable once built.
#[derive(Debug)]
pub struct Bundle {
    files: HashMap<String, Asset>,
}

/// A manifest path: one to ten segments (Rune's own scripts are as deep as in its repository) of `[A-Za-z0-9._-]`, none empty, none `.` or `..`, none starting with a dot.
fn plain_name(p: &str) -> bool {
    let segs: Vec<&str> = p.split('/').collect();
    (1..=10).contains(&segs.len()) && segs.iter().all(|s| !s.is_empty() && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')))
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

/// `name-<16 hex>.ext` under `assets/`, where the hex is the start of the file's own hash: the name changes whenever the bytes do.
fn content_addressed(path: &str, sha: &str) -> bool {
    let Some(name) = path.strip_prefix("assets/") else { return false };
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    stem.rsplit_once('-').is_some_and(|(_, h)| h.len() == 16 && sha.starts_with(h))
}

/// Reads `rel` under `root`, refusing a path that resolves outside it, and checks the bytes against `want`.
fn read_verified(root: &Path, rel: &str, want: &str) -> Result<Vec<u8>, BundleError> {
    let full = root.join(rel);
    let real = full.canonicalize().map_err(|_| BundleError::Missing(rel.into()))?;
    if !real.starts_with(root) {
        return Err(BundleError::Escapes(rel.into()));
    }
    let meta = std::fs::metadata(&real).map_err(|_| BundleError::Missing(rel.into()))?;
    if !meta.is_file() {
        return Err(BundleError::Missing(rel.into()));
    }
    let bytes = std::fs::read(&real).map_err(|_| BundleError::Missing(rel.into()))?;
    if !sha256_hex(&bytes).eq_ignore_ascii_case(want) {
        return Err(BundleError::Hash(rel.into()));
    }
    Ok(bytes)
}

impl Bundle {
    /// Loads and verifies the bundle in `dir` (see the module doc). Every listed file is read and hashed now; nothing is read later.
    pub fn load(dir: &Path) -> Result<Self, BundleError> {
        let root: PathBuf = dir.canonicalize().map_err(|e| BundleError::Dir(format!("{}: {e}", dir.display())))?;
        if !root.is_dir() {
            return Err(BundleError::Dir(format!("{} is not a directory", dir.display())));
        }
        let text = std::fs::read_to_string(root.join("manifest.json")).map_err(|e| BundleError::Manifest(e.to_string()))?;
        let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| BundleError::Manifest(e.to_string()))?;
        let entries = json.get("files").and_then(|f| f.as_array()).ok_or_else(|| BundleError::Manifest("no `files` list".into()))?;
        let mut files = HashMap::new();
        for e in entries {
            let path = e.get("path").and_then(|p| p.as_str()).ok_or_else(|| BundleError::Manifest("a file without `path`".into()))?;
            let sha = e.get("sha256").and_then(|p| p.as_str()).ok_or_else(|| BundleError::Manifest(format!("{path} has no `sha256`")))?;
            if !plain_name(path) || path.ends_with(".br") || path == "manifest.json" || Path::new(path).components().any(|c| !matches!(c, Component::Normal(_))) {
                return Err(BundleError::BadName(path.into()));
            }
            let plain = read_verified(&root, path, sha)?;
            let br = match e.get("br_sha256").and_then(|b| b.as_str()) {
                Some(h) => Some(read_verified(&root, &format!("{path}.br"), h)?),
                None => None,
            };
            let sha = sha.to_ascii_lowercase();
            let cache_control = if content_addressed(path, &sha) { IMMUTABLE } else { REVALIDATE };
            let asset = Asset { content_type: content_type(path), cache_control, etag: format!("\"{sha}\""), plain, br };
            // The page answers at `/` as well as at its own name.
            if path == "index.html" {
                files.insert("/".to_string(), Asset { content_type: asset.content_type, cache_control: asset.cache_control, etag: asset.etag.clone(), plain: asset.plain.clone(), br: asset.br.clone() });
            }
            files.insert(format!("/{path}"), asset);
        }
        if !files.contains_key("/") {
            return Err(BundleError::NoIndex);
        }
        Ok(Self { files })
    }

    /// How many URL paths it answers.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// The pages the Mac's app carries for a phone (ADR 0185), beside its program: `Contents/Resources/web`. Verified as any other; without them
/// the listener serves the protocol and no page.
pub fn of_this_app() -> Option<std::sync::Arc<Bundle>> {
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).ok()?;
    let dir = exe.parent()?.parent()?.join("Resources/web");
    if !dir.is_dir() {
        return None;
    }
    Bundle::load(&dir).inspect_err(|e| tracing::warn!(error = %e, "the app's own pages are not served")).ok().map(std::sync::Arc::new)
}

/// The parts of a request head that the static side reads.
#[derive(Debug, PartialEq, Eq)]
pub struct Head {
    pub method: String,
    /// The path of the request target, without its query string.
    pub path: String,
    pub if_none_match: Option<String>,
    pub accept_encoding: String,
    /// `Host`, `Origin` and `Content-Length`, for the browser rules of [`crate::browser`] (card #543).
    pub host: Option<String>,
    pub origin: Option<String>,
    pub content_length: usize,
    /// `Upgrade: websocket` is asked: not for this module.
    pub websocket: bool,
}

impl Head {
    /// Parses a request head (up to and including the blank line). `None` when it is not an HTTP/1.x request with an origin-form target.
    pub fn parse(bytes: &[u8]) -> Option<Head> {
        let text = std::str::from_utf8(bytes).ok()?;
        let mut lines = text.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (method, target, version) = (first.next()?, first.next()?, first.next()?);
        if first.next().is_some() || !version.starts_with("HTTP/1.") || !target.starts_with('/') || method.is_empty() {
            return None;
        }
        let path = target.split(['?', '#']).next()?.to_string();
        let (mut inm, mut enc, mut websocket) = (None, String::new(), false);
        let (mut host, mut origin, mut content_length) = (None, None, 0usize);
        for l in lines.take_while(|l| !l.is_empty()) {
            let (name, value) = l.split_once(':')?;
            let value = value.trim();
            match name.to_ascii_lowercase().as_str() {
                "if-none-match" => inm = Some(value.to_string()),
                "accept-encoding" => enc = value.to_ascii_lowercase(),
                "host" => host = Some(value.to_string()),
                "origin" => origin = Some(value.to_string()),
                "content-length" => content_length = value.parse().unwrap_or(usize::MAX),
                "upgrade" => websocket |= value.to_ascii_lowercase().contains("websocket"),
                _ => {}
            }
        }
        Some(Head { method: method.to_string(), path, if_none_match: inm, accept_encoding: enc, host, origin, content_length, websocket })
    }

    fn accepts_br(&self) -> bool {
        self.accept_encoding.split(',').any(|part| {
            let mut p = part.split(';');
            p.next().is_some_and(|t| t.trim() == "br") && !p.any(|q| matches!(q.trim().replace(' ', "").as_str(), "q=0" | "q=0.0" | "q=0.00" | "q=0.000"))
        })
    }
}

/// One answer, before it is written.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    /// For HEAD: the headers (and `Content-Length`) of a body that is not sent.
    pub head_only: bool,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The HTTP/1.1 bytes of this answer (the connection closes after it).
    pub fn to_bytes(&self) -> Vec<u8> {
        let reason = match self.status {
            200 => "OK",
            304 => "Not Modified",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            413 => "Content Too Large",
            429 => "Too Many Requests",
            _ => "Error",
        };
        let mut out = format!("HTTP/1.1 {} {reason}\r\n", self.status).into_bytes();
        for (n, v) in &self.headers {
            out.extend_from_slice(format!("{n}: {v}\r\n").as_bytes());
        }
        if self.status != 304 {
            out.extend_from_slice(format!("Content-Length: {}\r\n", self.body.len()).as_bytes());
        }
        out.extend_from_slice(b"Connection: close\r\n\r\n");
        if !self.head_only && self.status != 304 {
            out.extend_from_slice(&self.body);
        }
        out
    }
}

pub(crate) fn base(status: u16, cache: &'static str) -> Response {
    Response {
        status,
        headers: vec![
            ("Content-Security-Policy", CSP.to_string()),
            ("Cross-Origin-Opener-Policy", "same-origin".into()),
            ("Cross-Origin-Embedder-Policy", "require-corp".into()),
            ("Cross-Origin-Resource-Policy", "same-origin".into()),
            ("X-Content-Type-Options", "nosniff".into()),
            ("Referrer-Policy", "no-referrer".into()),
            ("Cache-Control", cache.into()),
        ],
        body: Vec::new(),
        head_only: false,
    }
}

/// The measures an installed page says of its screen (`measures` in boot.js), for the log: nobody has a real iPhone at hand while this is
/// written. Anybody who reaches the page can write here, so it is short, plain, and a few lines for each start.
// shortcut: a line of the log, to go when the foot of the page was seen right on a real iPhone (MOE-1336).
pub fn screen_said(path: &str) -> Option<&str> {
    static LEFT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(200);
    let said = path.strip_prefix("/assets/screen/")?;
    let plain = said.len() <= 160 && said.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    let one = |n: u32| n.checked_sub(1);
    use std::sync::atomic::Ordering::Relaxed;
    (plain && LEFT.fetch_update(Relaxed, Relaxed, one).is_ok()).then_some(said)
}

/// The answer to a request that is not a WebSocket upgrade, from `bundle` (none: nothing is served, every path is a 404).
pub fn respond(bundle: Option<&Bundle>, head: &Head) -> Response {
    let get = head.method == "GET";
    if !get && head.method != "HEAD" {
        let mut r = base(405, "no-store");
        r.headers.push(("Allow", "GET, HEAD".into()));
        return r;
    }
    let Some(asset) = bundle.and_then(|b| b.files.get(head.path.as_str())) else {
        let mut r = base(404, "no-store");
        r.head_only = !get;
        return r;
    };
    let mut r = base(200, asset.cache_control);
    r.head_only = !get;
    r.headers.push(("ETag", asset.etag.clone()));
    r.headers.push(("Vary", "Accept-Encoding".into()));
    if head.if_none_match.as_deref().is_some_and(|t| t.split(',').any(|t| t.trim().trim_start_matches("W/") == asset.etag)) {
        r.status = 304;
        return r;
    }
    r.headers.push(("Content-Type", asset.content_type.into()));
    match (&asset.br, head.accepts_br()) {
        (Some(br), true) => {
            r.headers.push(("Content-Encoding", "br".into()));
            r.body.clone_from(br);
        }
        _ => r.body.clone_from(&asset.plain),
    }
    r
}

/// The answer to a head that did not parse.
pub fn bad_request() -> Response {
    base(400, "no-store")
}

/// Writes `response` and flushes.
pub fn write_response(out: &mut impl Write, response: &Response) -> std::io::Result<()> {
    out.write_all(&response.to_bytes())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(method: &str, path: &str) -> Head {
        Head { method: method.into(), path: path.into(), if_none_match: None, accept_encoding: String::new(), host: None, origin: None, content_length: 0, websocket: false }
    }

    #[test]
    fn names_are_plain() {
        for ok in ["assets/snippets/rune-0a/src/platform/web/islands/bridge.js", "index.html", "assets/a-0123456789abcdef.js", "icons/phosphor/x.svg"] {
            assert!(plain_name(ok), "{ok}");
        }
        for bad in ["", "/index.html", "../x", "a/../b", "a//b", ".hidden", "a/.b", "a b", "a%2e", "a\\b", "a/b/c/d/e/f/g/h/i/j/k", "é.js"] {
            assert!(!plain_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn content_addressed_names_carry_their_own_hash() {
        let sha = "0123456789abcdef0000000000000000000000000000000000000000000000ff";
        assert!(content_addressed("assets/app-0123456789abcdef.js", sha));
        assert!(!content_addressed("assets/app-0123456789abcdee.js", sha), "a hash that is not the file's is not immutable");
        assert!(!content_addressed("icons/app-0123456789abcdef.js", sha), "only /assets/ is immutable");
        assert!(!content_addressed("assets/app.js", sha));
    }

    #[test]
    fn head_parse() {
        let h = Head::parse(b"GET /assets/a.js?x=1 HTTP/1.1\r\nHost: h\r\nAccept-Encoding: gzip, br;q=0.8\r\nIf-None-Match: \"e\"\r\n\r\n").unwrap();
        assert_eq!((h.method.as_str(), h.path.as_str(), h.if_none_match.as_deref()), ("GET", "/assets/a.js", Some("\"e\"")));
        assert!(h.accepts_br() && !h.websocket);
        assert!(!Head::parse(b"GET / HTTP/1.1\r\nAccept-Encoding: br;q=0\r\n\r\n").unwrap().accepts_br());
        assert!(Head::parse(b"GET / HTTP/1.1\r\nUpgrade: WebSocket\r\n\r\n").unwrap().websocket);
        assert!(Head::parse(b"GET http://evil/ HTTP/1.1\r\n\r\n").is_none(), "absolute-form target");
        assert!(Head::parse(b"GET *\r\n\r\n").is_none());
        assert!(Head::parse(b"\x00\xff").is_none());
    }

    #[test]
    fn what_a_page_says_of_its_screen_is_short_and_plain() {
        assert_eq!(screen_said("/assets/screen/420x912-in844-t68-appt"), Some("420x912-in844-t68-appt"));
        for no in ["/assets/a.js".to_string(), "/assets/screen/a%0ab".into(), "/assets/screen/a b".into(), format!("/assets/screen/{}", "a".repeat(161))] {
            assert_eq!(screen_said(&no), None, "{no}");
        }
        assert_eq!((0..500).filter(|_| screen_said("/assets/screen/a").is_some()).count(), 199, "it does not fill the log");
    }

    #[test]
    fn no_bundle_is_a_404_with_the_headers() {
        let r = respond(None, &head("GET", "/"));
        assert_eq!(r.status, 404);
        assert_eq!(r.header("cross-origin-opener-policy"), Some("same-origin"));
        assert_eq!(respond(None, &head("POST", "/")).status, 405);
    }
}
