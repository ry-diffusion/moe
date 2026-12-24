//! macOS notifications and the Dock badge for what waits on the user: a turn that ended, a card
//! in `needs_you`, a permission or question. `step` is the pure rule (what to notify, what the
//! badge counts), tested below; `Moe::notify_input` reads the app and `native` talks to
//! `UNUserNotificationCenter` and the Dock tile. Polled like the tray, so no hook at each place a
//! turn ends or a card moves.

#![cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]

use std::collections::{BTreeSet, HashMap, HashSet};

use moe_core::Item;

use crate::app::Moe;

#[derive(Clone, Debug, PartialEq)]
pub struct Sess {
    pub id: u64,
    pub title: String,
    pub running: bool,
    /// What each unanswered permission or question says.
    pub pending: Vec<String>,
    /// The agent's last message.
    pub last: String,
    /// A worker or reviewer of an Autopilot project, or its orchestrator answering a [moe] note: its turn ending is not news.
    pub autopilot_worker: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardRow {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub session: Option<u64>,
}

pub struct Input {
    pub enabled: bool,
    /// The Moe window is the focused one.
    pub focused: bool,
    /// The session on screen.
    pub current: Option<u64>,
    pub sessions: Vec<Sess>,
    pub needs_you: Vec<CardRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Session(u64),
    Card(i64),
    /// The closed-lid warning: nothing to open (card #459).
    Lid,
}

impl Target {
    pub fn id(&self) -> String {
        match self {
            Target::Session(n) => format!("s:{n}"),
            Target::Card(n) => format!("c:{n}"),
            Target::Lid => "lid".into(),
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        if id == "lid" {
            return Some(Target::Lid);
        }
        match id.split_once(':')? {
            ("s", n) => n.parse().ok().map(Target::Session),
            ("c", n) => n.parse().ok().map(Target::Card),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub title: String,
    pub body: String,
    pub target: Target,
}

/// What the previous tick saw: notifications fire on changes, not on levels.
#[derive(Default)]
pub struct State {
    primed: bool,
    running: HashSet<u64>,
    pending: HashMap<u64, usize>,
    needs: HashSet<i64>,
    /// Sessions whose finished turn the user has not looked at yet.
    unseen: BTreeSet<u64>,
}

/// How much of an agent's last message a notification input keeps.
const LAST_CHARS: usize = 1000;

fn short(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match s.char_indices().nth(140) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s,
    }
}

/// The notifications this tick raises and the Dock badge count. The first tick only learns the state.
pub fn step(st: &mut State, inp: &Input) -> (Vec<Note>, usize) {
    let on_screen = |id: u64| inp.focused && inp.current == Some(id);
    let mut notes = vec![];
    for s in &inp.sessions {
        let was_running = st.running.contains(&s.id);
        if was_running && !s.running {
            st.unseen.insert(s.id);
            if !on_screen(s.id) && !s.autopilot_worker {
                notes.push(Note { title: s.title.clone(), body: short(&s.last), target: Target::Session(s.id) });
            }
        }
        // `Item::Permission` covers both permissions and AskUserQuestion.
        if s.pending.len() > st.pending.get(&s.id).copied().unwrap_or(0) && !on_screen(s.id) {
            notes.push(Note { title: s.title.clone(), body: short(s.pending.last().map_or("", String::as_str)), target: Target::Session(s.id) });
        }
    }
    for c in inp.needs_you.iter().filter(|c| !st.needs.contains(&c.id)) {
        if !c.session.is_some_and(on_screen) {
            notes.push(Note { title: c.title.clone(), body: String::new(), target: Target::Card(c.id) });
        }
    }
    st.running = inp.sessions.iter().filter(|s| s.running).map(|s| s.id).collect();
    st.pending = inp.sessions.iter().map(|s| (s.id, s.pending.len())).collect();
    st.needs = inp.needs_you.iter().map(|c| c.id).collect();
    st.unseen.retain(|id| !on_screen(*id) && inp.sessions.iter().any(|s| s.id == *id));
    let badge = inp.needs_you.len() + inp.sessions.iter().map(|s| s.pending.len()).sum::<usize>() + st.unseen.len();
    let first = !std::mem::replace(&mut st.primed, true);
    if first || !inp.enabled {
        // Learned silently; what was already waiting at launch is not news. Badge off when disabled.
        st.unseen.clear();
        return (vec![], if inp.enabled { badge } else { 0 });
    }
    (notes, badge)
}

/// Side chats live in a panel and are never `current`: they would stay "off screen" and "unseen" forever.
fn listed(archived: bool, role: &str) -> bool {
    !archived && !moe_core::is_side(role)
}

/// Whose turn end Autopilot makes routine: workers and reviewers, and the orchestrator when the
/// turn began with a [moe] note (its integrates and spawns), not with something the user typed.
fn silent_turn(role: &str, turn_started_by: Option<&str>) -> bool {
    matches!(role, "worker" | "reviewer") || (role == "coordinator" && turn_started_by == Some("note"))
}

impl Moe {
    pub fn notify_input(&self, focused: bool) -> Input {
        let cards = self.cards_in_order();
        let sessions = self
            .sessions()
            .all()
            .filter(|s| listed(s.archived(), s.role()))
            .map(|s| Sess {
                id: s.id(),
                autopilot_worker: silent_turn(s.role(), s.transcript().items.iter().rev().find_map(|it| if let Item::User { system, .. } = it { Some(system.as_deref()) } else { None }).flatten())
                    && self.project_of(s.id()).is_some_and(|p| moe_host::orchestra::autopilot_enabled(&p, self.coordinator(&p).is_some())),
                title: s.title().to_string(),
                running: s.running(),
                pending: s
                    .transcript()
                    .items
                    .iter()
                    .filter_map(|it| match it {
                        Item::Permission(p) if p.answer.is_none() => Some(p.questions.first().map_or_else(|| p.command.clone().unwrap_or_else(|| p.title.clone()), |q| q.question.clone())),
                        _ => None,
                    })
                    .collect(),
                // Only the start is ever shown (`short`), so a long answer is not cloned in full every tick.
                last: s.transcript().items.iter().rev().find_map(|it| if let Item::Agent { text, .. } = it { Some(text.chars().take(LAST_CHARS).collect()) } else { None }).unwrap_or_default(),
            })
            .collect();
        let needs_you = cards
            .iter()
            .filter(|c| c.lane == "needs_you")
            .map(|c| CardRow { id: c.id, code: c.code(), title: c.title.clone(), session: c.session_key.as_deref().and_then(|k| self.sessions().by_key(k)).map(moe_proto::SessionRead::id) })
            .collect();
        Input { enabled: self.notifications, focused, current: self.current_id().filter(|_| self.board.is_none()), sessions, needs_you }
    }
}

/// A macOS notification right now (Autopilot's batch, disk and build news); elsewhere only logged.
pub fn post(n: &Note) {
    tracing::info!(title = %n.title, body = %n.body, "notifying the user");
    #[cfg(target_os = "macos")]
    native::send(n);
}

#[cfg(target_os = "macos")]
pub use native::install;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod native {
    use std::sync::Mutex;
    use std::time::Duration;

    use block2::{DynBlock, RcBlock};
    use gpui::App;
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, ProtocolObject};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSBundle, NSError, NSObject, NSObjectProtocol, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };

    use super::{Note, State, Target, step};
    use crate::tray::CurrentMoe;

    /// Notification clicks (request ids), drained by the poll loop on the main thread.
    static CLICKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "MoeNotifyDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            // Only raised for what is not on screen, so show it even though Moe is the active app.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(&self, _: &UNUserNotificationCenter, _: &UNNotification, done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
                done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List | UNNotificationPresentationOptions::Sound,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(&self, _: &UNUserNotificationCenter, r: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
                CLICKS.lock().unwrap().push(r.notification().request().identifier().to_string());
                done.call(());
            }
        }
    );

    /// `UNUserNotificationCenter` aborts without an app bundle (`cargo run`).
    fn bundled() -> bool {
        NSBundle::mainBundle().bundleIdentifier().is_some()
    }

    fn setup(mtm: MainThreadMarker) -> Option<Retained<Delegate>> {
        if !bundled() {
            tracing::info!("not running from an app bundle: no macOS notifications (the Dock badge still works)");
            return None;
        }
        let delegate: Retained<Delegate> = unsafe { msg_send![mtm.alloc::<Delegate>(), init] };
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let done = RcBlock::new(|ok: Bool, err: *mut NSError| {
            tracing::info!(granted = ok.as_bool(), error = ?unsafe { err.as_ref() }.map(|e| e.localizedDescription().to_string()), "notification permission");
        });
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge | UNAuthorizationOptions::Sound, &done);
        Some(delegate)
    }

    pub(super) fn send(n: &Note) {
        // Same guard as `setup`: a Moe started while bundle.sh rewrites the app has no bundle id and aborted here.
        if !bundled() {
            return;
        }
        let c = UNMutableNotificationContent::new();
        c.setTitle(&NSString::from_str(&n.title));
        c.setBody(&NSString::from_str(&n.body));
        c.setSound(Some(&UNNotificationSound::defaultSound()));
        // The target's id replaces an older notification for the same session or card.
        let req = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&n.target.id()), &c, None);
        let done = RcBlock::new(|err: *mut NSError| {
            if let Some(e) = unsafe { err.as_ref() } {
                tracing::warn!(error = %e.localizedDescription(), "notification not delivered");
            }
        });
        UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&req, Some(&done));
    }

    /// Polls Moe twice a second: notifies on changes, keeps the Dock badge and routes clicks.
    pub fn install(cx: &mut App) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let delegate = setup(mtm);
        let (mut st, mut shown) = (State::default(), 0usize);
        let mut push = crate::push::State::default();
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let clicks = std::mem::take(&mut *CLICKS.lock().unwrap());
            let input = cx.update(|cx| {
                let focused = cx.active_window().is_some();
                cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()).map(|m| m.read(cx).notify_input(focused))
            });
            let Some(input) = input else { continue };
            let (notes, badge) = step(&mut st, &input);
            crate::push::tick(&mut push, &input.needs_you.iter().map(|c| (c.id, format!("{} {}", c.code, c.title))).collect::<Vec<_>>());
            if delegate.is_some() {
                notes.iter().for_each(send);
            }
            if badge != shown {
                shown = badge;
                let label = (badge > 0).then(|| NSString::from_str(&badge.to_string()));
                NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(label.as_deref());
            }
            for t in clicks.iter().filter_map(|id| Target::parse(id)) {
                cx.update(|cx| {
                    crate::open_main_window(cx);
                    if let Some(m) = cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()) {
                        m.update(cx, |m, cx| match t {
                            Target::Session(id) => {
                                m.select(id, cx);
                            }
                            Target::Card(id) => m.open_card_ref(id, cx),
                            Target::Lid => {}
                        });
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(windows)]
pub use windows_notify::install;

#[cfg(windows)]
mod windows_notify {
    use std::time::Duration;

    use gpui::App;

    use super::{State, Target, step};
    use crate::platform::windows_tray;
    use crate::tray::CurrentMoe;

    /// Polls Moe twice a second: raises Windows tray notifications on changes and routes clicks.
    pub fn install(cx: &mut App) {
        let mut st = State::default();
        let mut push = crate::push::State::default();
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let clicks = windows_tray::take_notification_clicks();
            let input = cx.update(|cx| {
                let focused = cx.active_window().is_some();
                cx.try_global::<CurrentMoe>()
                    .and_then(|g| g.0.upgrade())
                    .map(|m| m.read(cx).notify_input(focused))
            });
            if let Some(input) = input {
                let (notes, _badge) = step(&mut st, &input);
                crate::push::tick(&mut push, &input.needs_you.iter().map(|c| (c.id, format!("{} {}", c.code, c.title))).collect::<Vec<_>>());
                for n in &notes {
                    windows_tray::show_balloon(&n.title, &n.body, &n.target.id());
                }
            }
            for t in clicks.iter().filter_map(|id| Target::parse(id)) {
                cx.update(|cx| {
                    crate::open_main_window(cx);
                    if let Some(m) = cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()) {
                        m.update(cx, |m, cx| match t {
                            Target::Session(id) => {
                                m.select(id, cx);
                            }
                            Target::Card(id) => m.open_card_ref(id, cx),
                            Target::Lid => {}
                        });
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn install(_: &mut gpui::App) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn sess(id: u64, running: bool, pending: &[&str]) -> Sess {
        Sess { id, title: format!("t{id}"), running, pending: pending.iter().map(ToString::to_string).collect(), last: "all done".into(), autopilot_worker: false }
    }

    fn input(focused: bool, current: Option<u64>, sessions: Vec<Sess>, needs_you: Vec<CardRow>) -> Input {
        Input { enabled: true, focused, current, sessions, needs_you }
    }

    fn primed(i: &Input) -> State {
        let mut st = State::default();
        step(&mut st, i);
        st
    }

    #[test]
    fn first_tick_is_silent_but_counts() {
        let i = input(false, None, vec![sess(1, false, &["Run rm?"])], vec![CardRow { id: 7, code: "ZED-7".into(), title: "c".into(), session: None }]);
        assert_eq!(step(&mut State::default(), &i), (vec![], 2));
    }

    #[test]
    fn an_autopilot_worker_ending_a_turn_is_silent_but_its_questions_are_not() {
        let w = |running, pending: &[&str]| Sess { autopilot_worker: true, ..sess(1, running, pending) };
        let mut st = primed(&input(false, None, vec![w(true, &[])], vec![]));
        assert_eq!(step(&mut st, &input(false, None, vec![w(false, &[])], vec![])).0, vec![]);
        let mut st = primed(&input(false, None, vec![w(true, &[])], vec![]));
        assert_eq!(step(&mut st, &input(false, None, vec![w(true, &["Run rm?"])], vec![])).0.len(), 1);
    }

    #[test]
    fn the_orchestrator_is_silent_only_for_turns_a_moe_note_started() {
        assert!(silent_turn("coordinator", Some("note")));
        assert!(!silent_turn("coordinator", None), "the user typed it");
        assert!(!silent_turn("coordinator", Some("orchestrator")));
        assert!(silent_turn("worker", None) && silent_turn("reviewer", None));
        assert!(!silent_turn("chat", Some("note")));
    }

    #[test]
    fn turn_end_notifies_off_screen_only() {
        let run = input(true, Some(1), vec![sess(1, true, &[]), sess(2, true, &[])], vec![]);
        let done = |focused, current| input(focused, current, vec![sess(1, false, &[]), sess(2, true, &[])], vec![]);
        let mut st = primed(&run);
        let (n, badge) = step(&mut st, &done(true, Some(1)));
        assert!(n.is_empty(), "on screen and focused");
        assert_eq!(badge, 0, "seen at once");
        let mut st = primed(&run);
        let (n, badge) = step(&mut st, &done(false, Some(1)));
        assert_eq!(n, vec![Note { title: "t1".into(), body: "all done".into(), target: Target::Session(1) }]);
        assert_eq!(badge, 1);
        // Another session on screen: still notifies; the badge clears once the user opens it.
        let mut st = primed(&run);
        assert_eq!(step(&mut st, &done(true, Some(2))).0.len(), 1);
        assert_eq!(step(&mut st, &done(true, Some(1))), (vec![], 0));
    }

    #[test]
    fn a_new_question_notifies_once_and_counts_until_answered() {
        let mut st = primed(&input(true, Some(1), vec![sess(2, true, &[])], vec![]));
        let asked = input(true, Some(1), vec![sess(2, true, &["Which one?"])], vec![]);
        let (n, badge) = step(&mut st, &asked);
        assert_eq!(n, vec![Note { title: "t2".into(), body: "Which one?".into(), target: Target::Session(2) }]);
        assert_eq!(badge, 1);
        assert_eq!(step(&mut st, &asked), (vec![], 1));
        assert_eq!(step(&mut st, &input(true, Some(1), vec![sess(2, true, &[])], vec![])), (vec![], 0));
    }

    #[test]
    fn a_card_reaching_needs_you_notifies_unless_its_session_is_on_screen() {
        let card = |session| vec![CardRow { id: 7, code: "ZED-7".into(), title: "Pick".into(), session }];
        let mut st = primed(&input(true, Some(1), vec![sess(1, true, &[])], vec![]));
        let (n, badge) = step(&mut st, &input(true, Some(1), vec![sess(1, true, &[])], card(Some(1))));
        assert_eq!(n, vec![]);
        assert_eq!(badge, 1);
        let mut st = primed(&input(true, Some(1), vec![], vec![]));
        let (n, _) = step(&mut st, &input(true, Some(1), vec![], card(None)));
        assert_eq!(n, vec![Note { title: "Pick".into(), body: String::new(), target: Target::Card(7) }]);
        assert_eq!(step(&mut st, &input(true, Some(1), vec![], card(None))).0, vec![]);
    }

    #[test]
    fn side_chats_and_archived_sessions_are_not_listed() {
        assert!(listed(false, "worker") && listed(false, "main"));
        assert!(!listed(false, "side") && !listed(true, "main"));
    }

    #[test]
    fn disabled_is_silent_and_badgeless() {
        let mut st = primed(&input(false, None, vec![sess(1, true, &[])], vec![]));
        let mut i = input(false, None, vec![sess(1, false, &["q"])], vec![]);
        i.enabled = false;
        assert_eq!(step(&mut st, &i), (vec![], 0));
    }

    #[test]
    fn bodies_are_one_short_line_and_ids_round_trip() {
        let long = format!("a\n\nb {}", "x".repeat(300));
        let b = short(&long);
        assert!(b.starts_with("a b xxx") && b.ends_with('…') && b.chars().count() == 141);
        for t in [Target::Session(3), Target::Card(9), Target::Lid] {
            assert_eq!(Target::parse(&t.id()), Some(t));
        }
        assert_eq!(Target::parse("x:1"), None);
    }
}
