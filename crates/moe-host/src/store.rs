//! Sessions in SQLite (moe-db), the single source of truth. The JSON files of earlier
//! versions (one per session in ~/Library/Application Support/Moe/sessions) are
//! imported once on first launch and left on disk.

use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use moe_acp::AgentKind;
use moe_core::{Level, Transcript};
use moe_db::{Db, SessionRow};
use serde_json::Value;

use crate::session::Session;
use crate::settings::data_dir;

static DB: LazyLock<Mutex<Option<Db>>> = LazyLock::new(|| {
    // Tests never touch the user's moe.db: one in-memory database for the whole test binary (card #343).
    #[cfg(any(test, feature = "test-support"))]
    return Mutex::new(Db::memory().ok());
    #[cfg(not(any(test, feature = "test-support")))]
    Mutex::new(match Db::open_default() {
        Ok(db) => Some(db),
        Err(e) => {
            tracing::error!(error = %e, "database unavailable; nothing will be saved");
            None
        }
    })
});

/// Tests that restart the app on a file: the store's connection becomes `db` (a temp file), and the next call opens the file again.
/// Only for a test binary of its own: the in-memory database is shared by every test of a binary.
#[cfg(any(test, feature = "test-support"))]
pub fn replace_db_for_test(db: Db) {
    flush();
    *DB.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(db);
}

/// Debug builds: the labels already reported as sync DB access on the UI thread.
#[cfg(debug_assertions)]
static UI_SEEN: LazyLock<Mutex<std::collections::HashSet<String>>> = LazyLock::new(Default::default);

/// Whether this is the process's main thread, where gpui runs the UI.
#[cfg(debug_assertions)]
fn on_ui_thread() -> bool {
    std::thread::current().name() == Some("main")
}

/// Logs WARN once per `what` when it is `on_main` and was not reported in `seen` yet; returns whether it did.
#[cfg(debug_assertions)]
fn warn_ui_access(on_main: bool, what: &str, seen: &Mutex<std::collections::HashSet<String>>) -> bool {
    if !on_main || !seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(what.to_string()) {
        return false;
    }
    tracing::warn!(what, "sync DB access on the UI thread: {what}");
    true
}

/// Debug builds only: makes the leftover sync DB calls of the UI thread visible in moe.log.
fn detect_ui_access(what: &str) {
    #[cfg(debug_assertions)]
    warn_ui_access(on_ui_thread(), what, &UI_SEEN);
    #[cfg(not(debug_assertions))]
    let _ = what;
}

/// Runs `f` on the app's connection; logs and returns None on failure.
pub fn with<T>(what: &str, f: impl FnOnce(&mut Db) -> moe_db::Result<T>) -> Option<T> {
    detect_ui_access(what);
    let started = std::time::Instant::now();
    let mut g = DB.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let db = g.as_mut()?;
    // A write waits on the writer thread's transaction (SQLite allows one writer): the lock wait counts as queue time.
    let r = traced("sync", what, started, || f(db));
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!(what, error = %e, "database operation failed");
            None
        }
    }
}

// ---- settings cache ------------------------------------------------------------------
//
// Pollers (notifications, tray) and the board's render read project settings (autopilot, fsd, gate, wip limit,
// picks, base branch) several times a second on the UI thread. `setting` is memory-only there (ADR 0044): it
// never touches the database, a key the cache does not hold is "not set" (the caller's default).
// The cache is filled once at boot (before the first frame) and refreshed by `load_settings` on the moe-io-read
// thread every `SETTING_TTL` (not on board changes, card #822). Every write from this process goes through
// `set_setting`, which updates the cache at once and queues the write on moe-io, so a refresh that raced with
// it is dropped (see `SettingsCache::apply`). A write by another process (a plugin's own connection) shows
// after at most one `SETTING_TTL`: the explicit staleness bound.

/// How often the app refreshes the cache from the database (covers writes by other processes).
/// 30 s since card #822: this process's writes never wait for it (they update the cache), so it only bounds how stale a plugin's own
/// write may look; at 5 s, plus a re-read on every board change, it was 182 reads in a few minutes on a slow disk.
pub const SETTING_TTL: std::time::Duration = std::time::Duration::from_secs(30);

/// Settings values longer than this are not cached (the cache holds flags, picks and branch names, not blobs).
const SETTING_MAX_LEN: i64 = 256;

#[derive(Default)]
pub struct SettingsCache {
    map: std::collections::HashMap<String, String>,
    /// Bumped by every local write, so a load that started before it is not applied over it.
    generation: u64,
}

impl SettingsCache {
    /// The value held for `key`; None when unset or not loaded. Never reads the database.
    pub fn get(&self, key: &str) -> Option<String> {
        self.map.get(key).cloned()
    }

    /// Records a value just written by this process.
    pub fn put(&mut self, key: &str, value: &str) {
        self.generation += 1;
        self.map.insert(key.to_string(), value.to_string());
    }

    /// Installs rows read when the cache was at `started` generation. False (and nothing changes) if a local
    /// write happened since: that write is newer than the rows.
    pub fn apply(&mut self, rows: Vec<(String, String)>, started: u64) -> bool {
        if started != self.generation {
            return false;
        }
        self.map = rows.into_iter().collect();
        true
    }
}

static SETTINGS: LazyLock<Mutex<SettingsCache>> = LazyLock::new(|| Mutex::new(SettingsCache::default()));

fn settings() -> std::sync::MutexGuard<'static, SettingsCache> {
    SETTINGS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A setting's value from memory only; None when unset (or before the first load).
pub fn setting(key: &str) -> Option<String> {
    settings().get(key)
}

/// Writes a setting: the cache changes now and the write is queued on moe-io (ordered after earlier saves).
pub fn set_setting(what: &'static str, key: &str, value: &str) {
    settings().put(key, value);
    let (k, v) = (key.to_string(), value.to_string());
    send(what, move |db| db.set_setting(&k, &v));
}

/// Adds to a numeric setting: the cache changes now and one SQL increment is queued on moe-io, so parallel
/// adders (the council) never overwrite each other's total.
pub fn add_to_setting(what: &'static str, key: &str, delta: i64) {
    // A key the cache does not hold is "not set": 0, as the SQL increment treats it.
    let cur = settings().get(key).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    settings().put(key, &(cur + delta).to_string());
    let k = key.to_string();
    send(what, move |db| db.add_to_setting(&k, delta));
}

/// The cache generation to hand to `apply_settings` with the rows `load_settings` reads next.
pub fn settings_generation() -> u64 {
    settings().generation
}

static SETTINGS_LOADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many settings reads this process started (boot and refreshes): what card #822 measures per tick.
pub fn settings_loads() -> usize {
    SETTINGS_LOADS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Reads the cacheable settings on the moe-io-read thread.
pub fn load_settings() -> impl std::future::Future<Output = Option<Vec<(String, String)>>> {
    SETTINGS_LOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    read_async("settings", |db| db.settings_small(SETTING_MAX_LEN))
}

/// Installs what `load_settings` read, unless a local write got ahead of it.
pub fn apply_settings(rows: Vec<(String, String)>, started: u64) {
    if !settings().apply(rows, started) {
        tracing::debug!("settings refresh dropped: a local write is newer");
    }
}

/// Fills the cache before the first frame (boot only; steady state uses `load_settings`). Blocking: the daemon calls it on its own
/// thread; the desktop goes through [`start_settings_prefill`] / [`wait_settings_prefill`] so the UI thread never reads the database.
/// Then each machine gets a worker limit of its own, if it has none (card MOE-1175).
pub fn prefill_settings() {
    SETTINGS_LOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let started = settings_generation();
    if let Some(rows) = read("settings", |db| db.settings_small(SETTING_MAX_LEN)) {
        let hosts = crate::run_task::remote::places().unwrap_or_else(|e| {
            tracing::warn!(error = %e, "the list of machines cannot be read; their worker limits are looked at again on the next start");
            crate::run_task::remote::Hosts::new()
        });
        // Worked out from the rows, not from the cache, which may not take them.
        let limits = crate::orchestra::machine_wip::missing_limits(hosts.keys().map(String::as_str), |k| rows.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()));
        apply_settings(rows, started);
        for (machine, n) in limits {
            crate::orchestra::set_machine_limit(&machine, n);
        }
    }
}

static PREFILL: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// Starts the boot read of the settings on a thread of its own (the desktop's `main`, before the window is made).
pub fn start_settings_prefill() {
    let mut g = PREFILL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if g.is_some() {
        return;
    }
    match std::thread::Builder::new().name("moe-boot-settings".into()).spawn(prefill_settings) {
        Ok(h) => *g = Some(h),
        Err(e) => tracing::warn!(error = %e, "could not start the settings prefill thread"),
    }
}

/// Waits for the boot read started by [`start_settings_prefill`] (starting it now if nobody did): the database is read off the UI
/// thread, and the cache is full when this returns.
pub fn wait_settings_prefill() {
    if PREFILL.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_none() {
        start_settings_prefill();
    }
    let handle = PREFILL.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    match handle {
        Some(h) => {
            if h.join().is_err() {
                tracing::warn!("the settings prefill thread panicked; settings start empty");
            }
        }
        // The thread could not be started: read here rather than start with no settings.
        None => prefill_settings(),
    }
}

/// Runs a sync op under a `db_op` span. On the io threads (the shared-connection fallback) the job is
/// already traced by its own span, so it just runs.
fn traced<R>(thread: &'static str, what: &str, queued: std::time::Instant, f: impl FnOnce() -> R) -> R {
    if std::thread::current().name().is_some_and(|n| n.starts_with("moe-io")) {
        return f();
    }
    crate::iostats::run(thread, what, queued, |_| f())
}

/// The app's read-only connection: in WAL a reader never waits for a writer, so reads (cards, events,
/// settings, frames) go here and do not queue behind a write's busy wait on `DB` (ADR 0040).
/// Opened after `DB`, which creates and migrates the file; None when it cannot be opened.
static READ: LazyLock<Mutex<Option<Db>>> = LazyLock::new(|| {
    LazyLock::force(&DB);
    #[cfg(any(test, feature = "test-support"))]
    return Mutex::new(None);
    #[cfg(not(any(test, feature = "test-support")))]
    Mutex::new(match Db::open_read_only_default() {
        Ok(db) => Some(db),
        Err(e) => {
            tracing::warn!(error = %e, "read-only connection unavailable; reads use the shared one");
            None
        }
    })
});

/// Runs the read `f` on the read-only connection (falls back to `with` when there is none); logs
/// and returns None on failure. Use it only for queries: that connection refuses writes.
pub fn read<T>(what: &str, f: impl FnOnce(&Db) -> moe_db::Result<T>) -> Option<T> {
    detect_ui_access(what);
    let started = std::time::Instant::now();
    let g = READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(db) = g.as_ref() else {
        drop(g);
        return with(what, |db| f(db));
    };
    let r = traced("sync", what, started, || f(db));
    drop(g);
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!(what, error = %e, "database read failed");
            None
        }
    }
}

/// How card `id` is written (`MOE-1099`, card #1123), `#1099` when there is no such card. Not inside a [`read`], [`call`] or [`with`] closure,
/// which holds the connection: there it is `db.card_code(id)`.
pub fn code_of(id: impl std::borrow::Borrow<i64>) -> String {
    let id = *id.borrow();
    read("card code", |db| Ok(db.card_code(id))).unwrap_or_else(|| moe_core::code::write(None, id))
}

/// A unique, sortable key for a new session. Strictly increasing within the process: the clock of some systems ticks in microseconds, so two
/// sessions made back to back (a worker and its coordinator, a test) could get the same nanosecond count and the second row would replace the
/// first on disk (card #506).
pub fn new_key() -> String {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
    let n = LAST.try_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst, |last| Some(now.max(last + 1))).map_or(now, |last| now.max(last + 1));
    format!("{n:x}")
}

fn secs(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn save(s: &Session, parent_key: Option<&str>) {
    let Some(row) = row_of(s, parent_key) else {
        save_row_only(s, parent_key);
        return;
    };
    // Serializing a long transcript (images as base64) takes ~1 s: the writer thread does it.
    // The main thread copies only the slices that changed since the last save (card #246).
    note_saved(&s.key, fingerprint(&row, Some(&s.t)));
    enqueue(Job::Save(Box::new(row), Box::new(snapshot(&s.key, &s.t))));
}

/// A session whose transcript is not in memory (still loading): only its row-level columns are
/// written, by an UPDATE that never touches the transcript or the chunks, so a rename or archive
/// right before quitting is kept. An unreadable one is not written at all.
fn save_row_only(s: &Session, parent_key: Option<&str>) {
    if s.transcript_unreadable {
        tracing::warn!(key = %s.key, "transcript unreadable; not saving this session so the stored row is kept");
        return;
    }
    let row = row_fields(s, parent_key);
    let fp = fingerprint(&row, None);
    drop(call("save session row", move |db| {
        let r = db.update_session_row(&row);
        if r.is_ok() {
            note_saved(&row.key, fp);
        }
        r
    }));
}

/// What the last save of each session sent (main thread's view): a fingerprint of the row's columns
/// and, for a loaded session, of the transcript without items. Quit saves only sessions that differ
/// (card #333). Optimistic like `SENT`: a failed write removes the entry, so the next quit writes it.
static LAST: LazyLock<Mutex<std::collections::HashMap<String, u64>>> = LazyLock::new(Default::default);

fn note_saved(key: &str, fp: u64) {
    LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key.to_string(), fp);
}

fn last_saved(key: &str) -> Option<u64> {
    LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(key).copied()
}

/// Hash of what a save would write besides the items: the row columns plus `rest` (the transcript
/// without items) when the session is loaded.
fn fingerprint(row: &SessionRow, rest: Option<&Transcript>) -> u64 {
    hash_of(&fingerprint_text(row, rest.map(rest_json).as_deref()))
}

fn rest_json(t: &Transcript) -> String {
    serde_json::to_string(&t.clone_without_items()).unwrap_or_default()
}

fn fingerprint_text(row: &SessionRow, rest_json: Option<&str>) -> String {
    let mut text = format!("{row:?}");
    if let Some(j) = rest_json {
        text.push_str(j);
    }
    text
}

/// The row text of each session as `load_rows` read it (card #336). A loaded transcript is seeded as
/// "already saved" only against this text, never against the session as it is by then, so a change
/// made between load and quit still shows as dirty.
static LOADED_ROW: LazyLock<Mutex<std::collections::HashMap<String, String>>> = LazyLock::new(Default::default);

/// What the background load saw of one transcript, to seed the bookkeeping once it is applied.
pub struct Seed {
    rest_json: String,
    /// Per slice, the hash of the stored body when re-encoding the loaded items gives exactly that
    /// body; None where it does not (a load-time fix-up changed the slice), so it stays dirty.
    slices: Vec<Option<u64>>,
}

/// Slice hashes the writer has no state for yet, from the load. Taken by the writer at its first
/// save of the session, so a partial save that leans on an unchanged slice finds its hash.
static SEEDED: LazyLock<Mutex<std::collections::HashMap<String, Vec<u64>>>> = LazyLock::new(Default::default);

/// Records a freshly applied transcript as already saved (card #336): its fingerprint in `LAST`, its
/// slices in `SENT` and their hashes for the writer. Only what matched the stored bytes at load is
/// trusted; the rest, or a session whose row changed since `load_rows`, stays dirty.
pub fn seed_loaded(key: &str, t: &Transcript, seed: Seed) {
    let Some(row_text) = LOADED_ROW.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(key) else { return };
    if seed.slices.len() != t.items.blocks().len() {
        return;
    }
    let mut sent = vec![];
    let mut hashes = vec![];
    for (c, h) in t.items.shared().iter().zip(&seed.slices) {
        // A slice the load does not vouch for must not look "unchanged": an empty entry never equals a real one,
        // and hash 0 never equals a real hash, so the writer rewrites it.
        sent.push(if h.is_some() { c.clone() } else { Arc::default() });
        hashes.push(h.unwrap_or(0));
    }
    note_saved(key, hash_of(&format!("{row_text}{}", seed.rest_json)));
    SENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key.to_string(), sent);
    SEEDED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key.to_string(), hashes);
}

/// Whether the writer was already sent exactly these items (nothing changed since the last save).
pub(crate) fn items_in_sync(key: &str, t: &Transcript) -> bool {
    let sent = SENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    sent.get(key).is_some_and(|c| c.len() == t.items.shared().len() && t.items.shared().iter().zip(c).all(|(a, b)| same_slice(a, b)))
}

/// What a quit save decided, for the log and the tests.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct QuitStats {
    pub sessions: usize,
    /// Unloaded sessions whose row changed: written in one transaction.
    pub row_writes: usize,
    /// Loaded sessions saved with their transcript (own transaction each, after the rows).
    pub full_saves: usize,
}

/// Switch for the old behaviour (every session, full, one op each). Kept for one release: env
/// `MOE_QUIT_SAVE_ALL=1` or setting `quit_save_all` = `1`.
fn quit_save_all() -> bool {
    std::env::var_os("MOE_QUIT_SAVE_ALL").is_some_and(|v| v == "1") || setting("quit_save_all").as_deref() == Some("1")
}

