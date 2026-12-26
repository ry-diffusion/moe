//! What an app whose window is only a client does for its Host (ADR 0177): the restart, the notices, the menu bar item, the notifications of
//! the system, and what a plugin or the Host asks of the computer. What reaches the system goes through [`Face`], so the tests see what is
//! asked of it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use moe_core::notice::{APP, NoteOp, Notification};
use moe_daemon::owner::{Answer, App};
use moe_host::actor::{HostHandle, Snapshot};
use moe_host::agent_event::UiEffect;
use moe_host::plugin_glue::CardTarget;
use moe_host::sleep_host::SleepEffect;
use moe_i18n::{I18n, Lang};
use moe_proto::{Preference, SessionsRead as _};

use crate::notices::{self, Notices, Says};
use crate::notify::{self, Note, Target};
use crate::tray::{self, Act, Model};

/// Where the window goes when something outside of it is clicked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// As it was.
    Here,
    /// A session, by its key.
    Session(String),
    /// The board of a project, by its path.
    Board(String),
}

/// The question before all the agents end.
pub struct Question {
    pub title: String,
    pub body: String,
    pub yes: String,
    pub no: String,
}

/// What the desk needs of the interface and of the system it is on. Called from any thread; nothing here waits for the person.
pub trait Face: Send + Sync {
    /// Ends the interface, and with it the process: every way out saves.
    fn quit(&self);
    fn copy(&self, text: String);
    /// Opens the window, or brings it to the front.
    fn show(&self, place: Place);
    /// Whether the window has the keyboard, and the key of the session on it.
    fn looks_at(&self) -> (bool, Option<String>);
    /// The notices that are open now, the oldest first.
    fn notices(&self, open: Vec<(String, String, Notification)>);
    /// The menu bar item. A click comes back by [`Desk::picked`], with the place of the item among the clickable ones.
    fn tray(&self, model: &Model);
    /// A notification of the system. A click comes back by [`Desk::clicked`], with [`Target::id`].
    fn post(&self, note: &Note);
    /// The number on the app's icon; 0 is none.
    fn badge(&self, n: usize);
    /// The store got slow, or stopped being: the slowest operations, each with its worst time in ms and how often it ran. Only while the
    /// setting "Slow I/O warning" is on.
    fn slow_io(&self, _slowest: Option<Vec<(String, u64, usize)>>) {}
    /// An agent's browser tool (ADR 0190), for the session with this key.
    fn browser(&self, _session: String, _tool: String, _args: serde_json::Value, answer: Answer) {
        answer(Err("Moe has no window with a browser open".into()));
    }
    /// Asks the person, and runs `yes` if they agree.
    fn ask(&self, question: Question, yes: Box<dyn FnOnce() + Send>);
}

/// What the desk remembers from one look to the next.
#[derive(Default)]
struct Seen {
    notices: Notices,
    told: Vec<(String, String, Notification)>,
    notify: notify::State,
    push: crate::push::State,
    state: Option<tray::Snapshot>,
    tray: Option<Model>,
    badge: usize,
    slow: Option<Vec<(String, u64, usize)>>,
}

pub struct Desk {
    /// What this program is opened again with.
    args: Vec<&'static str>,
    face: OnceLock<Box<dyn Face>>,
    host: OnceLock<HostHandle>,
    restarting: AtomicBool,
    /// The setting "notifications".
    notifies: AtomicBool,
    /// The setting "Slow I/O warning".
    warns_io: AtomicBool,
    words: Mutex<Arc<I18n>>,
    seen: Mutex<Seen>,
}

/// How often the state is looked at.
const LOOK: Duration = Duration::from_millis(500);

fn on_a_thread(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new().name(name.into()).spawn(work) {
        tracing::error!(name, %error, "no thread for this work; it was not done");
    }
}

impl Desk {
    pub fn new(args: Vec<&'static str>) -> Arc<Self> {
        let set = moe_host::settings::Settings::load();
        crate::push::configure(set.push_url.as_deref());
        let lang = set.lang.as_deref().and_then(Lang::from_code).unwrap_or_else(Lang::detect);
        Arc::new(Self {
            args,
            face: OnceLock::new(),
            host: OnceLock::new(),
            restarting: AtomicBool::new(false),
            notifies: AtomicBool::new(set.notifications.unwrap_or(true)),
            warns_io: AtomicBool::new(set.io_warning.unwrap_or(false)),
            words: Mutex::new(Arc::new(I18n::new(lang))),
            seen: Mutex::default(),
        })
    }

