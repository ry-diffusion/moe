//! The secrets of remote access: device tokens and pairing codes (ADR 0049 section 7.5, ADR 0064).
//!
//! Every type here that holds a secret prints `<redacted>` for `Debug` and has no `Display`, so a `{:?}` or a `tracing` field cannot leak
//! it. The only ways to the value are [`Token::expose`] and [`PairingCode::expose`], called where the secret is shown to its owner
//! once (the pairing reply, the host console). The server keeps the SHA-256 of a token ([`TokenHash`]), never the token.


use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;

/// Bytes of entropy in a token (256 bits).
pub const TOKEN_BYTES: usize = 32;
/// Bytes of entropy in a pairing code (128 bits).
pub const CODE_BYTES: usize = 16;

/// `n` bytes from the operating system's random source.
pub fn random_bytes<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut out = [0u8; N];
    // getrandom, not /dev/urandom: Windows has no such file and pairing failed there.
    getrandom::fill(&mut out).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(out)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold(String::with_capacity(64), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Equality that does not stop at the first different byte. Lengths are not secret (every hash has one).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

/// A device token: 256 random bits as base64url. Never `Clone`d, never printed.
pub struct Token(String);

impl Token {
    pub fn generate() -> std::io::Result<Self> {
        Ok(Self(URL_SAFE_NO_PAD.encode(random_bytes::<TOKEN_BYTES>()?)))
    }

    /// A token as a client presents it. Only the shape is checked here (length and alphabet); whether it is a device's is [`crate::auth`]'s job.
    pub fn parse(s: &str) -> Option<Self> {
        let ok = s.len() == 43 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_');
        ok.then(|| Self(s.to_string()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn hash(&self) -> TokenHash {
        TokenHash(sha256_hex(self.0.as_bytes()))
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

/// The SHA-256 of a token or a pairing code, as lowercase hex: what the server stores.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenHash(String);

impl TokenHash {
    /// The hex the store holds.
    pub fn from_hex(hex: &str) -> Self {
        Self(hex.to_string())
    }

    pub fn as_hex(&self) -> &str {
        &self.0
    }

    pub fn matches(&self, stored_hex: &str) -> bool {
        ct_eq(self.0.as_bytes(), stored_hex.as_bytes())
    }
}

impl std::fmt::Debug for TokenHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TokenHash(<redacted>)")
    }
}

const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// A one-time pairing code: 128 random bits as 26 base32 characters, shown in groups (`ABCDE-FGHIJ-...`).
pub struct PairingCode(String);

impl PairingCode {
    pub fn generate() -> std::io::Result<Self> {
        let bytes = random_bytes::<CODE_BYTES>()?;
        let (mut out, mut acc, mut bits) = (String::new(), 0u32, 0u32);
        for b in bytes {
            acc = (acc << 8) | u32::from(b);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                out.push(char::from(B32[((acc >> bits) & 31) as usize]));
            }
        }
        if bits > 0 {
            out.push(char::from(B32[((acc << (5 - bits)) & 31) as usize]));
        }
        Ok(Self(out))
    }

    /// A code as a person types it: case, spaces and dashes do not matter.
    pub fn parse(s: &str) -> Option<Self> {
        let n: String = s.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
        (n.len() == 26 && n.bytes().all(|c| B32.contains(&c))).then_some(Self(n))
    }

    /// The code in groups of five, for the console.
    pub fn expose(&self) -> String {
        self.0.as_bytes().chunks(5).map(|c| std::str::from_utf8(c).unwrap_or("")).collect::<Vec<_>>().join("-")
    }

    pub fn hash(&self) -> TokenHash {
        TokenHash(sha256_hex(self.0.as_bytes()))
    }
}

impl std::fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairingCode(<redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_have_256_bits_and_differ() {
        let (a, b) = (Token::generate().unwrap(), Token::generate().unwrap());
        assert_ne!(a.expose(), b.expose());
        assert_eq!(URL_SAFE_NO_PAD.decode(a.expose()).unwrap().len(), 32);
        assert!(Token::parse(a.expose()).is_some());
        assert!(Token::parse("short").is_none() && Token::parse(&"a".repeat(44)).is_none() && Token::parse(&format!("{}!", &a.expose()[1..])).is_none());
    }

    #[test]
    fn codes_have_128_bits_and_parse_as_typed() {
        let c = PairingCode::generate().unwrap();
        let shown = c.expose();
        assert_eq!(shown.len(), 26 + 5, "26 characters in 6 groups: {}", shown.len());
        let typed = shown.to_lowercase().replace('-', " ");
        assert_eq!(PairingCode::parse(&typed).unwrap().hash(), c.hash());
        assert!(PairingCode::parse("ABC").is_none() && PairingCode::parse(&"1".repeat(26)).is_none());
    }

    #[test]
    fn secrets_never_print_their_value() {
        let t = Token::generate().unwrap();
        let c = PairingCode::generate().unwrap();
        for s in [format!("{t:?}"), format!("{:?}", t.hash()), format!("{c:?}"), format!("{:?}", c.hash()), format!("{t:#?}")] {
            assert!(s.contains("redacted"), "{s}");
            assert!(!s.contains(t.expose()) && !s.contains(&t.hash().as_hex()[..16]) && !s.contains(&c.expose()) && !s.contains(&c.hash().as_hex()[..16]), "{s}");
        }
    }

    #[test]
    fn ct_eq_is_equality() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd") && !ct_eq(b"abc", b"ab") && !ct_eq(b"", b"a"));
        assert!(TokenHash::from_hex("ab").matches("ab") && !TokenHash::from_hex("ab").matches("ac"));
    }
}
