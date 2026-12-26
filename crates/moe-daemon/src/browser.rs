//! The browser's way in: cookie, CSRF token, `Origin` allowlist and `Host` check (ADR 0049 sections 4 and 7.8, ADR 0064 item 11, card #543).
//!
//! **Closed by default.** With no policy configured every request that carries an `Origin` is a 403 (the state ADR 0064 item 5 left). The
//! policy lives outside the repository: the environment (`MOE_WEB_ORIGINS`, `MOE_WEB_HOSTS`, comma lists) and the file `web.conf` in the
//! data directory (lines `origin=<origin>`, `host=<host[:port]>`, and `enabled=false` as the switch that turns the web client off). It is
//! read again at every upgrade, so removing an origin or setting `enabled=false` takes effect on the next connection with no restart.
//!
//! What a browser upgrade must show, in this order (each failure is its own status and nothing past it runs):
//! 1. `Origin` is in the allowlist (403);
//! 2. `Host` is in the host list, which is what stops DNS rebinding (403);
//! 3. the `moe_token` cookie holds a device's token (401). The token is `HttpOnly; Secure; SameSite=Strict`, so a page's script never sees it.
//!    It is not `Secure` for an `http://` origin that is in the allowlist, whose network has to be encrypted by itself (ADR 0191);
//! 4. the CSRF token, sent as the WebSocket subprotocol `moe.csrf.<hex>` (a browser cannot set a header on an upgrade), equals the one
//!    derived from that token (403). The CSRF token is `SHA-256("moe.csrf.v1:" + token)`: stateless, one-way (it does not reveal the
//!    credential) and readable by the page through the `moe_csrf` cookie, which is the double-submit.
//!
//! The cookie is set by the pairing page that `moe-daemon pair` serves on loopback (`GET /pair` is a form, `POST /pair` pairs with the code
//! and answers with the cookies). A browser sends a cookie to every port of the same host, so the cookie it gets from the pairing port is the
//! one the main listener reads. The bearer header keeps working for native clients (no `Origin`); a request with an `Origin` ignores it.

use std::sync::Arc;

use crate::secret::{ct_eq, sha256_hex};

pub const TOKEN_COOKIE: &str = "moe_token";
pub const CSRF_COOKIE: &str = "moe_csrf";
/// The subprotocol that carries the CSRF token on the upgrade.
pub const CSRF_PROTOCOL_PREFIX: &str = "moe.csrf.";
/// How long the cookies live: the device's idle expiry (30 days).
const MAX_AGE: u64 = 30 * 24 * 3600;
/// The pairing form's body is a code and a name: nothing here is big.
pub const MAX_FORM: usize = 2048;

/// What the operator allows. `Default` allows nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebPolicy {
    pub origins: Vec<String>,
    pub hosts: Vec<String>,
    /// The switch: `enabled=false` in `web.conf` closes the web client whatever the lists say.
    pub disabled: bool,
}

/// Where the policy comes from, asked at every browser request.
pub type PolicyFn = Arc<dyn Fn() -> WebPolicy + Send + Sync>;

fn norm(s: &str) -> String {
    s.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn split_list(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(',').map(norm).filter(|s| !s.is_empty())
}

impl WebPolicy {
    /// The lists of the environment, then (when given) the file's lines on top.
    pub fn read(env_origins: Option<&str>, env_hosts: Option<&str>, file: Option<&str>) -> Self {
        let mut p = WebPolicy::default();
        p.origins.extend(env_origins.into_iter().flat_map(split_list));
        p.hosts.extend(env_hosts.into_iter().flat_map(split_list));
        for line in file.unwrap_or_default().lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            match line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
                Some(("origin", v)) if !norm(v).is_empty() => p.origins.push(norm(v)),
                Some(("host", v)) if !norm(v).is_empty() => p.hosts.push(norm(v)),
                Some(("enabled", v)) if v.eq_ignore_ascii_case("false") || v == "0" => p.disabled = true,
                _ => {}
            }
        }
        p
    }

    pub fn allows_origin(&self, origin: &str) -> bool {
        !self.disabled && !origin.eq_ignore_ascii_case("null") && self.origins.iter().any(|o| *o == norm(origin))
    }

    /// A host is allowed when it is in the list or it is the address this listener is served on (`127.0.0.1:port` or `localhost:port`):
    /// a page loaded from the served address names it in `Host`, and a rebinding page cannot, because its `Host` is its own name.
    pub fn allows_host(&self, host: &str, served: Option<std::net::SocketAddr>) -> bool {
        if self.disabled {
            return false;
        }
        let host = norm(host);
        let own = served.is_some_and(|a| host == format!("127.0.0.1:{}", a.port()) || host == format!("localhost:{}", a.port()));
        own || self.hosts.contains(&host)
    }
}

