//! Every action of the registry, once, over the real Host: in memory, with no window and no socket. The Host of `moe-ui`'s own tests is made up,
//! so it says yes to what we think is right; this one is what says it. A new action that is not done here fails the test by its name.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::consequences::Report;
use moe_core::contract::Contract;
use moe_core::notice::{APP, Color, Notification, Progress};
use moe_core::tasks::record::Record;
use moe_core::{Artifact, FileKind, FileRef, Img, Item, Level, ToolStatus};
use moe_db::{Card, NewCard};
use moe_host::actor::HostActor;
use moe_host::board::build_board_snapshot;
use moe_host::host::Host;
use moe_host::hub::{Hub, Transport};
use moe_host::orchestra::state::DiffRevision;
use moe_host::orchestra::{self, Shown};
use moe_host::session::Session;
use moe_host::{checkpoint, run_task, store};
use moe_i18n::Lang;
use moe_proto::client::{Client, Link, Refusal};
use moe_proto::{Command, Envelope, Lane, MigrateScope, Reason, RequestId, SessionInfo, Slot};
use moe_ui::actions::ACTIONS;
use moe_ui::acts::{Disk, Job};
use moe_ui::app::{Connection, State, Surface};
use moe_ui::bare::Bare;
use moe_ui::beside::Ask;
use moe_ui::cards;
use moe_ui::files::Shelf;
use moe_ui::load::Load;
use moe_ui::model::{Event, Read};
use moe_ui::tree::{Filter, project_key, running, session_key};
use moe_ui::writes::End;
use rune::{Key, Mods};

#[path = "common/composer.rs"]
mod composer;
#[path = "common/panels.rs"]
mod panels;

/// The Host's own client, with a link that can be down, and what was sent.
struct Wire {
    client: Transport,
    link: Arc<Mutex<Link>>,
    sent: Arc<Mutex<Vec<Command>>>,
}

impl Client for Wire {
    fn send(&mut self, cmd: Command) -> RequestId {
        if self.link() != Some(UP) {
            return RequestId(0);
        }
        self.sent.lock().unwrap().push(cmd.clone());
        self.client.send(cmd)
    }
    fn poll(&mut self) -> Vec<Envelope> {
        if self.link() != Some(UP) {
            return Vec::new();
        }
        self.client.poll()
    }
    fn link(&self) -> Option<Link> {
        Some(self.link.lock().unwrap().clone())
    }
}

const UP: Link = Link::Connected { head_seq: 0 };

struct Moe {
    actor: HostActor,
    hub: Hub,
    link: Arc<Mutex<Link>>,
    sent: Arc<Mutex<Vec<Command>>>,
}

impl Moe {
    /// Two conversations, `Um` and `Dois`, in the first of these projects.
    fn new(projects: &[&Path]) -> Self {
        const { assert!(moe_host::IN_MEMORY_STORE, "never on moe.db") };
        let mut host = Host::new();
        host.headless = true;
        // The window speaks the language of the Host of its computer.
        host.set_lang(Lang::PtBr);
        for project in projects {
            host.add_project(project.to_path_buf());
        }
        for title in ["Dois", "Um"] {
            let (cwd, level) = (projects[0].to_path_buf(), Level::default());
            let id = host.insert_session(AgentKind::Claude, cwd, None, None, level, "default");
            host.session_mut(id).unwrap().title = title.into();
        }
        let actor = HostActor::start(host);
        let (h, hub) = (actor.handle(), Hub::default());
        let (served, shell) = (hub.clone(), Default::default());
        h.set_hook(move |host| host.serve_hub_headless(&served, &shell));
        let wake = h.clone();
        hub.set_waker(move || wake.wake());
        Self {
            actor,
            hub,
            link: Arc::new(Mutex::new(UP)),
            sent: Arc::default(),
        }
    }

    fn connection(&self) -> Connection {
        let (hub, link, sent) = (self.hub.clone(), self.link.clone(), self.sent.clone());
        let opens = self.link.clone();
        Connection {
            name: "Este computador".into(),
            connect: Box::new(move |_| {
                let mut client = hub.connect();
                client.follow_board();
                client.follow_sessions();
                let (link, sent) = (link.clone(), sent.clone());
                Box::new(Wire { client, link, sent })
            }),
            open_host: Some(Box::new(move || *opens.lock().unwrap() = UP)),
            peer: None,
        }
    }

    fn host<R: Send + 'static>(&self, read: impl FnOnce(&Host) -> R + Send + 'static) -> R {
        self.actor.handle().test_read("read", read).unwrap()
    }

    /// The key, the title, whether it is archived and the role of each session.
    fn sessions(&self) -> Vec<(String, String, bool, String)> {
        self.host(|h| {
            let all = h.sessions.iter();
            all.map(|s| (s.key.clone(), s.title.clone(), s.archived, s.role.clone()))
                .collect()
        })
    }

    fn archived(&self, key: &str) -> bool {
        self.sessions().iter().any(|s| s.0 == key && s.2)
    }

    fn groups(&self) -> Vec<String> {
        self.host(|h| {
            let all = h.sidebar_layout.groups.iter();
            all.map(|g| g.name.clone()).collect()
        })
    }

    /// Reads the board again and tells who follows it, as the program around the Host does after a change.
    fn board(&self) {
        store::flush();
        let snap = store::with("test: board", |db| build_board_snapshot(db)).unwrap();
        let hub = self.hub.clone();
        let tell = move |h: &mut Host| {
            for card in h.apply_board_snapshot(snap, false).cards {
                hub.card_changed(h.card_view(&card, &Shown::Lean));
            }
        };
        self.actor.handle().test_call("board", tell).unwrap();
    }

    fn last_sent(&self) -> Command {
        self.sent.lock().unwrap().last().unwrap().clone()
    }

    fn times_sent(&self, is: fn(&Command) -> bool) -> usize {
        self.sent.lock().unwrap().iter().filter(|c| is(c)).count()
    }
}

struct Person {
    w: Bare,
    did: HashSet<&'static str>,
}

impl Person {
    #[track_caller]
    fn until(&mut self, what: &str, so: impl Fn(&Bare) -> bool) {
        self.until_telling(what, so, |_| String::new());
    }

    /// The same, and `tell` says what was there instead, when it never came.
    #[track_caller]
    fn until_telling(
        &mut self,
        what: &str,
        so: impl Fn(&Bare) -> bool,
        tell: impl Fn(&Bare) -> String,
    ) {
        let end = Instant::now() + Duration::from_secs(20);
        while !so(&self.w) {
            assert!(
                Instant::now() < end,
                "{what}: {:?} {:?} {}",
                self.w.model.pending,
                self.w.model.notices,
                tell(&self.w)
            );
            std::thread::sleep(Duration::from_millis(2));
            self.w.wait(0.002);
        }
    }

    /// The Host answered all that was sent, and refused nothing.
    #[track_caller]
    fn taken(&mut self, what: &str) {
        self.until(what, |w| w.model.pending.is_empty());
        let done = |n: &moe_ui::writes::Notice| matches!(n.end, End::Done { .. });
        let told = &self.w.model.notices;
        assert!(told.iter().all(done), "{what}: {told:?}");
    }

    /// The Host answered with a refusal, which is read and closed.
    #[track_caller]
    fn refused(&mut self, what: &str) -> Option<Reason> {
        self.until(what, |w| w.model.pending.is_empty());
        let refusal = self.w.model.notices.iter().find_map(|n| match &n.end {
            End::Refused(error) => Some((n.id, error.reason)),
            _ => None,
        });
        let (id, reason) = refusal.unwrap_or_else(|| panic!("{what} was taken"));
        self.w.send(Event::Dismiss(id));
        reason
    }

    /// Does the action, with no answer waited for.
    #[track_caller]
    fn starts(&mut self, id: &'static str) {
        self.did.insert(id);
        self.w.act(id);
    }

    #[track_caller]
    fn does(&mut self, id: &'static str) {
        self.starts(id);
        self.taken(id);
    }

    fn on(&mut self, row: &str) {
        self.w.at_row = Some(row.into());
    }
}

#[test]
fn every_action_of_the_registry_is_taken_by_the_real_host() {
    crate::common::alone(
        "actions::every_action_of_the_registry_is_taken_by_the_real_host",
        scenario,
    );
}