/// Which sessions a quit must write: rows of unloaded ones whose columns changed, and loaded ones
/// whose row, transcript header or items changed since the last save sent. Pure of IO.
fn plan_quit<'a>(sessions: &[(&'a Session, Option<&'a str>)]) -> (Vec<(SessionRow, u64)>, Vec<(&'a Session, Option<&'a str>)>) {
    let mut rows = vec![];
    let mut fulls = vec![];
    for &(s, parent) in sessions {
        if s.transcript_unreadable {
            tracing::warn!(key = %s.key, "transcript unreadable; not saving this session so the stored row is kept");
            continue;
        }
        let row = row_fields(s, parent);
        if row_of(s, parent).is_none() {
            let fp = fingerprint(&row, None);
            if last_saved(&s.key) != Some(fp) {
                rows.push((row, fp));
            }
        } else if last_saved(&s.key) != Some(fingerprint(&row, Some(&s.t))) || !items_in_sync(&s.key, &s.t) {
            fulls.push((s, parent));
        }
    }
    (rows, fulls)
}

/// The quit / restart save: only sessions that changed since their last save. Unloaded sessions'
/// rows go in ONE `call` queued first, so a big transcript save behind it cannot delay them; each
/// changed loaded session then goes as a full snapshot (the writer still skips unchanged slices,
/// ADR 0035/0045). Everything dirty is queued before `flush` drains it.
pub fn save_dirty(sessions: &[(&Session, Option<&str>)]) -> QuitStats {
    let legacy = quit_save_all();
    if legacy {
        for &(s, parent) in sessions {
            save_full(s, parent);
        }
        return QuitStats { sessions: sessions.len(), row_writes: 0, full_saves: sessions.len() };
    }
    let (rows, fulls) = plan_quit(sessions);
    let stats = QuitStats { sessions: sessions.len(), row_writes: rows.len(), full_saves: fulls.len() };
    dispatch_quit(rows, fulls, &mut enqueue);
    stats
}

/// Hands a quit plan to the writer through `send`: the one row transaction first, then each changed
/// loaded session. (`send` is `enqueue` in the app; the tests give it their own writer.)
fn dispatch_quit(rows: Vec<(SessionRow, u64)>, fulls: Vec<(&Session, Option<&str>)>, send: &mut impl FnMut(Job)) {
    if !rows.is_empty() {
        let (job, _result) = call_job("save session rows", move |db| {
            let batch: Vec<SessionRow> = rows.iter().map(|(r, _)| r.clone()).collect();
            let n = db.update_session_rows(&batch)?;
            tracing::info!(rows = batch.len(), written = n, "session rows saved in one transaction");
            // Only a committed batch is remembered: a failure leaves these sessions dirty for the next quit.
            for (r, fp) in &rows {
                note_saved(&r.key, *fp);
            }
            Ok(n)
        });
        send(job);
    }
    for (s, parent) in fulls {
        match full_job(s, parent) {
            Some(job) => send(job),
            None => save_row_only(s, parent),
        }
    }
}

/// Like `save`, but always the whole transcript: the quit/flush path must not depend on partial
/// saves that may have failed earlier (card #266).
pub fn save_full(s: &Session, parent_key: Option<&str>) {
    match full_job(s, parent_key) {
        Some(job) => enqueue(job),
        None => save_row_only(s, parent_key),
    }
}

/// The whole-transcript save of a loaded session; None when it is not loaded (row only).
fn full_job(s: &Session, parent_key: Option<&str>) -> Option<Job> {
    let row = row_of(s, parent_key)?;
    // The whole transcript goes to the writer (nothing depends on earlier saves having succeeded), with a
    // per-slice hint of what changed since the last save sent. A failed save drops this state, so the hint
    // then says "all dirty" and the writer re-encodes everything (card #266, #335).
    let snap = if CHUNKED.load(std::sync::atomic::Ordering::SeqCst) == 1 {
        let mut sent = SENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_, _, slices) = diff_slices(sent.entry(s.key.clone()).or_default(), &s.t);
        Snapshot::Hinted(s.t.clone(), slices.iter().map(Option::is_some).collect())
    } else {
        forget(&s.key);
        Snapshot::Full(s.t.clone())
    };
    note_saved(&s.key, fingerprint(&row, Some(&s.t)));
    Some(Job::Save(Box::new(row), Box::new(snap)))
}

/// What the main thread hands the writer: the whole transcript (first save of a run, or the
/// inline fallback) or only the slices that changed.
enum Snapshot {
    Full(Transcript),
    /// The whole transcript plus, per slice, whether it differs from what the previous save sent
    /// (the quit path, card #335). The writer re-encodes only dirty slices, or ones it has no hash for.
    Hinted(Transcript, Vec<bool>),
    Partial {
        /// The transcript without items (the row's part).
        rest: Transcript,
        /// Items in the transcript now.
        total: usize,
        /// One entry per slice: Some = its items changed since the last save sent, None = same.
        slices: Vec<Option<Vec<moe_core::Item>>>,
    },
}

impl Default for Snapshot {
    fn default() -> Self {
        Snapshot::Full(Transcript::default())
    }
}

/// Whether the writer decided on slices this run: 0 undecided, 1 slices, 2 inline.
static CHUNKED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Tests of other modules that read what a save sent (`items_in_sync`) need the partial-save path on.
#[cfg(test)]
pub(crate) fn chunked_for_tests() {
    CHUNKED.store(1, std::sync::atomic::Ordering::SeqCst);
}

/// A slice as last sent to the writer: the transcript's own block, shared.
type SentSlice = Arc<Vec<moe_core::Item>>;

/// The slices as last sent to the writer, per session: the main thread compares against it (no
/// allocation) and clones only what differs. Forgotten on delete or when the writer fails, so
/// the next save is a full rewrite. It shares the transcript's blocks (ADR 0060), so what is saved is not in memory
/// twice: a block is copied only when the session changes it, until the next save (MOE-1215).
static SENT: LazyLock<Mutex<std::collections::HashMap<String, Vec<SentSlice>>>> = LazyLock::new(Default::default);

/// Whether two slices hold the same items; the same block is not walked.
fn same_slice(a: &SentSlice, b: &SentSlice) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

fn forget(key: &str) {
    SENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(key);
    SEEDED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(key);
}

/// Drops the main thread's copy of an archived session's slices; the next save sends them all again.
pub fn release_memory(key: &str) {
    forget(key);
}

/// A save failed: the slices of earlier saves may not be on disk, so the writer's hashes are not
/// trusted either. A later partial save relying on an unchanged slice then fails ("never written"),
/// and the next save is a full one.
fn after_failed_save(written: &mut Written, key: &str) {
    written.remove(key);
    forget(key);
    LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(key);
}

fn snapshot(key: &str, t: &Transcript) -> Snapshot {
    use std::sync::atomic::Ordering::SeqCst;
    if CHUNKED.load(SeqCst) != 1 {
        return Snapshot::Full(t.clone());
    }
    let mut sent = SENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (rest, total, slices) = diff_slices(sent.entry(key.to_string()).or_default(), t);
    Snapshot::Partial { rest, total, slices }
}

/// Compares `t`'s slices with `cache` (the last ones sent), updates it, returns what changed.
fn diff_slices(cache: &mut Vec<SentSlice>, t: &Transcript) -> (Transcript, usize, Vec<Option<Vec<moe_core::Item>>>) {
    let slices: Vec<Option<Vec<moe_core::Item>>> = t
        .items
        .shared()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let same = cache.get(i).is_some_and(|old| same_slice(old, c));
            // Equal items in another block (a walk that changed nothing) are shared again too.
            match cache.get_mut(i) {
                Some(old) => *old = c.clone(),
                None => cache.push(c.clone()),
            }
            (!same).then(|| c.to_vec())
        })
        .collect();
    cache.truncate(slices.len());
    (t.clone_without_items(), t.items.len(), slices)
}

/// A save superseded by a later one must not lose its slices: the main thread already counts
/// them as sent, so they move into the later save where it has none of its own.
fn merge_partial(earlier: &mut Snapshot, later: &mut Snapshot) {
    match (earlier, later) {
        (Snapshot::Partial { slices: e, .. }, Snapshot::Partial { slices: l, .. }) => {
            for (i, slot) in l.iter_mut().enumerate() {
                if slot.is_none() {
                    *slot = e.get_mut(i).and_then(Option::take);
                }
            }
        }
        // The skipped partial changed slices the hint calls unchanged (the main thread already counts them as sent).
        (Snapshot::Partial { slices: e, .. }, Snapshot::Hinted(_, dirty)) => {
            for (i, slot) in e.iter().enumerate() {
                if slot.is_some() && i < dirty.len() {
                    dirty[i] = true;
                }
            }
        }
        // A skipped full save already moved the main thread's view: the later partial must carry what it changed.
        (Snapshot::Full(t) | Snapshot::Hinted(t, _), Snapshot::Partial { slices: l, .. }) => {
            for (slot, chunk) in l.iter_mut().zip(t.items.blocks()) {
                if slot.is_none() {
                    *slot = Some(chunk.to_vec());
                }
            }
        }
        (Snapshot::Hinted(_, e), Snapshot::Hinted(_, l)) => {
            for (a, b) in e.iter().zip(l.iter_mut()) {
                *b |= *a;
            }
        }
        _ => {}
    }
}

/// Applies `superseded`: skipped saves hand their slices to the save that replaces them.
fn coalesce(mut batch: Vec<Job>) -> Vec<Job> {
    let keep = superseded(&batch);
    for i in 0..batch.len() {
        if !keep[i] {
            continue;
        }
        let Some(k) = batch[i].key().map(str::to_string) else { continue };
        let Some(j) = (i + 1..batch.len()).take_while(|&j| !batch[j].is_barrier()).find(|&j| batch[j].key() == Some(&k)) else { continue };
        let (a, b) = batch.split_at_mut(j);
        if let (Job::Save(_, e), Job::Save(_, l)) = (&mut a[i], &mut b[0]) {
            merge_partial(e, l);
        }
    }
    batch.into_iter().zip(keep).filter(|(_, skip)| !skip).map(|(j, _)| j).collect()
}

/// Saves and deletes, in order, on the writer thread with its own connection, so the UI never
/// waits on a big transcript. Consecutive saves of a session collapse into the last one.
enum Job {
    Save(Box<SessionRow>, Box<Snapshot>),
    Delete(String),
    /// Drops image blobs no session references; queued after the saves sent before it.
    Gc,
    /// One batch of the zstd / object-file migration (card #300); re-queues itself until done.
    Migrate,
    Flush(std::sync::mpsc::Sender<()>),
    /// A closure from `call`, run on the writer's connection in queue order.
    Run(Run),
}

/// A request for the io thread: what it is (for the log) and the work.
struct Run {
    what: &'static str,
    work: Box<dyn FnOnce(&mut Db) + Send>,
}

impl Job {
    fn key(&self) -> Option<&str> {
        match self {
            Job::Save(r, _) => Some(&r.key),
            Job::Delete(k) => Some(k),
            Job::Gc | Job::Migrate | Job::Flush(_) | Job::Run(_) => None,
        }
    }

    /// Jobs saves are never coalesced across: a `call` must see every save queued before it.
    fn is_barrier(&self) -> bool {
        matches!(self, Job::Flush(_) | Job::Run(_))
    }
}

static WRITER: LazyLock<Mutex<std::sync::mpsc::Sender<Job>>> = LazyLock::new(|| {
    let (tx, rx) = std::sync::mpsc::channel::<Job>();
    let spawned = std::thread::Builder::new().name("moe-io".into()).spawn(move || {
        // Tests: no second connection to the user's file; the writer borrows the shared in-memory one.
        #[cfg(any(test, feature = "test-support"))]
        let own: Option<Db> = None;
        #[cfg(not(any(test, feature = "test-support")))]
        let own = Db::open_default().map_err(|e| tracing::warn!(error = %e, "writer connection unavailable; using the shared one")).ok();
        writer_loop(rx, own);
    });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "moe-io thread failed to start");
    }
    Mutex::new(tx)
});

/// The io thread's body: runs the queue until every sender is gone. `own` is its connection (None:
/// it borrows the shared one through `with`).
fn writer_loop(rx: std::sync::mpsc::Receiver<Job>, mut own: Option<Db>) {
    // Hash of each item slice as last written, per session: only changed slices are written.
    let mut written = Written::new();
    // Whether the slice format may be used this run: decided at the first save, after the backup.
    let mut chunked: Option<bool> = None;
    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        batch.extend(rx.try_iter());
        let sent = batch.len();
        let jobs = coalesce(batch);
        // Jobs coalesced away never run: they leave the queue now.
        for _ in jobs.len()..sent {
            crate::iostats::dequeued(false);
        }
        for job in jobs {
            let queued = crate::iostats::dequeued(false).unwrap_or_else(std::time::Instant::now);
            match job {
                Job::Save(mut row, mut t) => crate::iostats::run("moe-io", "save session", queued, |x| {
                    let started = std::time::Instant::now();
                    let chunked = *chunked.get_or_insert_with(|| match own.as_ref() {
                        Some(db) => backup_once(db),
                        None => with("backup before slices", |db| Ok(backup_once(db))).unwrap_or(false),
                    });
                    CHUNKED.store(if chunked { 1 } else { 2 }, std::sync::atomic::Ordering::SeqCst);
                    let r = match own.as_mut() {
                        Some(db) => write_snapshot(db, &mut written, chunked, &mut row, &mut t).map_err(|e| tracing::warn!(key = %row.key, error = %e, "saving session failed")).ok(),
                        None => with("save session", |db| write_snapshot(db, &mut written, chunked, &mut row, &mut t)),
                    };
                    match r {
                        Some(bytes) => {
                            x.bytes = Some(bytes as u64);
                            tracing::info!(key = %row.key, bytes, ms = started.elapsed().as_millis() as u64, "session saved");
                        }
                        // Slices the main thread counted as sent may not be on disk: next save rewrites all.
                        None => after_failed_save(&mut written, &row.key),
                    }
                }),
                Job::Delete(key) => crate::iostats::run("moe-io", "delete session", queued, |_| {
                    written.remove(&key);
                    forget(&key);
                    if let Some(db) = own.as_mut() {
                        if let Err(e) = db.delete_session(&key) {
                            tracing::warn!(key, error = %e, "deleting session failed");
                        }
                    } else {
                        with("delete session", |db| db.delete_session(&key));
                    }
                }),
                Job::Gc => crate::iostats::run("moe-io", "blob gc", queued, |x| {
                    let r = match own.as_ref() {
                        Some(db) => db.gc_blobs().map_err(|e| tracing::warn!(error = %e, "blob gc failed")).ok(),
                        None => with("blob gc", |db| db.gc_blobs()),
                    };
                    if let Some(n) = r {
                        x.rows = Some(n as u64);
                        tracing::info!(removed = n, "unreferenced image blobs deleted");
                    }
                }),
                Job::Migrate => crate::iostats::run("moe-io", "storage migration", queued, |x| {
                    let r = match own.as_mut() {
                        Some(db) => db.storage_migration_step().map_err(|e| tracing::warn!(error = %e, "storage migration stopped; it resumes at the next launch")).ok(),
                        None => with("storage migration", Db::storage_migration_step),
                    };
                    x.rows = Some(1);
                    // Queued behind whatever arrived meanwhile, so saves are never starved by the migration.
                    if r == Some(moe_db::Progress::More) {
                        enqueue(Job::Migrate);
                    }
                }),
                Job::Flush(done) => {
                    let _ = done.send(());
                }
                Job::Run(Run { what, work }) => crate::iostats::run("moe-io", what, queued, |_| match own.as_mut() {
                    Some(db) => work(db),
                    None => {
                        with(what, |db| {
                            work(db);
                            Ok(())
                        });
                    }
                }),
            }
        }
    }
}

/// Runs `f` on the io thread's writer connection, in order after every save, delete and call queued
/// before it, and resolves with the result (None when it failed or the thread is gone). The caller
/// awaits it on the gpui executor; nothing blocks the UI. Logs `what`, its ms and its queue wait.
#[allow(dead_code)] // callers arrive with #281, #283 and #285
pub fn call<T: Send + 'static>(what: &'static str, f: impl FnOnce(&mut Db) -> moe_db::Result<T> + Send + 'static) -> impl std::future::Future<Output = Option<T>> {
    let (job, rx) = call_job(what, f);
    enqueue(job);
    async move { rx.await.ok().flatten() }
}

/// The queue entry of a `call` and the receiver of its result.
#[allow(dead_code)] // callers arrive with #281, #283 and #285
fn call_job<T: Send + 'static>(what: &'static str, f: impl FnOnce(&mut Db) -> moe_db::Result<T> + Send + 'static) -> (Job, futures::channel::oneshot::Receiver<Option<T>>) {
    let (tx, rx) = futures::channel::oneshot::channel();
    let work = Box::new(move |db: &mut Db| {
        let r = f(db).map_err(|e| tracing::warn!(what, error = %e, "database operation failed")).ok();
        let _ = tx.send(r);
    });
    (Job::Run(Run { what, work }), rx)
}