/// What `web.conf` in `data_dir` says, alone.
pub fn file(data_dir: &std::path::Path) -> WebPolicy {
    WebPolicy::read(None, None, std::fs::read_to_string(data_dir.join("web.conf")).ok().as_deref())
}

/// Writes the lists and the switch in `web.conf` (card MOE-1224). The comments and what this version does not know stay; the next browser
/// request reads it. The caller checked the addresses.
pub fn save(data_dir: &std::path::Path, access: &moe_proto::WebAccess) -> std::io::Result<()> {
    let path = data_dir.join("web.conf");
    let old = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let ours = |l: &&str| l.split_once('=').is_some_and(|(k, _)| ["origin", "host", "enabled"].contains(&k.trim()));
    let mut lines: Vec<String> = old.lines().filter(|l| !ours(l)).map(str::to_string).collect();
    if !access.enabled {
        lines.push("enabled=false".into());
    }
    lines.extend(access.origins.iter().map(|o| format!("origin={}", norm(o))));
    lines.extend(access.hosts.iter().map(|h| format!("host={}", norm(h))));
    std::fs::create_dir_all(data_dir)?;
    let tmp = data_dir.join("web.conf.tmp");
    std::fs::write(&tmp, lines.join("\n") + "\n")?;
    std::fs::rename(&tmp, &path)
}

/// A host's name or address: nothing a URL, a list or a command line reads as something else.
pub fn is_name(s: &str) -> bool {
    let inner = s.strip_prefix('[').and_then(|s| s.strip_suffix(']'));
    match inner {
        Some(v6) => v6.parse::<std::net::Ipv6Addr>().is_ok(),
        None => !s.is_empty() && s.len() <= 253 && !s.starts_with(['-', '.']) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.'),
    }
}

/// `name` or `name:port`.
pub fn is_host(s: &str) -> bool {
    is_name(s) || s.rsplit_once(':').is_some_and(|(name, port)| is_name(name) && port.parse::<u16>().is_ok_and(|p| p > 0))
}

/// `https://host`, or `http://` as for a page on this computer; nothing after the host.
pub fn is_origin(s: &str) -> bool {
    s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).is_some_and(is_host)
}

/// The policy of the environment only: what a server built by a test or by a plain `Config::new` has. Empty when the variables are unset.
pub fn from_env() -> PolicyFn {
    Arc::new(|| WebPolicy::read(std::env::var("MOE_WEB_ORIGINS").ok().as_deref(), std::env::var("MOE_WEB_HOSTS").ok().as_deref(), None))
}

/// The environment plus `web.conf` in `data_dir`, read at every call.
pub fn configured(data_dir: std::path::PathBuf) -> PolicyFn {
    Arc::new(move || {
        let file = std::fs::read_to_string(data_dir.join("web.conf")).ok();
        WebPolicy::read(std::env::var("MOE_WEB_ORIGINS").ok().as_deref(), std::env::var("MOE_WEB_HOSTS").ok().as_deref(), file.as_deref())
    })
}

/// The CSRF token of a device token.
pub fn csrf_of(token: &str) -> String {
    sha256_hex(format!("moe.csrf.v1:{token}").as_bytes())
}

/// The value of cookie `name` in a `Cookie` header.
pub fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').filter_map(|p| p.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v)
}

/// The CSRF token among the `Sec-WebSocket-Protocol` entries, with its protocol name (the one to echo).
pub fn csrf_protocol(header: &str) -> Option<&str> {
    header.split(',').map(str::trim).find(|p| p.starts_with(CSRF_PROTOCOL_PREFIX))
}

/// Whether the offered subprotocol carries the CSRF token that belongs to `token`.
pub fn csrf_matches(protocol: &str, token: &str) -> bool {
    protocol.strip_prefix(CSRF_PROTOCOL_PREFIX).is_some_and(|got| ct_eq(got.as_bytes(), csrf_of(token).as_bytes()))
}

/// Whether a page of this origin can only keep a cookie that is not `Secure`: it has no HTTPS. Only an origin that the operator wrote in the
/// list gets here, for a network that has its own encryption and no certificates (Tailscale with Headscale, ADR 0191).
pub fn is_plain(origin: &str) -> bool {
    norm(origin).starts_with("http://")
}

/// The two `Set-Cookie` values of a paired device: the credential (not readable by script) and the CSRF token (readable, to be sent back).
/// `plain`: the page has no HTTPS ([`is_plain`]), and a browser would throw away a `Secure` cookie.
pub fn set_cookies(token: &str, plain: bool) -> [String; 2] {
    let secure = if plain { "" } else { " Secure;" };
    [
        // The credential is sent only to the protocol's path. The CSRF cookie keeps `Path=/`: the page lives at `/` and `document.cookie`
        // shows a script only the cookies whose path covers the page's own.
        format!("{TOKEN_COOKIE}={token}; HttpOnly;{secure} SameSite=Strict; Path=/v1; Max-Age={MAX_AGE}"),
        format!("{CSRF_COOKIE}={};{secure} SameSite=Strict; Path=/; Max-Age={MAX_AGE}", csrf_of(token)),
    ]
}

