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

/// Whose account this computer is in, as its server said the last time: what every client shows at the foot of the list (card MOE-1381).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Whose {
    pub name: String,
    /// The server of the account, as [`Central::address`] says it.
    pub at: String,
    /// The bytes of the photo, in base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
}

const WHOSE: &str = "account_whose";
/// As it was read or kept last. Not in the cache of the settings: with a photo it is longer than what stays there (`SETTING_MAX_LEN`), and it
/// was gone at the next refresh.
static KNOWN: std::sync::Mutex<Option<Option<Whose>>> = std::sync::Mutex::new(None);
/// Of the photo, in base64: the server takes 512 KB.
const PHOTO_MOST: usize = 700 * 1024;

impl Whose {
    pub fn now() -> Option<Self> {
        let mut known = KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if known.is_none() {
            // With no store yet it is asked again the next time.
            let kept = crate::store::read("whose account this computer is in", |db| db.setting(WHOSE));
            *known = kept.map(|v| serde_json::from_str(&v?).ok());
        }
        known.clone().flatten()
    }

    /// Whether it is another one than before. A photo that is no picture is left out: a client names it and asks for its bytes.
    pub fn keep(whose: Option<Self>) -> bool {
        let whose = whose.map(|mut w| {
            w.name = w.name.chars().filter(|c| !c.is_control()).take(60).collect();
            w.photo.take_if(|p| p.len() > PHOTO_MOST || Self::bytes(p).is_none());
            w
        });
        if whose == Self::now() {
            return false;
        }
        let kept = whose.as_ref().and_then(|w| serde_json::to_string(w).ok()).unwrap_or_default();
        crate::store::set_setting("keep whose account this computer is in", WHOSE, &kept);
        *KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(whose);
        true
    }

    fn bytes(photo: &str) -> Option<Vec<u8>> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.decode(photo).ok().filter(|b| moe_core::icon::is_image_bytes(b))
    }

    /// The photo and its SHA-256, which is what a client asks for it by.
    pub(crate) fn picture(&self) -> Option<(String, Vec<u8>)> {
        use sha2::{Digest as _, Sha256};
        let bytes = Self::bytes(self.photo.as_deref()?)?;
        Some((Sha256::digest(&bytes).iter().fold(String::new(), |s, b| s + &format!("{b:02x}")), bytes))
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
    use base64::Engine as _;

    use super::{Central, KNOWN, Whose};

    /// It was gone thirty seconds after it came: what is longer than a flag does not stay in the cache of the settings.
    #[test]
    fn whose_account_it_is_stays_known_with_a_photo_and_after_moe_starts_again() {
        let photo = [&[0xff, 0xd8, 0xff, 0xe0][..], &[7; 40_000]].concat();
        let ana = Whose { name: "Ana\n".into(), at: "https://moe.example.com".into(), photo: Some(base64::engine::general_purpose::STANDARD.encode(&photo)) };
        assert!(Whose::keep(Some(ana.clone())));
        assert!(!Whose::keep(Some(ana)), "nothing new");
        // As at the next start, once what was written is there.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let again = loop {
            *KNOWN.lock().unwrap() = None;
            match Whose::now() {
                None if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(10)),
                now => break now,
            }
        };
        let again = again.expect("it was not kept");
        assert_eq!((again.name.as_str(), again.picture().map(|(_, bytes)| bytes)), ("Ana", Some(photo)));
        assert!(Whose::keep(None) && Whose::now().is_none());
    }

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