/// Fire-and-forget write: queues `f` on the io thread, in order with every save, delete, `send` and
/// `call` queued before it, and returns at once; the UI never waits on it. A failure is logged.
/// Use it only where the caller ignores the outcome; a write whose result is read back stays on `call`.
pub fn send(what: &'static str, f: impl FnOnce(&mut Db) -> moe_db::Result<()> + Send + 'static) {
    enqueue(send_job(what, f));
}

/// The queue entry of a `send`.
fn send_job(what: &'static str, f: impl FnOnce(&mut Db) -> moe_db::Result<()> + Send + 'static) -> Job {
    let work = Box::new(move |db: &mut Db| {
        if let Err(e) = f(db) {
            tracing::warn!(what, error = %e, "database operation failed");
            note_failed_write(what, &e.to_string());
        }
    });
    Job::Run(Run { what, work })
}

/// Queued writes that failed since the app last looked: (what, error). A `send` returns before it runs, so
/// the caller cannot see a failure; the app drains this on its tick and tells the user (the cache already
/// shows the new value, so a silent failure would make the screen lie about what is on disk).
static FAILED_WRITES: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

/// Remembers a failed queued write; bounded so a broken disk cannot grow it.
fn note_failed_write(what: &'static str, error: &str) {
    let mut g = FAILED_WRITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if g.len() < 50 {
        g.push((what, error.to_string()));
    }
}

/// The failed queued writes since the last call (oldest first).
pub fn take_failed_writes() -> Vec<(&'static str, String)> {
    std::mem::take(&mut *FAILED_WRITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// Appends an event to a card's log without waiting: queued on moe-io, in order with the other writes.
/// For notes, gate marks and decisions, where the caller ignores the outcome.
pub fn log_card(what: &'static str, card: i64, kind: &str, text: &str) {
    let (kind, text) = (kind.to_string(), text.to_string());
    send(what, move |db| db.log(card, &kind, &text));
}

/// A decision on a card's log, with who took it (`who` and `name` of [`moe_db::CardEvent`]).
pub fn log_decision(what: &'static str, card: i64, text: &str, who: &'static str, name: &str) {
    let (text, name) = (text.to_string(), name.to_string());
    send(what, move |db| db.log_by(card, "decision", &text, who, &name));
}

#[allow(dead_code)] // callers arrive with #281, #283 and #285
type ReadWork = Box<dyn FnOnce(&Db) + Send>;

#[allow(dead_code)] // callers arrive with #281, #283 and #285
type ReadJob = (&'static str, std::time::Instant, ReadWork);

#[allow(dead_code)] // callers arrive with #281, #283 and #285
static READER: LazyLock<Mutex<std::sync::mpsc::Sender<ReadJob>>> = LazyLock::new(|| {
    let (tx, rx) = std::sync::mpsc::channel::<ReadJob>();
    let spawned = std::thread::Builder::new().name("moe-io-read".into()).spawn(move || {
        // The writer thread creates and migrates the file (ADR 0040): open the reader after it.
        LazyLock::force(&DB);
        #[cfg(any(test, feature = "test-support"))]
        let own: Option<Db> = None;
        #[cfg(not(any(test, feature = "test-support")))]
        let own = Db::open_read_only_default().map_err(|e| tracing::warn!(error = %e, "read-only connection unavailable; async reads use the shared one")).ok();
        reader_loop(rx, own);
    });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "moe-io-read thread failed to start");
    }
    Mutex::new(tx)
});

/// The read thread's body: runs the queue until every sender is gone. `own` is its read-only
/// connection (None: it borrows the shared one through `with`).
#[allow(dead_code)] // callers arrive with #281, #283 and #285
fn reader_loop(rx: std::sync::mpsc::Receiver<ReadJob>, own: Option<Db>) {
    for (what, queued, work) in rx {
        crate::iostats::dequeued(true);
        crate::iostats::run("moe-io-read", what, queued, |_| match own.as_ref() {
            Some(db) => work(db),
            None => {
                with(what, |db| {
                    work(db);
                    Ok(())
                });
            }
        });
    }
}

/// The queue entry of a `read_async` and the receiver of its result.
#[allow(dead_code)] // callers arrive with #281, #283 and #285
fn read_job<T: Send + 'static>(what: &'static str, f: impl FnOnce(&Db) -> moe_db::Result<T> + Send + 'static) -> (ReadJob, futures::channel::oneshot::Receiver<Option<T>>) {
    let (tx, rx) = futures::channel::oneshot::channel();
    let work: ReadWork = Box::new(move |db: &Db| {
        let r = f(db).map_err(|e| tracing::warn!(what, error = %e, "database read failed")).ok();
        let _ = tx.send(r);
    });
    ((what, std::time::Instant::now(), work), rx)
}

/// Like `read`, off the calling thread: runs `f` on the read-only connection of the `moe-io-read`
/// thread (WAL: it never waits for the writer) and resolves with the result.
#[allow(dead_code)] // callers arrive with #281, #283 and #285
pub fn read_async<T: Send + 'static>(what: &'static str, f: impl FnOnce(&Db) -> moe_db::Result<T> + Send + 'static) -> impl std::future::Future<Output = Option<T>> {
    let (job, rx) = read_job(what, f);
    let q = READER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    crate::iostats::enqueued(true);
    if q.send(job).is_err() {
        crate::iostats::dequeued(true);
        tracing::error!(what, "moe-io-read is gone; read dropped");
    }
    async move { rx.await.ok().flatten() }
}

/// Items per stored slice: a save rewrites the slices that changed (usually the last one).
const CHUNK: usize = 50;
// The stored slices are the transcript's own blocks (a save reads them with no copy): the sizes must stay equal.
const _: () = assert!(CHUNK == moe_core::ITEM_BLOCK);

/// Copies moe.db once, before the first session goes into slices (older builds cannot read
/// them). False when the copy failed: then nothing is migrated and saves stay inline.
fn backup_once(db: &Db) -> bool {
    if db.setting("chunks_backup").ok().flatten().is_some() {
        return true;
    }
    let dir = data_dir().join("backups");
    let path = dir.join(format!("moe-pre-chunks-{}.db", secs(SystemTime::now())));
    let done = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| db.backup_to(&path).map_err(|e| e.to_string()));
    match done.and_then(|()| db.set_setting("chunks_backup", &path.display().to_string()).map_err(|e| e.to_string())) {
        Ok(()) => {
            tracing::info!(path = %path.display(), "database copied before the first save in slices");
            true
        }
        Err(e) => {
            tracing::warn!(error = %e, "database backup failed; sessions keep being saved inline, not in slices");
            false
        }
    }
}

/// A session's items: when both the row (an older build saved it inline after slices existed)
/// and the slices have items, the longer list wins, a tie going to the row (it is the newer write).
/// `f` of each of `all`, in order, on a few threads: read one after the other, the slices of the longest conversations held every start for
/// 3 to 13 s (card MOE-1341).
fn each<T: Sync, R: Send>(all: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    const FEW: usize = 8;
    if all.len() <= FEW {
        return all.iter().map(f).collect();
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(4);
    std::thread::scope(|s| {
        let parts: Vec<_> = all.chunks(all.len().div_ceil(threads)).map(|part| s.spawn(|| part.iter().map(&f).collect::<Vec<R>>())).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    })
}

fn merge_items(inline: Vec<moe_core::Item>, slices: &[String]) -> serde_json::Result<Vec<moe_core::Item>> {
    let read = each(slices, |c| moe_core::items_from_json(c)).into_iter().collect::<serde_json::Result<Vec<_>>>()?;
    let from_slices: Vec<moe_core::Item> = read.into_iter().flatten().collect();
    Ok(if from_slices.len() > inline.len() { from_slices } else { inline })
}
type Written = std::collections::HashMap<String, Vec<u64>>;

/// Writes what the main thread sent: a full transcript through `write_save`, or only the changed
/// slices. A slice the main thread did not send keeps the hash of the last write; with none to
/// keep (state lost) the save fails and the next one is a full rewrite.
fn write_snapshot(db: &mut Db, written: &mut Written, chunked: bool, row: &mut SessionRow, snap: &mut Snapshot) -> moe_db::Result<usize> {
    // Hashes from the load stand in for a first save's missing state (card #336); a seed for a
    // mismatching slice is 0, which never equals a real hash, so that slice is always rewritten.
    let seeded = SEEDED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&row.key);
    if let Some(h) = seeded {
        written.entry(row.key.clone()).or_insert(h);
    }
    let (rest, total, slices) = match snap {
        Snapshot::Full(t) => return write_save(db, written, chunked, row, t),
        Snapshot::Hinted(t, dirty) => return write_save_hinted(db, written, chunked, row, t, Some(dirty)),
        Snapshot::Partial { rest, total, slices } => (rest, *total, slices),
    };
    if !chunked {
        return Err(moe_db::DbError::Io(std::io::Error::other("partial snapshot without slice format")));
    }
    let old = written.get(&row.key).cloned().unwrap_or_default();
    let mut hashes = Vec::with_capacity(slices.len());
    let mut bodies: Vec<(usize, String)> = vec![];
    for (i, sl) in slices.iter().enumerate() {
        match sl {
            Some(items) => {
                let body = serde_json::to_string(items).unwrap_or_else(|_| "[]".into());
                let h = hash_of(&body);
                // Same bytes as the last write: nothing to store, so a missed change elsewhere cannot persist stale data.
                if old.get(i) != Some(&h) {
                    bodies.push((i, body));
                }
                hashes.push(h);
            }
            None => match old.get(i) {
                Some(h) => hashes.push(*h),
                None => return Err(moe_db::DbError::Io(std::io::Error::other(format!("slice {i} unchanged but never written")))),
            },
        }
    }
    let mut sent = Transcript::default();
    for sl in slices.iter_mut() {
        sent.items.extend(sl.take().unwrap_or_default());
    }
    row.transcript = serde_json::to_string(&*rest).unwrap_or_else(|_| "{}".into());
    let imgs = sent.images();
    let blobs: Vec<(&str, &str, &[u8])> = imgs.iter().map(|i| (i.sha256(), i.mime.as_str(), &*i.bytes)).collect();
    let changed: Vec<(usize, &str)> = bodies.iter().map(|(i, b)| (*i, b.as_str())).collect();
    let bytes = row.transcript.len() + changed.iter().map(|(_, b)| b.len()).sum::<usize>();
    db.save_session_chunked(row, &blobs, &changed, Some(slices.len()))?;
    note_pictures(&row.key, &blobs);
    debug_assert_eq!(total.div_ceil(CHUNK), slices.len());
    written.insert(row.key.clone(), hashes);
    Ok(bytes)
}

fn hash_of(body: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    body.hash(&mut h);
    h.finish()
}

/// Serializes the transcript (images by hash) and writes the row, its image blobs and only the
/// item slices that differ from the last write (card #202: the whole conversation, up to 9 MB,
/// was rewritten on every turn end).
fn write_save(db: &mut Db, written: &mut Written, chunked: bool, row: &mut SessionRow, t: &mut Transcript) -> moe_db::Result<usize> {
    write_save_hinted(db, written, chunked, row, t, None)
}

/// `write_save` with the main thread's hint: `dirty[i] == false` says slice i is what the previous
/// save sent. When the writer also holds a hash for that slice it is not re-encoded or re-hashed, and
/// its images are not touched (they were stored with it); anything else is encoded as before, so a
/// lost or stale writer state only costs time, never data (card #335).
fn write_save_hinted(db: &mut Db, written: &mut Written, chunked: bool, row: &mut SessionRow, t: &mut Transcript, dirty: Option<&[bool]>) -> moe_db::Result<usize> {
    if !chunked {
        // No backup, no new format: the whole transcript in the row, as before slices existed.
        row.transcript = serde_json::to_string(&*t).unwrap_or_else(|_| "{}".into());
        let imgs = t.images();
        let blobs: Vec<(&str, &str, &[u8])> = imgs.iter().map(|i| (i.sha256(), i.mime.as_str(), &*i.bytes)).collect();
        db.save_session_with_blobs(row, &blobs)?;
        written.remove(&row.key);
        return Ok(row.transcript.len());
    }
    let old = written.get(&row.key);
    let mut hashes = Vec::with_capacity(t.items.len().div_ceil(CHUNK));
    let mut bodies: Vec<(usize, String)> = vec![];
    let mut fresh: Vec<&[moe_core::Item]> = vec![];
    for (i, c) in t.items.blocks().enumerate() {
        let known = old.and_then(|o| o.get(i)).copied();
        if let (Some(h), Some(false)) = (known, dirty.and_then(|d| d.get(i)).copied()) {
            hashes.push(h);
            continue;
        }
        let body = serde_json::to_string(c).unwrap_or_else(|_| "[]".into());
        let h = hash_of(&body);
        if known != Some(h) {
            bodies.push((i, body));
            fresh.push(c);
        }
        hashes.push(h);
    }
    row.transcript = serde_json::to_string(&t.clone_without_items()).unwrap_or_else(|_| "{}".into());
    let blobs_of: Vec<&moe_core::Img> = if dirty.is_some() { images_in(&fresh) } else { images_in(&t.items.blocks().collect::<Vec<_>>()) };
    let blobs: Vec<(&str, &str, &[u8])> = blobs_of.iter().map(|i| (i.sha256(), i.mime.as_str(), &*i.bytes)).collect();
    let changed: Vec<(usize, &str)> = bodies.iter().map(|(i, b)| (*i, b.as_str())).collect();
    let bytes = row.transcript.len() + changed.iter().map(|(_, b)| b.len()).sum::<usize>();
    db.save_session_chunked(row, &blobs, &changed, Some(hashes.len()))?;
    note_pictures(&row.key, &blobs);
    written.insert(row.key.clone(), hashes);
    Ok(bytes)
}

/// Images with bytes in some slices of items.
fn images_in<'a>(slices: &[&'a [moe_core::Item]]) -> Vec<&'a moe_core::Img> {
    use moe_core::Item;
    slices
        .iter()
        .flat_map(|c| c.iter())
        .flat_map(Item::pictures)
        .filter(|i| !i.bytes.is_empty())
        .collect()
}

fn enqueue(job: Job) {
    let tx = WRITER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    crate::iostats::enqueued(false);
    if tx.send(job).is_err() {
        crate::iostats::dequeued(false);
        tracing::error!("store writer is gone; change not saved");
    }
}

/// Which jobs of a batch to skip: a save or delete followed by another job for the same session
/// before the next flush (the later one decides the final row).
fn superseded(batch: &[Job]) -> Vec<bool> {
    (0..batch.len())
        .map(|i| {
            let Some(k) = batch[i].key() else { return false };
            batch[i + 1..].iter().take_while(|j| !j.is_barrier()).any(|j| j.key() == Some(k))
        })
        .collect()
}

/// Queues one blob GC a few minutes after launch (at most once per run), behind any pending saves.
fn schedule_gc() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("moe-blob-gc".into()).spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(180));
            enqueue(Job::Gc);
        });
    });
}

/// Starts the storage migration (compressed slices, images as files) shortly after launch, once per
/// run. It does nothing when the database is already converted.
fn schedule_storage_migration() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("moe-storage-migration".into()).spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(20));
            enqueue(Job::Migrate);
        });
    });
}

/// Blocks until every save and delete sent so far is on disk (before quitting), for at most 30 s.
pub fn flush() {
    flush_within(std::time::Duration::from_secs(30));
}

/// [`flush`] with a bound of its own; false (and an error in the log) when the writer did not finish in time.
pub fn flush_within(limit: std::time::Duration) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    enqueue(Job::Flush(tx));
    let ok = rx.recv_timeout(limit).is_ok();
    if !ok {
        tracing::error!(limit_ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX), "store writer did not finish in time; some sessions may not be saved");
    }
    ok
}

/// The row to store; None for a session whose saved transcript could not be read.
fn row_of(s: &Session, parent_key: Option<&str>) -> Option<SessionRow> {
    // Not loaded yet: saving would write an empty transcript over the real one.
    if s.transcript_unreadable || !s.transcript_loaded {
        return None;
    }
    Some(row_fields(s, parent_key))
}

/// A loaded session as the database keeps it: its row, and the slices of its transcript.
pub(crate) fn whole_row(s: &Session) -> (SessionRow, Vec<String>) {
    let slices = s.t.items.blocks().map(|b| serde_json::to_string(b).unwrap_or_default()).collect();
    (SessionRow { transcript: rest_json(&s.t), ..row_fields(s, None) }, slices)
}

/// The row's columns from the session, with an empty transcript.
fn row_fields(s: &Session, parent_key: Option<&str>) -> SessionRow {
    SessionRow {
        key: s.key.clone(),
        agent: s.agent.code().into(),
        cwd: s.cwd.display().to_string(),
        title: s.title.clone(),
        level: Some(s.level.code().into()),
        model: s.model.clone(),
        effort: s.effort.clone(),
        branch: s.branch_name.clone(),
        parent: parent_key.map(str::to_string),
        archived: s.archived,
        perm_mode: s.perm_mode.clone(),
        last_activity: secs(s.last_activity),
        role: s.role.clone(),
        card_id: s.card_id,
        worktree: s.worktree.as_ref().map(|w| w.display().to_string()),
        acp_id: s.acp_id.clone(),
        // Saved together with the transcript: a reattach replays exactly what came after.
        last_seq: s.last_seq as i64,
        profile_id: s.profile_id.clone(),
        contract: s.contract.as_ref().and_then(|c| serde_json::to_string(c).ok()),
        transcript: String::new(),
    }
}

