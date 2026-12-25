//! Which address a push to the phone may go to (moved from the current app by card MOE-1224: a client saves it too). The address is a secret:
//! no error here has it.

/// Why a topic URL is refused. Never carries the URL itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UrlError {
    #[error("the address is not an http(s) URL with a topic, like https://ntfy.sh/your-topic")]
    Shape,
    #[error("use https (plain http only for a self-hosted server on your own network)")]
    Insecure,
}

/// `https://host/topic`, or `http://` only for an explicit self-host address (loopback, private
/// network, `.local`, `.internal`).
pub fn valid_url(url: &str) -> Result<(), UrlError> {
    if url.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\\')) {
        return Err(UrlError::Shape);
    }
    let (https, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(r), _) => (true, r),
        (_, Some(r)) => (false, r),
        _ => return Err(UrlError::Shape),
    };
    let (host_port, path) = rest.split_once('/').ok_or(UrlError::Shape)?;
    let host = host_port.rsplit_once('@').map_or(host_port, |(_, h)| h);
    let host = host.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(host, |(h, _)| h);
    if host.is_empty() || path.trim_matches('/').is_empty() || path.contains(['?', '#']) {
        return Err(UrlError::Shape);
    }
    if !https && !self_hosted(host) {
        return Err(UrlError::Insecure);
    }
    Ok(())
}

fn self_hosted(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".local") || h.ends_with(".internal") {
        return true;
    }
    let o: Vec<u8> = h.split('.').filter_map(|p| p.parse().ok()).collect();
    h.split('.').count() == 4 && o.len() == 4 && (o[0] == 127 || o[0] == 10 || (o[0] == 192 && o[1] == 168) || (o[0] == 172 && (16..32).contains(&o[1])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_must_be_https_or_an_explicit_self_host() {
        for ok in ["https://ntfy.sh/a-long-random-topic", "https://ntfy.example.com:8443/t", "http://localhost:2586/t", "http://192.168.1.5/t", "http://10.0.0.2/t", "http://nas.local/t", "http://172.20.0.1/t"] {
            assert_eq!(valid_url(ok), Ok(()), "{ok}");
        }
        assert_eq!(valid_url("http://ntfy.sh/t"), Err(UrlError::Insecure));
        assert_eq!(valid_url("http://172.40.0.1/t"), Err(UrlError::Insecure));
        for bad in ["", "ntfy.sh/t", "https://ntfy.sh", "https://ntfy.sh/", "ftp://x/t", "https:///t", "https://ntfy.sh/a b", "https://ntfy.sh/t\"", "https://ntfy.sh/t?x=1"] {
            assert_eq!(valid_url(bad), Err(UrlError::Shape), "{bad}");
        }
        assert!(!UrlError::Shape.to_string().contains("http://x"));
    }
}