/// A folder in the HOME of this test; with `git`, on the branch `main` and with another one.
fn folder(name: &str, git: bool) -> PathBuf {
    let dir = PathBuf::from(std::env::var_os("HOME").unwrap()).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let run = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.arg("-C").arg(&dir);
        git.args(["-c", "user.name=t", "-c", "user.email=t@example.com"]);
        git.args(["-c", "commit.gpgsign=false"]).args(args);
        assert!(git.status().unwrap().success(), "{args:?}");
    };
    if git {
        run(&["init", "-q", "-b", "main"]);
        run(&["commit", "-q", "--allow-empty", "-m", "um"]);
        run(&["branch", "outra"]);
    }
    dir
}

fn scenario() {
    let (a, b) = (folder("um", true), folder("dois", false));
    let (path_a, path_b) = (a.display().to_string(), b.display().to_string());
    let moe = Moe::new(&[&a, &b]);
    *moe.link.lock().unwrap() = Link::Refused(Refusal::Token);
    let state = State::new(Lang::PtBr, vec![moe.connection(), moe.connection()]);
    let mut p = Person {
        w: Bare::new(state),
        did: HashSet::new(),
    };

    connections(&mut p, &moe);
    let key = |title: &str| {
        let all = moe.sessions();
        all.iter().find(|s| s.1 == title).unwrap().0.clone()
    };
    let (one, two) = (key("Um"), key("Dois"));
    looking(&mut p, &moe, &one, &two);
    side_by_side(&mut p, &one, &two);
    talking(&mut p, &moe, &a, &one);
    panels::panels(&mut p, &moe, &a, &one);
    lists(&mut p, &moe, &path_a, &one);
    starting(&mut p, &moe, &path_a, &path_b);
    folders(&mut p, &moe, &one);
    sessions(&mut p, &moe, &one, &two);
    projects(&mut p, &moe, &path_a);
    groups(&mut p, &moe, &path_a, &path_b);
    boards(&mut p, &moe, &a);
    a_group_and_a_new_app(&mut p, &moe);

    // Of an account of a central server, which is another program and on the network: `moe-daemon`'s tests of the card MOE-1378 are of it.
    p.did
        .extend(["account-page", "account-join", "account-leave"]);
    // Of a project that two machines have: the tests of the card MOE-1609, in `moe-ui`, have both.
    p.did.insert("project-runs-on");
    // To another computer: the tests of the card MOE-1610, in `moe-ui`, have both, and the ones of the Host do each step.
    p.did.insert("session-move-to");
    let missing: Vec<_> = ACTIONS.iter().map(|a| a.id).collect();
    let missing: Vec<_> = missing.iter().filter(|id| !p.did.contains(*id)).collect();
    assert!(missing.is_empty(), "never done over the Host: {missing:?}");
}

/// The Hub and its old conversations; the dialog of a bot is opened beside a project and left, so that no agent starts.
fn a_group_and_a_new_app(p: &mut Person, moe: &Moe) {
    moe.actor
        .handle()
        .test_call("hub", |h| h.ensure_hub())
        .unwrap();
    p.until("the Hub", |w| {
        w.model
            .listed()
            .iter()
            .any(|s| s.place.as_ref().is_some_and(|p| p.hub.is_some()))
    });
    p.starts("hub-open");
    p.until("the members of the Hub", |w| {
        let members = w.model.members().and_then(|f| f.shown());
        members.is_some_and(|g| g.members.len() >= 2)
    });
    p.does("group-members");
    p.does("group-members");
    p.starts("hub-old-chats");
    p.w.surface = None;
    // A project's conversation is where a bot is still called.
    let project =
        p.w.model
            .listed()
            .iter()
            .find(|s| s.place.as_ref().is_some_and(|p| !p.in_chats));
    let project = project
        .expect("a conversation of a project")
        .session_id
        .clone();
    p.w.send(Event::Open(project));
    p.starts("chat-bot");
    p.until("the bots", |w| w.model.chat.bots.shown().is_some());
    p.w.surface = None;

    p.starts("create-app");
    p.w.see_plan("um site para a padaria");
    p.until("the plan", |w| w.model.create.plan.shown().is_some());
    p.w.confirm_plan();
    p.until("the project and its steps", |w| {
        w.model.create.done.is_some() && w.model.create.setup.shown().is_some()
    });
    let made = p.w.model.create.done.as_ref().unwrap().project.clone();
    assert!(Path::new(&made).join(".git").is_dir(), "{made}");
    let listed = moe.host(move |h| h.projects.iter().any(|p| p.display().to_string() == made));
    assert!(listed);
}

fn connections(p: &mut Person, moe: &Moe) {
    assert!(p.w.model.listed().is_empty());
    *moe.link.lock().unwrap() = UP;
    p.starts("connection-retry");
    p.until("connected", |w| w.model.listed().len() == 2);
    *moe.link.lock().unwrap() = Link::Absent;
    p.until("closed", |w| w.model.link == Some(Link::Absent));
    p.starts("host-open");
    p.until("open again", |w| w.model.link == Some(UP));
}

/// Two conversations of the Host in columns: both are read, each keeps what is written in it, and what is sent goes to its own.
fn side_by_side(p: &mut Person, one: &str, two: &str) {
    p.w.send(Event::Open(one.into()));
    p.w.picked = vec![two.into()];
    p.starts("session-beside");
    p.w.picked.clear();
    let keys = |w: &Bare| {
        let all = w.model.columns.all.iter();
        all.map(|c| c.key.clone()).collect::<Vec<_>>()
    };
    assert_eq!(keys(&p.w), [one, two]);
    let open = |w: &Bare| w.model.open.clone().unwrap();
    assert_eq!(open(&p.w), two);
    p.until("both conversations", |w| {
        [one, two].iter().all(|key| {
            let read = w.model.conversations.get(*key);
            read.is_some_and(|c| c.load.shown().is_some())
        })
    });
    p.starts("column-left");
    assert_eq!(open(&p.w), one);
    p.starts("column-right");
    assert_eq!(open(&p.w), two);
    p.starts("column-move-left");
    assert_eq!(keys(&p.w), [two, one]);
    p.starts("column-move-right");
    assert_eq!((keys(&p.w), open(&p.w)), (vec![one.into(), two.into()], two.into()));
    p.starts("column-even");
    // Nothing is drawn here, so there is room for one.
    p.starts("column-hidden");
    assert_eq!(open(&p.w), one);
    p.starts("column-close");
    assert!(keys(&p.w).is_empty() && open(&p.w) == two);
    p.starts("tab-back");
    assert_eq!((keys(&p.w).len(), open(&p.w)), (2, one.into()));
    p.starts("tab-new");
    assert_eq!((keys(&p.w).len(), p.w.model.open.clone()), (3, None));
    p.starts("column-close");
    p.starts("column-close");
    assert!(keys(&p.w).is_empty());
    p.w.send(Event::Open(two.into()));
    p.w.send(Event::Beside(one.into()));
    p.starts("column-only");
    assert!(keys(&p.w).is_empty() && open(&p.w) == one);
}