pub fn delete(key: &str) {
    forget(key);
    LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(key);
    enqueue(Job::Delete(key.to_string()));
}

/// The sidebar order, first to last.
pub fn set_order(keys: &[String]) {
    with("session order", |db| db.set_order(keys));
}

/// Earlier versions' JSON session files → rows (once).
fn import_json() {
    if read("import flag", |db| db.setting("imported_json")).flatten().is_some() {
        return;
    }
    let dir = data_dir().join("sessions");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).map_or_default(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect());
    files.sort();
    let mut n = 0;
    for f in files {
        let v = match std::fs::read(&f).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(file = %f.display(), error = %e, "old session file unreadable; not imported");
                continue;
            }
        };
        let s = |k: &str| v[k].as_str().map(str::to_string);
        let level: Level = serde_json::from_value(v["level"].clone()).unwrap_or_default();
        let row = SessionRow {
            key: s("key").unwrap_or_default(),
            agent: s("agent").unwrap_or_default(),
            cwd: s("cwd").unwrap_or_default(),
            title: s("title").unwrap_or_default(),
            level: Some(level.code().into()),
            model: s("model"),
            effort: s("effort"),
            branch: s("branch"),
            parent: s("parent"),
            archived: v["archived"].as_bool().unwrap_or(false),
            perm_mode: s("perm_mode").unwrap_or_else(|| "default".into()),
            last_activity: v["last_activity"].as_i64().unwrap_or(0),
            role: "chat".into(),
            transcript: v["transcript"].to_string(),
            ..Default::default()
        };
        if !row.key.is_empty() && with("import session", |db| db.save_session(&row)).is_some() {
            n += 1;
        }
    }
    with("import flag", |db| db.set_setting("imported_json", "1"));
    tracing::info!(count = n, from = %dir.display(), "old JSON sessions imported into SQLite");
}

/// An unloaded session from its stored row, with its bookkeeping seeded as saved (card #336).
fn session_from_row(r: SessionRow, next_id: &mut impl FnMut() -> u64) -> Option<(Session, Option<String>)> {
    let agent = AgentKind::from_code(&r.agent)?;
    let level = r.level.as_deref().and_then(|l| Level::ALL.into_iter().find(|x| x.code() == l)).unwrap_or_default();
    let mut s = Session::new(next_id(), agent, PathBuf::from(&r.cwd), level);
    s.key = r.key;
    s.title = r.title;
    s.model = r.model;
    s.effort = r.effort;
    // A row without a branch gets it from git in the launch probe (card #285), not here.
    s.branch_name = r.branch;
    s.archived = r.archived;
    s.perm_mode = r.perm_mode;
    s.role = r.role;
    s.card_id = r.card_id;
    s.worktree = r.worktree.map(PathBuf::from);
    s.acp_id = r.acp_id;
    s.last_seq = r.last_seq.max(0) as u64;
    s.profile_id = r.profile_id;
    // One that cannot be read lets nothing change.
    s.contract = r.contract.map(|c| serde_json::from_str(&c).unwrap_or_default());
    s.last_activity = UNIX_EPOCH + std::time::Duration::from_secs(r.last_activity.max(0) as u64);
    s.transcript_loaded = false;
    // On disk as read: what a quit compares against until something changes it. A later load
    // seeds the transcript part against this same text, never against the session as it is by then.
    let fp_row = row_fields(&s, r.parent.as_deref());
    note_saved(&s.key, fingerprint(&fp_row, None));
    LOADED_ROW.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(s.key.clone(), fingerprint_text(&fp_row, None));
    Some((s, r.parent))
}

/// Saved sessions in sidebar order, with ids from `next_id` on, parents linked by key. Only the
/// rows: titles and metadata, no transcripts. Each session is `transcript_loaded == false` until
/// `load_transcripts` fills it in (card #285), and is not saved before that.
pub fn load_rows(mut next_id: impl FnMut() -> u64) -> Vec<Session> {
    import_json();
    schedule_gc();
    schedule_storage_migration();
    // The locks of a move come with the rows or not at all: one that waits must not open as any other (ADR 0238).
    let (rows, moves) = read("load sessions", |db| Ok((db.session_rows()?, db.moves()?))).unzip();
    // Uploads of sessions that no longer exist; skipped by the sweep itself when the read failed or brought nothing (card #731).
    crate::uploads::sweep(&data_dir(), rows.as_ref().map(|r| r.iter().map(|r| r.key.clone()).collect()).as_ref());
    let rows = rows.unwrap_or_default();
    let mut out: Vec<(Session, Option<String>)> = vec![];
    for r in rows {
        if let Some(entry) = session_from_row(r, &mut next_id) {
            out.push(entry);
        }
    }
    crate::moving::lock(out.iter_mut().map(|(s, _)| s), &moves.unwrap_or_default());
    let keys: Vec<(String, u64)> = out.iter().map(|(s, _)| (s.key.clone(), s.id)).collect();
    tracing::info!(count = out.len(), "session rows loaded; transcripts follow");
    out.into_iter()
        .map(|(mut s, parent)| {
            s.parent = parent.and_then(|p| keys.iter().find(|(k, _)| *k == p).map(|(_, id)| *id));
            s
        })
        .collect()
}

/// One session's transcript as read in the background.
pub struct LoadedTranscript {
    pub key: String,
    /// Err(the stored text, row and slices) when it could not be parsed.
    pub t: Result<Transcript, (String, String)>,
    /// What to treat as already saved once `t` is applied (card #336); None when nothing can be trusted.
    pub seed: Option<Seed>,
}

/// Reads and parses the transcripts of `keys` (row part, slices, image blobs), off the UI thread.
/// One session at a time: the stored text of a session is let go before the next is read. All of them at once took as much memory
/// again as the transcripts, and the process kept it (MOE-1215).
pub fn load_transcripts(db: &Db, keys: &[String]) -> moe_db::Result<Vec<LoadedTranscript>> {
    let started = std::time::Instant::now();
    let mut out = Vec::with_capacity(keys.len());
    for key in keys {
        out.extend(load_transcript(db, key)?);
    }
    tracing::info!(count = out.len(), ms = started.elapsed().as_millis() as u64, "transcripts loaded");
    Ok(out)
}

/// Counts, for the tests, the sessions whose stored text a load holds: `(now, the most at once)` on this thread.
#[cfg(test)]
struct RawHeld(usize);

#[cfg(test)]
thread_local!(static RAW_HELD: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) });

#[cfg(test)]
impl RawHeld {
    fn new(n: usize) -> Self {
        let (now, most) = RAW_HELD.get();
        RAW_HELD.set((now + n, most.max(now + n)));
        Self(n)
    }
}

#[cfg(test)]
impl Drop for RawHeld {
    fn drop(&mut self) {
        let (now, most) = RAW_HELD.get();
        RAW_HELD.set((now - self.0, most));
    }
}

/// The transcript of `key`; none when there is no such session.
fn load_transcript(db: &Db, key: &String) -> moe_db::Result<Vec<LoadedTranscript>> {
    let parts = db.transcript_parts(std::slice::from_ref(key))?;
    #[cfg(test)]
    let _held = RawHeld::new(parts.len());
    // Per key: the stored slice bodies, kept for the seed after the fix-ups below (card #336).
    let mut bodies: std::collections::HashMap<String, (bool, Vec<String>)> = std::collections::HashMap::new();
    let mut out: Vec<LoadedTranscript> = parts
        .into_iter()
        .map(|(key, row, slices)| {
            let mut inline_empty = false;
            let parsed = serde_json::from_str::<Transcript>(&row).and_then(|mut t| {
                inline_empty = t.items.is_empty();
                t.items = merge_items(t.items.take(), &slices)?.into();
                Ok(t)
            });
            let t = match parsed {
                Ok(mut t) => {
                    // An unanswered prompt can still be answered when its agent lives on under its
                    // holder; otherwise its process is gone and nothing could answer it.
                    if !moe_acp::hold::alive(&key) {
                        t.items.retain(|it| !matches!(it, moe_core::Item::Permission(p) if p.answer.is_none()));
                    }
                    mark_moe_messages(&mut t);
                    bodies.insert(key.clone(), (inline_empty, slices));
                    Ok(t)
                }
                Err(e) => Err((e.to_string(), [row.as_str()].into_iter().chain(slices.iter().map(String::as_str)).collect::<Vec<_>>().join("\n"))),
            };
            LoadedTranscript { key, t, seed: None }
        })
        .collect();
    for l in &mut out {
        if let Ok(t) = &mut l.t {
            t.normalize_mcp();
        }
    }
    // Images are saved by hash. A client asks for the ones it shows, by that hash, so their bytes stay on the disk: those of fifty
    // conversations were half a gigabyte, read at each start (MOE-1294).
    if !HOLDS_PICTURES.load(std::sync::atomic::Ordering::Relaxed) {
        seed_all(&mut out, &bodies);
        return Ok(out);
    }
    // Fetch every blob in one query.
    let hashes: Vec<String> = out.iter_mut().filter_map(|l| l.t.as_mut().ok()).flat_map(moe_core::Transcript::unresolved_hashes).collect();
    if !hashes.is_empty() {
        // If the query fails the images stay unresolved (hash kept), so a save never drops them.
        match db.get_blobs(&hashes) {
            Ok(blobs) => {
                for l in &mut out {
                    if let Ok(t) = &mut l.t {
                        t.resolve_images(|h| blobs.get(h).cloned());
                    }
                }
            }
            Err(e) => tracing::warn!(error = %e, "load image blobs failed; images stay unresolved"),
        }
    }
    seed_all(&mut out, &bodies);
    Ok(out)
}

/// The previous app draws the pictures of a transcript from the transcript itself, so its process keeps them in memory.
pub static HOLDS_PICTURES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The pictures a save wrote, by session, until the Host lets its copies go.
static WRITTEN_PICTURES: LazyLock<Mutex<Vec<(String, Vec<String>)>>> = LazyLock::new(Default::default);

fn note_pictures(key: &str, blobs: &[(&str, &str, &[u8])]) {
    if !blobs.is_empty() && !HOLDS_PICTURES.load(std::sync::atomic::Ordering::Relaxed) {
        let hashes = blobs.iter().map(|(hash, ..)| (*hash).to_string()).collect();
        WRITTEN_PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((key.to_string(), hashes));
    }
}

/// Lets go of the pictures the last saves wrote, once each is seen on the disk (MOE-1294). An agent that looks at a screen every few
/// minutes brought some megabytes each time, and they stayed until Moe closed.
pub fn release_pictures(sessions: &mut crate::kept::Sessions) {
    let written = std::mem::take(&mut *WRITTEN_PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for (key, hashes) in written {
        let Some(s) = sessions.iter_mut().find(|s| s.key == key && s.transcript_loaded) else { continue };
        let there = |hash: &String| read("picture", |db| db.blob_head(hash, 1)).flatten().is_some_and(|b| !b.is_empty());
        let there = hashes.into_iter().filter(there).collect();
        let freed = s.t.release_pictures(&there);
        if freed == 0 {
            continue;
        }
        tracing::debug!(sid = s.id, pictures = there.len(), bytes = freed, "pictures left to the disk");
        // What was last sent holds the block as it was, with the bytes; the new one says the same.
        if let Some(sent) = SENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_mut(&key) {
            for (old, new) in sent.iter_mut().zip(s.t.items.shared()) {
                if !Arc::ptr_eq(old, new) && old == new {
                    *old = new.clone();
                }
            }
        }
    }
}

/// The bytes of a picture that is only named in a transcript; the one that stands for it when they are gone.
pub fn whole_picture(img: moe_core::Img) -> moe_core::Img {
    img.filled(|hash| read("picture", |db| db.get_blob(hash)).flatten())
}

/// How large a picture is, from the start of its file. Kept: the same pages are read again and again.
pub fn picture_size(img: &moe_core::Img) -> Option<(u32, u32)> {
    /// Past the notes a camera leaves before the size.
    const HEAD: u64 = 256 * 1024;
    static SIZES: LazyLock<Mutex<std::collections::HashMap<String, (u32, u32)>>> = LazyLock::new(Default::default);
    let of = |bytes: &[u8]| imagesize::blob_size(bytes).ok().and_then(|s| Some((u32::try_from(s.width).ok()?, u32::try_from(s.height).ok()?)));
    if !img.is_stub() {
        return of(&img.bytes);
    }
    let sizes = || SIZES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(known) = sizes().get(img.sha256()) {
        return Some(*known);
    }
    let size = read("picture size", |db| db.blob_head(img.sha256(), HEAD)).flatten().and_then(|head| of(&head))?;
    sizes().insert(img.sha256().to_string(), size);
    Some(size)
}

/// Seeds last, from the transcripts exactly as they will be applied. A slice is trusted only when
/// encoding it again gives the stored bytes (items resolved by hash serialize as saved), so
/// every fix-up before shows as a dirty slice instead of being hidden (card #336).
fn seed_all(out: &mut [LoadedTranscript], bodies: &std::collections::HashMap<String, (bool, Vec<String>)>) {
    for l in out {
        let (Ok(t), Some((true, stored))) = (&l.t, bodies.get(&l.key)) else { continue };
        let blocks: Vec<(usize, &[moe_core::Item])> = t.items.blocks().enumerate().collect();
        let slices = each(&blocks, |(i, c)| stored.get(*i).filter(|b| moe_core::items_to_json(c).is_ok_and(|e| e == **b)).map(|b| hash_of(b)));
        // Slices on disk that the items no longer fill (a fix-up removed some) are not a clean state.
        if stored.len() == slices.len() {
            l.seed = Some(Seed { rest_json: rest_json(t), slices });
        }
    }
}

/// Saved before Moe marked its own messages: recognize them by their opening.
fn mark_moe_messages(t: &mut Transcript) {
    for it in &mut t.items {
        if let moe_core::Item::User { text, system: system @ None, .. } = it {
            *system = if text.starts_with("You are Moe's orchestrator") {
                Some("orchestrator".into())
            } else if text.starts_with("You are a Moe worker") {
                Some("worker".into())
            } else if text.starts_with("[moe] ") {
                Some("note".into())
            } else {
                None
            };
        }
    }
}

/// Backs up the stored text of a transcript that could not be parsed. Err when the backup failed
/// too: then the session must never be saved over the stored row.
pub fn back_up_unreadable(key: &str, error: &str, raw: &str) -> bool {
    match backup_unreadable_transcript(&data_dir().join("corrupt-transcripts"), key, raw) {
        Ok(path) => {
            tracing::error!(key, error, backup = %path.display(), "transcript unreadable; backed up original and continuing so new turns are saved");
            true
        }
        Err(be) => {
            tracing::error!(key, error, backup_error = %be, "transcript unreadable and backup failed; session kept without history and never saved over the stored row");
            false
        }
    }
}

/// Saves a copy of an unreadable transcript so the original data is never lost, allowing the
/// session to continue saving new turns normally.
fn backup_unreadable_transcript(dir: &std::path::Path, key: &str, raw: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let safe_key: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let ts = secs(SystemTime::now());
    let path = dir.join(format!("{safe_key}-{ts}.json"));
    std::fs::write(&path, raw)?;
    Ok(path)
}

/// Settings key holding the pending queues (ADR 0038). Production has this one key, always.
const PENDING_KEY: &str = "pending_queues";

/// Test harness only (card #706): the in-memory database is one per process, so `pending_queues` would be one row for every `Host` the
/// binary ever made, and a Host left over from an earlier scenario could save over the scenario that runs now. A scenario names a
/// suffix; every Host made while it is set keeps its queues under `pending_queues#<suffix>` for its whole life.
#[cfg(any(test, feature = "test-support"))]
static SCENARIO: Mutex<Option<String>> = Mutex::new(None);

/// Starts a test scenario: Hosts made from now on (and `load_pending`) use a pending row of their own. Hosts made before keep theirs.
#[cfg(any(test, feature = "test-support"))]
pub fn begin_pending_scenario(name: &str) {
    *SCENARIO.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(name.to_string());
}

/// The settings key a Host made now saves its queues under (and reads at restore): [`PENDING_KEY`], except in a test scenario.
pub fn pending_key() -> String {
    scoped_key(PENDING_KEY)
}

/// `base`, or `base#<scenario>` while a test scenario is set (card #713: `perm_rules` is a whole-list row like `pending_queues`).
pub fn scoped_key(base: &str) -> String {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(name) = SCENARIO.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_deref() {
        return format!("{base}#{name}");
    }
    base.to_string()
}

/// The text moe-io wrote last (or loaded at startup) per key; only moe-io's closure compares and sets it.
static PENDING_LAST: Mutex<Option<std::collections::HashMap<String, String>>> = Mutex::new(None);

/// Records what the database already holds under `key`, so the first save of an unchanged queue is skipped.
pub fn note_pending_saved(key: &str, json: String) {
    let key = key.to_string();
    // On moe-io, in order with the saves already queued, so it cannot overtake one and desync the dedupe.
    send("note pending saved", move |_| {
        PENDING_LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_default().insert(key, json);
        Ok(())
    });
}

/// Saves the pending queues under `key` (card #504): base64, JSON and the write run on moe-io, in queue order with every other
/// op, so of two saves the later one is what the database holds. An empty snapshot clears them; an unchanged
/// text is skipped. Before the first non-empty write, moe.db is copied once to
/// backups/moe-pre-pending-<secs>.db (ADR 0038). Quit's `flush` drains it.
pub fn save_pending(key: &str, staged: crate::pending::Staged) {
    let key = key.to_string();
    send("save pending queues", move |db| {
        let snap = staged.finish();
        let json = snap.to_json();
        let mut last = PENDING_LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let last = last.get_or_insert_default();
        if last.get(&key).map(String::as_str) == Some(json.as_str()) {
            return Ok(());
        }
        if !snap.is_empty() && db.setting("pending_backup")?.is_none() {
            let dir = data_dir().join("backups");
            let path = dir.join(format!("moe-pre-pending-{}.db", secs(SystemTime::now())));
            match std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| db.backup_to(&path).map_err(|e| e.to_string())) {
                Ok(()) => db.set_setting("pending_backup", &path.display().to_string())?,
                // A setting is additive and old builds ignore it: the copy is a courtesy, not a gate.
                Err(e) => tracing::warn!(error = %e, "database backup before pending queues failed; saving anyway"),
            }
        }
        db.set_setting(&key, &json)?;
        last.insert(key, json);
        Ok(())
    });
}

