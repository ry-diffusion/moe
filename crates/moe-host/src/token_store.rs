//! Where the native client keeps a device token (card #542, ADR 0049 section 7.5, ADR 0064, ADR 0091).
//!
//! A [`TokenStore`] asks its backends in order: the OS keychain first (Keychain on macOS, Secret Service on Linux, Credential Manager on
//! Windows, through the `keyring` crate), then a `0600` file in a `0700` directory when the keychain is not there (no D-Bus session, a
//! locked or denied store). Nothing here touches SQLite: the server keeps a token's SHA-256, the client keeps the token, and only here.
//!
//! Rules that are not obvious:
//! * **The token never leaves a [`Secret`]**: its `Debug` prints `<redacted>`, and no error in this module carries text from the OS or from
//!   the token, only a fixed phrase, so a log line or a screen cannot leak it.
//! * **The file backend is strict.** A directory or file that is readable by group or others, or a symlink where the file should be, is
//!   *refused* ([`StoreError::Permissions`]), not repaired: someone else may already have read it, and the user should hear about that.
//!   On Windows there are no mode bits; the directory is under the user's profile, whose ACL keeps other users out (ADR 0021).
//! * **One copy.** A token saved in one backend is removed from the others, so deleting it (revoke, unpair) leaves nothing behind.
//! * **Migration** ([`TokenStore::get_or_migrate`]): a token an older build left in a plain `0600` file (`devboxes/<host>.token`, card #605)
//!   is moved into the store on first read and the old file is deleted. If it cannot be moved the file is left as it was and the caller says
//!   "pair this device again" ([`Migration::PairAgain`]).

use std::fmt;
use std::path::{Path, PathBuf};

use crate::ws_client::Secret;

/// Why the store could not do something. Every text is fixed: no variant holds the token or what the OS said.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// This backend is not there (no keychain, no D-Bus session, locked, denied). The next backend is tried.
    #[error("the secret store is not available")]
    Unavailable,
    /// The fallback file or its directory is open to other users, or is a symlink. Nothing is read from it or written to it.
    #[error("the token file {} is open to other users; Moe will not use it", .0.display())]
    Permissions(PathBuf),
    #[error("the token file could not be read or written ({0:?})")]
    Io(std::io::ErrorKind),
    #[error("the secret store refused the token")]
    Failed,
}

/// One place a token can live. `get` of a missing token is `Ok(None)`; `delete` of a missing token is `Ok`.
pub trait Backend: Send + Sync + fmt::Debug {
    fn name(&self) -> &'static str;
    fn get(&self, account: &str) -> Result<Option<Secret>, StoreError>;
    fn set(&self, account: &str, secret: &Secret) -> Result<(), StoreError>;
    fn delete(&self, account: &str) -> Result<(), StoreError>;
}

/// The `0600` file fallback: one file per account under `dir` (named by the SHA-256 of the account, so the name says nothing).
#[derive(Debug, Clone)]
pub struct FileBackend {
    dir: PathBuf,
}

impl FileBackend {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn file(&self, account: &str) -> PathBuf {
        self.dir.join(format!("{}.token", &hex_sha256(account)[..32]))
    }
}