/// What changes nothing in the Host, but is read from it.
fn looking(p: &mut Person, moe: &Moe, one: &str, two: &str) {
    p.starts("session-open");
    let sessions = p.w.lines();
    assert!(
        sessions.len() == 2 && sessions.iter().all(|k| k.starts_with("session:")),
        "{sessions:?}"
    );
    p.w.in_search(Key::Enter);
    let first = p.w.model.open.clone();
    assert!(first.is_some());
    p.starts("search");
    p.w.surface = None;
    p.did.insert("help");
    p.w.find_and_do("help");
    assert_eq!(p.w.surface, Some(Surface::Help));
    p.w.surface = None;
    p.starts("welcome");
    p.until("the engines", |w| {
        w.model.set.accounts.load.shown().is_some()
    });
    assert!(moe_ui::welcome::is_open(&p.w));
    p.w.begin();
    p.taken("welcome");
    assert!(!moe_ui::welcome::is_open(&p.w));
    p.starts("settings");
    p.until("the settings", |w| w.model.preferences().is_some());
    p.starts("devices");
    assert_eq!(p.w.settings.page, Some(moe_ui::settings::Page::Devices));
    p.w.settings(|s, _| moe_ui::settings::form::close(s));
    p.starts("sidebar");
    assert!(p.w.sidebar_hidden);
    p.starts("sidebar");

    p.w.send(Event::Open(one.into()));
    p.w.send(Event::Open(two.into()));
    p.starts("nav-back");
    assert_eq!(p.w.model.open.as_deref(), Some(one));
    p.starts("nav-forward");
    assert_eq!(p.w.model.open.as_deref(), Some(two));
    p.w.send(Event::Open(one.into()));
    let read = |w: &Bare| {
        let open = w.model.conversation();
        open.is_some_and(|(_, c)| c.load.shown().is_some())
    };
    p.until("the conversation", read);
    p.does("views");
    assert!(p.w.views.page && p.w.views.open.is_none());
    assert!(moe.times_sent(|c| matches!(c, Command::ListViews)) > 0);
    p.does("nav-back");
    assert!(!p.w.views.page);
    assert_eq!(p.w.model.open.as_deref(), Some(one));

    let pages = || moe.times_sent(|c| matches!(c, Command::GetTranscriptPage { .. }));
    let before = pages();
    p.starts("conversation-reload");
    assert_eq!(pages(), before + 1);
    p.until("the conversation again", read);
    // What is attached goes to the Host with its message (`common/composer.rs`).
    p.starts("attach");
    p.w.runtime().resolve_file_dialog_files(None).unwrap();
    p.w.at_end = false;
    p.starts("conversation-latest");
    p.starts("conversation-summary");
    p.until("the summary", |w| {
        let mut all = w.model.digests.values();
        all.any(|d| d.shown().is_some())
    });
    p.until("what it offers", |w| w.model.about.is_some());
    p.does("conversation-script");
    let old = |to: Option<&'static str>| {
        let key = one.to_string();
        let on = move |h: &mut Host| {
            let s = h.sessions.iter_mut().find(|s| s.key == key).unwrap();
            s.agent_from = to.map(Into::into);
            s.t.resume = to.map(Into::into);
            // The line that says it was made new is not of what is tried next.
            s.t.items.clear();
        };
        moe.actor.handle().test_call("old", on).unwrap();
    };
    let is_old = |w: &Bare| {
        let place = w.model.session(one).and_then(|s| s.place.as_ref());
        place.is_some_and(|p| p.agent_from.is_some())
    };
    old(Some("2026.12.305.0"));
    p.until("the agent of an older Moe", is_old);
    p.does("conversation-renew");
    p.until("the agent of this Moe", |w| !is_old(w));
    old(None);
    let contract = |to: Option<Contract>| {
        let key = one.to_string();
        let on = move |h: &mut Host| {
            let s = h.sessions.iter_mut().find(|s| s.key == key).unwrap();
            s.contract = to;
        };
        moe.actor.handle().test_call("contract", on).unwrap();
    };
    let files = |w: &Bare| {
        let place = w.model.session(one).and_then(|s| s.place.as_ref());
        place.and_then(|p| Some(p.contract.as_ref()?.files.clone()))
    };
    contract(Some(Contract::default()));
    p.until("a contract", |w| files(w) == Some(vec![]));
    p.starts("conversation-contract");
    p.w.name("docs, src/a.rs");
    p.w.yes();
    p.taken("the contract is changed");
    p.until("the new contract", |w| {
        files(w) == Some(vec!["docs".into(), "src/a.rs".into()])
    });
    contract(None);
    p.starts("conversation-github");
    p.until("the board on GitHub", |w| {
        w.model.github.load.shown().is_some()
    });
    p.w.surface = None;

    let told = |h: &mut Host| {
        let notice = Notification {
            title: "Aviso de exemplo".into(),
            body: None,
            color: Color::Amber,
            progress: Progress::None,
            sticky: true,
            buttons: vec![],
        };
        h.notices_shown(vec![(APP.into(), "um".into(), notice)]);
    };
    moe.actor.handle().test_call("notice", told).unwrap();
    p.starts("notices");
    p.until("the notices", |w| {
        w.model.told.load.shown().is_some_and(|n| n.len() == 1)
    });
    p.w.send(Event::Write(Command::DismissNotice {
        owner: APP.into(),
        id: "um".into(),
    }));
    p.taken("a notice is dismissed");
    assert!(moe.host(|h| !h.notices[0].open));
    p.w.surface = None;
}

/// What is done to the messages of a conversation, and to what the agent left in it. It ends as empty as it was.
fn talking(p: &mut Person, moe: &Moe, dir: &Path, one: &str) {
    let change = |f: Box<dyn FnOnce(&mut Session) + Send>| {
        let key = one.to_string();
        let on = move |h: &mut Host| {
            // The agent sleeps, so what is sent waits in the queue and no agent starts.
            let asleep = moe_core::sleep::key("claude", None);
            h.sleeps.put(&asleep, i64::MAX / 2);
            f(h.sessions.iter_mut().find(|s| s.key == key).unwrap());
        };
        moe.actor.handle().test_call("change", on).unwrap();
    };
    let items = || {
        let key = one.to_string();
        moe.host(move |h| {
            let s = h.sessions.iter().find(|s| s.key == key).unwrap();
            (s.t.items.len(), s.queued.len())
        })
    };
    let written = |w: &Bare| w.model.draft().unwrap().text.text.clone();
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        assert!(
            git.arg("-C")
                .arg(dir)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&["config", "user.name", "t"]);
    git(&["config", "user.email", "t@example.com"]);
    let file = dir.join("a.txt");
    std::fs::write(&file, "antes").unwrap();
    let run = a_run(dir, one);
    let picture = Img::new("image/svg+xml", DRAWING.to_vec());
    let (path, id) = (file.display().to_string(), run.id.clone());
    let fill = move |s: &mut Session| {
        s.t.push_user("primeiro pedido".into(), vec![]);
        s.t.artifacts.push(Artifact {
            id: "painel".into(),
            kind: "html".into(),
            title: "Painel".into(),
            content: "<p>oi</p>".into(),
            version: 1,
        });
        let given = FileRef {
            path,
            name: "a.txt".into(),
            size: 5,
            kind: FileKind::File,
            unreachable: false,
        };
        let mut tool = moe_ui::fixture::run(&id);
        tool.status = ToolStatus::Done;
        s.t.items.extend([
            Item::Chapter {
                title: "Começo".into(),
            },
            Item::Tool(tool),
            Item::Artifact {
                id: "painel".into(),
                version: 1,
                plan: None,
            },
            Item::Files {
                caption: String::new(),
                files: vec![given],
            },
        ]);
        s.t.push_user("segundo pedido".into(), vec![picture]);
    };
    change(Box::new(fill));
    let all = items().0;
    let second = all - 1;
    p.starts("conversation-reload");
    let here = move |w: &Bare| {
        let open = w.model.conversation().and_then(|(_, c)| c.load.shown());
        open.is_some_and(|c| c.items.len() == all)
    };
    p.until("the messages", here);

    p.starts("conversation-find");
    p.w.find_here("PEDIDO");
    p.until("what has the words", move |w| {
        let found = w.model.found.as_ref();
        found.is_some_and(|f| f.all().len() == 2 && f.all()[1] == second)
    });
    p.w.in_find(Key::Escape, Mods::default());
    p.starts("conversation-plan");
    assert_eq!(p.w.surface, Some(Surface::Plan));
    p.w.surface = None;
    for id in [
        "detail-thinking",
        "detail-verbose",
        "detail-scripts",
        "detail-normal",
    ] {
        p.starts(id);
    }

    a_run_ends(p, &run);
    p.does("artifact-open");
    panels(p, one);
    files(p, dir, &file);

    let watch = |h: &mut Host| {
        let of = h.sessions.iter().find(|s| s.title == "Um").unwrap().id;
        let pr = serde_json::json!({"repo": "o/r", "pr": 7});
        h.watch_pr(of, &pr).unwrap();
    };
    moe.actor.handle().test_call("watch", watch).unwrap();
    // It is read with the conversation.
    p.w.send(Event::Open(one.into()));
    p.starts("conversation-reload");
    p.until("the wait", |w| w.model.watches().len() == 1);
    p.does("watch-cancel");
    p.until("no wait", |w| w.model.watches().is_empty());

    p.does("message-edit");
    assert_eq!(written(&p.w), "segundo pedido");
    assert_eq!(items().0, all, "the conversation is as it was");
    p.w.write("");
    p.does("message-retry");
    assert_eq!(items().1, 1, "it waits for the agent that sleeps");
    change(Box::new(|s| s.queued.clear()));
    let before = moe.sessions().len();
    p.does("message-fork");
    let fork = p.w.model.open.clone().unwrap();
    assert!(fork != one && moe.sessions().len() == before + 1);
    // The list has it a moment after the answer does.
    let listed = fork.clone();
    p.until("the fork in the list", move |w| {
        w.model.session(&listed).is_some()
    });
    p.does("session-archive");
    let gone = move |h: &mut Host| h.sessions.retain(|s| s.key != fork);
    moe.actor.handle().test_call("gone", gone).unwrap();
    p.w.send(Event::Open(one.into()));
    p.until("the messages again", here);

    // No copy of the files was kept: it is said, and nothing goes back.
    p.starts("message-rewind");
    p.w.rewind(true);
    assert_eq!(p.refused("message-rewind"), Some(Reason::CheckpointMissing));
    assert_eq!(items().0, all);
    checkpoint::capture(dir, &checkpoint::ref_name(one, second)).unwrap();
    std::fs::write(&file, "depois").unwrap();
    p.starts("message-rewind");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "depois", "it asks");
    p.w.rewind(true);
    p.taken("message-rewind");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "antes");
    assert_eq!(
        (items().0, written(&p.w)),
        (second, "segundo pedido".into())
    );
    p.w.write("");
    let fewer = move |w: &Bare| {
        let open = w.model.conversation().and_then(|(_, c)| c.load.shown());
        open.is_some_and(|c| c.items.len() == second)
    };
    p.until("without the last message", fewer);
    std::fs::write(&file, "fica").unwrap();
    p.starts("message-rewind");
    p.w.rewind(false);
    p.taken("message-rewind, the conversation alone");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "fica");
    assert_eq!((items().0, written(&p.w)), (0, "primeiro pedido".into()));
    p.w.write("");
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir_all(dir.join(".moe")).unwrap();
}

