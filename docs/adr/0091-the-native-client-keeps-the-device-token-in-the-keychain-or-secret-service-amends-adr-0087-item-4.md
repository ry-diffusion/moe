# The native client keeps the device token in the Keychain or Secret Service, with a strict 0600 file as fallback (amends ADR 0087 item 4)

Status: accepted
Date: 2026-12-15
Card: #542

## Context

ADR 0049 section 7.5 says the native client keeps its token in its own Keychain / Secret Service entry; ADR 0087 item 4 left that to the install cards and kept the token in memory only. Card #605 (add a devbox) then had to keep the token somewhere and wrote a plain `0600` file, `devboxes/<host>.token`, with a note that #542 would replace it. The user approved the move on 2026-12-15, knowing a device that cannot be migrated has to pair again and that the first use may show a Keychain prompt. The server side does not change: it keeps the SHA-256 of a token in SQLite, never the token.

## Decision

1. `moe_host::token_store::TokenStore` keeps a device token per account (the address or devbox host). Backends in order: the OS keychain through the `keyring` crate (Keychain on macOS, Secret Service over D-Bus on Linux, Credential Manager on Windows), then a file under `<data dir>/secrets`. The keychain backend is behind the `os-keyring` feature, which the shell and `moe-daemon` turn on; the daemon-only core does not link it.
2. The file fallback is strict: the directory must be `0700` and the file `0600`, not a symlink. Anything looser is refused with an error, not repaired, because someone else may already have read it. On Windows there are no mode bits; the directory is under the user's profile, whose ACL keeps other users out (ADR 0021), and the Credential Manager is the first choice there anyway.
3. A token lives in one backend: saving removes it from the others. Delete removes it from all of them.
4. The token is a `Secret` everywhere (`Debug` prints `<redacted>`, no `Display`). No error of the store carries OS text or the token; the connection screen and the logs say where it was kept and nothing else. Tests cover SQLite files, `Debug` of every type involved and a TRACE log.
5. The connection screen saves the typed token only after the host accepted it; an empty token field reuses the saved one; a refused token (revoked, expired, unknown) and "Forget this device" delete it, and the screen asks to pair again (en and pt-BR). `moe-daemon devbox forget <host>` does the same for a devbox. Revoking on the host does not reach this machine by itself: the next connection is refused and the local copy is deleted then.
6. Migration: a token in the plain `devboxes/<host>.token` file is moved into the store the first time it is read, and the file is deleted. If it cannot be moved, the file stays and the user is told to pair again. There was never a client token in SQLite, so there is nothing to migrate from there.

## Options considered

Own FFI to the Keychain and libsecret: rejected, `keyring` is mature and has no `unsafe` for us. A master-password-encrypted file: rejected, the user would type a second secret. Encrypting the fallback file with a key kept next to it: rejected, it adds nothing over the `0600` mode. Chmod a loose file back to `0600`: rejected, the secret may already have leaked.

## Consequences

Easier: unpairing is one deletion and leaves no copy; a stolen backup of the data directory has no token when the keychain works. Harder: the first read on macOS may show a Keychain prompt; on a Linux box with no Secret Service the fallback file is only as safe as the user's account; `moe-daemon` links `zbus` on Linux through `keyring`. Devices paired before this card keep working: their token file is moved on first use, or the user pairs again.