/// The stored `pending_queues` text ("{}" when none), read after the writer's queue drained (tests, via `flush`).
#[cfg(test)]
pub fn pending_json() -> String {
    let key = pending_key();
    read("test: pending json", move |db| db.setting(&key)).flatten().unwrap_or_else(|| "{}".into())
}

/// The queues under the current key (what a Host made now restores).
pub fn load_pending() -> crate::pending::Snapshot {
    load_pending_of(&pending_key())
}

/// The queues saved under `key`.
pub fn load_pending_of(key: &str) -> crate::pending::Snapshot {
    let key = key.to_string();
    read("load pending queues", move |db| db.setting(&key)).flatten().map_or_default(|t| crate::pending::Snapshot::from_json(&t))
}

/// Tests that write sessions through the shared store take this, so they do not interleave with the quit tests.
#[cfg(test)]
pub(crate) static STORE_TESTS: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod memory;

#[cfg(test)]
mod tests {
    #[test]
    fn keys_made_back_to_back_never_repeat_and_sort() {
        let keys: Vec<String> = (0..10_000).map(|_| new_key()).collect();
        let set: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(set.len(), keys.len());
        assert!(keys.windows(2).all(|w| u64::from_str_radix(&w[0], 16).unwrap() < u64::from_str_radix(&w[1], 16).unwrap()));
    }

    use super::*;

    #[test]
    fn a_cold_key_is_unset_and_never_read() {
        // `get` has no loader: a key that was never loaded or written is None, not a database read.
        let c = SettingsCache::default();
        assert_eq!(c.get("autopilot:/p"), None);
        assert_eq!(setting("a-key-nobody-ever-wrote"), None);
    }

    #[test]
    fn settings_cache_write_shows_at_once_and_invalidates_a_racing_load() {
        let mut c = SettingsCache::default();
        assert!(c.apply(vec![("k".into(), "a".into())], 0));
        assert_eq!(c.get("k").as_deref(), Some("a"));
        // A load starts (generation 0), then this process writes: the load's rows are older and dropped.
        let started = c.generation;
        c.put("k", "w");
        assert!(!c.apply(vec![("k".into(), "old".into())], started));
        assert_eq!(c.get("k").as_deref(), Some("w"));
        // The next load, started after the write, wins and carries other processes' writes.
        assert!(c.apply(vec![("k".into(), "other".into())], c.generation));
        assert_eq!(c.get("k").as_deref(), Some("other"));
    }

    #[test]
    fn a_load_replaces_the_cache_so_removed_keys_go_unset() {
        let mut c = SettingsCache::default();
        c.put("gone", "1");
        assert!(c.apply(vec![("k".into(), "v".into())], c.generation));
        assert_eq!(c.get("gone"), None);
    }

    #[test]
    fn a_session_with_an_unreadable_transcript_is_never_saved() {
        let mut s = Session::new(1, AgentKind::Claude, PathBuf::from("/tmp"), Level::default());
        assert!(row_of(&s, None).is_some());
        s.transcript_unreadable = true;
        assert!(row_of(&s, None).is_none(), "saving would write {{}} over the real transcript");
    }

    #[test]
    fn unreadable_transcript_backup_preserves_original_and_allows_new_turns() {
        let dir = moe_tmp::TempPath::new("moe-corrupt-backup", "");
        let _ = std::fs::remove_dir_all(&dir);
        let raw = r#"{"items": [broken json"#;
        let path = backup_unreadable_transcript(&dir, "abc/123", raw).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
        let mut s = Session::new(1, AgentKind::Claude, PathBuf::from("/tmp"), Level::default());
        s.t.items.push(moe_core::Item::User { text: "new turn".into(), images: vec![], files: vec![], at: 0, system: None });
        assert!(row_of(&s, None).is_some(), "backed-up session saves new turns");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The guard removes the db and its -wal/-shm on Drop (card #305), even when an assert fails.
    fn temp_db(name: &str) -> (Db, moe_tmp::TempPath) {
        // A directory of its own: image files go to `objects/` beside the database (card #300).
        let p = moe_tmp::TempPath::dir(&format!("moe-store-{name}"));
        let db = Db::open(&p.path().join("moe.db")).unwrap();
        // The slice format is on for every test database. A writer on a fresh one would copy it to
        // `backups/moe-pre-chunks-<secs>.db` (VACUUM INTO refuses an existing file), so two tests
        // in the same second made the second backup fail, the writer fell back to inline saves and
        // flipped the process-wide `CHUNKED` to 2 under tests that were mid-quit (card #575).
        db.set_setting("chunks_backup", "test").unwrap();
        (db, p)
    }

    fn with_images(key: &str, imgs: Vec<moe_core::Img>) -> (SessionRow, Transcript) {
        let mut t = Transcript::default();
        t.push_user("hi".into(), imgs);
        (SessionRow { key: key.into(), agent: "claude".into(), cwd: "/x".into(), perm_mode: "default".into(), role: "chat".into(), ..Default::default() }, t)
    }

    fn load(db: &Db, key: &str) -> Transcript {
        let row = db.sessions().unwrap().into_iter().find(|r| r.key == key).unwrap();
        let mut t: Transcript = serde_json::from_str(&row.transcript).unwrap();
        t.items = merge_items(t.items.take(), &db.all_chunks().unwrap().remove(key).unwrap_or_default()).unwrap().into();
        let blobs = db.get_blobs(&t.unresolved_hashes()).unwrap();
        t.resolve_images(|h| blobs.get(h).cloned());
        t
    }

    fn loaded_seed_is_clean(db: &Db) -> bool {
        let all = load_transcripts(db, &["a".to_string()]).unwrap();
        all.iter().all(|l| l.seed.as_ref().is_some_and(|s| s.slices.iter().all(Option::is_some)))
    }

    /// MOE-1294: what a client is told of a picture that is only named, and what goes to the agent when its message is sent again.
    #[test]
    fn a_picture_left_on_the_disk_says_its_size_and_comes_whole_when_it_is_sent_again() {
        // A PNG of 3 by 2, and what an editor may leave after it.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x03\0\0\0\x02\x08\x06\0\0\0".to_vec();
        png.extend(vec![7; 400_000]);
        let img = moe_core::Img::new("image/png", png);
        with("test", |db| db.put_blob(img.sha256(), "image/png", &img.bytes)).unwrap();
        let mut t = Transcript::default();
        t.push_user("look".into(), vec![img.clone()]);
        let back: Transcript = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        let moe_core::Item::User { images, .. } = &back.items[0] else { panic!("a message") };
        assert!(images[0].is_stub());
        assert_eq!((images[0].clone(), picture_size(&images[0])), (img.clone(), Some((3, 2))), "the same picture, with its size");
        let (text, whole, _) = crate::sessions::user_message(&back, 0).unwrap();
        assert_eq!((text.as_str(), whole[0].bytes.len()), ("look", img.bytes.len()));
        // One whose file is gone is not sent as nothing.
        let lost = r#"{"items":[{"User":{"text":"x","images":[{"mime":"image/png","sha256":"HASH"}]}}],"usage":{"cost":null,"tokens":0,"ctx_used":0,"ctx_size":0,"turns":0,"agent_secs":0},"title":null,"commands":[]}"#.replace("HASH", &"0".repeat(64));
        let back: Transcript = serde_json::from_str(&lost).unwrap();
        assert_eq!(crate::sessions::user_message(&back, 0).unwrap().1[0].bytes, moe_core::Img::unavailable().bytes);
    }

    #[test]
    fn a_picture_of_a_live_conversation_leaves_the_memory_once_it_is_on_the_disk() {
        let mut s = Session::new(1, AgentKind::Claude, PathBuf::from("/tmp"), Level::default());
        s.key = "live-picture".into();
        let (seen, new) = (moe_core::Img::new("image/png", vec![1; 900]), moe_core::Img::new("image/png", vec![2; 900]));
        s.t.push_user("one".into(), vec![seen.clone()]);
        s.t.push_user("two".into(), vec![new.clone()]);
        // Written, and one of them not to be found there.
        with("test", |db| db.put_blob(seen.sha256(), "image/png", &seen.bytes)).unwrap();
        let blobs = [&seen, &new].map(|i| (i.sha256(), i.mime.as_str(), &*i.bytes));
        note_pictures(&s.key, &blobs);
        SENT.lock().unwrap().insert(s.key.clone(), s.t.items.shared().to_vec());
        let before = serde_json::to_string(&s.t).unwrap();
        let mut all = vec![s].into();
        release_pictures(&mut all);
        let s = &mut all[0];
        // Nobody holds the old block, and nothing is left to save.
        let sent = SENT.lock().unwrap().remove("live-picture").unwrap();
        assert!(sent.iter().zip(s.t.items.shared()).all(|(a, b)| Arc::ptr_eq(a, b)));
        assert_eq!(s.t.unresolved_hashes(), [seen.sha256()]);
        assert_eq!(imgs_of(&mut s.t), std::slice::from_ref(&new), "what is not on the disk stays");
        assert_eq!(serde_json::to_string(&s.t).unwrap(), before, "it is saved as it was");
        assert!(WRITTEN_PICTURES.lock().unwrap().iter().all(|(k, _)| k != "live-picture"));
    }

    fn imgs_of(t: &mut Transcript) -> Vec<moe_core::Img> {
        t.images().into_iter().cloned().collect()
    }

    #[test]
    fn rows_come_without_transcripts_and_the_transcripts_load_apart() {
        let (mut db, _p) = temp_db("lazy");
        let img = moe_core::Img::new("image/png", vec![9; 500]);
        let (mut row, mut t) = with_images("a", vec![img.clone()]);
        write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        let rows = db.session_rows().unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].transcript.is_empty(), "rows alone must not carry the transcript");
        let mut loaded = load_transcripts(&db, &["a".to_string(), "missing".to_string()]).unwrap();
        assert_eq!(loaded.len(), 1, "a key with no row is skipped");
        let mut got = loaded.remove(0).t.expect("parsed");
        assert_eq!(got.items.len(), 1);
        assert!(imgs_of(&mut got).is_empty(), "the bytes of the pictures stay on the disk");
        assert_eq!(got.unresolved_hashes(), [img.sha256()]);
        assert!(loaded_seed_is_clean(&db), "a picture known by its hash is no change to save");
    }

    /// Card #349: the host reads what is on disk unchanged, whichever format wrote it: zstd BLOB slices (ADR 0045), plain
    /// TEXT slices and rows of builds before it, a mix of both in one transcript, and the oldest shape, every item inline in the row.
    #[test]
    fn transcripts_load_the_same_from_legacy_text_zstd_blobs_a_mix_and_inline_rows() {
        let (mut db, _p) = temp_db("formats");
        let mut t = Transcript::default();
        for i in 0..(CHUNK * 2 + 20) {
            t.push_user(format!("message {i}"), vec![]);
        }
        let want = t.items.clone();
        let row_for = |key: &str| SessionRow { key: key.into(), agent: "claude".into(), cwd: "/x".into(), perm_mode: "default".into(), role: "chat".into(), ..Default::default() };
        for key in ["blob", "text", "mixed"] {
            write_save(&mut db, &mut Written::new(), true, &mut row_for(key), &mut t.clone()).unwrap();
        }
        // Three slices each. "text": everything TEXT. "mixed": the row and slice 1 TEXT, slices 0 and 2 stay BLOB.
        db.rewrite_as_legacy_text("text", true, &[0, 1, 2]).unwrap();
        db.rewrite_as_legacy_text("mixed", true, &[1]).unwrap();
        write_save(&mut db, &mut Written::new(), false, &mut row_for("inline"), &mut t.clone()).unwrap();
        let keys: Vec<String> = ["blob", "text", "mixed", "inline"].map(String::from).to_vec();
        let loaded = load_transcripts(&db, &keys).unwrap();
        assert_eq!(loaded.len(), 4);
        for l in loaded {
            let got = l.t.unwrap_or_else(|(e, _)| panic!("{}: {e}", l.key));
            assert_eq!(got.items, want, "{} reads unchanged", l.key);
        }
    }

    /// Cold-start numbers on a COPY of moe.db: `MOE_BENCH_DB=/copy/moe.db cargo test -p moe-host bench_cold_load -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs MOE_BENCH_DB, a copy of a real moe.db"]
    fn bench_cold_load() {
        let Ok(path) = std::env::var("MOE_BENCH_DB") else { return };
        let db = Db::open_read_only(std::path::Path::new(&path)).unwrap();
        let live: Vec<String> = db.session_rows().unwrap().into_iter().filter(|r| !r.archived).map(|r| r.key).collect();
        let t = std::time::Instant::now();
        let some = load_transcripts(&db, &live).unwrap();
        println!("background load of non-archived only ({}): {:?}", some.len(), t.elapsed());
    }

    #[test]
    fn rename_and_archive_of_an_unloaded_session_persist_and_leave_the_chunks_alone() {
        let (mut db, p) = temp_db("rowonly");
        let (mut row, mut t) = with_images("a", vec![]);
        for _ in 0..120 {
            t.push_user("x".into(), vec![]);
        }
        write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        let before = db.all_chunks().unwrap();
        let (acp_before, seq_before) = db.sessions().unwrap().iter().map(|r| (r.acp_id.clone(), r.last_seq)).next().unwrap();
        let mut s = Session::new(1, AgentKind::Claude, PathBuf::from("/x"), Level::default());
        s.key = "a".into();
        s.transcript_loaded = false;
        s.title = "renamed".into();
        s.archived = true;
        s.acp_id = Some("must-not-be-written".into());
        s.last_seq = 99;
        assert!(db.update_session_row(&row_fields(&s, None)).unwrap());
        drop(db);
        let db = Db::open(&p.path().join("moe.db")).unwrap();
        let r = db.sessions().unwrap().remove(0);
        assert_eq!((r.title.as_str(), r.archived), ("renamed", true));
        assert_eq!((r.acp_id, r.last_seq), (acp_before, seq_before), "the resume token goes with the transcript");
        assert_eq!(db.all_chunks().unwrap(), before, "chunks untouched");
        let mut loaded = load_transcripts(&db, &["a".to_string()]).unwrap();
        assert_eq!(loaded.remove(0).t.unwrap().items.len(), 121);
        // A missing row is not created.
        let mut ghost = row_fields(&s, None);
        ghost.key = "ghost".into();
        assert!(!db.update_session_row(&ghost).unwrap());
    }

    /// MOE-1522: what an agent may change outlives Moe, and one that cannot be read lets nothing change.
    #[test]
    fn the_contract_of_a_session_comes_back_from_its_row() {
        let one = moe_core::contract::Contract { files: vec!["docs".into()], never: vec!["Bash(git stash*)".into()] };
        let mut s = unloaded("contract-row", "t");
        s.contract = Some(one.clone());
        let back = |row: SessionRow| session_from_row(row, &mut || 9).unwrap().0;
        let row = row_fields(&s, None);
        assert_eq!(back(row.clone()).held(), Some(one));
        assert_eq!(back(SessionRow { contract: Some("broken".into()), ..row.clone() }).held(), Some(moe_core::contract::Contract::default()));
        assert_eq!(back(SessionRow { contract: None, ..row.clone() }).held(), None);
        assert_eq!(back(SessionRow { contract: None, role: moe_core::HELPER.into(), ..row }).held(), Some(moe_core::contract::Contract::default()), "a helper from before the contracts");
    }

    fn unloaded(key: &str, title: &str) -> Session {
        let mut s = Session::new(1, AgentKind::Claude, PathBuf::from("/x"), Level::default());
        s.key = key.into();
        s.title = title.into();
        s.transcript_loaded = false;
        s
    }