const DRAWING: &[u8] =
    br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>"#;

/// A run of this session in the queue of the machine, which nothing runs.
fn a_run(dir: &Path, session: &str) -> Record {
    std::fs::create_dir_all(dir.join(".moe")).unwrap();
    let tasks = "[[task]]\nname = \"greet\"\ncmd = \"echo hi\"\nqueue = \"test\"\n";
    std::fs::write(dir.join(".moe/tasks.toml"), tasks).unwrap();
    let ask = run_task::Ask {
        name: "greet".into(),
        args: String::new(),
        cwd: dir.to_path_buf(),
        session: Some(session.into()),
        card: None,
        perm_mode: "default".into(),
        on: None,
    };
    let run = run_task::prepare(&ask, &[]).unwrap();
    run_task::write_record(&run).unwrap();
    run_task::adopt_from_disk(moe_db::now());
    run_task::status::refresh(moe_db::now(), false);
    std::fs::write(&run.log, "primeira\núltima linha\n").unwrap();
    run
}

fn a_run_ends(p: &mut Person, run: &Record) {
    let can = |id: &'static str| {
        let a = moe_ui::actions::find(id).unwrap();
        move |w: &Bare| a.blocked(w).is_none()
    };
    p.until("its run", can("run-output"));
    p.starts("run-output");
    let id = run.id.clone();
    p.until("the run in a tab of the terminal", move |w| {
        let tab = w.model.panes.tab();
        tab.is_some_and(|t| t.task.as_deref() == Some(id.as_str()))
    });
    p.starts("panel-tasks");
    p.w.log(&run.id);
    p.until("the end of the log", |w| {
        let log = w.model.output.as_ref().and_then(|(_, o)| o.load.shown());
        log.is_some_and(|o| o.text.contains("última linha"))
    });
    p.starts("panel-tasks");
    assert!(!run_task::cancel_path(run).exists());
    p.does("run-cancel");
    assert!(run_task::cancel_path(run).exists(), "the runner is told");
}

/// The disk is the one of the program, and nothing is opened: what would be is written down.
fn files(p: &mut Person, dir: &Path, file: &Path) {
    static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let opened = || OPENED.lock().unwrap().clone();
    let real = moe_app::disk(|path| {
        OPENED.lock().unwrap().push(path.to_path_buf());
        Ok(())
    });
    let down = folder("baixados", false);
    let to = down.clone();
    let does = real.does.clone();
    p.w.disk = Disk {
        downloads: Some(down.clone()),
        does: Arc::new(move |job| match job {
            // The folder of downloads is the one of the person: here it is one of the test.
            Job::Copy { root, files } => does(Job::Copy {
                root,
                files: files
                    .into_iter()
                    .map(|(path, at)| (path, moved(at, &to)))
                    .collect(),
            }),
            other => does(other),
        }),
    };
    p.starts("file-open");
    p.until("the file opened", |_| opened() == [file]);
    p.starts("file-save");
    p.w.picked(down.join("outro.txt").to_str());
    p.until("the file saved", |w| w.told("Arquivo salvo") == 1);
    assert_eq!(std::fs::read(down.join("outro.txt")).unwrap(), b"antes");
    p.starts("files-save");
    p.until("all of them saved", |_| down.join("a.txt").exists());

    p.starts("picture-open");
    let read = moe_ui::actions::find("picture-save").unwrap();
    p.until("the picture", |w| read.blocked(w).is_none());
    let clipboard = rune::clipboard::memory();
    p.w.runtime().use_clipboard(&clipboard);
    let copy = moe_ui::actions::find("picture-copy").unwrap();
    p.until("the picture decoded", |w| copy.blocked(w).is_none());
    p.starts("picture-copy");
    p.until("copied", |w| w.told("Imagem copiada") == 1);
    p.starts("picture-save");
    p.w.picked(down.join("imagem.svg").to_str());
    p.until("saved", |_| {
        std::fs::read(down.join("imagem.svg")).is_ok_and(|b| b == DRAWING)
    });
    p.starts("picture-app");
    p.until("the picture outside", |_| opened().len() == 2);
    p.w.surface = None;

    // What is not in the folder of the session is not opened, whatever the conversation says.
    let does = real.does;
    let outside = Job::Open {
        root: dir.to_path_buf(),
        path: down.join("outro.txt").display().to_string(),
    };
    assert!(does(outside).is_err());
    assert_eq!(opened().len(), 2);
    std::fs::remove_dir_all(down).unwrap();
}

fn moved(at: moe_ui::acts::To, down: &Path) -> moe_ui::acts::To {
    use moe_ui::acts::To;
    match at {
        To::Downloads(name) => To::At(down.join(name)),
        at => at,
    }
}

fn lists(p: &mut Person, moe: &Moe, project: &str, one: &str) {
    for (id, filter) in [
        ("filter-waiting", Filter::Waiting),
        ("filter-running", Filter::Running),
        ("filter-idle", Filter::Idle),
        ("filter-archived", Filter::Archived),
        ("filter-all", Filter::All),
    ] {
        p.starts(id);
        assert_eq!(p.w.model.filter, filter);
    }
    let asked = || moe.times_sent(|c| matches!(c, Command::ListSessions { .. }));
    let before = asked();
    p.starts("sessions-reload");
    assert_eq!(asked(), before + 1);

    let layout = || moe.host(|h| h.sidebar_layout.clone());
    let open = layout();
    p.on(&project_key(project));
    p.does("row-fold");
    assert_ne!(layout(), open);
    p.does("row-fold");
    let order = || {
        let all = moe.sessions().into_iter();
        all.map(|s| s.0).collect::<Vec<_>>()
    };
    let before = order();
    p.on(&session_key(one));
    // The first of the two goes down, and back.
    let (go, back) = if p.w.rows().last() == Some(&session_key(one)) {
        ("row-up", "row-down")
    } else {
        ("row-down", "row-up")
    };
    p.does(go);
    assert_ne!(order(), before);
    p.does(back);
    assert_eq!(order(), before);
}

/// The Host with no window takes no new conversation: the app that has the window starts it (`crates/moe/src/app/write.rs`). So what is proved
/// here is what is asked, and that the refusal is said.
fn starting(p: &mut Person, moe: &Moe, a: &str, b: &str) {
    let folder = || match moe.last_sent() {
        Command::NewSession { cwd, .. } => cwd,
        other => panic!("{other:?}"),
    };
    p.starts("session-new");
    assert_eq!(folder(), a, "where the open one is");
    p.refused("session-new");
    p.on(&project_key(b));
    p.w.key(Key::Command('n'), Mods::CMD);
    assert_eq!(folder(), b, "on a project's row it is in that project");
    p.refused("session-new on a project's row");
    assert_eq!(moe.sessions().len(), 2);
    p.w.at_row = None;
}