    /// The words, in the language the person chose.
    fn i(&self) -> Arc<I18n> {
        self.words.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The Host started; until then nothing can restart. What a launch looks for on the computer is looked for now.
    pub fn serves(self: &Arc<Self>, host: HostHandle) {
        if self.host.set(host.clone()).is_err() {
            return;
        }
        host.post_named("keep_awake_tick", moe_host::host::Host::keep_awake_tick);
        // A test runs nobody's CLI.
        if !moe_host::IN_MEMORY_STORE {
            let (of, desk) = (host.clone(), Arc::downgrade(self));
            on_a_thread("moe-desk-design", move || {
                if moe_host::settings::Settings::load().start_figcraft == Some(true) {
                    // Hidden, for its pane; nothing when it is not installed or already runs.
                    moe_figcraft::start_app(&of.snapshot().projects);
                }
                crate::design::watch(&of, &desk);
            });
            on_a_thread("moe-desk-launch", move || {
                for project in host.snapshot().projects.clone() {
                    worktrees(&host, project);
                }
                let found = [(moe_acp::AgentKind::Codex, moe_host::session::codex_cached_models()), (moe_acp::AgentKind::Agy, moe_host::session::discover_agy_models())];
                let found = found.into_iter().filter(|(_, models)| !models.is_empty()).collect();
                host.post_named("models_discovered", move |h| h.models_discovered(found));
            });
        }
    }

    /// The interface is up. From here on the desk looks at the state by itself, until it is dropped.
    pub fn shows(self: &Arc<Self>, face: impl Face + 'static) {
        if self.face.set(Box::new(face)).is_err() {
            return;
        }
        let desk: Weak<Self> = Arc::downgrade(self);
        on_a_thread("moe-desk", move || {
            loop {
                std::thread::sleep(LOOK);
                let Some(desk) = desk.upgrade() else { return };
                desk.look(Instant::now());
            }
        });
    }

    fn up(&self) -> Option<(&HostHandle, &dyn Face)> {
        Some((self.host.get()?, self.face.get()?.as_ref()))
    }

    /// One look at the state: what changed since the last one goes to the system and to the window.
    pub fn look(&self, now: Instant) {
        let Some((host, face)) = self.up() else { return };
        let snap = host.snapshot();
        let i = self.i();
        {
            let mut seen = self.seen();
            let state = tray::snapshot(&*snap, &snap.cards_sorted, i.lang);
            if seen.state.as_ref() != Some(&state) {
                let model = state.model();
                face.tray(&model);
                (seen.state, seen.tray) = (Some(state), Some(model));
            }
            let (focused, key) = face.looks_at();
            let current = key.and_then(|k| snap.by_key(&k)).map(moe_proto::SessionRead::id);
            let on_autopilot = |id| snap.project_of(id).is_some_and(|p| moe_host::orchestra::autopilot_enabled(&p, snap.coordinator(&p).is_some()));
            let input = notify::input(&*snap, &snap.cards_sorted, (self.notifies.load(Ordering::Relaxed), focused), current, snap.hub, on_autopilot);
            let (notes, badge) = notify::step(&mut seen.notify, &input);
            let waiting: Vec<_> = input.needs_you.iter().map(|c| (c.id, format!("{} {}", c.code, c.title))).collect();
            crate::push::tick(&mut seen.push, &waiting);
            for n in &notes {
                face.post(n);
                // The phone hears of the Hub as it hears of a card.
                if matches!(n.target, notify::Target::Session(id) if snap.hub.is_some_and(|(hub, _)| hub == id)) {
                    crate::push::push(&n.title, &n.body);
                }
            }
            if badge != seen.badge {
                face.badge(badge);
                seen.badge = badge;
            }
            let theirs = std::mem::take(&mut snap.plugin_shared.lock().unwrap_or_else(PoisonError::into_inner).notes);
            for op in theirs {
                seen.notices.apply(crate::toast_wit::note_op(op), now);
            }
            for (what, error) in moe_host::store::take_failed_writes() {
                let (id, n) = notices::write_failed(&i, what, &error);
                seen.notices.set(APP, &id, n, now);
            }
            seen.notices.expire(now);
            let warns = self.warns_io.load(Ordering::Relaxed);
            let slow = (warns && moe_host::iostats::slow_io()).then(|| moe_host::iostats::slowest(6).into_iter().map(|s| (s.what, s.max_ms, s.count)).collect::<Vec<_>>());
            if slow != seen.slow {
                seen.slow.clone_from(&slow);
                face.slow_io(slow);
            }
        }
        self.tell();
    }

    /// Tells the window and the clients of the Host which notices are open, when that changed.
    fn tell(&self) {
        let Some((host, face)) = self.up() else { return };
        let mut seen = self.seen();
        let open = seen.notices.shown();
        if open != seen.told {
            seen.told.clone_from(&open);
            face.notices(open.clone());
            host.post_named("notices_shown", move |h| h.notices_shown(open));
        }
    }

    fn change(&self, change: impl FnOnce(&mut Notices)) {
        change(&mut self.seen().notices);
        self.tell();
    }

    fn set(&self, id: &str, n: Notification) {
        self.change(|all| all.apply(NoteOp::Set { plugin: APP.into(), id: id.into(), n }, Instant::now()));
    }

    fn dismiss(&self, owner: &str, id: &str) {
        self.change(|all| all.dismiss(owner, id));
    }

    fn post(&self, note: &Note) {
        if let Some((_, face)) = self.up().filter(|_| self.notifies.load(Ordering::Relaxed)) {
            face.post(note);
        }
    }

    /// The person clicked the item at this place of the menu that is shown.
    pub fn picked(self: &Arc<Self>, tag: isize) {
        let act = self.seen().tray.as_ref().and_then(|m| tray::act_at(&m.entries, tag));
        let Some((act, (host, face))) = act.zip(self.up()) else { return };
        match act {
            Act::Open => face.show(Place::Here),
            Act::Focus(id) => face.show(session(&host.snapshot(), id)),
            Act::QuitApp => face.quit(),
            Act::QuitAll => {
                let (snap, i) = (host.snapshot(), self.i());
                let busy = tray::snapshot(&*snap, &snap.cards_sorted, i.lang).running();
                let desk = self.clone();
                let ends = move || on_a_thread("moe-desk-ends", move || desk.end_all());
                if busy == 0 {
                    return ends();
                }
                let body = i.ta("tray-confirm-body", &[("n", busy.into())]);
                face.ask(Question { title: i.t("tray-confirm-title"), body, yes: i.t("tray-confirm-quit"), no: i.t("tray-confirm-cancel") }, Box::new(ends));
            }
        }
    }

    /// Every agent ends, and then Moe. Blocking.
    fn end_all(&self) {
        let Some((host, face)) = self.up() else { return };
        tracing::info!("quitting Moe and all agents from the menu bar");
        host.post_named("stop_all_agents", |h| h.sessions.iter().for_each(moe_host::session::stop_agent));
        tray::end_agents(host.snapshot().sessions.iter().map(|s| s.key.clone()).collect());
        face.quit();
    }

    /// The person clicked the notification with this id.
    pub fn clicked(self: &Arc<Self>, id: &str) {
        let Some((target, (host, face))) = Target::parse(id).zip(self.up()) else { return };
        match target {
            Target::Lid => face.show(Place::Here),
            Target::Session(id) => face.show(session(&host.snapshot(), id)),
            Target::Card(id) => {
                let desk = self.clone();
                host.post_named("card_target", move |h| {
                    let place = match h.card_target(id) {
                        CardTarget::Session(id) => h.session(id).map_or(Place::Here, |s| Place::Session(s.key.clone())),
                        CardTarget::Board(project) => Place::Board(project.display().to_string()),
                        CardTarget::Nothing => Place::Here,
                    };
                    if let Some((_, face)) = desk.up() {
                        face.show(place);
                    }
                });
            }
        }
    }

    /// Saves, opens this program again and ends this one. The agents go on under their holders and the new one reattaches them. When the new
    /// one cannot be opened, this one goes on. Blocking: never on the interface's thread, nor on the owner's own.
    fn restart_now(&self) {
        let Some((host, face)) = self.up() else {
            tracing::warn!("asked to restart before the app was up; ignored");
            return;
        };
        if self.restarting.swap(true, Ordering::SeqCst) {
            return;
        }
        // Saved (and drained) before the new one is on its way: it waits for this one's lock, but not for ever.
        let (stats, took) = moe_host::lifecycle::quit_save(host);
        tracing::info!(ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX), ?stats, "saved for the restart");
        // Keep the computer awake until the new one holds its own guard (card #456).
        host.post_named("keep_awake_bridge", |h| {
            h.keep_awake_bridge();
        });
        let opened = std::env::current_exe().and_then(|exe| moe_host::platform::relaunch(&exe, &self.args));
        match opened {
            Ok(()) => face.quit(),
            Err(e) => {
                tracing::error!(error = %e, "restart failed; Moe keeps running");
                self.restarting.store(false, Ordering::SeqCst);
            }
        }
    }
}