    fn seed_rows(db: &mut Db, keys: &[String]) {
        for k in keys {
            let mut row = row_fields(&unloaded(k, "t"), None);
            let mut t = Transcript::default();
            write_save(db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        }
    }

    #[test]
    fn quitting_with_unchanged_sessions_issues_zero_row_writes() {
        let (mut db, _p) = temp_db("quit-unchanged");
        let keys: Vec<String> = (0..50).map(|i| format!("quit-unchanged-{i}")).collect();
        // One set of sessions for the seed and the quit: `last_activity` is the creation second, and two sets built a
        // second apart differ in that column (a flake of 1 run in ~6 under load).
        let sessions: Vec<Session> = keys.iter().map(|k| unloaded(k, "t")).collect();
        for s in &sessions {
            let mut row = row_fields(s, None);
            let mut t = Transcript::default();
            write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        }
        let list: Vec<(&Session, Option<&str>)> = sessions.iter().map(|s| (s, None)).collect();
        // First quit of the run: nothing is known, so every row is a candidate...
        let (rows, fulls) = plan_quit(&list);
        assert_eq!((rows.len(), fulls.len()), (50, 0));
        // ...but the one transaction writes none of them: the columns equal what is stored.
        let batch: Vec<SessionRow> = rows.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(db.update_session_rows(&batch).unwrap(), 0, "unchanged rows are not written");
        for (r, fp) in &rows {
            note_saved(&r.key, *fp);
        }
        // Every later quit plans nothing at all.
        let (rows, fulls) = plan_quit(&list);
        assert_eq!((rows.len(), fulls.len()), (0, 0));
    }

    #[test]
    fn only_the_dirty_sessions_are_written_and_in_one_transaction() {
        let (mut db, p) = temp_db("quit-dirty");
        let keys: Vec<String> = (0..20).map(|i| format!("quit-dirty-{i}")).collect();
        seed_rows(&mut db, &keys);
        let mut sessions: Vec<Session> = keys.iter().map(|k| unloaded(k, "t")).collect();
        let list: Vec<(&Session, Option<&str>)> = sessions.iter().map(|s| (s, None)).collect();
        for (r, fp) in plan_quit(&list).0 {
            note_saved(&r.key, fp);
        }
        sessions[3].title = "renamed".into();
        sessions[7].archived = true;
        let list: Vec<(&Session, Option<&str>)> = sessions.iter().map(|s| (s, None)).collect();
        let (rows, _) = plan_quit(&list);
        assert_eq!(rows.iter().map(|(r, _)| r.key.as_str()).collect::<Vec<_>>(), vec!["quit-dirty-3", "quit-dirty-7"]);
        let batch: Vec<SessionRow> = rows.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(db.update_session_rows(&batch).unwrap(), 2);
        // Durable without any graceful close: reopen the file.
        drop(db);
        let db = Db::open(&p.path().join("moe.db")).unwrap();
        let got = db.sessions().unwrap();
        let by = |k: &str| got.iter().find(|r| r.key == k).unwrap().clone();
        assert_eq!(by("quit-dirty-3").title, "renamed");
        assert!(by("quit-dirty-7").archived);
        assert_eq!(by("quit-dirty-0").title, "t");
    }

    /// Runs `jobs` on a real writer loop with its own connection to `path`, then drains it like `flush`.
    fn run_writer(path: &std::path::Path, jobs: Vec<Job>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let db = Db::open(path).unwrap();
        let h = std::thread::Builder::new().name("moe-io-test".into()).spawn(move || writer_loop(rx, Some(db))).unwrap();
        for j in jobs {
            tx.send(j).unwrap();
        }
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        tx.send(Job::Flush(done_tx)).unwrap();
        done_rx.recv_timeout(std::time::Duration::from_secs(30)).expect("flush drains the writer");
        drop(tx);
        h.join().unwrap();
    }

    fn quit_through_writer(path: &std::path::Path, sessions: &[Session]) -> QuitStats {
        let list: Vec<(&Session, Option<&str>)> = sessions.iter().map(|s| (s, None)).collect();
        let (rows, fulls) = plan_quit(&list);
        let stats = QuitStats { sessions: list.len(), row_writes: rows.len(), full_saves: fulls.len() };
        let mut jobs = vec![];
        dispatch_quit(rows, fulls, &mut |j| jobs.push(j));
        run_writer(path, jobs);
        stats
    }

    /// A second connection that makes any write of a session titled "boom" fail, like a disk error mid-quit.
    fn poison(path: &std::path::Path, on: bool) {
        let c = rusqlite::Connection::open(path).unwrap();
        let sql = if on {
            "CREATE TRIGGER boom BEFORE UPDATE ON sessions WHEN NEW.title = 'boom' BEGIN SELECT RAISE(ABORT, 'boom'); END;"
        } else {
            "DROP TRIGGER boom;"
        };
        c.execute_batch(sql).unwrap();
    }

    #[test]
    fn a_quit_whose_writes_fail_leaves_every_dirty_session_dirty_and_the_retry_makes_them_durable() {
        let _one = super::STORE_TESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut db, p) = temp_db("quit-crash");
        let path = p.path().join("moe.db");
        let keys: Vec<String> = ["row-a", "row-b"].iter().map(|k| format!("quit-crash-{k}")).collect();
        seed_rows(&mut db, &keys);
        // A loaded session with stored content too.
        let loaded_key = "quit-crash-loaded".to_string();
        let mut loaded = unloaded(&loaded_key, "t");
        loaded.apply_transcript(Ok(Transcript::default()));
        let mut row = row_fields(&loaded, None);
        let mut t = Transcript::default();
        write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        drop(db);
        let mut sessions: Vec<Session> = keys.iter().map(|k| unloaded(k, "t")).collect();
        sessions.push(loaded);
        // A clean first quit: every candidate is checked, nothing is changed.
        quit_through_writer(&path, &sessions);
        // Everything becomes dirty, and the disk refuses the writes.
        for s in &mut sessions {
            s.title = "boom".into();
        }
        sessions[2].t.push_user("new message".into(), vec![]);
        poison(&path, true);
        let stats = quit_through_writer(&path, &sessions);
        assert_eq!((stats.row_writes, stats.full_saves), (2, 1));
        {
            let db = Db::open(&path).unwrap();
            assert!(db.sessions().unwrap().iter().all(|r| r.title == "t"), "failed batch is all or nothing");
        }
        // The process "restarts the quit": the same sessions are still planned.
        let list: Vec<(&Session, Option<&str>)> = sessions.iter().map(|s| (s, None)).collect();
        let (rows, fulls) = plan_quit(&list);
        assert_eq!((rows.len(), fulls.len()), (2, 1), "still dirty after the failure");
        // Disk is fine again: the retry makes all of it durable after a flush.
        poison(&path, false);
        for s in &mut sessions {
            s.title = "kept".into();
        }
        quit_through_writer(&path, &sessions);
        let db = Db::open(&path).unwrap();
        let got = db.sessions().unwrap();
        assert!(keys.iter().chain([&loaded_key]).all(|k| got.iter().find(|r| &r.key == k).is_some_and(|r| r.title == "kept")));
        assert_eq!(load(&db, &loaded_key).items.len(), 1, "the dirty loaded session's items are on disk after the flush");
        // And once durable, a further quit has nothing to write.
        let list: Vec<(&Session, Option<&str>)> = sessions.iter().map(|s| (s, None)).collect();
        let (rows, fulls) = plan_quit(&list);
        assert_eq!((rows.len(), fulls.len()), (0, 0));
    }