fn folders(p: &mut Person, moe: &Moe, one: &str) {
    let opens = |app: Option<&str>| Command::OpenFolder {
        session_id: one.into(),
        app: app.map(Into::into),
    };
    p.did.insert("folder-open");
    let mods = Mods {
        shift: true,
        ..Mods::CMD
    };
    p.w.key(Key::Command('o'), mods);
    assert_eq!(moe.last_sent(), opens(None));
    p.taken("folder-open");
    p.does("folder-files");
    assert_eq!(moe.last_sent(), opens(None));
    p.does("folder-terminal");
    assert_eq!(moe.last_sent(), opens(Some("Terminal")));
    for (id, app) in [
        ("folder-zed", "Zed"),
        ("folder-code", "Visual Studio Code"),
        ("folder-cursor", "Cursor"),
    ] {
        p.starts(id);
        assert_eq!(moe.last_sent(), opens(Some(app)));
        // Taken where it is installed.
        p.until(id, |w| w.model.pending.is_empty());
        let mut told = p.w.model.notices.iter();
        if told.any(|n| matches!(n.end, End::Refused(_))) {
            assert_eq!(p.refused(id), Some(Reason::AppMissing));
        }
    }
}

fn sessions(p: &mut Person, moe: &Moe, one: &str, two: &str) {
    p.starts("session-rename");
    p.w.title(Some("Outro nome"));
    p.taken("session-rename");
    let named = |s: &(String, String, bool, String)| s.0 == one && s.1 == "Outro nome";
    assert!(moe.sessions().iter().any(named));
    let clipboard = rune::clipboard::memory();
    p.w.runtime().use_clipboard(&clipboard);
    p.does("session-copy");
    p.w.turn();
    assert!(clipboard.text().is_some());

    let id = one.to_string();
    let work = move |h: &mut Host| {
        let s = h.sessions.iter_mut().find(|s| s.key == id);
        s.unwrap().running = true;
    };
    moe.actor.handle().test_call("work", work).unwrap();
    let key = one.to_string();
    p.until("at work", move |w| {
        w.model.session(&key).is_some_and(running)
    });
    p.does("session-stop");
    let id = one.to_string();
    let rest = move |h: &mut Host| {
        let s = h.sessions.iter_mut().find(|s| s.key == id);
        s.unwrap().running = false;
    };
    moe.actor.handle().test_call("rest", rest).unwrap();

    p.starts("session-select");
    assert_eq!(p.w.picked, [one]);
    p.starts("selection-clear");
    assert!(p.w.picked.is_empty());
    p.does("session-archive");
    assert!(moe.archived(one));
    p.does("undo");
    assert!(!moe.archived(one));
    p.does("session-archive");
    p.does("session-unarchive");
    assert!(!moe.archived(one));
    p.w.picked = vec![one.into(), two.into()];
    p.does("session-archive");
    assert!(moe.archived(one) && moe.archived(two));
    p.does("undo");
    assert!(!moe.archived(one) && !moe.archived(two));

    p.does("session-fork");
    assert_eq!(moe.sessions().len(), 3);
    p.w.send(Event::Open(two.into()));
    p.starts("session-delete");
    assert_eq!(moe.sessions().len(), 3, "it asks first");
    p.w.yes();
    p.taken("session-delete");
    assert!(moe.sessions().iter().all(|s| s.0 != two));
    p.w.send(Event::Open(one.into()));
    p.does("session-orchestrator");
    let leads = |s: &(String, String, bool, String)| s.0 == one && s.3 == "coordinator";
    assert!(moe.sessions().iter().any(leads));
}

fn projects(p: &mut Person, moe: &Moe, project: &str) {
    let leader = || {
        let project = PathBuf::from(project);
        moe.host(move |h| h.coordinator(&project))
    };
    p.on(&project_key(project));
    p.until("its orchestrator", |w| {
        let stop = moe_ui::actions::find("project-stop").unwrap();
        stop.blocked(w).is_none()
    });
    p.does("project-stop");
    assert_eq!(leader(), None);
    let stopped = |w: &Bare| {
        let stop = moe_ui::actions::find("project-stop").unwrap();
        stop.blocked(w).is_some()
    };
    p.until("no orchestrator", stopped);
    p.does("project-orchestrator");
    assert!(leader().is_some());
    let leads = |s: &&SessionInfo| s.place.as_ref().is_some_and(|p| p.role == "coordinator");
    let other = p.w.model.listed().iter().find(|s| !leads(s)).unwrap();
    let other = other.session_id.clone();
    p.w.send(Event::Open(other.clone()));
    p.on(&project_key(project));
    p.starts("project-beside");
    assert_eq!(p.w.model.columns.all.len(), 2);
    assert_ne!(p.w.model.open, Some(other));
    p.w.send(Event::OnlyColumn);

    p.starts("project-migrate");
    assert_eq!(p.w.surface, Some(Surface::Migrate));
    p.w.migrates(MigrateScope::Orchestrator, "codex", None);
    p.w.yes();
    p.taken("project-migrate");
    p.until("the other engine", |_| {
        let id = leader();
        moe.host(move |h| {
            id.and_then(|id| h.session(id))
                .is_some_and(|s| s.agent == AgentKind::Codex)
        })
    });

    p.starts("project-branch");
    let known = |w: &Bare| {
        let mut all = w.model.branches.values();
        all.any(|b| b.load.shown().is_some())
    };
    p.until("the branches", known);
    p.w.switch("outra");
    p.taken("project-branch");
    let head = std::fs::read_to_string(Path::new(project).join(".git/HEAD")).unwrap();
    assert!(head.contains("outra"), "{head}");

    let mine = Path::new(project).join("aviso.txt");
    std::fs::write(&mine, "um\n").unwrap();
    p.w.open_source(project, "aviso.txt");
    p.until("the file", |w| w.code.text.text == "um\n");
    p.w.write_source("um\ndois\n");
    // Somebody else writes at the other end of it: both are saved.
    std::fs::write(&mine, "zero\num\n").unwrap();
    p.starts("code-save");
    let saved = |_: &Bare| std::fs::read_to_string(&mine).is_ok_and(|t| t == "zero\num\ndois\n");
    p.until("the file on the disk", saved);
    p.until("nothing left to save", |w| w.unsaved.is_empty());
    std::fs::remove_file(&mine).unwrap();
    p.w.files = Default::default();
    p.w.send(Event::Focus(None));

    p.starts("project-edit");
    p.w.name("Vitrine");
    p.w.code("VIT");
    p.w.yes();
    p.taken("project-edit");
    let project = project.to_string();
    p.until("the new name and code", move |w| {
        let of = w.model.grouped().unwrap();
        of.names.get(&project).is_some_and(|n| n == "Vitrine")
            && of.codes.get(&project).is_some_and(|c| c == "VIT")
    });

    for (id, name) in [("project-new", "novo"), ("project-add", "mais")] {
        let dir = folder(name, false);
        p.starts(id);
        p.w.picked(dir.to_str());
        p.taken(id);
        let is_new = id == "project-new";
        let there = moe.host(move |h| (h.projects.contains(&dir), h.coordinator(&dir).is_some()));
        assert_eq!(there, (true, is_new), "{id}");
    }
}

fn groups(p: &mut Person, moe: &Moe, a: &str, b: &str) {
    for name in ["Loja", "Casa"] {
        p.starts("group-new");
        p.w.name(name);
        p.w.yes();
        p.taken("group-new");
    }
    assert_eq!(moe.groups(), ["Loja", "Casa"]);
    p.on("section-0");
    p.starts("group-rename");
    p.w.name("Estudo");
    p.w.yes();
    p.taken("group-rename");
    p.on("section-0");
    p.does("group-down");
    assert_eq!(moe.groups(), ["Casa", "Estudo"]);
    p.on("section-1");
    p.does("group-up");
    assert_eq!(moe.groups(), ["Estudo", "Casa"]);
    p.on(&project_key(a));
    p.starts("project-move");
    p.w.put(Slot::Group(0));
    p.taken("project-move");
    let inside = moe.host(|h| h.sidebar_layout.groups[0].projects.clone());
    assert_eq!(inside, [a]);
    p.on("section-0");
    p.does("group-delete");
    assert_eq!(moe.groups(), ["Casa"]);
    p.on(&project_key(b));
    p.starts("project-remove");
    p.w.yes();
    p.taken("project-remove");
    let b = PathBuf::from(b);
    assert!(moe.host(move |h| !h.projects.contains(&b)));
}

