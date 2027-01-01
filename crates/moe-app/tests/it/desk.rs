//! What the owner asks of the window and of the system, with a real owner on the store in memory and a face that only writes it down.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_app::desk::{AtDesk, Desk, Face, Place, Question};
use moe_app::notify::Note;
use moe_app::tray::Model;
use moe_core::notice::{APP, Notification};
use moe_daemon::owner::{As, start};
use moe_host::agent_event::UiEffect;
use moe_host::ownership::{Owner, acquire};
use moe_i18n::Lang;
use moe_proto::{Command, Preference};

use crate::common::alone;
use crate::owner::{Never, ask, new_session, until};

#[derive(Debug, PartialEq)]
enum Asked {
    Quit,
    Show(Place),
    Tray(String, usize),
    Post(String, String, String),
    Badge(usize),
    Question(String),
}

#[derive(Clone, Default)]
struct Recorder {
    all: Arc<Mutex<Vec<Asked>>>,
    notices: Arc<Mutex<Vec<(String, String, Notification)>>>,
    /// Whether the last thing told of the store was that it is slow.
    slow: Arc<Mutex<bool>>,
}

impl Recorder {
    fn note(&self, asked: Asked) {
        self.all.lock().unwrap().push(asked);
    }

    /// Waits for this to be asked, and forgets all that was asked so far.
    fn asked(&self, what: &Asked) {
        until(&format!("{what:?}"), || {
            let mut all = self.all.lock().unwrap();
            all.contains(what).then(|| all.clear())
        });
    }

    fn open(&self) -> Vec<Notification> {
        let open = self.notices.lock().unwrap();
        open.iter().map(|(_, _, n)| n.clone()).collect()
    }
}

impl Face for Recorder {
    fn quit(&self) {
        self.note(Asked::Quit);
    }
    fn copy(&self, _: String) {}
    fn show(&self, place: Place) {
        self.note(Asked::Show(place));
    }
    fn looks_at(&self) -> (bool, Option<String>) {
        (false, None)
    }
    fn notices(&self, open: Vec<(String, String, Notification)>) {
        *self.notices.lock().unwrap() = open;
    }
    fn tray(&self, m: &Model) {
        self.note(Asked::Tray(m.title.clone(), m.entries.len()));
    }
    fn post(&self, n: &Note) {
        self.note(Asked::Post(n.target.id(), n.title.clone(), n.body.clone()));
    }
    fn badge(&self, n: usize) {
        self.note(Asked::Badge(n));
    }
    fn slow_io(&self, slowest: Option<Vec<(String, u64, usize)>>) {
        *self.slow.lock().unwrap() = slowest.is_some_and(|s| !s.is_empty());
    }
    fn ask(&self, q: Question, yes: Box<dyn FnOnce() + Send>) {
        self.note(Asked::Question(q.yes));
        yes();
    }
}

#[test]
fn the_system_is_asked_what_the_current_app_asks_of_it() {
    alone(
        "desk::the_system_is_asked_what_the_current_app_asks_of_it",
        asked_of_the_system,
    );
}

