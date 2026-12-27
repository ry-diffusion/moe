//! Who may talk to the daemon (ADR 0049 section 7, amended by ADR 0064, card #489): pairing, device tokens, rate limits, revoke, audit.
//!
//! [`Auth`] is the one object the network layer asks. It owns the device store (SQLite, token hashes only), the limiters, the live
//! connections (so a revoke can close them) and the audit log. Time comes from an injected [`Clock`], so tests move it by hand.
//!
//! Order of work in [`Auth::authenticate`]: the address's block is looked at first (a blocked source costs a map lookup), then the token is
//! hashed and compared in constant time against every device (no early exit), then the device's idle expiry and connection cap.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use moe_db::{AuditRow, Db, DeviceRow};

use crate::audit::{AuditEntry, AuditFile, AuditResult};
use crate::limits::{Blocked, Bucket, Limiter, Penalty};
use crate::policy::Scope;
use crate::secret::{PairingCode, Token, TokenHash};

/// Milliseconds since the epoch.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| u64::try_from(moe_db::now()).unwrap_or(0) * 1000)
}

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug)]
pub struct AuthConfig {
    /// A device unused for this long is deleted at its next try (default 30 days).
    pub idle_ms: u64,
    pub max_connections_per_device: usize,
    /// Pairing attempts per address per minute before the back-off starts, and wrong codes from anywhere that a code outlives.
    pub pair_attempts: usize,
    /// Failed authentications per address per minute before the block.
    pub auth_failures: usize,
    pub block_ms: u64,
    pub code_ttl_ms: u64,
    pub command_burst: u64,
    pub commands_per_sec: u64,
    /// Stream frames and stream credits per device (a bulk stream is many frames, so this is far above the command rate).
    pub stream_burst: u64,
    pub stream_frames_per_sec: u64,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self { idle_ms: 30 * DAY, max_connections_per_device: 4, pair_attempts: 5, auth_failures: 10, block_ms: 15 * MINUTE, code_ttl_ms: 2 * MINUTE, command_burst: 60, commands_per_sec: 20, stream_burst: 256, stream_frames_per_sec: 1000 }
    }
}

/// Who did something that is audited.
#[derive(Clone, Debug)]
pub enum Actor {
    /// The person at the host's shell (`moe-daemon grant`, `revoke`, `pair`).
    Host,
    Device { id: String, name: String, addr: IpAddr },
    /// The person, through an app on the local channel (ADR 0139).
    Local,
}