/// A card in the first lane of this project, with its report on file: nothing is left to compute before it starts.
fn a_card(dir: &Path, title: &str, report: &Report) -> i64 {
    let new = NewCard {
        project: dir.display().to_string(),
        title: title.into(),
        spec: "O que se pede".into(),
        ..NewCard::default()
    };
    let id = store::with("test: add card", move |db| db.add_card(&new)).unwrap();
    reported(id, report);
    id
}

/// The report is of the card's words: new words ask for a new one.
fn reported(id: i64, report: &Report) {
    let json = serde_json::to_string(report).unwrap();
    let put = move |db: &mut moe_db::Db| {
        let rev = orchestra::consequences::spec_key(&db.card(id)?);
        db.set_consequences(id, "spec", &rev, &json)
    };
    store::with("test: report", put).unwrap();
}

fn stored(id: i64) -> Card {
    store::flush();
    store::with("test: card", move |db| db.card(id)).unwrap()
}

/// Its log. The Host answers a write before the line about it is there.
fn logged(id: i64) -> Vec<moe_db::CardEvent> {
    store::flush();
    store::with("test: log", move |db| db.events(id)).unwrap()
}

/// The card is as told on the screen.
#[track_caller]
fn seen(p: &mut Person, moe: &Moe, id: i64, what: &str, so: impl Fn(&cards::Card) -> bool) {
    moe.board();
    p.until(what, |w| w.model.card_of(id).is_some_and(&so));
}

/// The board of a project whose base is the branch it is on. What starts has no agent to run: the card, its branch and its session are what
/// is looked at.
fn boards(p: &mut Person, moe: &Moe, dir: &Path) {
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        assert!(
            git.arg("-C")
                .arg(dir)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    std::fs::create_dir_all(dir.join(".moe")).unwrap();
    let rules = "gates = \"true\"\nmin_free_gb = 0\n";
    std::fs::write(dir.join(".moe/worktree.toml"), rules).unwrap();
    std::fs::create_dir_all(dir.join("docs/adr")).unwrap();
    let adr = "# O carrinho\n\nStatus: accepted\n\n## Decision\n\nNo servidor.\n";
    std::fs::write(dir.join("docs/adr/0001-o-carrinho.md"), adr).unwrap();
    git(&["config", "commit.gpgsign", "false"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "rules"]);
    orchestra::set_base_branch(dir, "outra");
    orchestra::queue::set_queue_enabled(dir, true);

    sheets(p, dir);
    let calm = Report::default();
    let grave = Report {
        irreversible: true,
        ..Report::default()
    };
    let one = a_card(dir, "Primeiro", &calm);
    let last = a_card(dir, "Segundo", &calm);
    let waits = a_card(dir, "Terceiro", &grave);
    let project = dir.display().to_string();
    p.w.surface = None;
    // What goes on in it, in a tab of its own: the real Host tells what was delivered.
    p.w.send(Event::Focus(Some(project.clone())));
    p.starts("overview");
    assert_eq!(p.w.files.shelf, Some(Shelf::Overview));
    p.until("what was delivered", |w| {
        w.model.sheets.diary(&project).is_some_and(|d| d.load.shown().is_some())
    });
    let diaries = moe.times_sent(|c| matches!(c, Command::GetDiary { .. }));
    assert_eq!(diaries, 1);
    p.starts("column-close");
    p.w.surface = None;
    p.on(&project_key(&project));
    p.starts("board-open");
    assert_eq!(p.w.model.board.as_deref(), Some(project.as_str()));
    p.w.at_row = None;
    seen(p, moe, waits, "the cards", |_| true);
    p.starts("board-details");
    assert!(p.w.board.details);
    p.starts("board-paused");
    assert!(moe_ui::board::is_folded(&p.w, Lane::Paused));

    p.w.board.at = Some(one);
    p.starts("card-open");
    assert_eq!(p.w.surface, Some(Surface::Card(one)));
    p.until("the whole card", |w| {
        let open = w.model.card.as_ref();
        open.is_some_and(|c| c.full.shown().is_some() && c.log.shown().is_some())
    });
    p.w.leave_card();
    p.starts("card-decide");
    assert_eq!(p.w.surface, Some(Surface::Card(one)));
    p.w.board.decision.replace_text("Sem biblioteca nova");
    p.w.decide();
    p.taken("card-decide");
    // What the person writes on an issue is a comment, and no decision (MOE-1590).
    store::flush();
    let said = store::with("test: comments", move |db| db.comments(one)).unwrap();
    let mine = |c: &moe_db::comment::Comment| c.who == "person" && c.text == "Sem biblioteca nova";
    assert!(said.iter().any(mine), "{said:?}");
    assert!(logged(one).iter().all(|e| e.kind != "decision"));
    p.does("card-urgent");
    assert!(stored(one).urgent);
    p.starts("card-edit");
    p.until("what the card says", |w| {
        !w.board.edit.title.text.is_empty()
    });
    p.w.board.edit.title.replace_text("Outro título");
    p.w.yes();
    p.taken("card-edit");
    assert_eq!(stored(one).title, "Outro título");
    reported(one, &calm);
    p.w.leave_card();
    p.w.turn();

    p.w.board.at = Some(last);
    p.starts("card-move");
    assert_eq!(p.w.surface, Some(Surface::Card(last)));
    p.w.go(Lane::Paused);
    p.taken("card-move");
    assert_eq!(stored(last).lane, "paused");
    p.w.go(Lane::Inbox);
    p.taken("back in the first lane");
    p.w.leave_card();
    p.w.turn();
    p.w.board.at = Some(last);
    p.does("card-last");
    seen(p, moe, last, "the end of the line", |c| {
        c.queue_place == Some(3)
    });
    p.does("card-next");
    seen(p, moe, last, "the next one", |c| c.queue_place == Some(1));

    let issue = move |db: &mut moe_db::Db| db.set_github_seen(last, Some(7), "{}");
    store::with("test: issue", issue).unwrap();
    seen(p, moe, last, "its issue", |c| c.issue == Some(7));
    let public = stored(last).public_spec;
    p.does("card-public");
    assert_ne!(stored(last).public_spec, public);

    bundles(p, moe, dir);
    steps(p, moe, dir);
    designs(p, moe, last);

    p.w.board.at = Some(waits);
    p.starts("card-accept");
    p.w.yes();
    p.taken("card-accept");
    let ends = logged(waits);
    assert!(ends.len() > 1, "it is in its log: {ends:?}");

    p.w.board.at = Some(one);
    p.does("card-start");
    seen(p, moe, one, "a worker", |c| c.worker.is_some());
    p.w.board.at = Some(one);
    // With one place in the project, taken, the other card waits for its limit, and one press leads there.
    p.w.limit(None, 1);
    p.taken("one place");
    p.w.board.at = Some(last);
    let held = moe_ui::actions::find("card-limit").unwrap();
    p.until("what holds it", |w| held.blocked(w).is_none());
    p.starts("card-limit");
    assert_eq!(p.w.board.settings, Some(moe_ui::board::Section::Work));
    p.starts("board-queue");
    p.w.limit(None, 3);
    p.taken("three places");
    p.w.board.at = Some(one);
    let can = moe_ui::actions::find("card-session").unwrap();
    p.until("its session", |w| can.blocked(w).is_none());
    p.starts("card-session");
    assert_eq!(p.w.model.open, stored(one).session_key);
    p.w.send(Event::Board(project.clone()));
    p.w.board.at = Some(one);
    p.starts("card-beside");
    assert_eq!(p.w.model.open, stored(one).session_key);
    p.w.send(Event::OnlyColumn);
    p.w.send(Event::Board(project.clone()));
    p.w.board.at = Some(one);
    p.starts("card-stop");
    assert_eq!(p.w.surface, Some(Surface::CardStop));
    p.w.yes();
    p.taken("card-stop");
    let stopped = stored(one);
    assert_eq!(
        (stopped.lane.as_str(), stopped.session_key),
        ("inbox", None)
    );

    // Its branch is there, so it can be checked.
    let ask = move |db: &mut moe_db::Db| db.move_card(one, "needs_you", None, None);
    store::with("test: asks", ask).unwrap();
    seen(p, moe, one, "it asks", |c| {
        c.lane == Lane::NeedsYou && c.branch.is_some()
    });
    p.w.board.at = Some(one);
    p.does("card-retry");
    let log = logged(one);
    assert!(log.iter().any(|e| e.text.contains("validating")), "{log:?}");

    git(&["checkout", "-qb", "feat"]);
    std::fs::write(dir.join("novo.txt"), "novo").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "novo"]);
    git(&["checkout", "-q", "outra"]);
    let ready = is_ready(p, moe, dir);
    p.w.board.at = Some(ready);
    p.starts("card-integrate");
    p.w.yes();
    p.taken("card-integrate");
    let there = dir.join("novo.txt");
    p.until("the branch on the base", |_| there.is_file());

    // Nothing is refused while a card goes in.
    p.until("it went in", |_| stored(ready).lane == "done");
    reviews(p, moe, one);

    p.w.leave_card();
    p.until("its orchestrator", |w| {
        let ask = moe_ui::actions::find("board-ask").unwrap();
        ask.blocked(w).is_none()
    });
    p.w.board.ask.replace_text("Um filtro por preço");
    p.does("board-ask");
    let words = |c: &Command| matches!(c, Command::Send { message, .. } if message == "Um filtro por preço");
    assert_eq!(moe.times_sent(words), 1);
    p.does("board-orchestrator");
    assert!(p.w.model.open.is_some() && p.w.model.board.is_none());
}

