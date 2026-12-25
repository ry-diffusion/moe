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

#[cfg(test)]
mod tests {
    use super::normalize_url as n;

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