impl Actor {
    pub(crate) fn stamp(&self, e: &mut AuditEntry) {
        match self {
            Actor::Host => e.device_name = Some("host".into()),
            Actor::Local => e.device_name = Some("local app".into()),
            Actor::Device { id, name, addr } => {
                e.device_id = Some(id.clone());
                e.device_name = Some(name.clone());
                e.addr = Some(addr.to_string());
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum AuthError {
    /// The address is blocked for this many more milliseconds (HTTP 429).
    Blocked(u64),
    /// No credentials, or not a device's (HTTP 401). The caller is told nothing more.
    Invalid,
    /// The device was idle too long and is gone (HTTP 401).
    Expired,
    /// The device has its connections open already (HTTP 429).
    TooManyConnections,
    Internal,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PairError {
    Blocked(u64),
    /// Wrong, expired or already used: the device is told no more than that.
    Refused,
    BadName,
    Internal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdminError {
    NotFound,
    Ambiguous,
    SelfGrant,
    BadScope,
    Internal,
}

struct PendingCode {
    hash: TokenHash,
    scope: Scope,
    expires_at: u64,
    used: bool,
    /// How many wrong codes, from anywhere, this one still outlives. An address says nothing here: behind a tunnel all of them are the same.
    tries: usize,
}

#[derive(Default)]
struct Live {
    /// Connections open per device, each with the flag that tells it to close.
    by_device: HashMap<String, Vec<Arc<AtomicBool>>>,
}

struct Inner {
    pair: Limiter<IpAddr>,
    fails: Limiter<IpAddr>,
    buckets: HashMap<String, Bucket>,
    stream_buckets: HashMap<String, Bucket>,
    codes: Vec<PendingCode>,
    live: Live,
}

/// A paired device as the host shows it. The token hash is not part of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub scope: Scope,
    pub created_at: i64,
    pub last_seen: i64,
    pub last_addr: Option<String>,
}

/// The setting with the ids of the devices that are Moes, each with what it runs on, as a JSON object.
const MOES: &str = "daemon.moes";

fn view(d: &DeviceRow) -> DeviceView {
    DeviceView { id: d.id.clone(), name: d.name.clone(), scope: Scope::parse(&d.scope).unwrap_or(Scope::Read), created_at: d.created_at, last_seen: d.last_seen, last_addr: d.last_addr.clone() }
}

pub struct Auth {
    store: Mutex<Db>,
    clock: Clock,
    cfg: AuthConfig,
    inner: Mutex<Inner>,
    file: AuditFile,
    /// The last device paired in this process, for the `pair` command waiting on its code.
    paired: (Mutex<Option<DeviceView>>, Condvar),
}

/// What pairing gives the new device. The token is shown once and is not stored.
pub struct Paired {
    pub device_id: String,
    pub token: Token,
    pub scope: Scope,
}

impl Auth {
    pub fn new(db: Db, clock: Clock, cfg: AuthConfig, audit_file: Option<std::path::PathBuf>) -> Arc<Self> {
        let inner = Inner {
            pair: Limiter::new(cfg.pair_attempts, MINUTE, Penalty::Backoff { base: MINUTE, cap: 60 * MINUTE }),
            fails: Limiter::new(cfg.auth_failures, MINUTE, Penalty::Fixed(cfg.block_ms)),
            buckets: HashMap::new(),
            stream_buckets: HashMap::new(),
            codes: Vec::new(),
            live: Live::default(),
        };
        Arc::new(Self { store: Mutex::new(db), clock, cfg, inner: Mutex::new(inner), file: AuditFile::new(audit_file), paired: (Mutex::new(None), Condvar::new()) })
    }

    pub fn config(&self) -> &AuthConfig {
        &self.cfg
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    fn db(&self) -> MutexGuard<'_, Db> {
        self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    // ---- audit -------------------------------------------------------------------------------

    /// Appends one line to the table and the file. A failure to write is logged and does not stop the request: the line that could not be
    /// written is the loudest thing the log can say.
    pub fn audit(&self, e: AuditEntry) {
        let row = AuditRow { id: 0, at: i64::try_from(self.now() / 1000).unwrap_or(0), device_id: e.device_id, device_name: e.device_name, addr: e.addr, kind: e.kind, target: e.target, result: e.result.as_str().into(), digest: e.digest };
        let stored = self.db().append_audit(&row);
        match stored {
            Ok(id) => self.file.append(&AuditRow { id, ..row }),
            Err(e) => {
                tracing::error!(error = %e, "audit_log write failed");
                self.file.append(&row);
            }
        }
    }

    pub fn audit_lines(&self, limit: usize) -> Vec<AuditRow> {
        self.db().audit(limit).unwrap_or_default()
    }

    // ---- devices -----------------------------------------------------------------------------

    pub fn devices(&self) -> Vec<DeviceView> {
        self.db().devices().map_or_default(|d| d.iter().map(view).collect())
    }

    /// The devices that were on the line to be opened through this one (ADR 0192): the Moes of other computers. The last one seen comes first.
    pub(crate) fn moes(&self) -> Vec<(DeviceView, Option<String>)> {
        let mut kinds = self.moe_kinds();
        let mut all: Vec<_> = self.devices().into_iter().filter_map(|d| Some((kinds.remove(&d.id)?, d))).map(|(kind, d)| (d, kind)).collect();
        all.sort_by_key(|(d, _)| std::cmp::Reverse(d.last_seen));
        all
    }

    /// `kind`: what it runs on, which one from before MOE-1368 does not say.
    pub(crate) fn is_a_moe(&self, id: &str, kind: Option<&str>) {
        let mut kinds = self.moe_kinds();
        let kind = kind.map(String::from);
        if kinds.get(id) == Some(&kind) {
            return;
        }
        // The ones that were taken off are not kept.
        let known = self.devices();
        kinds.retain(|i, _| known.iter().any(|d| d.id == *i));
        kinds.insert(id.into(), kind);
        if let Err(e) = self.db().set_setting(MOES, &serde_json::json!(kinds).to_string()) {
            tracing::warn!(error = %e, "a computer will not be listed when it is away");
        }
    }

    fn moe_kinds(&self) -> BTreeMap<String, Option<String>> {
        let kept = self.db().setting(MOES).ok().flatten().unwrap_or_default();
        // v2026.12.246 kept a list of ids.
        let of_ids = || serde_json::from_str::<Vec<String>>(&kept).ok().map(|ids| ids.into_iter().map(|id| (id, None)).collect());
        serde_json::from_str(&kept).ok().or_else(of_ids).unwrap_or_default()
    }

    pub fn device_count(&self) -> usize {
        self.db().devices().map_or(0, |d| d.len())
    }

    /// A device by id, by id prefix or by name, when exactly one fits.
    pub fn resolve(&self, reference: &str) -> Result<DeviceView, AdminError> {
        let all = self.db().devices().map_err(|_| AdminError::Internal)?;
        let exact: Vec<_> = all.iter().filter(|d| d.id == reference).collect();
        let found: Vec<_> = if exact.is_empty() { all.iter().filter(|d| d.name == reference || (reference.len() >= 4 && d.id.starts_with(reference))).collect() } else { exact };
        match found.as_slice() {
            [] => Err(AdminError::NotFound),
            [one] => Ok(view(one)),
            _ => Err(AdminError::Ambiguous),
        }
    }

    // ---- pairing -----------------------------------------------------------------------------

    /// A new one-time code for the host's console. It lives [`AuthConfig::code_ttl_ms`] and works once.
    pub fn issue_code(&self, scope: Scope) -> Result<(PairingCode, u64), AdminError> {
        let code = PairingCode::generate().map_err(|_| AdminError::Internal)?;
        let expires_at = self.now() + self.cfg.code_ttl_ms;
        {
            let now = self.now();
            let mut inner = self.inner();
            inner.codes.retain(|c| c.expires_at > now);
            inner.codes.push(PendingCode { hash: code.hash(), scope, expires_at, used: false, tries: self.cfg.pair_attempts });
        }
        let mut e = AuditEntry::new("pair_code_issued", AuditResult::Ok);
        Actor::Host.stamp(&mut e);
        e.target = Some(format!("scope:{}", scope.as_str()));
        self.audit(e);
        Ok((code, expires_at))
    }

    /// Completes a pairing: checks the address's attempts, then the code, and mints the device's token.
    pub fn pair(&self, addr: IpAddr, code: &str, name: &str) -> Result<Paired, PairError> {
        let now = self.now();
        let mut entry = AuditEntry::new("pair", AuditResult::BadAuth);
        entry.addr = Some(addr.to_string());
        {
            let mut inner = self.inner();
            if let Err(Blocked(ms)) = inner.pair.check(&addr, now) {
                drop(inner);
                entry.result = AuditResult::RateLimited;
                self.audit(entry);
                return Err(PairError::Blocked(ms));
            }
            inner.pair.hit(&addr, now);
            if let Err(Blocked(ms)) = inner.pair.check(&addr, now) {
                // This was the attempt that used the last of them: the host is told, the device is not slowed down yet.
                tracing::warn!(%addr, wait_ms = ms, "pairing attempts from this address used up; further ones wait");
            }
        }
        let Some(parsed) = PairingCode::parse(code) else {
            entry.target = Some("malformed".into());
            self.audit(entry);
            return Err(PairError::Refused);
        };
        let hash = parsed.hash();
        let taken = {
            let mut inner = self.inner();
            // Every pending code is compared, none is skipped: the time does not say which one was close.
            let mut found = None;
            for (i, c) in inner.codes.iter().enumerate() {
                if c.hash.matches(hash.as_hex()) {
                    found = Some(i);
                }
            }
            match found {
                None => {
                    for c in &mut inner.codes {
                        c.tries = c.tries.saturating_sub(1);
                        c.used |= c.tries == 0;
                    }
                    Err("unknown_code")
                }
                Some(i) => {
                    let c = &mut inner.codes[i];
                    if c.used {
                        Err("code_reused")
                    } else if c.expires_at <= now {
                        c.used = true;
                        Err("code_expired")
                    } else {
                        c.used = true;
                        Ok(c.scope)
                    }
                }
            }
        };
        let scope = match taken {
            Ok(s) => s,
            Err(why) => {
                entry.target = Some(why.into());
                self.audit(entry);
                return Err(PairError::Refused);
            }
        };
        let name = clean_name(name).ok_or(PairError::BadName)?;
        let (Ok(token), Ok(id)) = (Token::generate(), crate::secret::random_bytes::<8>()) else { return Err(PairError::Internal) };
        let device_id = id.iter().fold(String::from("d-"), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        });
        let at = i64::try_from(now / 1000).unwrap_or(0);
        let row = DeviceRow { id: device_id.clone(), name: name.clone(), token_hash: token.hash().as_hex().into(), scope: scope.as_str().into(), created_at: at, last_seen: at, last_addr: Some(addr.to_string()) };
        if let Err(e) = self.db().add_device(&row) {
            tracing::error!(error = %e, "could not store the new device");
            return Err(PairError::Internal);
        }
        entry.result = AuditResult::Ok;
        entry.device_id = Some(device_id.clone());
        entry.device_name = Some(name);
        entry.target = Some(format!("scope:{}", scope.as_str()));
        self.audit(entry);
        *self.paired.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = self.resolve(&device_id).ok();
        self.paired.1.notify_all();
        Ok(Paired { device_id, token, scope })
    }

    /// Whether pairing attempts from `addr` are blocked right now, and for how long: asked at the upgrade, before anything else.
    pub fn pair_blocked(&self, addr: IpAddr) -> Option<u64> {
        let now = self.now();
        self.inner().pair.check(&addr, now).err().map(|Blocked(ms)| ms)
    }

    /// Waits until a device pairs in this process, or `timeout` passes. Returns the device, or `None` on the timeout.
    pub fn wait_paired(&self, timeout: Duration) -> Option<DeviceView> {
        let guard = self.paired.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (guard, _) = self.paired.1.wait_timeout_while(guard, timeout, |p| p.is_none()).unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.clone()
    }

    // ---- authentication ----------------------------------------------------------------------

    /// Checks the `Authorization` header of an upgrade request. A session comes back only for a device's own token.
    pub fn authenticate(self: &Arc<Self>, addr: IpAddr, authorization: Option<&str>) -> Result<Session, AuthError> {
        let now = self.now();
        // 1. Throttling comes first: a blocked address is refused before any hash or comparison.
        if let Err(Blocked(ms)) = self.inner().fails.check(&addr, now) {
            let mut e = AuditEntry::new("auth", AuditResult::RateLimited);
            e.addr = Some(addr.to_string());
            self.audit(e);
            return Err(AuthError::Blocked(ms));
        }
        let token = authorization.and_then(|h| h.strip_prefix("Bearer ")).and_then(Token::parse);
        let found = token.as_ref().and_then(|t| self.find(&t.hash()));
        let Some(device) = found else {
            self.inner().fails.hit(&addr, now);
            let mut e = AuditEntry::new("auth", AuditResult::BadAuth);
            e.addr = Some(addr.to_string());
            self.audit(e);
            return Err(AuthError::Invalid);
        };
        let mut e = AuditEntry::new("auth", AuditResult::Ok);
        e.addr = Some(addr.to_string());
        e.device_id = Some(device.id.clone());
        e.device_name = Some(device.name.clone());
        // 2. Idle expiry.
        if now.saturating_sub(u64::try_from(device.last_seen).unwrap_or(0) * 1000) > self.cfg.idle_ms {
            let _ = self.db().delete_device(&device.id);
            e.result = AuditResult::Denied;
            e.target = Some("idle_expired".into());
            self.audit(e);
            return Err(AuthError::Expired);
        }
        // 3. Connection cap, then the registration, in one step.
        let closed = Arc::new(AtomicBool::new(false));
        {
            let mut inner = self.inner();
            let open = inner.live.by_device.entry(device.id.clone()).or_default();
            if open.len() >= self.cfg.max_connections_per_device {
                drop(inner);
                e.result = AuditResult::RateLimited;
                e.target = Some("too_many_connections".into());
                self.audit(e);
                return Err(AuthError::TooManyConnections);
            }
            open.push(closed.clone());
            inner.fails.forgive(&addr);
            inner.buckets.entry(device.id.clone()).or_insert_with(|| Bucket::new(self.cfg.command_burst, self.cfg.commands_per_sec, now));
        }
        let _ = self.db().touch_device(&device.id, i64::try_from(now / 1000).unwrap_or(0), &addr.to_string());
        e.target = Some("connect".into());
        self.audit(e);
        Ok(Session { auth: self.clone(), device_id: device.id, name: device.name, addr: Some(addr), closed, guest: None })
    }

    /// A session of the host's own user on the local channel (ADR 0139). Only the code that checked the peer's uid may ask for one: no token,
    /// scope or grant leads here. Each has an id of its own, so two windows do not share what is counted per device.
    #[cfg_attr(not(unix), allow(dead_code))] // Windows has no local channel until stage 8.
    pub(crate) fn local_session(self: &Arc<Self>) -> Session {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let device_id = format!("local-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let s = Session { auth: self.clone(), device_id, name: "local app".into(), addr: None, closed: Arc::default(), guest: None };
        self.audit_for(&s, "local", AuditResult::Ok, Some("connect".into()), None);
        s
    }

    /// The session of a design's socket (ADR 0196), which a ticket made for `actor` opens: counted and closed with the device's other
    /// connections. `None` when the device is gone or has no room.
    pub(crate) fn view_session(self: &Arc<Self>, actor: &Actor) -> Option<Session> {
        let Actor::Device { id, name, addr } = actor else { return matches!(actor, Actor::Local).then(|| self.local_session()) };
        let closed = Arc::new(AtomicBool::new(false));
        {
            let mut inner = self.inner();
            let open = inner.live.by_device.entry(id.clone()).or_default();
            if open.len() >= self.cfg.max_connections_per_device {
                return None;
            }
            open.push(closed.clone());
        }
        let session = Session { auth: self.clone(), device_id: id.clone(), name: name.clone(), addr: Some(*addr), closed, guest: None };
        session.scope_now().ok().map(|_| session)
    }

    /// A device of the Moe this one offers itself through (ADR 0192), which says who it is and what it may do. It is not in this store: it is
    /// here while that line is up, with the limits of a device and never as the local user.
    pub(crate) fn guest_session(self: &Arc<Self>, id: &str, name: &str, scope: Scope) -> Session {
        let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
        let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
        let s = Session { auth: self.clone(), device_id: format!("through-{id}"), name, addr: Some(std::net::Ipv4Addr::LOCALHOST.into()), closed: Arc::default(), guest: Some(scope) };
        self.audit_for(&s, "auth", AuditResult::Ok, Some("connect_through".into()), None);
        s
    }

    /// The device whose token hashes to `hash`. Every stored hash is compared; the loop never ends early.
    fn find(&self, hash: &TokenHash) -> Option<DeviceRow> {
        let all = self.db().devices().ok()?;
        let mut hit = None;
        for d in all {
            let same = hash.matches(&d.token_hash);
            if same {
                hit = Some(d);
            }
        }
        hit
    }

    /// One command's worth from the device's bucket.
    pub fn take_command(&self, device_id: &str) -> bool {
        let now = self.now();
        let mut inner = self.inner();
        let (burst, rate) = (self.cfg.command_burst, self.cfg.commands_per_sec);
        inner.buckets.entry(device_id.to_string()).or_insert_with(|| Bucket::new(burst, rate, now)).take(now)
    }

    /// One stream frame's (or credit's) worth from the device's own bucket: a stream cannot spend the command allowance, nor the reverse.
    pub fn take_stream_frame(&self, device_id: &str) -> bool {
        let now = self.now();
        let mut inner = self.inner();
        let (burst, rate) = (self.cfg.stream_burst, self.cfg.stream_frames_per_sec);
        inner.stream_buckets.entry(device_id.to_string()).or_insert_with(|| Bucket::new(burst, rate, now)).take(now)
    }

    // ---- revoke and grant --------------------------------------------------------------------

    /// Deletes the device's hash and closes its connections now.
    pub fn revoke(&self, reference: &str, by: &Actor) -> Result<DeviceView, AdminError> {
        let d = self.resolve(reference)?;
        self.db().delete_device(&d.id).map_err(|_| AdminError::Internal)?;
        self.close_connections(&d.id);
        self.audit_admin("revoke", by, &d.id, AuditResult::Ok);
        Ok(d)
    }

    /// "Revoke all": every device, every connection.
    pub fn revoke_all(&self, by: &Actor) -> usize {
        let ids: Vec<String> = self.devices().into_iter().map(|d| d.id).collect();
        let n = self.db().delete_all_devices().unwrap_or(0);
        for id in &ids {
            self.close_connections(id);
        }
        self.audit_admin("revoke_all", by, &format!("{n} devices"), AuditResult::Ok);
        n
    }

    fn close_connections(&self, id: &str) {
        if let Some(open) = self.inner().live.by_device.remove(id) {
            for flag in open {
                flag.store(true, Ordering::Release);
            }
        }
        self.inner().buckets.remove(id);
        self.inner().stream_buckets.remove(id);
    }

    /// Changes a device's scope. A device never grants to itself; the host always may. (ADR 0049 7.4, kept by ADR 0064.)
    pub fn grant(&self, reference: &str, scope: &str, by: &Actor) -> Result<DeviceView, AdminError> {
        let target = self.resolve(reference);
        let scope_parsed = Scope::parse(scope);
        let result = (|| {
            let target = target.clone()?;
            let scope = scope_parsed.ok_or(AdminError::BadScope)?;
            if matches!(by, Actor::Device { id, .. } if *id == target.id) {
                return Err(AdminError::SelfGrant);
            }
            self.db().set_device_scope(&target.id, scope.as_str()).map_err(|_| AdminError::Internal)?;
            Ok(DeviceView { scope, ..target })
        })();
        let target_text = target.as_ref().map_or_else(|_| reference.to_string(), |d| d.id.clone());
        let mut e = AuditEntry::new("grant", if result.is_ok() { AuditResult::Ok } else { AuditResult::Denied });
        by.stamp(&mut e);
        e.target = Some(format!("device:{target_text} scope:{}", scope_parsed.map_or("invalid", Scope::as_str)));
        self.audit(e);
        result
    }

    fn audit_admin(&self, kind: &str, by: &Actor, target: &str, result: AuditResult) {
        let mut e = AuditEntry::new(kind, result);
        by.stamp(&mut e);
        e.target = Some(format!("device:{target}"));
        self.audit(e);
    }

    pub fn audit_for(&self, s: &Session, kind: &str, result: AuditResult, target: Option<String>, digest: Option<String>) {
        self.audit_by(&s.actor(), kind, result, target, digest);
    }

    pub(crate) fn audit_by(&self, by: &Actor, kind: &str, result: AuditResult, target: Option<String>, digest: Option<String>) {
        let mut e = AuditEntry::new(kind, result);
        by.stamp(&mut e);
        e.target = target;
        e.digest = digest;
        self.audit(e);
    }
}

/// A device name as shown: trimmed, 1 to 64 characters, no control characters.
fn clean_name(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty() && t.chars().count() <= 64 && !t.chars().any(char::is_control)).then(|| t.to_string())
}

/// One authenticated connection. Dropping it takes it off the live list.
pub struct Session {
    auth: Arc<Auth>,
    pub device_id: String,
    pub name: String,
    /// `None` on the local channel, which has no address.
    pub addr: Option<IpAddr>,
    closed: Arc<AtomicBool>,
    /// What a device that came through another Moe may do; it has no row in the store.
    guest: Option<Scope>,
}

/// The device is gone, or revoked: close the connection.
#[derive(Debug, PartialEq, Eq)]
pub struct Gone;

impl Session {
    pub fn actor(&self) -> Actor {
        match self.addr {
            Some(addr) => Actor::Device { id: self.device_id.clone(), name: self.name.clone(), addr },
            None => Actor::Local,
        }
    }

    /// The host's own user, not a device: the rules for devices do not apply (ADR 0139 item 3).
    pub fn is_local(&self) -> bool {
        self.addr.is_none()
    }

    /// Set the moment this device is revoked in this process.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// The device's scope as it is now, from the store: a revoke from another process shows here, and so does a `grant`.
    pub fn scope_now(&self) -> Result<Scope, Gone> {
        if self.is_closed() {
            return Err(Gone);
        }
        if self.is_local() {
            return Ok(Scope::Control);
        }
        if let Some(scope) = self.guest {
            return Ok(scope);
        }
        match self.auth.db().device(&self.device_id) {
            Ok(Some(d)) => Ok(Scope::parse(&d.scope).unwrap_or(Scope::Read)),
            Ok(None) => {
                self.closed.store(true, Ordering::Release);
                Err(Gone)
            }
            // A store that cannot be read is not a reason to grant anything.
            Err(_) => Err(Gone),
        }
    }

    pub fn take_command(&self) -> bool {
        self.is_local() || self.auth.take_command(&self.device_id)
    }

    pub fn take_stream_frame(&self) -> bool {
        self.is_local() || self.auth.take_stream_frame(&self.device_id)
    }

    pub fn auth(&self) -> &Arc<Auth> {
        &self.auth
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut inner = self.auth.inner();
        if let Some(open) = inner.live.by_device.get_mut(&self.device_id) {
            open.retain(|f| !Arc::ptr_eq(f, &self.closed));
        }
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("device", &self.device_id).field("addr", &self.addr).finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;
    use super::*;

    const IP: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    const OTHER: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 9));

    pub(crate) struct Rig {
        pub auth: Arc<Auth>,
        pub now: Arc<AtomicU64>,
    }

    pub(crate) fn rig() -> Rig {
        let now = Arc::new(AtomicU64::new(1_000_000_000));
        let n = now.clone();
        let auth = Auth::new(Db::memory().unwrap(), Arc::new(move || n.load(Ordering::SeqCst)), AuthConfig::default(), None);
        Rig { auth, now }
    }

    pub(crate) fn pair(r: &Rig, scope: Scope, name: &str) -> Paired {
        let (code, _) = r.auth.issue_code(scope).unwrap();
        r.auth.pair(IP, code.expose(), name).unwrap()
    }

    fn bearer(p: &Paired) -> String {
        format!("Bearer {}", p.token.expose())
    }

    #[test]
    fn pairing_gives_a_token_that_authenticates_and_the_store_holds_only_its_hash() {
        let r = rig();
        let p = pair(&r, Scope::Control, "phone");
        assert_eq!(p.scope, Scope::Control);
        let rows = r.auth.db().devices().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].token_hash, p.token.hash().as_hex());
        assert_ne!(rows[0].token_hash, p.token.expose());
        let s = r.auth.authenticate(IP, Some(&bearer(&p))).unwrap();
        assert_eq!((s.device_id.as_str(), s.scope_now()), (p.device_id.as_str(), Ok(Scope::Control)));
    }

    #[test]
    fn an_expired_code_is_refused() {
        let r = rig();
        let (code, _) = r.auth.issue_code(Scope::Control).unwrap();
        r.now.fetch_add(120_001, Ordering::SeqCst);
        assert_eq!(r.auth.pair(IP, code.expose(), "late").err(), Some(PairError::Refused));
        assert_eq!(r.auth.device_count(), 0);
        assert_eq!(r.auth.audit_lines(10).last().unwrap().target.as_deref(), Some("code_expired"));
    }

    #[test]
    fn a_code_works_once() {
        let r = rig();
        let (code, _) = r.auth.issue_code(Scope::Read).unwrap();
        assert!(r.auth.pair(IP, code.expose(), "a").is_ok());
        assert_eq!(r.auth.pair(IP, code.expose(), "b").err(), Some(PairError::Refused));
        assert_eq!(r.auth.device_count(), 1);
        assert_eq!(r.auth.audit_lines(10).last().unwrap().target.as_deref(), Some("code_reused"));
    }

    #[test]
    fn a_wrong_code_is_refused_and_pairing_attempts_are_rate_limited_with_backoff() {
        let r = rig();
        let (code, _) = r.auth.issue_code(Scope::Control).unwrap();
        for _ in 0..5 {
            assert_eq!(r.auth.pair(IP, "nothing like a code", "x").err(), Some(PairError::Refused));
        }
        // The right code does not help while the address is blocked; another address is not blocked.
        let Err(PairError::Blocked(ms)) = r.auth.pair(IP, code.expose(), "x") else { panic!("blocked") };
        assert_eq!(ms, 60_000);
        assert!(r.auth.pair(OTHER, code.expose(), "x").is_ok());
        assert_eq!(r.auth.audit_lines(20).iter().filter(|l| l.result == "rate_limited").count(), 1);
    }

    /// Six letters are few: who has many addresses must not have many guesses (ADR 0193).
    #[test]
    fn five_wrong_codes_from_anywhere_end_the_code() {
        let r = rig();
        let from = |n: u8| IpAddr::V4(Ipv4Addr::new(127, 0, 1, n));
        let wrong = |code: &PairingCode| if code.expose() == "AAAAAA" { "BBBBBB" } else { "AAAAAA" };
        let (code, _) = r.auth.issue_code(Scope::Read).unwrap();
        for n in 0..4 {
            assert_eq!(r.auth.pair(from(n), wrong(&code), "x").err(), Some(PairError::Refused));
        }
        assert!(r.auth.pair(from(4), code.expose(), "a person who took a few tries").is_ok());

        let (code, _) = r.auth.issue_code(Scope::Read).unwrap();
        for n in 5..10 {
            assert_eq!(r.auth.pair(from(n), wrong(&code), "x").err(), Some(PairError::Refused));
        }
        assert_eq!(r.auth.pair(from(10), code.expose(), "x").err(), Some(PairError::Refused));
        // The next one is whole again.
        let (code, _) = r.auth.issue_code(Scope::Read).unwrap();
        assert!(r.auth.pair(from(10), code.expose(), "x").is_ok());
    }

    #[test]
    fn a_wrong_token_is_refused_through_the_same_comparison_and_ten_failures_block_for_15_minutes() {
        let r = rig();
        let good = pair(&r, Scope::Control, "p");
        for _ in 0..10 {
            assert_eq!(r.auth.authenticate(IP, Some("Bearer ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopq")).err(), Some(AuthError::Invalid));
        }
        // Blocked: even the right token waits, and the refusal came before any comparison.
        assert!(matches!(r.auth.authenticate(IP, Some(&bearer(&good))), Err(AuthError::Blocked(ms)) if ms == 15 * 60_000));
        r.now.fetch_add(15 * 60_000 + 1, Ordering::SeqCst);
        assert!(r.auth.authenticate(IP, Some(&bearer(&good))).is_ok());
        for bad in [None, Some("Basic x"), Some("Bearer short"), Some("")] {
            assert_eq!(r.auth.authenticate(OTHER, bad).err(), Some(AuthError::Invalid));
        }
    }

    #[test]
    fn revoke_closes_the_live_connection_and_the_token_stops_working() {
        let r = rig();
        let p = pair(&r, Scope::Control, "p");
        let s = r.auth.authenticate(IP, Some(&bearer(&p))).unwrap();
        assert!(!s.is_closed());
        r.auth.revoke(&p.device_id, &Actor::Host).unwrap();
        assert!(s.is_closed() && s.scope_now().is_err());
        assert_eq!(r.auth.authenticate(IP, Some(&bearer(&p))).err(), Some(AuthError::Invalid));
        assert_eq!(r.auth.revoke(&p.device_id, &Actor::Host).err(), Some(AdminError::NotFound));
    }

    #[test]
    fn a_revoke_made_elsewhere_shows_at_the_next_look_at_the_store() {
        let r = rig();
        let p = pair(&r, Scope::Control, "p");
        let s = r.auth.authenticate(IP, Some(&bearer(&p))).unwrap();
        r.auth.db().delete_device(&p.device_id).unwrap();
        assert!(!s.is_closed());
        assert_eq!(s.scope_now(), Err(Gone));
        assert!(s.is_closed());
    }

    #[test]
    fn revoke_all_closes_everything() {
        let r = rig();
        let (a, b) = (pair(&r, Scope::Control, "a"), pair(&r, Scope::Read, "b"));
        let (sa, sb) = (r.auth.authenticate(IP, Some(&bearer(&a))).unwrap(), r.auth.authenticate(IP, Some(&bearer(&b))).unwrap());
        assert_eq!(r.auth.revoke_all(&Actor::Host), 2);
        assert!(sa.is_closed() && sb.is_closed());
        assert_eq!(r.auth.device_count(), 0);
    }

    #[test]
    fn a_device_idle_for_30_days_is_expired_and_deleted() {
        let r = rig();
        let p = pair(&r, Scope::Control, "p");
        r.now.fetch_add(30 * DAY + 1, Ordering::SeqCst);
        assert_eq!(r.auth.authenticate(IP, Some(&bearer(&p))).err(), Some(AuthError::Expired));
        assert_eq!(r.auth.device_count(), 0);
    }

    #[test]
    fn four_connections_per_device() {
        let r = rig();
        let p = pair(&r, Scope::Control, "p");
        let open: Vec<_> = (0..4).map(|_| r.auth.authenticate(IP, Some(&bearer(&p))).unwrap()).collect();
        assert_eq!(r.auth.authenticate(IP, Some(&bearer(&p))).err(), Some(AuthError::TooManyConnections));
        drop(open);
        assert!(r.auth.authenticate(IP, Some(&bearer(&p))).is_ok());
    }

    #[test]
    fn the_command_bucket_runs_dry() {
        let r = rig();
        let p = pair(&r, Scope::Control, "p");
        let s = r.auth.authenticate(IP, Some(&bearer(&p))).unwrap();
        let taken = (0..200).take_while(|_| s.take_command()).count();
        assert_eq!(taken, 60);
        r.now.fetch_add(1_000, Ordering::SeqCst);
        assert_eq!((0..200).take_while(|_| s.take_command()).count(), 20);
    }

    #[test]
    fn a_device_cannot_grant_itself_and_the_host_can() {
        let r = rig();
        let (ro, ctl) = (pair(&r, Scope::Read, "reader"), pair(&r, Scope::Control, "boss"));
        let as_ro = Actor::Device { id: ro.device_id.clone(), name: "reader".into(), addr: IP };
        let as_ctl = Actor::Device { id: ctl.device_id.clone(), name: "boss".into(), addr: IP };
        assert_eq!(r.auth.grant(&ro.device_id, "control", &as_ro).err(), Some(AdminError::SelfGrant));
        assert_eq!(r.auth.grant(&ctl.device_id, "read", &as_ctl).err(), Some(AdminError::SelfGrant));
        assert_eq!(r.auth.grant(&ro.device_id, "root", &Actor::Host).err(), Some(AdminError::BadScope));
        assert_eq!(r.auth.resolve("reader").unwrap().scope, Scope::Read);
        assert_eq!(r.auth.grant("reader", "control", &Actor::Host).unwrap().scope, Scope::Control);
        assert_eq!(r.auth.resolve("reader").unwrap().scope, Scope::Control);
        let denied = r.auth.audit_lines(50).into_iter().filter(|l| l.kind == "grant" && l.result == "denied").count();
        assert_eq!(denied, 3, "every refused grant is audited");
    }

    #[test]
    fn a_name_is_trimmed_and_bounded() {
        assert_eq!(clean_name("  my phone "), Some("my phone".into()));
        assert!(clean_name("").is_none() && clean_name(&"x".repeat(65)).is_none() && clean_name("a\nb").is_none());
    }
}