fn session(snap: &Snapshot, id: u64) -> Place {
    snap.session(id).map_or(Place::Here, |s| Place::Session(s.key.clone()))
}

/// The worktrees of a project, for its branches and for who works in one. Blocking: it asks git.
fn worktrees(host: &HostHandle, project: std::path::PathBuf) {
    let found = moe_host::projects::list_worktrees(&project);
    host.post_named("worktrees_found", move |h| h.worktrees_found(project, found));
}

/// The desk as the owner holds it.
pub struct AtDesk(pub Arc<Desk>);

impl App for AtDesk {
    fn effect(&self, host: &HostHandle, effect: UiEffect) {
        let desk = &self.0;
        match effect {
            UiEffect::Restart => self.restart(),
            UiEffect::DismissNotice { owner, id } => desk.dismiss(&owner, &id),
            UiEffect::ActNotice { id, action } => {
                desk.dismiss(APP, &id);
                notices::act(host, &host.snapshot(), &action);
            }
            UiEffect::PluginsChanged => desk.change(Notices::forget_plugins),
            UiEffect::Preference(Preference::Notifications(on)) => desk.notifies.store(on, Ordering::Relaxed),
            UiEffect::Preference(Preference::IoWarning(on)) => desk.warns_io.store(on, Ordering::Relaxed),
            UiEffect::Preference(Preference::Language(code)) => {
                if let Some(lang) = Lang::from_code(&code) {
                    *desk.words.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(I18n::new(lang));
                }
            }
            UiEffect::Preference(Preference::PushAddress(url)) => crate::push::configure(url.as_ref().map(|u| u.0.as_str())),
            UiEffect::ProjectAdded(project) => {
                let host = host.clone();
                on_a_thread("moe-desk-project", move || {
                    host.post_named("discover_icons", moe_host::host::Host::discover_icons);
                    worktrees(&host, project);
                });
            }
            effect => {
                let snap = host.snapshot();
                let code = |id| snap.cards_by_id.get(&id).map_or_else(|| moe_core::code::write(None, id), moe_db::Card::code);
                match notices::says(&effect, &desk.i(), code) {
                    Some(Says::Show(id, n, post)) => {
                        desk.set(id, n);
                        if let Some(post) = post {
                            desk.post(&post);
                        }
                    }
                    Some(Says::Over(id)) => desk.dismiss(APP, id),
                    // The window learns the rest as any client does.
                    None => tracing::debug!(?effect, "nothing to show"),
                }
            }
        }
    }

