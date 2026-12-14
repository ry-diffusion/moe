//! Release signing (card #609), run by CI and by the maintainer, never by the daemon.
//!
//! ```text
//! release_sign keygen <secret-file>   new 32-byte seed (base64, mode 0600); prints the public key and its fingerprint
//! release_sign sign <file>            signs the file with the seed in $MOE_RELEASE_SIGNING_KEY; prints the signature (base64)
//! release_sign public                 prints the public key of $MOE_RELEASE_SIGNING_KEY
//! ```
//!
//! Run as `cargo run -p moe-daemon --example release_sign -- <args>`. The seed lives only in a CI secret (and the maintainer's own file);
//! the repository holds the public key only (`src/release.rs`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer as _, SigningKey};
use moe_daemon::release::fingerprint;

fn seed_from_env() -> SigningKey {
    let raw = std::env::var("MOE_RELEASE_SIGNING_KEY").expect("MOE_RELEASE_SIGNING_KEY is not set");
    let bytes: [u8; 32] = STANDARD
        .decode(raw.trim())
        .expect("the key is not base64")
        .try_into()
        .expect("the seed is not 32 bytes");
    SigningKey::from_bytes(&bytes)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["keygen", out] => {
            let seed = moe_daemon::secret::random_bytes::<32>().expect("random bytes");
            let key = SigningKey::from_bytes(&seed);
            let pk = key.verifying_key().to_bytes();
            {
                use std::io::Write as _;
                let mut opts = std::fs::OpenOptions::new();
                opts.write(true).create_new(true);
                // The private key is readable by its owner only; Windows has no mode, the profile's ACL applies.
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
                let mut f = opts.open(out).expect("create the key file (it must not exist)");
                writeln!(f, "{}", STANDARD.encode(seed)).expect("write the key");
            }
            println!(
                "public key:  {}\nfingerprint: {}",
                STANDARD.encode(pk),
                fingerprint(&pk)
            );
        }
        ["sign", file] => {
            let bytes = std::fs::read(file).expect("read the file");
            println!(
                "{}",
                STANDARD.encode(seed_from_env().sign(&bytes).to_bytes())
            );
        }
        ["public"] => {
            let pk = seed_from_env().verifying_key().to_bytes();
            println!(
                "public key:  {}\nfingerprint: {}",
                STANDARD.encode(pk),
                fingerprint(&pk)
            );
        }
        _ => {
            eprintln!("usage: release_sign keygen <secret-file> | sign <file> | public");
            std::process::exit(2);
        }
    }
}