/// The look of the pairing page. It has no script, and this is the only style its CSP lets in, by its hash.
const PAIR_STYLE: &str = ":root{color-scheme:light dark;--s:#fff;--c:#eceff6;--t:#161616;--m:#4d5358;--p:#0353e9;--o:#fff;--e:#c92368}@media(prefers-color-scheme:dark){:root{--s:#161616;--c:#282828;--t:#f2f4f8;--m:#a2a9b0;--p:#78a9ff;--o:#161616;--e:#f2609f}}*{box-sizing:border-box}body{margin:0;min-height:100vh;display:grid;place-items:center;padding:24px;background:var(--s);color:var(--t);font:16px/24px system-ui,sans-serif}main{width:100%;max-width:400px;padding:32px 24px;border-radius:28px;background:var(--c)}h1{margin:0 0 8px;font-size:28px;line-height:36px;font-weight:500}p{margin:0 0 24px;color:var(--m)}label{display:block;margin-bottom:16px;font-size:14px;color:var(--m)}input{display:block;width:100%;height:56px;margin-top:4px;padding:0 16px;border:1px solid var(--m);border-radius:16px;background:var(--s);color:var(--t);font:inherit;font-size:16px}input:focus{outline:2px solid var(--p);outline-offset:-1px}button{width:100%;height:56px;margin-top:8px;border:0;border-radius:28px;background:var(--p);color:var(--o);font:inherit;font-weight:600;transition:border-radius .2s}button:active{border-radius:12px}.bad{color:var(--e)}";

fn pair_screen(body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"pt-BR\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>Moe</title><style>{PAIR_STYLE}</style><main>{body}</main></html>"
    )
}

/// The form. `wrong` says why the last try did not work; it is ours, never what was typed.
pub fn pair_page(wrong: Option<&str>) -> String {
    let why = wrong.map_or_else(|| "<p>O Moe mostra o código em Configurações, Acesso remoto. Ele vale por poucos minutos.</p>".to_string(), |w| format!("<p class=\"bad\" role=\"alert\">{w}</p>"));
    pair_screen(&format!(
        "<h1>Insira o código de pareamento</h1>{why}<form method=\"post\" action=\"/pair\">\
         <label>Código de pareamento<input name=\"code\" autocomplete=\"one-time-code\" autocapitalize=\"characters\" spellcheck=\"false\" autofocus required></label>\
         <label>Nome deste aparelho<input name=\"name\" maxlength=\"64\" value=\"Meu celular\" required></label>\
         <button>Conectar</button></form>"
    ))
}

pub fn paired_page() -> String {
    // An app on a home screen has no tab to close: the way on is a button.
    pair_screen("<h1>Conectado</h1><p>Este aparelho já pode abrir o Moe.</p><form action=\"/\"><button>Abrir o Moe</button></form>")
}

/// The CSP of the pairing answers: the page's own form and look, and nothing else.
pub const PAIR_CSP: &str = "default-src 'none'; style-src 'sha256-989LitWXGbwX5TxRDEMY3LeFDXwsHFPUh/ta4HRRi3E='; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