    fn sleep(&self, host: &HostHandle, effect: SleepEffect) {
        match effect {
            SleepEffect::SuggestMigration { agent, profile } => {
                if let Some((id, n)) = notices::quota(&host.snapshot(), &self.0.i(), agent, profile.as_deref()) {
                    self.0.set(&id, n);
                }
            }
            SleepEffect::Asleep { agent } => self.0.dismiss(APP, &notices::quota_id(agent)),
        }
    }

    fn plugin(&self, command: moe_plugins::Command) {
        match command {
            moe_plugins::Command::Copy(text) => {
                if let Some((_, face)) = self.0.up() {
                    face.copy(text);
                }
            }
            moe_plugins::Command::Open(path) => {
                if let Err(e) = moe_host::platform::open_path(std::ffi::OsStr::new(&path)) {
                    tracing::warn!(path, error = %e, "open failed");
                }
            }
            // A message is the Host's to send (card #562), and a view is in the window's own list of them.
            other => tracing::debug!(?other, "left to the window"),
        }
    }

    fn browser(&self, session: String, tool: String, args: serde_json::Value, answer: Answer) {
        match self.0.up() {
            Some((_, face)) => face.browser(session, tool, args, answer),
            None => answer(Err("moe is starting".into())),
        }
    }

    fn lid(&self) {
        self.0.post(&notices::lid(&self.0.i()));
    }

    fn restart(&self) {
        let desk = self.0.clone();
        on_a_thread("moe-restarts", move || desk.restart_now());
    }
}
