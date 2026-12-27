//! The central server of the person's account (card MOE-1378, `central/`): what its address is, and the way to it. It is the only thing Moe
//! reaches over HTTPS itself; everything else goes through `ssh` or stays on this computer.

use std::io::{Error, ErrorKind, Result};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crate::local::Stream;

/// `https://host`, with nothing after it. A plain `http` is only for one on this same computer, which is how it is tested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Central {
    secure: bool,
    host: String,
}

impl Central {
    pub fn parse(address: &str) -> Option<Self> {
        let address = address.trim().trim_end_matches('/');
        let (secure, host) = match address.split_once("://") {
            Some(("https", host)) => (true, host),
            Some(("http", host)) => (false, host),
            _ => return None,
        };
        let (name, port) = host.split_once(':').map_or((host, None), |(n, p)| (n, Some(p)));
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
        let good = !name.is_empty() && name.chars().all(plain) && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|p| p > 0));
        let near = matches!(name, "localhost" | "127.0.0.1");
        (good && (secure || near)).then(|| Self { secure, host: host.to_ascii_lowercase() })
    }

    /// As it is kept, and as the person reads it.
    pub fn address(&self) -> String {
        format!("{}://{}", if self.secure { "https" } else { "http" }, self.host)
    }

    pub fn socket(&self, path: &str) -> String {
        format!("{}://{}{path}", if self.secure { "wss" } else { "ws" }, self.host)
    }

    /// A connection to it, whose certificate is good for its name. Each address of the name is tried, all of them within `within`.
    pub fn connect(&self, within: Duration) -> Result<Stream> {
        let end = Instant::now() + within;
        let (name, port) = self.host.split_once(':').map_or((self.host.as_str(), if self.secure { 443 } else { 80 }), |(n, p)| (n, p.parse().unwrap_or(443)));
        let mut last = Error::new(ErrorKind::NotFound, "that name has no address");
        for addr in (name, port).to_socket_addrs()? {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match TcpStream::connect_timeout(&addr, left) {
                Ok(tcp) => return self.over(name, tcp, left),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn over(&self, name: &str, tcp: TcpStream, within: Duration) -> Result<Stream> {
        tcp.set_nodelay(true)?;
        tcp.set_read_timeout(Some(within))?;
        tcp.set_write_timeout(Some(within))?;
        if !self.secure {
            return Ok(Stream::Tcp(tcp));
        }
        let name = rustls::pki_types::ServerName::try_from(name.to_owned()).map_err(|e| Error::new(ErrorKind::InvalidInput, e))?;
        let mut tls = rustls::StreamOwned::new(rustls::ClientConnection::new(TRUST.clone(), name).map_err(Error::other)?, tcp);
        // Now, while a wrong certificate can still be said as what it is.
        while tls.conn.is_handshaking() {
            tls.conn.complete_io(&mut tls.sock)?;
        }
        Ok(Stream::Tls(Box::new(tls)))
    }
}

static TRUST: LazyLock<Arc<rustls::ClientConfig>> = LazyLock::new(|| {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    // Said to be old for having no post-quantum keys yet. The other one is built with CMake, which the machine that makes the Mac's app has not.
    #[allow(deprecated)]
    let ring = Arc::new(rustls::crypto::ring::default_provider());
    #[allow(clippy::expect_used)]
    let versions = rustls::ClientConfig::builder_with_provider(ring).with_safe_default_protocol_versions().expect("ring has the versions rustls asks for");
    Arc::new(versions.with_root_certificates(roots).with_no_client_auth())
});

#[cfg(test)]
mod tests {
    use super::Central;

    #[test]
    fn an_address_is_https_and_a_host_and_nothing_after_it() {
        let said = |a: &str| Central::parse(a).map(|c| (c.address(), c.socket("/v1/link")));
        assert_eq!(said(" https://Moe.example.com/ "), Some(("https://moe.example.com".into(), "wss://moe.example.com/v1/link".into())));
        assert_eq!(said("http://localhost:8787"), Some(("http://localhost:8787".into(), "ws://localhost:8787/v1/link".into())));
        for bad in ["", "moe.example.com", "http://moe.example.com", "http://localhost.evil.example", "https://", "https://a/b", "https://a?b", "https://user@a", "https://a:0", "https://a:x", "https://a b", "ssh://a", "https://a\r\nX: y"] {
            assert_eq!(said(bad), None, "{bad:?}");
        }
    }
}