fn hex_sha256(text: &str) -> String {
    use sha2::{Digest as _, Sha256};
    use std::fmt::Write as _;
    Sha256::digest(text.as_bytes()).iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn io(e: &std::io::Error) -> StoreError {
    StoreError::Io(e.kind())
}

#[cfg(unix)]
mod private {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
    use std::path::Path;

    use super::{StoreError, io};

    /// True when group and others have no permission bits at all (the low six bits are zero).
    fn closed_to_others(mode: u32) -> bool {
        mode.trailing_zeros() >= 6
    }

    /// Creates the directory `0700`, or accepts an existing one only if it is a real directory closed to group and others.
    pub fn dir(dir: &Path, create: bool) -> Result<bool, StoreError> {
        match std::fs::symlink_metadata(dir) {
            Ok(m) => {
                if !m.is_dir() || !closed_to_others(m.mode()) {
                    return Err(StoreError::Permissions(dir.to_path_buf()));
                }
                Ok(true)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !create {
                    return Ok(false);
                }
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| io(&e))?;
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| io(&e))?;
                Ok(true)
            }
            Err(e) => Err(io(&e)),
        }
    }

    /// True when the file is a regular file closed to group and others.
    pub fn file_is_private(path: &Path) -> Result<bool, StoreError> {
        let m = std::fs::symlink_metadata(path).map_err(|e| io(&e))?;
        Ok(m.is_file() && closed_to_others(m.mode()))
    }

    pub fn create(path: &Path) -> Result<std::fs::File, StoreError> {
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(|e| io(&e))
    }
}

#[cfg(not(unix))]
mod private {
    use std::path::Path;

    use super::{StoreError, io};

    pub fn dir(dir: &Path, create: bool) -> Result<bool, StoreError> {
        if dir.is_dir() {
            return Ok(true);
        }
        if create {
            std::fs::create_dir_all(dir).map_err(|e| io(&e))?;
        }
        Ok(create)
    }

    /// No mode bits to check here, but a missing file is still `Io(NotFound)`, exactly as on unix.
    pub fn file_is_private(path: &Path) -> Result<bool, StoreError> {
        let m = std::fs::symlink_metadata(path).map_err(|e| io(&e))?;
        Ok(m.is_file())
    }

    pub fn create(path: &Path) -> Result<std::fs::File, StoreError> {
        std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| io(&e))
    }
}

impl Backend for FileBackend {
    fn name(&self) -> &'static str {
        "file"
    }

    fn get(&self, account: &str) -> Result<Option<Secret>, StoreError> {
        if !private::dir(&self.dir, false)? {
            return Ok(None);
        }
        let path = self.file(account);
        match private::file_is_private(&path) {
            Ok(true) => {}
            Ok(false) => return Err(StoreError::Permissions(path)),
            Err(StoreError::Io(std::io::ErrorKind::NotFound)) => return Ok(None),
            Err(e) => return Err(e),
        }
        let text = std::fs::read_to_string(&path).map_err(|e| io(&e))?;
        let text = text.trim();
        Ok((!text.is_empty()).then(|| Secret::new(text)))
    }

    fn set(&self, account: &str, secret: &Secret) -> Result<(), StoreError> {
        use std::io::Write as _;
        private::dir(&self.dir, true)?;
        let path = self.file(account);
        // An existing file that is open to others is refused, not overwritten: it may already have been read.
        match private::file_is_private(&path) {
            Ok(false) => return Err(StoreError::Permissions(path)),
            Ok(true) | Err(StoreError::Io(std::io::ErrorKind::NotFound)) => {}
            Err(e) => return Err(e),
        }
        let tmp = path.with_extension("token.tmp");
        let _ = std::fs::remove_file(&tmp);
        let mut f = private::create(&tmp)?;
        f.write_all(secret.expose().as_bytes()).map_err(|e| io(&e))?;
        f.sync_all().map_err(|e| io(&e))?;
        std::fs::rename(&tmp, &path).map_err(|e| io(&e))
    }

    fn delete(&self, account: &str) -> Result<(), StoreError> {
        match std::fs::remove_file(self.file(account)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io(&e)),
        }
    }
}

/// The OS keychain through the `keyring` crate. Never used by a test: they run on [`FileBackend`] in a temporary directory or a fake.
#[cfg(feature = "os-keyring")]
#[derive(Debug, Default, Clone, Copy)]
pub struct OsKeyring;

#[cfg(feature = "os-keyring")]
impl OsKeyring {
    const SERVICE: &'static str = "moe-device-token";

    fn entry(account: &str) -> Result<keyring::Entry, StoreError> {
        keyring::Entry::new(Self::SERVICE, account).map_err(|e| Self::map(&e))
    }