/// `application/x-www-form-urlencoded` into (key, value) pairs.
pub fn parse_form(body: &str) -> Vec<(String, String)> {
    fn decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' if b.get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) => {
                    let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("00");
                    out.push(u8::from_str_radix(hex, 16).unwrap_or(b'?'));
                    i += 2;
                }
                c => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
    body.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_of_the_pairing_page_lets_in_its_own_look_and_no_script() {
        use base64::Engine as _;
        use sha2::Digest as _;
        let hash = base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(PAIR_STYLE));
        assert!(PAIR_CSP.contains(&format!("style-src 'sha256-{hash}'")), "the style changed: its hash is {hash}");
        assert!(!PAIR_CSP.contains("script-src") && PAIR_CSP.starts_with("default-src 'none'"));
        for page in [pair_page(None), pair_page(Some("não")), paired_page()] {
            assert!(!page.contains("<script") && page.contains("width=device-width"), "{page}");
        }
    }

    #[test]
    fn nothing_is_allowed_by_default() {
        let p = WebPolicy::default();
        assert!(!p.allows_origin("https://moe.test") && !p.allows_host("moe.test", None));
        // With nothing configured the served address is still a host, but an origin has to be allowed.
        let at: std::net::SocketAddr = "127.0.0.1:7".parse().unwrap();
        assert!(p.allows_host("127.0.0.1:7", Some(at)) && p.allows_host("localhost:7", Some(at)));
        assert!(!p.allows_host("127.0.0.1:8", Some(at)) && !p.allows_host("127.0.0.1", Some(at)) && !p.allows_host("evil.test:7", Some(at)));
    }

    #[test]
    fn lists_come_from_the_environment_and_the_file() {
        let p = WebPolicy::read(Some("HTTPS://Moe.test/, http://127.0.0.1:1"), Some("moe.test"), Some("# c\norigin=https://b.test\nhost = b.test:443\nenabled=true"));
        assert!(p.allows_origin("https://moe.test") && p.allows_origin("https://b.test") && p.allows_origin("http://127.0.0.1:1"));
        assert!(p.allows_host("MOE.test", None) && p.allows_host("b.test:443", None));
        assert!(!p.allows_origin("https://evil.test") && !p.allows_origin("null") && !p.allows_host("evil.test", None));
    }

    #[test]
    fn the_switch_closes_everything() {
        let p = WebPolicy::read(Some("https://moe.test"), Some("moe.test"), Some("enabled=false"));
        assert!(!p.allows_origin("https://moe.test") && !p.allows_host("moe.test", None) && !p.allows_host("127.0.0.1:7", Some("127.0.0.1:7".parse().unwrap())));
    }

    #[test]
    fn the_file_is_written_with_what_is_allowed_and_keeps_the_rest() {
        let d = moe_tmp::TempPath::new("moe-1224-web", "");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("web.conf"), "# mine\norigin=https://old.test\nlater=1\nenabled=false\n").unwrap();
        let access = moe_proto::WebAccess { enabled: true, origins: vec!["https://Moe.test".into()], hosts: vec!["moe.test:443".into()] };
        save(&d, &access).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("web.conf")).unwrap(), "# mine\nlater=1\norigin=https://moe.test\nhost=moe.test:443\n");
        assert_eq!(file(&d), WebPolicy { origins: vec!["https://moe.test".into()], hosts: vec!["moe.test:443".into()], disabled: false });
        save(&d, &moe_proto::WebAccess { enabled: false, ..access }).unwrap();
        assert!(file(&d).disabled);
    }

    #[test]
    fn only_an_origin_and_a_host_are_taken() {
        for ok in ["https://moe.test", "http://127.0.0.1:8080", "https://[::1]:1"] {
            assert!(is_origin(ok), "{ok}");
        }
        for bad in ["", "*", "null", "moe.test", "https://", "https://moe.test/", "https://moe.test/x", "https://a@moe.test", "https://moe.test\nenabled=true", "ftp://moe.test", "https://*.moe.test"] {
            assert!(!is_origin(bad), "{bad:?}");
        }
        assert!(is_host("moe.test") && is_host("moe.test:443") && !is_host("moe.test:0") && !is_host("moe.test,evil.test") && !is_host("-x"));
    }

    #[test]
    fn cookies_and_csrf() {
        let [t, c] = set_cookies("tok", true);
        assert!(!t.contains("Secure") && !c.contains("Secure"), "a page with no HTTPS keeps none that is");
        assert!(t.contains("HttpOnly; SameSite=Strict; Path=/v1;") && c.contains("; SameSite=Strict; Path=/;"));
        assert!(is_plain(" HTTP://moe.test:47420") && !is_plain("https://moe.test"));
        let [t, c] = set_cookies("tok", false);
        assert!(t.contains("Path=/v1;") && c.contains("Path=/;"), "the credential goes to /v1 only; the page reads its CSRF cookie at /");
        assert!(t.contains("HttpOnly") && t.contains("Secure") && t.contains("SameSite=Strict"));
        assert!(!c.contains("HttpOnly") && c.contains("Secure") && c.contains("SameSite=Strict") && !c.contains("tok;"));
        assert_eq!(cookie_value("a=1; moe_token=abc; b=2", TOKEN_COOKIE), Some("abc"));
        assert_eq!(cookie_value("xmoe_token=abc", TOKEN_COOKIE), None);
        let proto = format!("chat, {CSRF_PROTOCOL_PREFIX}{}", csrf_of("tok"));
        assert!(csrf_matches(csrf_protocol(&proto).unwrap(), "tok"));
        assert!(!csrf_matches(csrf_protocol(&proto).unwrap(), "other"));
        assert!(csrf_protocol("moe.bearer.x").is_none());
    }

    #[test]
    fn forms_decode() {
        assert_eq!(parse_form("code=AB%20C&name=my+phone%21&x"), vec![("code".to_string(), "AB C".to_string()), ("name".to_string(), "my phone!".to_string())]);
    }
}
