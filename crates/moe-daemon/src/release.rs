//! The signed `moe-daemon` that CI publishes (ADR 0049 section 6 Packaging, card #609).
//!
//! A release carries, per platform, `moe-daemon-<target>`, `moe-daemon-<target>.sha256` and `moe-daemon-<target>.sig` (an Ed25519
//! signature over the binary's bytes, base64). The private key exists only in the CI secret `MOE_RELEASE_SIGNING_KEY`; this file holds the
//! public key and pins its fingerprint, so a swapped key constant is refused before it is used. The download uses the system `curl`
//! (https only); nothing is installed from here, [`crate::devbox::run`] verifies again before a byte leaves the machine.

use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, VerifyingKey};

use crate::devbox::{Artifact, Error};
use crate::secret::sha256_hex;

/// The release public key (Ed25519, base64). Rotating it is a reviewed change to this constant AND to [`KEY_FINGERPRINT`].
pub const PUBLIC_KEY: &str = "ZRlQlY5uL39Lz+RgaWWpd2rU9cjqQ+tGxNCI37u2y5M=";
/// SHA-256 of the raw public key bytes, pinned separately so the two constants must change together.
pub const KEY_FINGERPRINT: &str = "8658ccf29b78c94e8ca3542b5f39aead20d7a9958eba26a039b081ef769ea31b";
/// Where releases live.
pub const RELEASES: &str = "https://github.com/ry-diffusion/moe/releases";
/// The platform of the devbox setup today (ADR 0049: Linux x86-64; macOS arm64 is published too, for a Mac that hosts the daemon).
pub const LINUX_X86_64: &str = "moe-daemon-x86_64-linux";

pub fn fingerprint(public_key: &[u8]) -> String {
    sha256_hex(public_key)
}

/// The pinned key, or an error if the constant no longer matches its pinned fingerprint.
pub fn pinned_key() -> Result<VerifyingKey, Error> {
    let raw = STANDARD.decode(PUBLIC_KEY).map_err(|e| Error::Signature(format!("the pinned public key is not base64: {e}")))?;
    if fingerprint(&raw) != KEY_FINGERPRINT {
        return Err(Error::Signature("the public key does not match its pinned fingerprint".into()));
    }
    let raw: [u8; 32] = raw.try_into().map_err(|_| Error::Signature("the pinned public key is not 32 bytes".into()))?;
    VerifyingKey::from_bytes(&raw).map_err(|e| Error::Signature(format!("the pinned public key is invalid: {e}")))
}

/// Checks `signature_b64` (an Ed25519 signature) over `bytes`. Strict: malleable signatures are refused too.
pub fn verify(bytes: &[u8], signature_b64: &str, key: &VerifyingKey) -> Result<(), Error> {
    let raw = STANDARD.decode(signature_b64.trim()).map_err(|_| Error::Signature("the signature is not base64".into()))?;
    let sig = Signature::from_slice(&raw).map_err(|_| Error::Signature("the signature has the wrong length".into()))?;
    key.verify_strict(bytes, &sig).map_err(|_| Error::Signature("the signature does not match the binary".into()))
}

/// `tag` is `v2026.12.1.0` or `None` for the latest release.
pub fn asset_url(tag: Option<&str>, file: &str) -> String {
    match tag {
        Some(t) => format!("{RELEASES}/download/{t}/{file}"),
        None => format!("{RELEASES}/latest/download/{file}"),
    }
}

fn fetch(curl: &Path, url: &str, to: &Path) -> Result<(), Error> {
    let out = Command::new(curl)
        .args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--max-filesize", "200000000", "--output"])
        .arg(to)
        .args(["--", url])
        .output()
        .map_err(|e| Error::Download(format!("could not run curl: {e}")))?;
    if out.status.success() { Ok(()) } else { Err(Error::Download(format!("{url}: {}", String::from_utf8_lossy(&out.stderr).trim()))) }
}

/// Downloads the binary, its hash and its signature into `dir` (an empty directory the caller owns) and verifies both against the pinned key.
/// Any failure is an error and no file is trusted; the caller points the user at the local-build fallback.
pub fn download(curl: &Path, tag: Option<&str>, asset: &str, dir: &Path, key: &VerifyingKey) -> Result<Artifact, Error> {
    let bin: PathBuf = dir.join(asset);
    fetch(curl, &asset_url(tag, asset), &bin)?;
    let sha_file = dir.join(format!("{asset}.sha256"));
    let sig_file = dir.join(format!("{asset}.sig"));
    fetch(curl, &asset_url(tag, &format!("{asset}.sha256")), &sha_file)?;
    fetch(curl, &asset_url(tag, &format!("{asset}.sig")), &sig_file)?;
    let read = |p: &Path| std::fs::read_to_string(p).map_err(|e| Error::Io(format!("read {}: {e}", p.display())));
    let sha256 = read(&sha_file)?.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    let signature = read(&sig_file)?.trim().to_string();
    let bytes = std::fs::read(&bin).map_err(|e| Error::Io(format!("read {}: {e}", bin.display())))?;
    let actual = sha256_hex(&bytes);
    if actual != sha256 {
        return Err(Error::ArtifactHash { expected: sha256, actual });
    }
    verify(&bytes, &signature, key)?;
    Ok(Artifact { path: bin, sha256, signature: Some(signature) })
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::{Signer as _, SigningKey};

    use super::*;

    #[test]
    fn the_committed_key_matches_its_pinned_fingerprint() {
        pinned_key().expect("PUBLIC_KEY and KEY_FINGERPRINT must change together");
    }

    #[test]
    fn a_good_signature_passes_and_a_tampered_binary_or_signature_fails() {
        let sk = SigningKey::from_bytes(&[7; 32]);
        let key = sk.verifying_key();
        let sig = STANDARD.encode(sk.sign(b"binary").to_bytes());
        verify(b"binary", &sig, &key).unwrap();
        assert!(verify(b"binary!", &sig, &key).is_err());
        assert!(verify(b"binary", "AAAA", &key).is_err());
        let other = SigningKey::from_bytes(&[8; 32]).verifying_key();
        assert!(verify(b"binary", &sig, &other).is_err());
    }
}