    /// Only the kind of the error is kept; the OS's own text is dropped.
    fn map(e: &keyring::Error) -> StoreError {
        use keyring::Error as E;
        tracing::debug!(kind = ?std::mem::discriminant(e), "the OS keychain did not answer");
        match e {
            E::NoStorageAccess(_) | E::NoDefaultStore | E::PlatformFailure(_) => StoreError::Unavailable,
            _ => StoreError::Failed,
        }
    }
}

#[cfg(feature = "os-keyring")]
impl Backend for OsKeyring {
    fn name(&self) -> &'static str {
        "keychain"
    }

    fn get(&self, account: &str) -> Result<Option<Secret>, StoreError> {
        match Self::entry(account)?.get_password() {
            Ok(p) => Ok(Some(Secret::new(p))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(Self::map(&e)),
        }
    }

    fn set(&self, account: &str, secret: &Secret) -> Result<(), StoreError> {
        Self::entry(account)?.set_password(secret.expose()).map_err(|e| Self::map(&e))
    }

    fn delete(&self, account: &str) -> Result<(), StoreError> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(Self::map(&e)),
        }
    }
}

/// What happened to a token an older build left in a plain file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Migration {
    /// There was no old file.
    NothingToMove,
    /// The token is now in the store and the old file is gone.
    Moved,
    /// The old file could not be moved (empty, unreadable, or the store refused it). The caller tells the user to pair again, in words
    /// ([`pair_again_key`]). A file that could not be read is left; one that held nothing is removed.
    PairAgain(StoreError),
}

/// The Fluent key of the message that asks for a new pairing (en and pt-BR in `moe-i18n`).
#[must_use]
pub const fn pair_again_key() -> &'static str {
    "token-pair-again"
}

/// The backends in order of preference.
#[derive(Debug)]
pub struct TokenStore {
    backends: Vec<Box<dyn Backend>>,
}

impl TokenStore {
    /// Backends in order: the first that works holds the token.
    pub fn new(backends: Vec<Box<dyn Backend>>) -> Self {
        Self { backends }
    }

    /// Only the `0600` file store under `dir`: what a test, or a machine with no keychain, uses.
    pub fn file_only(dir: impl Into<PathBuf>) -> Self {
        Self::new(vec![Box::new(FileBackend::new(dir))])
    }

    /// The OS keychain first, then the `0600` file under `<data_dir>/secrets`.
    #[cfg(feature = "os-keyring")]
    pub fn system(data_dir: &Path) -> Self {
        Self::new(vec![Box::new(OsKeyring), Box::new(FileBackend::new(data_dir.join("secrets")))])
    }