/// The page of an issue in parts, and what the person says about a review that waits for them.
fn reviews(p: &mut Person, moe: &Moe, id: i64) {
    let asks = move || {
        let ask = move |db: &mut moe_db::Db| db.move_card(id, "needs_you", None, None);
        store::with("test: asks", ask).unwrap();
    };
    asks();
    let round = move |db: &mut moe_db::Db| db.open_round(id, "c1", "t1", "", &[]);
    store::with("test: round", round).unwrap();
    // A comment nobody closed is what the person can take the issue over.
    let open = moe_db::comment::Comment {
        card_id: id,
        who: "reviewer".into(),
        text: "O mínimo é sobre os produtos".into(),
        state: moe_db::comment::SAID.into(),
        mark: "open".into(),
        ..Default::default()
    };
    store::with("test: comment", move |db| db.add_comment(&open)).unwrap();
    p.w.board.at = Some(id);
    // They are on from the start: off and on again.
    p.does("issue-parts");
    p.does("issue-parts");
    let open = |p: &mut Person, action: &str| {
        let lane = |c: &cards::Card| c.lane == Lane::NeedsYou;
        seen(p, moe, id, "it waits for the person", lane);
        p.w.board.at = Some(id);
        p.starts("card-open");
        let action = moe_ui::actions::find(action).unwrap();
        p.until("its review", |w| action.blocked(w).is_none());
    };

    open(p, "card-approve");
    p.starts("card-approve");
    p.w.yes();
    p.taken("card-approve");
    assert_eq!(stored(id).lane, "ready");
    p.w.leave_card();

    // The review gave it to the person: what they ask is a round of it.
    let given = move |db: &mut moe_db::Db| {
        db.open_round(id, "c2", "t2", "", &[])?;
        db.end_round(id, "person")
    };
    store::with("test: given to the person", given).unwrap();
    asks();
    open(p, "card-ask-change");
    p.starts("card-ask-change");
    p.w.pr.note.replace_text("O mínimo é sobre os produtos");
    p.w.ask_change();
    p.taken("card-ask-change");
    assert_eq!(stored(id).lane, "building");
    let rounds = store::with("test: rounds", move |db| db.rounds(id)).unwrap();
    assert_eq!(rounds.last().map(|r| r.outcome.as_str()), Some("changes"));
    p.w.leave_card();

    asks();
    open(p, "card-refuse");
    p.starts("card-refuse");
    p.w.pr.why.replace_text("O caminho é outro");
    p.w.yes();
    p.taken("card-refuse");
    assert_eq!(stored(id).lane, "inbox");
}

/// The sheets of the board, with no card in it, so that nothing starts by itself.
fn sheets(p: &mut Person, dir: &Path) {
    let project = dir.display().to_string();
    p.w.send(Event::Board(project));
    let settings = |w: &Bare| w.model.settings.shown().cloned();
    p.until("the settings", |w| settings(w).is_some());

    p.starts("board-queue");
    p.until("the machines", |w| !w.model.machines().is_empty());
    let was = settings(&p.w).unwrap();
    p.w.limit(None, 7);
    p.w.limit(Some("local"), 9);
    p.taken("board-queue");
    p.until("the limits", |w| {
        settings(w).unwrap().worker_limit == 7
            && w.model.sheets.machines.shown().unwrap()[0].limit == 9
    });
    assert_eq!(orchestra::wip_limit(dir), 7);
    // What the Host says when it is asked again, not what the screen shows meanwhile.
    let of = |w: &Bare| match &w.model.settings.load {
        Load::Ready(b) => Some((b.queue, b.autopilot, b.gate, b.fsd)),
        _ => None,
    };
    let council = moe_ui::actions::find("board-council").unwrap();
    assert!(council.blocked(&p.w).is_some(), "the Autopilot is off");
    p.until("the settings again", |w| of(w).is_some());
    let first = of(&p.w);
    for id in ["board-queue-toggle", "board-gate"] {
        p.does(id);
        p.until(id, |w| of(w).is_some_and(|b| Some(b) != first));
        p.does(id);
        p.until(id, |w| of(w) == first);
    }
    p.does("board-autopilot-toggle");
    p.until("the Autopilot", |w| of(w).is_some_and(|b| b.1));
    p.does("board-council");
    p.until("the council", |w| of(w).is_some_and(|b| b.3));
    p.does("board-autopilot-toggle");
    p.until("no council either", |w| of(w) == first);
    p.does("board-autopilot-toggle");
    p.until("the council again", |w| of(w).is_some_and(|b| b.1 && b.3));
    p.does("board-council");
    p.does("board-autopilot-toggle");
    p.until("as it was", |w| of(w) == first);
    p.starts("board-team");
    p.until("the engines", |w| w.model.sheets.engines.shown().is_some());
    p.w.pick("worker", Some("codex"));
    p.w.pick(moe_ui::sheets::COUNCIL[0], Some("claude"));
    p.taken("board-team");
    p.until("the team", |w| {
        let now = settings(w).unwrap();
        now.team
            .get("worker")
            .is_some_and(|t| t.agent.as_deref() == Some("codex"))
    });
    p.w.pick("worker", None);
    p.w.pick(moe_ui::sheets::COUNCIL[0], None);
    p.w.limit(None, was.worker_limit);
    p.w.limit(Some("local"), 0);
    p.taken("as it was");

    p.starts("board-base");
    let branches = |w: &Bare| {
        let mut all = w.model.branches.values();
        all.find_map(|b| b.load.shown().cloned())
    };
    p.until("the branches", |w| branches(w).is_some());
    let all = branches(&p.w).unwrap().branches;
    let other = all.into_iter().find(|b| b != "outra").unwrap();
    for to in [other.as_str(), "outra"] {
        p.w.base(to);
        p.taken("board-base");
        p.until("the base", |w| {
            settings(w).unwrap().base.as_deref() == Some(to)
        });
    }

    p.starts("board-rules");
    p.until("the rules", |w| w.sheets.rules.text.text.contains("gates"));
    let rules = p.w.sheets.rules.text.text.clone();
    p.w.sheets.rules.text = rune::TextEdit::new("gates = ");
    p.w.yes();
    assert_eq!(p.refused("rules in pieces"), Some(Reason::RulesInvalid));
    assert_eq!(p.w.board.settings, Some(moe_ui::board::Section::Rules));
    let new = format!("{rules}# mais\n");
    p.w.sheets.rules.text = rune::TextEdit::new(&new);
    p.w.yes();
    p.taken("board-rules");
    assert_eq!(p.w.surface, None);
    let file = std::fs::read_to_string(dir.join(".moe/worktree.toml")).unwrap();
    assert_eq!(file, new);

    p.starts("board-watch");
    p.w.sheets.watch.url.replace_text("isto não é um PR");
    p.w.yes();
    assert_eq!(
        p.refused("no pull request"),
        Some(Reason::PullRequestInvalid)
    );
    p.w.sheets.watch.url.replace_text("exemplo/proj-a#7");
    p.w.yes();
    p.taken("board-watch");
    let watched = |w: &Bare| w.model.sheets.watchers.shown().cloned().unwrap_or_default();
    p.until("the pull request", |w| watched(w).len() == 1);
    let id = watched(&p.w).remove(0).id;
    let (id, paused) = (id.clone(), Command::PauseWatcher { id, paused: true });
    p.w.send(Event::Write(paused));
    p.taken("a pause");
    p.until("it rests", |w| watched(w)[0].state == "paused");
    p.w.send(Event::Write(Command::RemoveWatcher { id }));
    p.taken("no more of it");
    p.until("none", |w| watched(w).is_empty());

    p.starts("board-decisions");
    p.until("the decisions", |w| {
        w.model.sheets.council.shown().is_some()
    });
    // What the project decided is one of its files.
    let of = p.w.model.board.clone().unwrap();
    p.w.send(Event::Again(Read::Files(of.clone(), None)));
    let adr = |w: &Bare| {
        let all = w.model.sheets.files.shown()?;
        all.files
            .iter()
            .find(|f| f.starts_with("docs/adr/"))
            .cloned()
    };
    p.until("the files", |w| adr(w).is_some());
    let path = adr(&p.w).unwrap();
    p.w.send(Event::Again(Read::Source(of, None, path)));
    p.until("one of them, whole", |w| {
        let file = w.model.sheets.file.as_ref();
        file.is_some_and(|f| f.1.shown().is_some_and(|t| t.text.contains("No servidor")))
    });
    let decision = Command::CouncilOverturn { decision: 99 };
    p.w.send(Event::Write(decision));
    assert_eq!(p.refused("no such one"), Some(Reason::DecisionNotFound));
    p.starts("board-decisions");
    p.w.surface = None;
    p.w.turn();
}

