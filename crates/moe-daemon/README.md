# moe-daemon

Moe's headless daemon (ADR 0049, ADR 0062). Run `moe-daemon --help` for the commands.

## Where the binary comes from

**CI builds it.** Pushing a `v*` tag runs `.github/workflows/release.yml`: native runners (Linux x86-64 on `ubuntu-latest`, macOS arm64 on
`macos-latest`, no cross build) produce, per platform, three files on the GitHub release:

| file | what |
| --- | --- |
| `moe-daemon-x86_64-linux`, `moe-daemon-aarch64-macos` | the binary |
| `<binary>.sha256` | its SHA-256 (`sha256sum` format) |
| `<binary>.sig` | an Ed25519 signature over the binary's bytes, base64 |

A tag with a `-` (for example `v2026.12.1.0-rc1`) is published as a pre-release: use one to dry-run a release before cutting a real one.

`moe-daemon devbox add <ssh-host>` downloads the Linux release (`--version <tag>` for a specific one, otherwise the latest), checks the
SHA-256, then checks the signature against the public key compiled into the daemon (`src/release.rs`, fingerprint pinned), and only then
sends it over your own `ssh`. A wrong hash or signature stops the flow before the first ssh command, and the devbox checks the hash again
after the upload.

### Verify a release by hand

```sh
sha256sum -c moe-daemon-x86_64-linux.sha256
# the public key is the PUBLIC_KEY constant in crates/moe-daemon/src/release.rs; its SHA-256 (over the raw 32 bytes) is KEY_FINGERPRINT
# the signature is raw Ed25519 over the file: with OpenSSL 3, after wrapping the key as PEM,
openssl pkeyutl -verify -pubin -inkey moe-release.pub.pem -rawin -in moe-daemon-x86_64-linux -sigfile <(base64 -d moe-daemon-x86_64-linux.sig)
```

### The signing key

The private seed exists only in the repository secret `MOE_RELEASE_SIGNING_KEY` (and the maintainer's own offline copy); the repo is public
and holds the public key only. Make a key pair with
`cargo run -p moe-daemon --example release_sign -- keygen <file>`, set the secret from that file, and change `PUBLIC_KEY` **and**
`KEY_FINGERPRINT` in `src/release.rs` together (a test fails if they disagree). The release job refuses to publish if the secret is not
the pinned key.

## Fallback: build it yourself

When the download or the verification fails (no network, no release yet, an odd architecture), build the binary and give it to the flow:

```sh
# on a Mac, a Linux x86-64 build needs zig (brew install zig) and the target:
rustup target add x86_64-unknown-linux-gnu
# build with the C compiler of scripts/zig-cc-linux-x86_64.sh (see scripts/check-linux.sh), or build on any Linux x86-64 box:
cargo build --release -p moe-daemon --target x86_64-unknown-linux-gnu
shasum -a 256 target/x86_64-unknown-linux-gnu/release/moe-daemon
moe-daemon devbox add <ssh-host> --binary target/x86_64-unknown-linux-gnu/release/moe-daemon --sha256 <the hash above>
```

A local build carries no signature: its origin is your own machine, and the flow still checks the hash locally and on the devbox.