    /// Which backend holds the token now (for a one-line "saved in the Keychain" notice); `None` if none does.
    pub fn where_is(&self, account: &str) -> Option<&'static str> {
        self.backends.iter().find(|b| matches!(b.get(account), Ok(Some(_)))).map(|b| b.name())
    }

    pub fn get(&self, account: &str) -> Result<Option<Secret>, StoreError> {
        let mut answered = false;
        for b in &self.backends {
            match b.get(account) {
                Ok(Some(s)) => return Ok(Some(s)),
                Ok(None) => answered = true,
                Err(StoreError::Unavailable) => {}
                Err(e) => return Err(e),
            }
        }
        if answered || self.backends.is_empty() { Ok(None) } else { Err(StoreError::Unavailable) }
    }

    /// Saves in the first backend that works and removes the token from the others. Returns the name of the backend that holds it.
    pub fn set(&self, account: &str, secret: &Secret) -> Result<&'static str, StoreError> {
        for (n, b) in self.backends.iter().enumerate() {
            match b.set(account, secret) {
                Ok(()) => {
                    for other in self.backends.iter().enumerate().filter(|(i, _)| *i != n).map(|(_, o)| o) {
                        if let Err(e) = other.delete(account) {
                            tracing::warn!(backend = other.name(), error = %e, "a stale copy of a device token could not be removed");
                        }
                    }
                    tracing::info!(backend = b.name(), "a device token was saved");
                    return Ok(b.name());
                }
                Err(StoreError::Unavailable) => tracing::info!(backend = b.name(), "not available; trying the next secret store"),
                Err(e) => return Err(e),
            }
        }
        Err(StoreError::Unavailable)
    }

    /// Revoke and unpair: removes the token from every backend. A backend that is not there has nothing to remove. The first real
    /// failure is returned after every backend was tried.
    pub fn delete(&self, account: &str) -> Result<(), StoreError> {
        let mut first = None;
        for b in &self.backends {
            match b.delete(account) {
                Ok(()) | Err(StoreError::Unavailable) => {}
                Err(e) => {
                    tracing::warn!(backend = b.name(), error = %e, "a device token could not be deleted");
                    first.get_or_insert(e);
                }
            }
        }
        tracing::info!("a device token was deleted");
        first.map_or(Ok(()), Err)
    }

    /// Moves a token from the old plain file into the store, then deletes the file.
    pub fn migrate_file(&self, account: &str, old: &Path) -> Migration {
        let text = match std::fs::read_to_string(old) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Migration::NothingToMove,
            Err(e) => return Migration::PairAgain(io(&e)),
        };
        let text = text.trim();
        if text.is_empty() {
            let _ = std::fs::remove_file(old);
            return Migration::PairAgain(StoreError::Failed);
        }
        if let Err(e) = self.set(account, &Secret::new(text)) {
            return Migration::PairAgain(e);
        }
        match std::fs::remove_file(old) {
            Ok(()) => Migration::Moved,
            Err(e) => {
                // The new copy exists but the old one stays readable: undo, so there is one copy and the user is told.
                let _ = self.delete(account);
                Migration::PairAgain(io(&e))
            }
        }
    }

    /// The token for `account`, moving it from `old` first if that is where it still is.
    pub fn get_or_migrate(&self, account: &str, old: &Path) -> Result<(Option<Secret>, Migration), StoreError> {
        if let Some(s) = self.get(account)? {
            return Ok((Some(s), Migration::NothingToMove));
        }
        let m = self.migrate_file(account, old);
        let s = if m == Migration::Moved { self.get(account)? } else { None };
        Ok((s, m))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    const TOKEN: &str = "tok-5f3a9c1e7b2d4680aa11bb22cc33dd44ee55ff66";

    /// An in-memory backend, so no test touches the real Keychain. `up = false` plays a machine with no keychain.
    #[derive(Clone, Default)]
    struct Fake {
        up: bool,
        data: Arc<Mutex<std::collections::HashMap<String, String>>>,
    }

    /// Like the real backends, it holds the tokens but does not print them.
    impl fmt::Debug for Fake {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("Fake").field("up", &self.up).finish_non_exhaustive()
        }
    }

    impl Backend for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn get(&self, a: &str) -> Result<Option<Secret>, StoreError> {
            if !self.up {
                return Err(StoreError::Unavailable);
            }
            Ok(self.data.lock().unwrap().get(a).map(Secret::new))
        }
        fn set(&self, a: &str, s: &Secret) -> Result<(), StoreError> {
            if !self.up {
                return Err(StoreError::Unavailable);
            }
            self.data.lock().unwrap().insert(a.into(), s.expose().into());
            Ok(())
        }
        fn delete(&self, a: &str) -> Result<(), StoreError> {
            if !self.up {
                return Err(StoreError::Unavailable);
            }
            self.data.lock().unwrap().remove(a);
            Ok(())
        }
    }

    fn two(up: bool, dir: &Path) -> (TokenStore, Fake) {
        let fake = Fake { up, ..Fake::default() };
        (TokenStore::new(vec![Box::new(fake.clone()), Box::new(FileBackend::new(dir.join("secrets")))]), fake)
    }

    fn files(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir).into_iter().flatten().filter_map(|e| e.ok().map(|e| e.path())).collect()
    }

    #[test]
    fn a_token_goes_to_the_keychain_and_not_to_the_file() {
        let d = moe_tmp::TempPath::dir("tok-keychain");
        let (store, fake) = two(true, d.path());
        assert_eq!(store.set("box", &Secret::new(TOKEN)).unwrap(), "fake");
        assert_eq!(store.get("box").unwrap().unwrap().expose(), TOKEN);
        assert!(fake.data.lock().unwrap().contains_key("box"));
        assert!(files(&d.path().join("secrets")).is_empty(), "no file copy while the keychain works");
    }

    #[test]
    fn without_a_keychain_the_token_goes_to_a_file_and_comes_back() {
        let d = moe_tmp::TempPath::dir("tok-fallback");
        let (store, _) = two(false, d.path());
        assert_eq!(store.set("box", &Secret::new(TOKEN)).unwrap(), "file");
        assert_eq!(store.get("box").unwrap().unwrap().expose(), TOKEN);
        assert_eq!(store.get("other").unwrap(), None);
    }

    #[test]
    fn a_keychain_that_comes_back_takes_over_and_the_file_copy_goes() {
        let d = moe_tmp::TempPath::dir("tok-takeover");
        let (down, _) = two(false, d.path());
        down.set("box", &Secret::new(TOKEN)).unwrap();
        assert_eq!(files(&d.path().join("secrets")).len(), 1);
        let (up, _) = two(true, d.path());
        assert_eq!(up.get("box").unwrap().unwrap().expose(), TOKEN, "still found in the file");
        up.set("box", &Secret::new(TOKEN)).unwrap();
        assert!(files(&d.path().join("secrets")).is_empty(), "one copy only");
    }

    #[test]
    fn revoking_or_unpairing_deletes_every_copy() {
        let d = moe_tmp::TempPath::dir("tok-delete");
        let (store, fake) = two(true, d.path());
        store.set("box", &Secret::new(TOKEN)).unwrap();
        // a stale copy in the file too (an older run when the keychain was down)
        FileBackend::new(d.path().join("secrets")).set("box", &Secret::new(TOKEN)).unwrap();
        store.delete("box").unwrap();
        assert!(fake.data.lock().unwrap().is_empty());
        assert!(files(&d.path().join("secrets")).is_empty(), "no file left");
        assert_eq!(store.get("box").unwrap(), None);
        store.delete("box").unwrap();
    }

    #[test]
    fn a_missing_account_file_in_an_existing_secrets_dir_is_no_token() {
        let d = moe_tmp::TempPath::dir("tok-missing");
        let dir = d.path().join("secrets");
        let store = TokenStore::file_only(&dir);
        store.set("other", &Secret::new(TOKEN)).unwrap();
        assert!(dir.is_dir());
        assert_eq!(store.get("never-saved").unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_fallback_file_is_0600_in_a_0700_directory() {
        use std::os::unix::fs::PermissionsExt as _;
        let d = moe_tmp::TempPath::dir("tok-modes");
        let dir = d.path().join("secrets");
        TokenStore::file_only(&dir).set("box", &Secret::new(TOKEN)).unwrap();
        let file = files(&dir).pop().unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(!file.file_name().unwrap().to_string_lossy().contains("box"), "the name says nothing");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_or_directory_open_to_others_is_refused_not_repaired() {
        use std::os::unix::fs::PermissionsExt as _;
        let d = moe_tmp::TempPath::dir("tok-strict");
        let dir = d.path().join("secrets");
        let store = TokenStore::file_only(&dir);
        store.set("box", &Secret::new(TOKEN)).unwrap();
        let file = files(&dir).pop().unwrap();

        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(store.get("box").unwrap_err(), StoreError::Permissions(file.clone()));
        assert!(matches!(store.set("box", &Secret::new("new")), Err(StoreError::Permissions(_))), "not overwritten either");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o644, "not repaired");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(store.get("box"), Err(StoreError::Permissions(_))));
        assert!(matches!(store.set("box", &Secret::new("new")), Err(StoreError::Permissions(_))));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(store.get("box").unwrap().unwrap().expose(), TOKEN);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_in_place_of_the_token_file_is_refused() {
        let d = moe_tmp::TempPath::dir("tok-symlink");
        let dir = d.path().join("secrets");
        let store = TokenStore::file_only(&dir);
        store.set("box", &Secret::new(TOKEN)).unwrap();
        let file = files(&dir).pop().unwrap();
        let elsewhere = d.path().join("elsewhere");
        std::fs::rename(&file, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &file).unwrap();
        assert!(matches!(store.get("box"), Err(StoreError::Permissions(_))));
    }

    #[test]
    fn nothing_prints_the_token_not_debug_not_errors_not_the_store() {
        let d = moe_tmp::TempPath::dir("tok-debug");
        let (store, _) = two(true, d.path());
        let secret = Secret::new(TOKEN);
        store.set("box", &secret).unwrap();
        let mut shown = format!("{secret:?} {store:?} {:?}", store.get("box"));
        for e in [StoreError::Unavailable, StoreError::Permissions(d.path().into()), StoreError::Io(std::io::ErrorKind::NotFound), StoreError::Failed] {
            shown += &format!(" {e} {e:?}");
        }
        shown += &format!(" {:?} {:?}", Migration::PairAgain(StoreError::Failed), Migration::Moved);
        assert!(!shown.contains(TOKEN), "{shown}");
        assert!(shown.contains("<redacted>"));
    }

    #[test]
    fn an_old_token_file_moves_into_the_store_and_is_deleted() {
        let d = moe_tmp::TempPath::dir("tok-migrate");
        let old = d.path().join("devboxes").join("box.token");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, TOKEN).unwrap();
        let (store, fake) = two(true, d.path());
        let (got, m) = store.get_or_migrate("box", &old).unwrap();
        assert_eq!(m, Migration::Moved);
        assert_eq!(got.unwrap().expose(), TOKEN);
        assert!(!old.exists(), "the old file is gone");
        assert_eq!(fake.data.lock().unwrap().get("box").map(String::as_str), Some(TOKEN));
        // the next read finds it where it is now and has nothing to move
        let (again, m) = store.get_or_migrate("box", &old).unwrap();
        assert_eq!((again.unwrap().expose(), m), (TOKEN, Migration::NothingToMove));
    }

    #[test]
    fn an_old_token_that_cannot_be_moved_says_pair_again_and_stays_put() {
        let d = moe_tmp::TempPath::dir("tok-stuck");
        let old = d.path().join("box.token");
        std::fs::write(&old, TOKEN).unwrap();
        // no keychain, and the fallback directory is a plain file: nothing can take the token
        let blocker = d.path().join("blocker");
        std::fs::write(&blocker, "x").unwrap();
        let (store, _) = two(false, &blocker);
        let m = store.migrate_file("box", &old);
        assert!(matches!(m, Migration::PairAgain(_)), "{m:?}");
        assert!(old.exists(), "the old file is untouched");
        assert_eq!(pair_again_key(), "token-pair-again");
        // an old file with nothing in it is removed and also says pair again
        std::fs::write(&old, "  \n").unwrap();
        let (fresh, _) = two(true, d.path());
        assert_eq!(fresh.migrate_file("box", &old), Migration::PairAgain(StoreError::Failed));
        assert!(!old.exists());
    }

    #[test]
    fn no_old_file_and_no_token_is_just_none() {
        let d = moe_tmp::TempPath::dir("tok-none");
        let (store, _) = two(true, d.path());
        let (got, m) = store.get_or_migrate("box", &d.path().join("missing")).unwrap();
        assert!(got.is_none());
        assert_eq!(m, Migration::NothingToMove);
    }
}