/// Two cards are put together, a third joins and leaves.
fn bundles(p: &mut Person, moe: &Moe, dir: &Path) {
    let calm = Report::default();
    let [a, b, c] = ["Um", "Outro", "Mais um"].map(|t| a_card(dir, t, &calm));
    seen(p, moe, c, "the new cards", |_| true);
    p.w.board.at = Some(a);
    p.starts("card-pick");
    p.w.board.at = Some(b);
    p.does("card-bundle");
    let pack = stored(a).pack_id.unwrap();
    assert_eq!(stored(b).pack_id, Some(pack));
    seen(p, moe, pack, "the bundle", |c| c.bundle);
    p.w.board.at = Some(c);
    p.w.act("card-pick");
    p.w.board.at = Some(pack);
    p.does("card-join");
    seen(p, moe, c, "in the bundle", |c| c.pack_id == Some(pack));
    p.w.board.at = Some(c);
    p.does("card-take-out");
    assert_eq!(stored(c).pack_id, None);
    seen(p, moe, c, "out of it", |c| c.pack_id.is_none());
    // A member goes nowhere alone, and the Host says so.
    p.w.drop_on_lane(a, Lane::Ready);
    assert_eq!(
        p.refused("a member on another lane"),
        Some(Reason::CardInBundle)
    );
    seen(p, moe, a, "where it was", |c| c.lane == Lane::Inbox);
    p.w.drop_on_card(c, pack);
    p.taken("a card on the bundle");
    assert_eq!(stored(c).pack_id, Some(pack));
    p.w.drop_on_card(c, pack);
    assert_eq!(p.refused("the same again"), Some(Reason::BundleRefused));
    seen(p, moe, c, "still in it", |c| c.pack_id == Some(pack));
}

/// The steps of a plan that waits change places, and one leaves it and comes back.
fn steps(p: &mut Person, moe: &Moe, dir: &Path) {
    let calm = Report::default();
    let [whole, a, b] = ["Plano", "Passo um", "Passo dois"].map(|t| a_card(dir, t, &calm));
    let draft = move |db: &mut moe_db::Db| {
        db.draft_card(whole, None)?;
        db.draft_card(a, Some(whole))?;
        db.draft_card(b, Some(whole))
    };
    store::with("test: drafts", draft).unwrap();
    seen(p, moe, b, "the steps", |c| c.part_of == Some(whole));
    let held = || {
        store::flush();
        store::with("test: steps", move |db| db.parts_of(whole)).unwrap()
    };
    // Its page has a tab of its own, and the board is in the other.
    p.w.board.at = Some(b);
    p.starts("card-tab");
    assert_eq!(moe_ui::board::page(&p.w), Some(b));
    p.starts("column-close");
    assert_eq!(moe_ui::board::page(&p.w), None);
    p.w.board.at = Some(b);
    p.does("card-step-up");
    assert_eq!(held(), [b, a]);
    p.w.board.at = Some(b);
    p.does("card-step-down");
    assert_eq!(held(), [a, b]);
    p.w.board.at = Some(a);
    p.does("card-step-out");
    assert_eq!((held(), stored(a).draft), (vec![b], true));
    seen(p, moe, a, "on its own", |c| c.part_of.is_none());
    p.does("undo");
    assert_eq!(held(), [a, b]);
}

/// Each of these panes opens beside the conversation and hears from the Host. The others, and where a pane can go, are in `common/panels.rs`.
fn panels(p: &mut Person, one: &str) {
    p.starts("panel-artifact");
    let made = moe_ui::artifacts::shown(&p.w).map(|(_, a)| a.title.clone());
    assert_eq!(made.as_deref(), Some("Painel"));
    let answered = |w: &Bare, ask: &Ask| {
        let slot = w.model.beside.get(ask);
        slot.is_some_and(|f| f.load.shown().is_some() || f.load.error().is_some())
    };
    let known = |w: &Bare, ask: &Ask| w.model.beside.answer(ask).is_some();
    p.starts("panel-manager");
    p.until("what the computer does", |w| known(w, &Ask::Use));
    p.starts("panel-side");
    let side = Ask::Side(one.into());
    p.until("the chat beside", |w| known(w, &side));
    p.starts("panel-plugin");
    let plugins = Ask::Plugins(one.into());
    p.until("the plugins", |w| known(w, &plugins));
    // There may be no program of designs here: then it says why.
    p.starts("panel-design");
    p.until("the design, or why not", |w| {
        let of = moe_ui::design::project(w).unwrap_or_default();
        answered(w, &Ask::Design(of, None))
    });
}

/// There may be no program of designs here: the frames are read or the reason is said, and one is linked by its number.
fn designs(p: &mut Person, moe: &Moe, card: i64) {
    p.w.board.at = Some(card);
    p.starts("card-design");
    assert_eq!(p.w.surface, Some(Surface::CardDesign));
    p.until("the frames, or why not", |w| {
        let asked = w.model.frames.as_ref();
        asked.is_some_and(|(_, f)| f.load.shown().is_some() || f.load.error().is_some())
    });
    p.w.link("loja", 12);
    p.taken("card-design");
    seen(p, moe, card, "its frame", |c| c.frames.len() == 1);
    p.w.board.at = Some(card);
    p.starts("card-compare");
    assert_eq!(p.w.surface, Some(Surface::Frame));
    p.w.surface = None;
    p.w.board.at = Some(card);
    p.does("card-design-seen");
}

/// A card that is ready on the branch `feat`, with what it changes already read.
fn is_ready(p: &mut Person, moe: &Moe, dir: &Path) -> i64 {
    let report = Report {
        sensitive: Some(false),
        ..Report::default()
    };
    let id = a_card(dir, "Pronto", &report);
    let rev = DiffRevision::for_branches(dir, "outra", "feat").unwrap();
    let (key, json) = (rev.key(), serde_json::to_string(&report).unwrap());
    let put = move |db: &mut moe_db::Db| {
        // The Host looks at the board by itself too: a ready card with no branch there has nothing to read, and that answer, when it was
        // late, took away what is put below (MOE-1625).
        db.lease(id, "nobody", Some("feat"), None, Duration::from_secs(60))?;
        db.release(id)?;
        db.move_card(id, "ready", None, None)?;
        db.set_consequences(id, "diff", &key, &json)
    };
    store::with("test: ready", put).unwrap();
    moe.board();
    let card = stored(id);
    let hub = moe.hub.clone();
    let tell = move |h: &mut Host| {
        h.put_card_in_cache(&card);
        h.consequences.resolved.insert(id, rev);
        hub.card_changed(h.card_view(&card, &Shown::Lean));
    };
    moe.actor.handle().test_call("ready", tell).unwrap();
    p.until("it is ready", |w| {
        w.model.card_of(id).is_some_and(|c| c.lane == Lane::Ready)
    });
    id
}

#[test]
fn the_agents_have_the_names_the_host_gives_them() {
    for agent in AgentKind::ALL {
        assert_eq!(moe_ui::talk::agent_name(agent.code()), agent.name());
    }
}
