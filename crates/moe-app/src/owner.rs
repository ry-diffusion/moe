//! The window as the owner of the store (ADR 0177): only when it is told to be, and never beside another owner.

use std::cell::RefCell;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::desk::{AtDesk, Desk, Face, Place as Goes, Question};
use crate::launch::{self, Claim};
use crate::local_auth::NativeAuth;
use crate::system::{self, Looks, Window};
use crate::{agent_pages, disk, engine, open, pages};
use color_eyre::eyre::{Result, bail, eyre};
use moe_core::last_view::ScrollMark;
use moe_daemon::owner::{As, Running, start};
use moe_daemon::remote::Remote;
use moe_host::actor::HostHandle;
use moe_host::orchestra::state::WindowQuiet;
use moe_host::store;
use moe_host::ws_client::{Secret, WsClient, WsConfig};
use moe_i18n::{I18n, Lang};
use moe_ui::app::{Connect, Connection, State, limit_pictures, see_through};
use moe_ui::menu_bar::app_with_bar;
use moe_ui::watch::{Place, Seen};

/// Owns the store and shows it.
pub const OWNER: &str = "--owner";
/// With [`OWNER`]: no window. For the tests, which never open one on somebody's screen.
pub const NO_WINDOW: &str = "--no-window";

/// The owner of this process, until it ends.
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// The end was asked for: it is no fall.
fn quits() {
    #[cfg(target_os = "macos")]
    crate::fall::quits(&moe_db::logs_dir());
}

/// The time of the clock, for a person.
fn clock(at: std::time::SystemTime) -> String {
    let since = at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    moe_core::sleep::clock(i64::try_from(since.as_secs()).unwrap_or_default(), None)
}

/// Saves and lets the store go. Every normal end of the interface comes through here, once.
fn finish() {
    quits();
    let running = RUNNING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(running) = running {
        running.stop();
    }
}

/// The system ends the session and may not wait for [`finish`]: what is not on disk goes now, in a bounded time.
fn save() {
    quits();
    let host = RUNNING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(Running::handle);
    if let Some(host) = host {
        moe_host::lifecycle::quit_save_bounded(
            &host,
            "app quit",
            moe_host::lifecycle::QUIT_EXTERNAL_BOUND,
        );
    }
}

/// Nobody's screen: it only waits to be told to end.
struct Nobody(std::sync::mpsc::Sender<()>);

impl Face for Nobody {
    fn quit(&self) {
        let _ = self.0.send(());
    }

    fn copy(&self, _: String) {}
    fn show(&self, _: Goes) {}
    fn looks_at(&self) -> (bool, Option<String>) {
        (false, None)
    }
    fn notices(&self, _: Vec<(String, String, moe_core::notice::Notification)>) {}
    fn tray(&self, _: &crate::tray::Model) {}
    fn post(&self, _: &crate::notify::Note) {}
    fn badge(&self, _: usize) {}
    fn ask(&self, _: Question, _: Box<dyn FnOnce() + Send>) {}
}

/// The setting with what was on the screen, in the words it always had.
const LAST_VIEW: &str = "last_view";
/// The one with how its pages were left. The name is from before the window was called `moe-ui`: under another, what is kept would be lost.
const PAGES: &str = "rune_pages";
/// The one with what the person wrote in files and did not save.
const UNSAVED: &str = "unsaved_code";

fn place_of(saved: &str) -> Option<Place> {
    match saved.lines().next()?.split_once('\t')? {
        ("s", key) if !key.is_empty() => Some(Place::Session(key.into())),
        ("b", project) if !project.is_empty() => Some(Place::Board(project.into())),
        _ => None,
    }
}

/// Where the conversation of that screen was being read: the second line.
fn mark_of(saved: &str) -> Option<ScrollMark> {
    saved.lines().nth(1).and_then(ScrollMark::decode)
}