    /// Card #575: two writers on fresh test databases in the same second must both stay on slices. A
    /// writer without the `chunks_backup` setting copies the database to a file named by the second,
    /// `VACUUM INTO` refuses an existing file, and the loser flips the process-wide `CHUNKED` to 2.
    #[test]
    fn fresh_test_databases_never_race_for_the_pre_chunks_backup() {
        let _one = super::STORE_TESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, pa) = temp_db("chunks-race-a");
        let (b, pb) = temp_db("chunks-race-b");
        assert!(a.setting("chunks_backup").unwrap().is_some() && b.setting("chunks_backup").unwrap().is_some(), "test databases start with the slice format on");
        drop((a, b));
        for (p, key) in [(&pa, "chunks-race-a-1"), (&pb, "chunks-race-b-1")] {
            let mut t = Transcript::default();
            t.push_user("hi".into(), vec![]);
            let row = SessionRow { key: key.into(), agent: "claude".into(), cwd: "/x".into(), perm_mode: "default".into(), role: "chat".into(), ..Default::default() };
            run_writer(&p.path().join("moe.db"), vec![Job::Save(Box::new(row), Box::new(Snapshot::Full(t)))]);
            assert_eq!(CHUNKED.load(std::sync::atomic::Ordering::SeqCst), 1, "a fresh test database is saved in slices");
        }
    }

    #[test]
    fn a_loaded_session_is_dirty_only_when_items_or_header_changed() {
        let key = "quit-loaded-1";
        let mut s = unloaded(key, "t");
        s.apply_transcript(Ok(Transcript::default()));
        let list = [(&s, None)];
        assert_eq!(plan_quit(&list).1.len(), 1, "never saved this run: written whole");
        // As the save would leave it.
        let row = row_fields(&s, None);
        note_saved(key, fingerprint(&row, Some(&s.t)));
        snapshot_for_test(key, &s.t);
        assert_eq!(plan_quit(&list).1.len(), 0, "clean");
        s.t.push_user("hello".into(), vec![]);
        assert_eq!(plan_quit(&[(&s, None)]).1.len(), 1, "new item");
    }

    /// What `load_rows` + the background load + `apply_loaded` do at launch, on a database file.
    fn launch(path: &std::path::Path, loaded_keys: &[String]) -> Vec<Session> {
        let db = Db::open(path).unwrap();
        let mut n = 0;
        let mut sessions: Vec<Session> = db.session_rows().unwrap().into_iter().filter_map(|r| session_from_row(r, &mut || { n += 1; n })).map(|(s, _)| s).collect();
        for l in load_transcripts(&db, loaded_keys).unwrap() {
            let s = sessions.iter_mut().find(|s| s.key == l.key).unwrap();
            if s.apply_transcript(l.t) && let Some(seed) = l.seed {
                seed_loaded(&s.key, &s.t, seed);
            }
        }
        sessions
    }

    /// A database with `n_loaded` sessions of 120 items (3 slices) and `n_rows` rows without a transcript.
    fn launch_db(name: &str, n_loaded: usize, n_rows: usize) -> (moe_tmp::TempPath, std::path::PathBuf, Vec<String>) {
        let (mut db, p) = temp_db(name);
        let path = p.path().join("moe.db");
        // The slice format is on for this database: no backup copy into the real data directory.
        db.set_setting("chunks_backup", "test").unwrap();
        let mut loaded = vec![];
        for i in 0..n_loaded {
            let key = format!("{name}-loaded-{i}");
            let mut s = unloaded(&key, "t");
            s.transcript_loaded = true;
            for j in 0..120 {
                s.t.push_user(format!("message {j}"), vec![]);
            }
            let mut row = row_fields(&s, None);
            let mut t = s.t.clone();
            write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
            loaded.push(key);
        }
        seed_rows(&mut db, &(0..n_rows).map(|i| format!("{name}-row-{i}")).collect::<Vec<_>>());
        (p, path, loaded)
    }

    #[test]
    fn a_restart_right_after_launch_with_no_activity_writes_nothing() {
        let (_p, path, loaded) = launch_db("quit-seeded", 3, 10);
        let sessions = launch(&path, &loaded);
        assert_eq!(sessions.len(), 13);
        let stats = quit_through_writer(&path, &sessions);
        assert_eq!(stats, QuitStats { sessions: 13, row_writes: 0, full_saves: 0 });
    }

    #[test]
    fn an_edit_after_load_is_written_and_only_the_edit() {
        let (_p, path, loaded) = launch_db("quit-seeded-edit", 2, 3);
        let mut sessions = launch(&path, &loaded);
        // By key: the rows' order is not the seeding order, so `sessions[0]` may be `loaded[1]`.
        sessions.iter_mut().find(|s| s.key == loaded[0]).unwrap().t.push_user("after load".into(), vec![]);
        sessions.iter_mut().find(|s| s.key.ends_with("row-0")).unwrap().title = "renamed row".into();
        let stats = quit_through_writer(&path, &sessions);
        assert_eq!((stats.row_writes, stats.full_saves), (1, 1), "the edited transcript and the renamed row only");
        let db = Db::open(&path).unwrap();
        assert_eq!(load(&db, &loaded[0]).items.len(), 121);
        assert_eq!(load(&db, &loaded[1]).items.len(), 120);
        assert!(db.session_rows().unwrap().iter().any(|r| r.title == "renamed row"));
    }

    /// How many of the session's blocks the save bookkeeping holds as they are, without a copy.
    fn shared_with_sent(s: &Session) -> usize {
        SENT.lock().unwrap()[&s.key].iter().zip(s.t.items.shared()).filter(|(a, b)| Arc::ptr_eq(a, b)).count()
    }

    /// MOE-1215: knowing what was saved does not keep a second copy of the conversation.
    #[test]
    fn what_was_saved_shares_the_blocks_of_the_transcript() {
        let (_p, path, loaded) = launch_db("sent-shared", 1, 0);
        let mut sessions = launch(&path, &loaded);
        let s = &mut sessions[0];
        assert_eq!(shared_with_sent(s), 3, "all of them after the load");
        s.t.items[60] = user("edited");
        assert!(!items_in_sync(&s.key, &s.t), "the edit does not reach what was saved");
        assert_eq!(shared_with_sent(s), 2, "only the changed block is held apart");
        snapshot_for_test(&s.key, &s.t);
        assert_eq!(shared_with_sent(s), 3, "and the next save shares it again");
        // A walk that may write but changes nothing copies the blocks: still clean, and shared again at the next save.
        assert_eq!(s.t.items.iter_mut().count(), 120);
        assert_eq!((shared_with_sent(s), items_in_sync(&s.key, &s.t)), (0, true));
        snapshot_for_test(&s.key, &s.t);
        assert_eq!(shared_with_sent(s), 3);
    }

    /// MOE-1215: the stored text of a session is let go before the next one is read.
    #[test]
    fn a_load_holds_the_stored_text_of_one_session_at_a_time() {
        let (_p, path, loaded) = launch_db("one-at-a-time", 4, 0);
        let db = Db::open(&path).unwrap();
        RAW_HELD.set((0, 0));
        assert_eq!(load_transcripts(&db, &loaded).unwrap().len(), 4);
        assert_eq!(RAW_HELD.get(), (0, 1), "(held after the load, the most at once)");
    }

    /// MOE-1215: closing and opening again brings back every message, the ones changed or added after a load too.
    #[test]
    fn close_and_open_again_loses_no_message() {
        let (_p, path, loaded) = launch_db("reopen", 3, 2);
        let mut sessions = launch(&path, &loaded);
        for round in 0..3 {
            let s = sessions.iter_mut().find(|s| s.key == loaded[round % 2]).unwrap();
            s.t.items[round * 50] = user(&format!("edited in round {round}"));
            s.t.push_user(format!("new in round {round}"), vec![moe_core::Img::new("image/png", vec![round as u8 + 1; 500])]);
            let before: Vec<(String, Vec<moe_core::Item>)> = loaded.iter().map(|k| (k.clone(), sessions.iter().find(|s| s.key == *k).unwrap().t.items.to_vec())).collect();
            quit_through_writer(&path, &sessions);
            for k in &loaded {
                release_memory(k);
            }
            sessions = launch(&path, &loaded);
            for (k, items) in &before {
                assert_eq!(&sessions.iter().find(|s| s.key == *k).unwrap().t.items.to_vec(), items, "round {round}, {k}");
            }
        }
    }

    /// The seeded SENT has to come with the writer's hashes: a normal per-turn save of a seeded session
    /// sends only the changed slice and must not fail on "unchanged but never written".
    #[test]
    fn a_partial_save_of_a_seeded_session_keeps_the_untouched_slices() {
        let (_p, path, loaded) = launch_db("quit-seeded-partial", 1, 0);
        let mut sessions = launch(&path, &loaded);
        let s = &mut sessions[0];
        s.t.push_user("one more".into(), vec![]);
        let row = row_of(s, None).unwrap();
        CHUNKED.store(1, std::sync::atomic::Ordering::SeqCst);
        let job = Job::Save(Box::new(row), Box::new(snapshot(&s.key, &s.t)));
        run_writer(&path, vec![job]);
        let db = Db::open(&path).unwrap();
        assert_eq!(load(&db, &loaded[0]).items.len(), 121);
    }

    /// A load-time fix-up (here: a prompt nobody can answer is dropped) is not on disk, so the session is not "saved".
    #[test]
    fn a_load_time_fixup_leaves_the_session_dirty() {
        let (mut db, p) = temp_db("quit-seeded-fixup");
        let path = p.path().join("moe.db");
        let key = "quit-seeded-fixup-a".to_string();
        let mut s = unloaded(&key, "t");
        s.transcript_loaded = true;
        s.t.push_user("hi".into(), vec![]);
        let perm: moe_core::Permission = serde_json::from_value(serde_json::json!({"rpc_id": 1, "title": "Run", "command": "ls", "options": [], "answer": null})).expect("permission json");
        s.t.items.push(moe_core::Item::Permission(perm));
        let mut row = row_fields(&s, None);
        let mut t = s.t.clone();
        write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        drop(db);
        let sessions = launch(&path, &[key]);
        assert_eq!(sessions[0].t.items.len(), 1, "the unanswerable prompt was dropped at load");
        assert_eq!(plan_quit(&[(&sessions[0], None)]).1.len(), 1, "so it still has something to save");
    }

    /// Launch → quit on a COPY of moe.db: `MOE_BENCH_DB=/copy/moe.db cargo test -p moe bench_launch_then_quit -- --ignored --nocapture`.
    /// Loads every non-archived transcript like the app does and prints what a quit with no activity plans.
    #[test]
    #[ignore = "needs MOE_BENCH_DB, a copy of a real moe.db"]
    fn bench_launch_then_quit() {
        let Ok(path) = std::env::var("MOE_BENCH_DB") else { return };
        let db = Db::open(std::path::Path::new(&path)).unwrap();
        let mut n = 0;
        let (mut sessions, parents): (Vec<Session>, Vec<Option<String>>) = db.session_rows().unwrap().into_iter().filter_map(|r| session_from_row(r, &mut || { n += 1; n })).unzip();
        let keys: Vec<String> = sessions.iter().filter(|s| !s.archived).map(|s| s.key.clone()).collect();
        let t = std::time::Instant::now();
        let loaded = load_transcripts(&db, &keys).unwrap();
        println!("load + seed of {} transcripts: {:?}", loaded.len(), t.elapsed());
        let seeded = loaded.iter().filter(|l| l.seed.is_some()).count();
        for l in loaded {
            let s = sessions.iter_mut().find(|s| s.key == l.key).unwrap();
            if s.apply_transcript(l.t) && let Some(seed) = l.seed {
                seed_loaded(&s.key, &s.t, seed);
            }
        }
        let list: Vec<(&Session, Option<&str>)> = sessions.iter().zip(&parents).map(|(s, p)| (s, p.as_deref())).collect();
        let (rows, fulls) = plan_quit(&list);
        println!("seeded {seeded}; stats = sessions {}, row_writes {}, full_saves {}", list.len(), rows.len(), fulls.len());
    }

    fn snapshot_for_test(key: &str, t: &Transcript) {
        let mut sent = SENT.lock().unwrap();
        diff_slices(sent.entry(key.to_string()).or_default(), t);
    }

    /// Quit-save numbers on a COPY of moe.db: `MOE_BENCH_DB=/copy/moe.db cargo test -p moe bench_quit_rows -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs MOE_BENCH_DB, a copy of a real moe.db"]
    fn bench_quit_rows() {
        let Ok(path) = std::env::var("MOE_BENCH_DB") else { return };
        let mut db = Db::open(std::path::Path::new(&path)).unwrap();
        let rows: Vec<SessionRow> = db.session_rows().unwrap();
        let t = std::time::Instant::now();
        let n = db.update_session_rows(&rows).unwrap();
        println!("one transaction, {} unchanged rows: {:?}, rows written: {n}", rows.len(), t.elapsed());
        let t = std::time::Instant::now();
        for r in &rows {
            db.update_session_row(r).unwrap();
        }
        println!("old way, {} separate updates: {:?}", rows.len(), t.elapsed());
    }

    #[test]
    fn a_session_whose_transcript_has_not_loaded_is_never_saved() {
        let mut s = Session::new(1, AgentKind::Claude, PathBuf::from("/tmp"), Level::default());
        s.transcript_loaded = false;
        assert!(row_of(&s, None).is_none(), "saving would write an empty transcript over the real one");
        s.apply_transcript(Ok(Transcript::default()));
        assert!(row_of(&s, None).is_some());
    }

    #[test]
    fn save_then_load_resolves_blobs_and_shares_them_between_sessions() {
        let (mut db, p) = temp_db("share");
        let img = moe_core::Img::new("image/png", vec![7; 1000]);
        for k in ["a", "b"] {
            let (mut row, mut t) = with_images(k, vec![img.clone()]);
            write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        }
        assert_eq!(imgs_of(&mut load(&db, "a")), vec![img.clone()]);
        assert_eq!(imgs_of(&mut load(&db, "b")), vec![img]);
        let n: i64 = db.sessions().unwrap().len() as i64;
        assert_eq!(n, 2);
        assert_eq!(db.gc_blobs().unwrap(), 0, "both sessions reference the one blob");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn gc_keeps_the_pictures_of_a_view() {
        let (mut db, _p) = temp_db("view-gc");
        let img = moe_core::Img::new("image/png", vec![3; 500]);
        let (mut row, mut t) = with_images("a", vec![]);
        let step = moe_core::ViewStep { label: "open".into(), picture: Some(img.clone()), ok: Some(true), ..moe_core::ViewStep::default() };
        t.items.push(moe_core::Item::View { title: "t".into(), by: "Codex".into(), at: 1, steps: vec![step] });
        write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        assert_eq!(db.gc_blobs().unwrap(), 0);
        assert_eq!(db.get_blob(img.sha256()).unwrap().as_deref(), Some(&*img.bytes));
        assert_eq!(load(&db, "a").picture(img.sha256()), Some(&img));
    }

    #[test]
    fn gc_removes_only_unreferenced_blobs() {
        let (mut db, p) = temp_db("gc");
        let (mut row, mut t) = with_images("a", vec![moe_core::Img::new("image/png", vec![1; 50])]);
        write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        db.put_blob("orphan", "image/png", &[9]).unwrap();
        assert_eq!(db.gc_blobs().unwrap(), 1);
        assert!(db.get_blob("orphan").unwrap().is_none());
        assert_eq!(imgs_of(&mut load(&db, "a")).len(), 1);
        db.delete_session("a").unwrap();
        assert_eq!(db.gc_blobs().unwrap(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn a_missing_blob_loads_as_a_placeholder() {
        let (mut db, p) = temp_db("missing");
        let (mut row, mut t) = with_images("a", vec![moe_core::Img::new("image/png", vec![1; 50])]);
        write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        // Drop the blob while the row stays: delete the session, collect, put the row back alone.
        db.delete_session("a").unwrap();
        db.gc_blobs().unwrap();
        row.transcript = serde_json::to_string(&t).unwrap();
        db.save_session(&row).unwrap();
        let got = imgs_of(&mut load(&db, "a"));
        assert_eq!(got, vec![moe_core::Img::unavailable()]);
        let _ = std::fs::remove_file(p);
    }

    /// Card #157: 39 images of ~1 MB. Before: base64 inside the row on every save.
    #[test]
    fn the_saved_row_no_longer_carries_image_bytes() {
        let (mut db, p) = temp_db("size");
        let imgs: Vec<_> = (0..39u8).map(|n| moe_core::Img::new("image/png", vec![n; 1_000_000])).collect();
        let (mut row, mut t) = with_images("a", imgs.clone());
        write_save(&mut db, &mut Written::new(), true, &mut row, &mut t).unwrap();
        let before: usize = imgs.iter().map(|i| 4 * i.bytes.len().div_ceil(3)).sum();
        eprintln!("row size: before ~{before} bytes (base64), after {} bytes", row.transcript.len());
        assert!(row.transcript.len() < 10_000 && before > 50_000_000);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn a_later_job_for_the_same_session_supersedes_earlier_ones_until_a_flush() {
        let save = |k: &str| Job::Save(Box::new(SessionRow { key: k.into(), ..SessionRow::default() }), Box::default());
        let (tx, _rx) = std::sync::mpsc::channel();
        let batch = vec![save("a"), save("b"), Job::Delete("a".into()), save("a"), Job::Flush(tx), save("a")];
        assert_eq!(superseded(&batch), [true, false, true, false, false, false]);
    }

    /// Card #202: a save writes only the slices that changed, and the conversation loads back whole.
    #[test]
    fn a_save_writes_only_the_changed_slices() {
        let (mut db, p) = temp_db("slices");
        let (mut row, mut t) = with_images("a", vec![]);
        for i in 0..(CHUNK * 3) {
            t.push_user(format!("message {i} {}", "x".repeat(1000)), vec![]);
        }
        let mut w = Written::new();
        let first = write_save(&mut db, &mut w, true, &mut row, &mut t).unwrap();
        t.push_user("one more".into(), vec![]);
        let second = write_save(&mut db, &mut w, true, &mut row, &mut t).unwrap();
        let third = write_save(&mut db, &mut w, true, &mut row, &mut t).unwrap();
        eprintln!("bytes written: first {first}, one new item {second}, nothing new {third}");
        assert!(first > 100_000 && second < first / 2 && third < 2_000, "{first} {second} {third}");
        assert_eq!(load(&db, "a").items.len(), t.items.len());
        t.items.truncate(10);
        write_save(&mut db, &mut w, true, &mut row, &mut t).unwrap();
        assert_eq!(load(&db, "a").items.len(), 10, "slices past the end are dropped");
        let _ = std::fs::remove_file(p);
    }

    fn big(n: usize) -> Transcript {
        let mut t = Transcript::default();
        for i in 0..n {
            t.push_user(format!("message {i}"), vec![]);
        }
        t
    }

    fn sent_count(slices: &[Option<Vec<moe_core::Item>>]) -> usize {
        slices.iter().filter(|s| s.is_some()).count()
    }

    /// Card #246: appending one item copies only the last slice; any edit copies exactly its slice.
    #[test]
    fn the_main_thread_copies_only_the_slices_that_changed() {
        let mut t = big(CHUNK * 3);
        let mut cache = vec![];
        let (_, total, first) = diff_slices(&mut cache, &t);
        assert_eq!((total, sent_count(&first)), (CHUNK * 3, 3), "first save sends everything");
        t.push_user("one more".into(), vec![]);
        let (_, _, second) = diff_slices(&mut cache, &t);
        assert_eq!(second.len(), 4);
        assert_eq!(second.iter().map(Option::is_some).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!(sent_count(&diff_slices(&mut cache, &t).2), 0, "nothing new copies nothing");
        // An in-place edit of any item (a mutator that never says so) is seen by the comparison.
        for idx in [0, CHUNK, CHUNK * 2 + 5, CHUNK * 3] {
            t.items[idx] = user(&format!("edited {idx}"));
            let (_, _, s) = diff_slices(&mut cache, &t);
            let dirty: Vec<usize> = s.iter().enumerate().filter(|(_, x)| x.is_some()).map(|(i, _)| i).collect();
            assert_eq!(dirty, [idx / CHUNK]);
        }
        // Removing items from the middle shifts every slice after it; truncating drops the tail.
        t.items.remove(3);
        assert_eq!(sent_count(&diff_slices(&mut cache, &t).2), 3, "150 items left: three slices, all shifted");
        t.items.truncate(10);
        let (_, total, s) = diff_slices(&mut cache, &t);
        assert_eq!((total, s.len(), cache.len()), (10, 1, 1));
    }

    /// Replays partial saves like the writer does and checks the database equals the transcript.
    #[test]
    fn load_after_partial_saves_equals_the_transcript() {
        let (mut db, p) = temp_db("partial");
        let (mut row, mut t) = with_images("a", vec![]);
        t.items.clear();
        let (mut cache, mut w) = (vec![], Written::new());
        let mut step = |db: &mut Db, t: &Transcript| {
            let (rest, total, slices) = diff_slices(&mut cache, t);
            write_snapshot(db, &mut w, true, &mut row, &mut Snapshot::Partial { rest, total, slices }).unwrap()
        };
        t.items = big(CHUNK * 2 + 7).items;
        let first = step(&mut db, &t);
        t.push_user("appended".into(), vec![]);
        let second = step(&mut db, &t);
        assert!(second < first / 2, "{first} {second}");
        t.items[3] = user("edited");
        t.items.truncate(CHUNK + 1);
        step(&mut db, &t);
        let loaded = load(&db, "a");
        assert_eq!(loaded.items, t.items);
        let _ = std::fs::remove_file(p);
    }

    /// Card #266: a failed partial write must not let a later partial save keep a stale slice.
    #[test]
    fn a_failed_partial_write_never_leaves_a_stale_slice_after_the_next_save() {
        let (mut db, p) = temp_db("failed-partial");
        let (mut row, mut t) = with_images("a", vec![]);
        t.items = big(CHUNK * 4).items;
        let (mut cache, mut w) = (vec![], Written::new());
        let partial = |t: &Transcript, cache: &mut Vec<SentSlice>| {
            let (rest, total, slices) = diff_slices(cache, t);
            Snapshot::Partial { rest, total, slices }
        };
        write_snapshot(&mut db, &mut w, true, &mut row, &mut partial(&t, &mut cache)).unwrap();
        // Save A changes slice 3; its write fails (the database is locked): the writer's cleanup runs.
        t.items[CHUNK * 3 + 1] = user("edited in A");
        let _lost = partial(&t, &mut cache);
        after_failed_save(&mut w, "a");
        forget("a");
        // Save B was snapshotted before the cleanup: slice 3 is None (the cache saw it as sent).
        t.push_user("added in B".into(), vec![]);
        let mut b = partial(&t, &mut cache);
        let Snapshot::Partial { slices, .. } = &b else { panic!() };
        assert!(slices[3].is_none(), "the scenario: B relies on slice 3 being unchanged");
        assert!(write_snapshot(&mut db, &mut w, true, &mut row, &mut b).is_err(), "must not reuse the stale hash");
        // The disk still holds a consistent older state, never a mix claiming to be current.
        // The next save is full (cache forgotten) and rewrites everything.
        cache.clear();
        write_snapshot(&mut db, &mut w, true, &mut row, &mut partial(&t, &mut cache)).unwrap();
        assert_eq!(load(&db, "a").items, t.items);
        // The quit path: a Full snapshot after any history equals the transcript.
        t.items[0] = user("edited before quit");
        write_snapshot(&mut db, &mut w, true, &mut row, &mut Snapshot::Full(t.clone())).unwrap();
        assert_eq!(load(&db, "a").items, t.items);
        let _ = std::fs::remove_file(p);
    }

    /// Card #294: deleting a session forgets everything the save path remembers about it, so a
    /// later save or the quit path can neither re-seed nor resurrect it. Archiving forgets the
    /// slices through `release_memory`.
    #[test]
    fn delete_and_release_memory_forget_the_save_bookkeeping() {
        let remember = |key: &str| {
            SENT.lock().unwrap().insert(key.into(), vec![Arc::default()]);
            SEEDED.lock().unwrap().insert(key.into(), vec![1]);
            LAST.lock().unwrap().insert(key.into(), 7);
        };
        let known = |key: &str| SENT.lock().unwrap().contains_key(key) || SEEDED.lock().unwrap().contains_key(key);
        remember("deleted-294");
        delete("deleted-294");
        assert!(!known("deleted-294"));
        assert!(!LAST.lock().unwrap().contains_key("deleted-294"));
        remember("archived-294");
        release_memory("archived-294");
        assert!(!known("archived-294"));
    }

    /// A save superseded in the same batch hands its slices to the later one.
    #[test]
    fn a_superseded_partial_save_hands_its_slices_to_the_next() {
        let mut t = big(CHUNK * 2);
        let mut cache = vec![];
        let mut job = |t: &Transcript| {
            let (rest, total, slices) = diff_slices(&mut cache, t);
            Job::Save(Box::new(SessionRow { key: "a".into(), ..SessionRow::default() }), Box::new(Snapshot::Partial { rest, total, slices }))
        };
        let a = job(&t);
        t.items[0] = user("edited");
        t.push_user("tail".into(), vec![]);
        let b = job(&t);
        let c = job(&t); // nothing new: all None
        let out = coalesce(vec![a, b, c]);
        assert_eq!(out.len(), 1);
        let Job::Save(_, snap) = &out[0] else { panic!() };
        let Snapshot::Partial { slices, .. } = &**snap else { panic!() };
        assert_eq!(sent_count(slices), 3, "slices 0, 1 and 2 all survive");
    }

    /// The writer's hash check: a slice sent again unchanged is not written, and an unchanged
    /// slice with no remembered hash fails the save instead of persisting a hole.
    #[test]
    fn the_writer_skips_identical_slices_and_refuses_a_hole() {
        let (mut db, p) = temp_db("hole");
        let (mut row, _) = with_images("a", vec![]);
        let t = big(CHUNK + 1);
        let mut w = Written::new();
        let (rest, total, slices) = diff_slices(&mut vec![], &t);
        let first = write_snapshot(&mut db, &mut w, true, &mut row, &mut Snapshot::Partial { rest: rest.clone(), total, slices: slices.clone() }).unwrap();
        let again = write_snapshot(&mut db, &mut w, true, &mut row, &mut Snapshot::Partial { rest: rest.clone(), total, slices }).unwrap();
        assert!(again < first / 2);
        let hole = vec![None, None];
        w.clear();
        assert!(write_snapshot(&mut db, &mut w, true, &mut row, &mut Snapshot::Partial { rest, total, slices: hole }).is_err());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn a_session_saved_with_inline_items_still_loads_and_the_inline_save_drops_slices() {
        let (db, p) = temp_db("inline");
        let (mut row, t) = with_images("a", vec![]);
        row.transcript = serde_json::to_string(&t).unwrap();
        db.save_session(&row).unwrap();
        assert_eq!(load(&db, "a").items.len(), 1);
        let _ = std::fs::remove_file(p);
    }

    fn user(text: &str) -> moe_core::Item {
        moe_core::Item::User { text: text.into(), images: vec![], files: vec![], at: 0, system: None }
    }

    /// An older build saves the row inline after slices exist: the longer source wins, in both directions.
    #[test]
    fn the_source_with_more_items_wins_when_a_row_has_inline_items_and_slices() {
        let slices = vec![serde_json::to_string(&[user("a"), user("b"), user("c")]).unwrap()];
        // The old build added items inline: they are newer, the slices are stale.
        let inline = vec![user("a"), user("b"), user("c"), user("old build")];
        assert_eq!(merge_items(inline, &slices).unwrap().len(), 4);
        // Only the slices have more (or the row has none, as the new build writes it).
        assert_eq!(merge_items(vec![user("a")], &slices).unwrap().len(), 3);
        assert_eq!(merge_items(vec![], &slices).unwrap().len(), 3);
        // A tie goes to the row.
        let tie = merge_items(vec![user("x"), user("y"), user("z")], &slices).unwrap();
        assert!(matches!(&tie[0], moe_core::Item::User { text, .. } if text == "x"));
        assert!(merge_items(vec![], &["not json".into()]).is_err());
    }

    /// Card #699: a slice holding the files item reads back the same, and an item of a kind this build does not know (a newer build's) is
    /// `Unknown` in its place, so the slice and the indices around it survive.
    #[test]
    fn a_slice_round_trips_the_files_item_and_reads_an_unknown_item_as_unknown() {
        let files = moe_core::Item::Files {
            caption: "done".into(),
            files: vec![moe_core::FileRef { path: "/w/out/model.3mf".into(), name: "model.3mf".into(), size: 4, kind: moe_core::FileKind::File, unreachable: false }],
        };
        let slice = serde_json::to_string(&[user("a"), files.clone(), user("b")]).unwrap();
        assert_eq!(merge_items(vec![], std::slice::from_ref(&slice)).unwrap()[1], files);
        let newer = slice.replace("\"Files\"", "\"Hologram\"");
        assert_ne!(newer, slice);
        let got = merge_items(vec![], &[newer]).unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[1], moe_core::Item::Unknown);
        assert!(matches!(&got[2], moe_core::Item::User { text, .. } if text == "b"));
        // And Unknown itself is saved and read back as Unknown.
        let again = serde_json::to_string(&got).unwrap();
        assert_eq!(merge_items(vec![], &[again]).unwrap()[1], moe_core::Item::Unknown);
    }

    #[test]
    fn deleting_a_session_drops_its_slices_and_blobs_and_archiving_keeps_them() {
        let (mut db, p) = temp_db("delete");
        let (mut row, mut t) = with_images("a", vec![moe_core::Img::new("image/png", vec![3; 80])]);
        let mut w = Written::new();
        write_save(&mut db, &mut w, true, &mut row, &mut t).unwrap();
        row.archived = true;
        write_save(&mut db, &mut w, true, &mut row, &mut t).unwrap();
        assert_eq!(load(&db, "a").items.len(), 1, "archiving keeps the slices");
        assert_eq!(db.gc_blobs().unwrap(), 0, "the blob is referenced from a slice");
        db.delete_session("a").unwrap();
        assert!(db.all_chunks().unwrap().is_empty());
        assert_eq!(db.gc_blobs().unwrap(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn without_a_backup_saves_stay_inline_and_the_backup_is_made_once() {
        let (mut db, p) = temp_db("inline-mode");
        let (mut row, mut t) = with_images("a", vec![]);
        write_save(&mut db, &mut Written::new(), false, &mut row, &mut t).unwrap();
        assert!(db.all_chunks().unwrap().is_empty());
        assert_eq!(serde_json::from_str::<Transcript>(&row.transcript).unwrap().items.len(), 1);
        let copy = moe_tmp::TempPath::new("moe-store-copy", ".db");
        let _ = std::fs::remove_file(&copy);
        db.backup_to(&copy).unwrap();
        assert_eq!(Db::open(&copy).unwrap().sessions().unwrap().len(), 1);
        assert!(db.backup_to(&copy).is_err(), "an existing file is never overwritten");
        let _ = std::fs::remove_file(copy);
        let _ = std::fs::remove_file(p);
    }

    /// Card #202 measurement, not a regression test: `MOE_MEASURE=inline|slices cargo test -p moe
    /// measure_writer_vs_main_thread -- --ignored --nocapture` under `/usr/bin/time -l`. A writer thread
    /// saves a 9 MB conversation 20 times (one new item each, a turn end); the main thread
    /// meanwhile writes a card-like row through the other connection and records its worst wait.
    #[test]
    #[ignore = "measurement (about 15 s per mode), run by hand"]
    fn measure_writer_vs_main_thread() {
        use std::time::{Duration, Instant};
        let chunked = std::env::var("MOE_MEASURE").is_ok_and(|m| m == "slices");
        let (mut db, p) = temp_db("measure");
        let main_db = Db::open(&p.path().join("moe.db")).unwrap();
        let mut t = Transcript::default();
        for i in 0..3000 {
            t.push_user(format!("{i} {}", "x".repeat(3000)), vec![]);
        }
        let (mut row, _) = with_images("a", vec![]);
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = done.clone();
        let mut w = Written::new();
        write_save(&mut db, &mut w, chunked, &mut row, &mut t).unwrap(); // the first save of a run writes everything; measure the steady state
        let writer = std::thread::spawn(move || {
            let started = Instant::now();
            let mut bytes = 0;
            for i in 0..20 {
                t.push_user(format!("turn {i}"), vec![]);
                bytes += write_save(&mut db, &mut w, chunked, &mut row, &mut t).unwrap();
            }
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            (started.elapsed(), bytes)
        });
        let mut worst = Duration::ZERO;
        let mut n = 0;
        while !done.load(std::sync::atomic::Ordering::SeqCst) {
            let at = Instant::now();
            main_db.set_setting("probe", &n.to_string()).unwrap();
            worst = worst.max(at.elapsed());
            n += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
        let (took, bytes) = writer.join().unwrap();
        eprintln!("MEASURE mode={} 20 saves: {} ms, {} bytes sent to the db, main-thread write worst wait {} ms over {n} writes", if chunked { "slices" } else { "inline" }, took.as_millis(), bytes, worst.as_millis());
        for x in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{x}", p.display()));
        }
    }

    #[test]
    fn calls_run_in_queue_order_and_a_write_before_flush_is_on_disk() {
        let (_db, path) = temp_db("io-order");
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let p2 = path.path().join("moe.db");
        let h = std::thread::Builder::new().name("moe-io-test".into()).spawn(move || writer_loop(rx, Some(Db::open(&p2).unwrap()))).unwrap();
        let (rtx, rrx) = std::sync::mpsc::channel();
        for i in 0..20 {
            let rtx = rtx.clone();
            let work = Box::new(move |db: &mut Db| {
                db.set_setting("order", &i.to_string()).unwrap();
                rtx.send(i).unwrap();
            });
            tx.send(Job::Run(Run { what: "test write", work })).unwrap();
        }
        // Quit: flush, then the file holds the last write.
        let (ftx, frx) = std::sync::mpsc::channel();
        tx.send(Job::Flush(ftx)).unwrap();
        frx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(rrx.try_iter().collect::<Vec<_>>(), (0..20).collect::<Vec<_>>());
        assert_eq!(Db::open_read_only(&path.path().join("moe.db")).unwrap().setting("order").unwrap().as_deref(), Some("19"));
        drop(tx);
        h.join().unwrap();
    }

    #[test]
    fn send_keeps_order_with_call() {
        let (_db, path) = temp_db("io-send");
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let p2 = path.path().join("moe.db");
        let h = std::thread::Builder::new().name("moe-io-test".into()).spawn(move || writer_loop(rx, Some(Db::open(&p2).unwrap()))).unwrap();
        for i in 0..20 {
            tx.send(send_job("test send", move |db| db.set_setting("sent", &i.to_string()))).unwrap();
        }
        // A failing send is only logged; the queue goes on.
        tx.send(send_job("test failing send", |_| Err(moe_db::DbError::Io(std::io::Error::other("boom"))))).unwrap();
        let (job, mut rrx) = call_job("test call", |db| db.setting("sent"));
        tx.send(job).unwrap();
        drop(tx);
        h.join().unwrap();
        assert_eq!(rrx.try_recv().unwrap().flatten().flatten().as_deref(), Some("19"));
    }

    /// A toggle burst: each toggle is visible in memory the moment it is made, and the queued writes land in
    /// the order they were sent; a flush (quit) acknowledges them, so the file holds the last value.
    #[test]
    fn a_toggle_burst_reads_back_at_once_and_lands_in_order() {
        let (_db, path) = temp_db("io-toggle");
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let p2 = path.path().join("moe.db");
        let h = std::thread::Builder::new().name("moe-io-test".into()).spawn(move || writer_loop(rx, Some(Db::open(&p2).unwrap()))).unwrap();
        let mut cache = SettingsCache::default();
        for i in 0..31 {
            let v = if i % 2 == 0 { "1" } else { "0" };
            // The set_setting recipe: cache first, then queue the write.
            cache.put("autopilot:/p", v);
            assert_eq!(cache.get("autopilot:/p").as_deref(), Some(v), "an immediate read sees the toggle from memory");
            tx.send(send_job("toggle", move |db| {
                db.set_setting("autopilot:/p", v)?;
                let seen = db.setting("trail")?.unwrap_or_default();
                db.set_setting("trail", &format!("{seen}{i},"))
            }))
            .unwrap();
        }
        let (ftx, frx) = std::sync::mpsc::channel();
        tx.send(Job::Flush(ftx)).unwrap();
        frx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        let ro = Db::open_read_only(&path.path().join("moe.db")).unwrap();
        let want: String = (0..31).fold(String::new(), |acc, i| acc + &i.to_string() + ",");
        assert_eq!(ro.setting("trail").unwrap().as_deref(), Some(want.as_str()), "the writes ran in send order");
        assert_eq!(ro.setting("autopilot:/p").unwrap().as_deref(), Some("1"), "the last toggle is what is on disk");
        assert_eq!(cache.get("autopilot:/p").as_deref(), Some("1"));
        drop(tx);
        h.join().unwrap();
    }

    /// A queued write that fails is remembered for the app to show, not only logged.
    #[test]
    fn a_failed_queued_write_is_kept_for_the_user() {
        let (_db, path) = temp_db("io-failed");
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let p2 = path.path().join("moe.db");
        let h = std::thread::Builder::new().name("moe-io-test".into()).spawn(move || writer_loop(rx, Some(Db::open(&p2).unwrap()))).unwrap();
        tx.send(send_job("failing toggle test", |_| Err(moe_db::DbError::Io(std::io::Error::other("disk full"))))).unwrap();
        drop(tx);
        h.join().unwrap();
        let failed = take_failed_writes();
        assert!(failed.iter().any(|(what, e)| *what == "failing toggle test" && e.contains("disk full")), "{failed:?}");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_ui_thread_detector_fires_once_per_label() {
        let seen = Mutex::new(std::collections::HashSet::new());
        assert!(warn_ui_access(true, "a", &seen));
        assert!(!warn_ui_access(true, "a", &seen));
        assert!(warn_ui_access(true, "b", &seen));
        assert!(!warn_ui_access(false, "c", &seen), "other threads never warn");
        assert!(warn_ui_access(true, "c", &seen), "and do not use up the label");
    }

    #[test]
    fn a_long_write_does_not_block_a_read() {
        let (_db, path) = temp_db("io-read");
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let p2 = path.path().join("moe.db");
        let h = std::thread::Builder::new().name("moe-io-test".into()).spawn(move || writer_loop(rx, Some(Db::open(&p2).unwrap()))).unwrap();
        tx.send(send_job("long write", |db| {
            db.set_setting("k", "v")?;
            std::thread::sleep(std::time::Duration::from_millis(800));
            Ok(())
        }))
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let started = std::time::Instant::now();
        // The app's read path: a read_job on the read thread's loop, over a read-only connection.
        let (rtx, rrx) = std::sync::mpsc::channel::<ReadJob>();
        let ro = Db::open_read_only(&path.path().join("moe.db")).unwrap();
        let reader = std::thread::Builder::new().name("moe-io-read-test".into()).spawn(move || reader_loop(rrx, Some(ro))).unwrap();
        let (job, mut result) = read_job("test read", |db| db.setting("k"));
        rtx.send(job).unwrap();
        let got = loop {
            if let Ok(Some(v)) = result.try_recv() {
                break v;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(5), "the read never finished");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(got.flatten().as_deref(), Some("v"));
        drop(rtx);
        reader.join().unwrap();
        assert!(started.elapsed() < std::time::Duration::from_millis(400), "the read waited for the writer");
        drop(tx);
        h.join().unwrap();
    }

    /// A 20k-item transcript with images, the shape of a long orchestrator session (card #335).
    fn long_transcript() -> Transcript {
        let mut t = Transcript::default();
        for i in 0..20_000 {
            let imgs = if i % 500 == 0 { vec![moe_core::Img::new("image/png", vec![(i / 500) as u8; 200_000])] } else { vec![] };
            t.push_user(format!("message {i} {}", "lorem ipsum ".repeat(8)), imgs);
        }
        t
    }

    /// Card #335: a full save then a load gives back exactly the in-memory transcript, and a full save
    /// that only appends one item costs the delta, not the whole conversation.
    #[test]
    fn full_save_of_a_long_transcript_round_trips_and_costs_the_delta() {
        let (mut db, p) = temp_db("long-full");
        let (mut row, mut t) = with_images("a", vec![]);
        t.items = long_transcript().items;
        let mut w = Written::new();
        // The main thread's view, as `full_job` keeps it.
        let mut cache: Vec<SentSlice> = vec![];
        let mut full = |db: &mut Db, w: &mut Written, row: &mut SessionRow, t: &Transcript| {
            let (_, _, slices) = diff_slices(&mut cache, t);
            let dirty: Vec<bool> = slices.iter().map(Option::is_some).collect();
            let started = std::time::Instant::now();
            let bytes = write_snapshot(db, w, true, row, &mut Snapshot::Hinted(t.clone(), dirty)).unwrap();
            (bytes, started.elapsed())
        };
        let (first, _) = full(&mut db, &mut w, &mut row, &t);
        let loaded = load(&db, "a");
        assert_eq!(loaded.items, t.items, "full save then load must equal the transcript");
        assert_eq!(imgs_of(&mut { loaded }).len(), 40);

        t.push_user("one more".into(), vec![]);
        let (second, took) = full(&mut db, &mut w, &mut row, &t);
        println!("first save {first} bytes, appended-one save {second} bytes in {took:?}");
        assert!(second < first / 20, "{first} {second}");
        assert!(took < std::time::Duration::from_millis(100), "a full save with one appended item took {took:?}");
        assert_eq!(load(&db, "a").items, t.items);

        // A change inside an old slice is written, and a shorter transcript drops the slices past its end.
        t.items[7] = user("edited");
        full(&mut db, &mut w, &mut row, &t);
        assert_eq!(load(&db, "a").items, t.items);
        t.items.truncate(120);
        full(&mut db, &mut w, &mut row, &t);
        assert_eq!(load(&db, "a").items, t.items);
        assert_eq!(db.all_chunks().unwrap()["a"].len(), 3, "slices past the new end are deleted");
        let _ = std::fs::remove_file(p);
    }

    /// Card #335: an earlier partial save skipped by coalescing hands its slices to a later hinted full
    /// save, so the hint cannot make the writer keep a stale slice.
    #[test]
    fn a_superseded_partial_save_marks_its_slices_dirty_in_the_later_full_save() {
        let (mut db, p) = temp_db("superseded-hint");
        let (mut row, mut t) = with_images("a", vec![]);
        t.items = big(CHUNK * 3).items;
        let (mut cache, mut w) = (vec![], Written::new());
        let (rest, total, slices) = diff_slices(&mut cache, &t);
        write_snapshot(&mut db, &mut w, true, &mut row, &mut Snapshot::Partial { rest, total, slices }).unwrap();
        // Save A (partial) edits slice 1; save B (hinted full) changes nothing more: A is skipped.
        t.items[CHUNK + 1] = user("edited");
        let (rest, total, slices) = diff_slices(&mut cache, &t);
        let mut a = Snapshot::Partial { rest, total, slices };
        let (_, _, same) = diff_slices(&mut cache, &t);
        let mut b = Snapshot::Hinted(t.clone(), same.iter().map(Option::is_some).collect());
        merge_partial(&mut a, &mut b);
        write_snapshot(&mut db, &mut w, true, &mut row, &mut b).unwrap();
        assert_eq!(load(&db, "a").items, t.items);
        let _ = std::fs::remove_file(p);
    }
}