fn asked_of_the_system() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let desk = Desk::new(vec![]);
    let who = As::App {
        app: Arc::new(AtDesk(desk.clone())),
        auth: Arc::new(Never),
        lang: Lang::En,
    };
    let moe = start(acquire(&moe_db::data_dir(), Owner::Desktop).unwrap(), who).unwrap();
    let host = moe.handle();
    desk.serves(host.clone());
    let seen = Recorder::default();
    let mut client = moe.clients()(Arc::new(|| ()));
    let c = client.as_mut();
    let english = Command::SetPreference {
        preference: Preference::Language("en".into()),
    };
    ask(c, english).unwrap();
    let Ok(moe_proto::Reply::SessionStarted(born)) = ask(c, new_session(&home, None)) else {
        panic!("not a session")
    };
    let key = born.session_id;
    let of = key.clone();
    let id = host
        .test_call("id", move |h| {
            h.sessions.iter().find(|s| s.key == of).unwrap().id
        })
        .unwrap();
    let runs = |on: bool| {
        host.test_call("runs", move |h| h.session_mut(id).unwrap().running = on)
            .unwrap();
    };
    desk.shows(seen.clone());
    // Nothing runs: the title, a line, open and the two ways out.
    seen.asked(&Asked::Tray(String::new(), 5));

    // A turn that runs is in the menu; its end is a notification and a number on the icon.
    runs(true);
    seen.asked(&Asked::Tray(String::new(), 6));
    desk.picked(0);
    seen.asked(&Asked::Show(Place::Session(key.clone())));
    runs(false);
    until("the end of the turn is told", || {
        let all = seen.all.lock().unwrap();
        let post = Asked::Post(format!("s:{id}"), "Uma conversa".into(), String::new());
        (all.contains(&post) && all.contains(&Asked::Badge(1))).then_some(())
    });
    desk.clicked(&format!("s:{id}"));
    seen.asked(&Asked::Show(Place::Session(key)));

    // A draft waits for the person once a conversation shows it, and no more after the answer. The phone is told of the same list.
    let project = home.display().to_string();
    let new = moe_db::NewCard { project, title: "Loja nova".into(), spec: "O plano.".into(), ..Default::default() };
    let card = moe_host::store::with("draft", move |db| { let id = db.add_card(&new)?; db.draft_card(id, None) }).unwrap();
    let (draft, kept) = (card.id, card.clone());
    host.test_call("the board has it", move |h| { h.put_card_in_cache(&kept); h.board_dirty(); }).unwrap();
    let told = Asked::Post(format!("c:{draft}"), "Loja nova".into(), String::new());
    std::thread::sleep(Duration::from_secs(2));
    {
        // The menu counts it, as every list does, and nothing calls the person to it.
        let all = seen.all.lock().unwrap();
        assert!(!all.contains(&told), "it is still being written");
        assert!(all.contains(&Asked::Tray("●".into(), 6)), "{all:?}");
    }
    let plan = move |answer| moe_core::Item::Artifact { id: "a1".into(), version: 1, plan: Some(moe_core::artifact::Plan { cards: vec![draft], answer, issue: Some(draft) }) };
    host.test_call("shown", move |h| h.session_mut(id).unwrap().t.items.push(plan(None))).unwrap();
    seen.asked(&told);
    let yes = moe_core::artifact::PlanAnswer { go: true, at: 1, said: None, picks: vec![] };
    let counts = |n| seen.all.lock().unwrap().contains(&Asked::Badge(n)).then_some(());
    host.test_call("answered", move |h| *h.session_mut(id).unwrap().t.items.last_mut().unwrap() = plan(Some(yes))).unwrap();
    // The issue keeps the answer too.
    moe_host::store::with("answer", move |db| db.answer_draft(draft, true, "{}")).unwrap();
    host.test_call("the board has the answer", |h| h.board_dirty()).unwrap();
    // The turn that ended before is still to be read.
    until("it waits no more", || counts(1));

    // The restart that Autopilot announces, and the button that postpones it.
    host.post(|h| h.park_ui_effect(UiEffect::RestartAnnounce { n: 2 }));
    until("the restart is announced", || {
        let open = seen.open();
        (open.len() == 1 && open[0].buttons.len() == 1).then_some(())
    });
    let (owner, notice) = (APP.to_string(), seen.notices.lock().unwrap()[0].clone());
    until("the clients of the Host have it too", || {
        let (id, action) = (notice.1.clone(), notice.2.buttons[0].action.clone());
        let press = Command::ActNotice {
            owner: owner.clone(),
            id,
            action,
        };
        ask(c, press).ok()
    });
    until("it leaves", || seen.open().is_empty().then_some(()));
    let postponed = host.test_call("postponed", |h| h.autopilot.postponed_until.is_some());
    assert_eq!(postponed, Some(true));

    // Notifications off: the notice is still in the window, and the system hears nothing.
    let failed = || {
        host.post(|h| {
            h.park_ui_effect(UiEffect::AutopilotBuildFailed { error: "e".into() });
        });
    };
    let turn = |on| Command::SetPreference {
        preference: Preference::Notifications(on),
    };
    ask(c, turn(false)).unwrap();
    until("the icon has no number", || {
        seen.all
            .lock()
            .unwrap()
            .contains(&Asked::Badge(0))
            .then_some(())
    });
    seen.all.lock().unwrap().clear();
    failed();
    until("the window tells it", || {
        (seen.open().len() == 1).then_some(())
    });
    let posts = |all: &[Asked]| all.iter().any(|a| matches!(a, Asked::Post(..)));
    assert!(!posts(&seen.all.lock().unwrap()));
    ask(c, turn(true)).unwrap();
    failed();
    until("the system tells it", || {
        posts(&seen.all.lock().unwrap()).then_some(())
    });

    // A slow store is told to the window, only while the setting is on.
    for _ in 0..moe_host::iostats::WINDOW_OPS {
        let queued = Instant::now() - Duration::from_secs(10);
        moe_host::iostats::run("sync", "a slow disk", queued, |_| ());
    }
    let warns = |on| Command::SetPreference {
        preference: Preference::IoWarning(on),
    };
    let slow = |is: bool| (*seen.slow.lock().unwrap() == is).then_some(());
    assert!(!*seen.slow.lock().unwrap(), "the setting is off");
    ask(c, warns(true)).unwrap();
    until("the window is told", || slow(true));
    ask(c, warns(false)).unwrap();
    until("and told it is over", || slow(false));

    // The last item ends all the agents and then Moe, after a yes when one is at work.
    runs(true);
    seen.asked(&Asked::Tray(String::new(), 6));
    desk.picked(3);
    until("it asks, and quits", || {
        let all = seen.all.lock().unwrap();
        let asks = all.iter().any(|a| matches!(a, Asked::Question(_)));
        (asks && all.contains(&Asked::Quit)).then_some(())
    });

    // It looks on its own, and a slow look is not a wait for anybody.
    let t = Instant::now();
    desk.look(t);
    assert!(t.elapsed() < Duration::from_secs(1));
    moe.stop();
}