/// The project its list was narrowed to: the third line.
fn focus_of(saved: &str) -> Option<String> {
    let line = saved.lines().nth(2)?;
    (!line.is_empty()).then(|| line.into())
}

fn saved(place: &Place, scroll: Option<&ScrollMark>, focus: Option<&str>) -> String {
    let screen = match place {
        Place::Session(key) => format!("s\t{key}"),
        Place::Board(project) => format!("b\t{project}"),
        Place::New => "n".into(),
    };
    let mark = scroll.map(ScrollMark::encode);
    match (mark, focus) {
        (None, None) => screen,
        (Some(mark), None) => format!("{screen}\n{mark}"),
        (mark, Some(focus)) => format!("{screen}\n{}\n{focus}", mark.unwrap_or_default()),
    }
}

/// The window comes back to what the last run showed, keeps that for the next one, and tells the Host when a restart would interrupt somebody.
pub fn accompany(state: &mut State, host: HostHandle, looks: Arc<Looks>) {
    let last = store::setting(LAST_VIEW);
    state.back_to = last.as_deref().and_then(place_of);
    if let (Some(Place::Session(key)), Some(mark)) =
        (&state.back_to, last.as_deref().and_then(mark_of))
    {
        state.reading.back_at(key.clone(), mark);
    }
    state.model.focus = last.as_deref().and_then(focus_of);
    state.model.narrow = true;
    let pages = store::setting(PAGES);
    if let Some(pages) = &pages {
        moe_ui::kept::read(state, pages);
    }
    let unsaved = store::setting(UNSAVED);
    if let Some(unsaved) = &unsaved {
        moe_ui::code::read_unsaved(state, unsaved);
    }
    let unsaved = RefCell::new(unsaved.map(Arc::from));
    let pages = RefCell::new(pages);
    let kept = RefCell::new(None);
    state.watch = Some(Box::new(move |seen: &Seen| {
        looks.at(seen.place.as_ref());
        let quiet = WindowQuiet {
            typed_text: seen.writing,
            popup_open: seen.busy,
        };
        host.post_named("window_quiet", move |h| h.set_window_quiet(quiet));
        if let Some(now) = &seen.pages
            && pages.replace(Some(now.clone())).as_ref() != Some(now)
        {
            store::set_setting("the pages", PAGES, now);
        }
        if let Some(now) = &seen.unsaved
            && unsaved.replace(Some(now.clone())).as_ref() != Some(now)
        {
            store::set_setting("what is not saved", UNSAVED, now);
        }
        if let Some(place) = &seen.place {
            let now = saved(place, seen.scroll.as_ref(), seen.focus.as_deref());
            if kept.replace(Some(now.clone())).as_ref() != Some(&now) {
                store::set_setting("last view", LAST_VIEW, &now);
            }
        }
    }));
}

/// Tells the Host of the keys, for Autopilot to restart only after a pause in them. At most once a second: a pause is minutes.
fn typed(host: HostHandle) -> impl FnMut() {
    let mut told: Option<Instant> = None;
    move || {
        let now = Instant::now();
        if told.is_none_or(|t| now - t >= Duration::from_secs(1)) {
            told = Some(now);
            host.post_named("note_input", move |h| h.autopilot.last_input = Some(now));
        }
    }
}

