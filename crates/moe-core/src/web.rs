//! The address of a page, as a person types it.

/// Always returns an http(s) URL: keeps an existing http/https scheme, otherwise prefixes
/// `http://` for local hosts (localhost, loopback/IP, *.local) and `https://` for the rest.
pub fn normalize_url(input: &str) -> String {
    let s = input.trim();
    let lower = s.to_ascii_lowercase();
    // Non-network schemes stay as they are ("https://about:blank" is not a URL and makes
    // WKWebView's loader panic).
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("about:") || lower.starts_with("file:") || lower.starts_with("data:") {
        return s.to_string();
    }
    if s.is_empty() {
        return "about:blank".into();
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let name = if host.starts_with('[') {
        host
    } else {
        host.split(':').next().unwrap_or("")
    };
    let local = name == "localhost"
        || name.ends_with(".localhost")
        || name.ends_with(".local")
        || name.starts_with('[')
        || (!name.is_empty() && name.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())));
    format!("{}://{s}", if local { "http" } else { "https" })
}

/// The page for what a person typed: the address when it is one, else a search for the words, as any browser does.
pub fn page_for(typed: &str) -> String {
    let s = typed.trim();
    // A port alone is of this computer.
    if s.strip_prefix(':').is_some_and(|p| p.starts_with(|c: char| c.is_ascii_digit())) {
        return page_for(&format!("localhost{s}"));
    }
    let scheme = ["http://", "https://", "about:", "file:", "data:"].iter().any(|p| s.to_ascii_lowercase().starts_with(p));
    let host = s.split(['/', '?', '#']).next().unwrap_or("");
    let port = host.rsplit_once(':').is_some_and(|(_, p)| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let named = host == "localhost" || host.starts_with('[') || port || host.trim_matches('.').contains('.');
    if s.is_empty() || scheme || (named && !s.contains(char::is_whitespace)) {
        return normalize_url(s);
    }
    let words: String = s.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    format!("https://www.google.com/search?q={words}")
}

/// Ports where debuggers listen (Chrome's and Node's): who reaches one runs code as the person.
const DEBUGGERS: [u16; 2] = [9222, 9229];

/// The address an agent may open: a page of this computer and nothing else. Stricter than [`normalize_url`], which lets `file:` and
/// `data:` through; credentials and backslashes are refused because engines read them differently from a person.
pub fn agent_address(input: &str) -> Result<String, String> {
    let url = normalize_url(input);
    let no = || Err(format!("refused address {input:?}: only http(s) pages of this computer (localhost, *.localhost, 127.0.0.1, [::1]), and not on a debugger's port (9222, 9229)"));
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://")) else { return no() };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if url.chars().any(|c| c.is_control() || c == ' ' || c == '\\') || authority.contains('@') {
        return no();
    }
    let (host, port) = match authority.strip_prefix("[::1]") {
        Some(after) => ("[::1]", after),
        None => authority.split_at(authority.find(':').unwrap_or(authority.len())),
    };
    let port_ok = port.is_empty() || port.strip_prefix(':').is_some_and(|p| p.parse::<u16>().is_ok_and(|p| !DEBUGGERS.contains(&p)));
    let local = matches!(host, "[::1]" | "localhost" | "127.0.0.1")
        || host.strip_suffix(".localhost").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.'));
    if local && port_ok { Ok(url) } else { no() }
}

#[cfg(test)]
mod tests {
    use super::normalize_url as n;

    #[test]
    fn an_agent_opens_only_this_computer() {
        use super::agent_address as a;
        for ok in ["localhost:3000", "http://LOCALHOST/a?b=1", "127.0.0.1:8080/x", "[::1]:5173", "https://app.localhost/", "http://localhost#@evil.com"] {
            assert!(a(ok).is_ok(), "{ok}");
        }
        for no in [
            "example.com", "http://localhost.evil.com", "http://127.0.0.1.evil.com", "http://evil.com/localhost", "http://localhost@evil.com",
            "http://evil.com@localhost", "http://evil.com\\@localhost", "http://127.1", "http://0.0.0.0", "http://[::2]", "http://[::1].evil.com",
            "http://localhost:80evil", "http://localhost:99999", "localhost:9222/json", "http://[::1]:9229", "127.0.0.1:09222", "http://.localhost", "http://local\thost", "http://%6cocalhost",
            "file:///etc/passwd", "data:text/html,x", "about:blank", "javascript:alert(1)", "ftp://localhost", "",
        ] {
            assert!(a(no).is_err(), "{no}");
        }
    }

    #[test]
    fn words_are_searched_and_addresses_are_opened() {
        use super::page_for as p;
        assert_eq!(p("link inválido"), "https://www.google.com/search?q=link%20inv%C3%A1lido");
        assert_eq!(p("rust"), "https://www.google.com/search?q=rust");
        assert_eq!(p("o que é a.b?"), "https://www.google.com/search?q=o%20que%20%C3%A9%20a%2Eb%3F");
        assert_eq!(p("example.com/a b"), "https://www.google.com/search?q=example%2Ecom%2Fa%20b");
        for (typed, page) in [("localhost", "http://localhost"), (":3000/a", "http://localhost:3000/a"), ("moe:3000/x", "https://moe:3000/x"), ("example.com", "https://example.com"), ("", "about:blank"), ("http://a b", "http://a b")] {
            assert_eq!(p(typed), page);
        }
    }

    #[test]
    fn normalizes() {
        assert_eq!(n("localhost:3000"), "http://localhost:3000");
        assert_eq!(n(" localhost:3000/a?b=1 "), "http://localhost:3000/a?b=1");
        assert_eq!(n("127.0.0.1:8080"), "http://127.0.0.1:8080");
        assert_eq!(n("[::1]:5173"), "http://[::1]:5173");
        assert_eq!(n("app.local"), "http://app.local");
        assert_eq!(n("example.com"), "https://example.com");
        assert_eq!(n("example.com:8443/x"), "https://example.com:8443/x");
        assert_eq!(n("http://example.com"), "http://example.com");
        assert_eq!(n("HTTPS://Example.com"), "HTTPS://Example.com");
        assert_eq!(n("about:blank"), "about:blank");
        assert_eq!(n(""), "about:blank");
        assert_eq!(n("file:///tmp/a.html"), "file:///tmp/a.html");
    }
}