/// Runs as the owner until it is closed. `args` is what follows the program's name.
pub fn run(args: &[String]) -> Result<()> {
    let window = match args {
        [a] if a == OWNER => true,
        [a, b] if a == OWNER && b == NO_WINDOW => false,
        _ => bail!("{OWNER} goes alone"),
    };
    crate::cli::use_login_path();
    // Read by nobody, what is printed goes to a file, and the log is a file already.
    #[cfg(target_os = "macos")]
    let read = crate::fall::keep_printed(&moe_db::logs_dir());
    #[cfg(not(target_os = "macos"))]
    let read = true;
    crate::cli::init_tracing("info", read);
    moe_host::platform::raise_nofile();
    crate::cli::log_panics();
    if moe_host::IN_MEMORY_STORE {
        bail!(
            "this binary was built with moe-host/test-support: nothing would be saved. Build it alone, with cargo build -p moe-app"
        );
    }
    let data = moe_db::data_dir();
    tracing::info!(
        version = moe_core::version::full(),
        commit = crate::COMMIT,
        "moe-ui starting as the owner"
    );
    // Before the database, the Host or moe.sock (ADR 0152). A lock that fails is a refusal here: this one never opens a store it cannot hold.
    let owner = match launch::claim(&data, launch::HANDOVER, launch::bring_forward) {
        Ok(Claim::Open(Some(owner))) => owner,
        Ok(Claim::Open(None)) => bail!("{} could not be locked; not opening it", data.display()),
        Ok(Claim::Leave) => {
            eprintln!(
                "Moe is already open on {}; not opening another one",
                data.display()
            );
            return Ok(());
        }
        Err(e) => return Err(eyre!("{e}")),
    };
    #[cfg(target_os = "macos")]
    moe_acp::launchd::startup_cleanup();
    #[cfg(target_os = "macos")]
    let fell = {
        let dir = moe_db::logs_dir();
        let fell = crate::fall::last(&dir);
        crate::fall::watch(&dir);
        fell
    };
    #[cfg(not(target_os = "macos"))]
    let fell: Option<std::time::SystemTime> = None;

    let again = if window {
        vec![OWNER]
    } else {
        vec![OWNER, NO_WINDOW]
    };
    let desk = Desk::new(again);
    let detected = Lang::detect();
    let running = start(
        owner,
        As::App {
            app: Arc::new(AtDesk(desk.clone())),
            auth: Arc::new(NativeAuth),
            lang: detected,
        },
    )?;
    let host = running.handle();
    let connect = running.clients();
    let remote = running.remote().as_ref().ok().cloned();
    let views = running.views();
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some(running);
    desk.serves(host.clone());
    #[cfg(unix)]
    moe_host::lifecycle::watch_stop_signals(host.clone(), |code| {
        quits();
        std::process::exit(code)
    })?;

    if !window {
        let (tx, ended) = std::sync::mpsc::channel();
        desk.shows(Nobody(tx));
        let _ = ended.recv();
        finish();
        return Ok(());
    }
    let lang = moe_host::settings::Settings::load()
        .lang
        .as_deref()
        .and_then(Lang::from_code)
        .unwrap_or(detected);
    let here = Connection {
        name: I18n::new(lang).t("ui-this-computer"),
        connect: Box::new(connect),
        // It is this process: there is nothing to open, but the connection is to this computer.
        open_host: Some(Box::new(|| ())),
        peer: None,
    };
    let mut state = State::new(lang, vec![here]);
    if let Some(remote) = remote {
        // The hub of this Moe's own line (ADR 0192), or the other computers of the account.
        state.goes_through(Box::new(move |id| through(remote.clone(), id.to_string())));
    }
    state.disk = disk(open);
    let files = std::rc::Rc::new(engine::Files::new(&data));
    state.browser.opens = pages();
    // With the engine installed and on, the person's pages are its (ADR 0203).
    #[cfg(target_os = "macos")]
    if let Some(downloads) = state.disk.downloads.clone() {
        let otherwise = state.browser.opens.take();
        state.browser.opens =
            otherwise.map(|o| crate::person::opens(&data, files.clone(), downloads, o));
    }
    state.browser.agent.opens = agent_pages();
    state.views.surfaces = surfaces(views);
    state.browser.engine = Some(files);
    state.fell = fell.map(clock);
    #[cfg(target_os = "macos")]
    {
        state.picker = Some(crate::picker::opens);
        let column = crate::lights::Stand {
            middle: moe_kit::values::LIGHTS_MIDDLE,
            top: moe_kit::values::LIGHTS_TOP,
            step: moe_kit::values::LIGHTS_STEP,
        };
        state.lights = Some(Box::new(move |stand| {
            crate::lights::stand(stand.then_some(column));
        }));
    }
    let looks = Arc::new(Looks::default());
    accompany(&mut state, host.clone(), looks.clone());
    let mut typed = typed(host);
    let app = see_through(limit_pictures(app_with_bar(state)))
        .args([])
        .on_window_key(move |_| typed())
        .on_window_focus({
            let looks = looks.clone();
            move |e| looks.focused.store(e.focused(), Ordering::Relaxed)
        })
        .on_quit(|_, _| save());
    // The menu bar item brings the window back; without one, closing it is the end.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let app = app.keep_running();
    system::prepare(desk.clone());
    desk.shows(Window {
        app: app.handle(),
        looks,
        desk: desk.clone(),
    });
    rune::fast_exit(finish);
    // The save is bounded by itself; past this something is stuck, and the system takes the process.
    app.on_quit_cleanup(Duration::from_secs(40), |_, done, _| {
        let ends = std::thread::Builder::new()
            .name("moe-ui-ends".into())
            .spawn(move || {
                finish();
                done.finish();
            });
        if let Err(error) = ends {
            tracing::error!(%error, "no thread to end on; ending at once");
        }
    })
    .run();
    Ok(())
}

/// What reaches the Moe this one is on the line of. While there is no way to it, it is as a Moe that does not answer.
/// The engine's own frames of a view, with no copy: one surface a view, kept, so that a still page is there when it is looked at again.
#[cfg(target_os = "macos")]
fn surfaces(views: Arc<moe_daemon::views::Views>) -> Option<moe_ui::views::Surfaces> {
    let made = RefCell::new(std::collections::HashMap::new());
    Some(std::rc::Rc::new(move |no, waker| {
        if !views.is_of_engine(no) {
            return None;
        }
        let mut made = made.borrow_mut();
        let surface = made.entry(no).or_insert_with(|| {
            let surface = rune::NativeSurface::new();
            surface.set_waker(waker);
            views.paint(no, Box::new(shown_on(&surface)));
            surface
        });
        Some(surface.clone())
    }))
}

/// Puts each frame of the engine on this surface.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) fn shown_on(
    surface: &rune::NativeSurface,
) -> impl Fn(moe_engine::host::Surface) + use<> {
    use rune::native_surface::{ColorInfo, macos::PixelBuffer};
    let (to, number) = (surface.clone(), std::sync::atomic::AtomicU64::new(0));
    move |frame| {
        // SAFETY: a live BGRA surface of the checked size. The engine writes another of its ring while this one is in use.
        let buffer = unsafe { PixelBuffer::from_iosurface(frame.raw(), ColorInfo::default()) };
        let n = number.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if let Err(e) = buffer.and_then(|b| to.push(b, n)) {
            tracing::debug!(error = %e, "a frame of the engine was not shown");
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn surfaces(_: Arc<moe_daemon::views::Views>) -> Option<moe_ui::views::Surfaces> {
    None
}

fn through(remote: Arc<Remote>, id: String) -> Connect {
    Box::new(move |waker| {
        let nowhere = || WsConfig::new("127.0.0.1:1", Secret::new(""));
        let cfg = remote.way_to(&id).unwrap_or_else(nowhere);
        Box::new(WsClient::connect(cfg, Some(waker)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_on_the_screen_is_read_as_it_was_kept() {
        let (place, mark) = (Place::Session("a".into()), ScrollMark::at(3, 0.0, false));
        for scroll in [None, Some(&mark)] {
            for focus in [None, Some("/exemplo/proj-a")] {
                let kept = saved(&place, scroll, focus);
                assert_eq!(place_of(&kept), Some(place.clone()));
                assert_eq!(mark_of(&kept).as_ref(), scroll);
                assert_eq!(focus_of(&kept).as_deref(), focus);
            }
        }
    }
}
