//! Card #1124: every stage 2 command of the Rune app (sessions, projects, notices) through a real client of the hub, once done and once
//! refused with its reason. `window` is the Host inside the app, the other the daemon's: both answer through the same path. Who may send
//! which command is the daemon's policy (`moe-daemon/tests/it/writes_634.rs`).

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::notice::{APP, Button, Color, Notification, Progress};
use moe_core::{Item, Level};
use moe_host::actor::HostActor;
use moe_host::agent_event::UiEffect;
use moe_host::host::Host;
use moe_host::hub::{Client as _, Hub, InProcess};
use moe_host::session::Session;
use moe_proto::{BranchesReply, Command, ErrorCode, Event, LayoutOp, NoticesReply, ProjectsReply, ProtoError, Reason, Reply, Slot};

pub(super) struct Rig {
    pub(super) actor: HostActor,
    pub(super) client: InProcess,
    pub(super) done: Arc<Mutex<moe_host::work::Done>>,
    pub(super) dir: moe_tmp::TempPath,
}

fn chat(id: u64, key: &str, cwd: &Path) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, cwd.to_path_buf(), Level::Off);
    s.key = key.into();
    s.title = format!("Title {key}");
    s.role = "chat".into();
    s.transcript_loaded = true;
    s.t.items.push(Item::User { text: "hello".into(), images: vec![], files: vec![], at: 1, system: None });
    s.t.items.push(Item::Agent { text: "hi there".into(), images: vec![] });
    s
}

fn next(host: &Host) -> u64 {
    host.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Two chats in the listed project `<dir>/proj-a`.
pub(super) fn rig(name: &str, window: bool) -> Rig {
    let dir = moe_tmp::TempPath::new(name, "");
    let _ = std::fs::remove_dir_all(&dir);
    let a = dir.join("proj-a");
    std::fs::create_dir_all(&a).unwrap();
    let mut host = Host::new();
    host.headless = !window;
    host.sessions = vec![chat(next(&host), &format!("{name}-1"), &a), chat(next(&host), &format!("{name}-2"), &a)].into();
    host.projects = vec![a];
    let done = host.done.clone();
    let actor = HostActor::start(host);
    let (hub, shell) = (Hub::default(), Arc::new(Mutex::new(Vec::new())));
    let (hub2, h) = (hub.clone(), actor.handle());
    h.set_hook(move |host| if window { host.serve_hub(&hub2, &shell) } else { host.serve_hub_headless(&hub2, &shell) });
    hub.set_waker(move || h.wake());
    let client = hub.connect_in_process();
    Rig { actor, client, done, dir }
}

impl Rig {
    pub(super) fn ask(&mut self, cmd: Command) -> Result<Reply, ProtoError> {
        let id = self.client.send(cmd);
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            for e in self.client.poll() {
                match e.event {
                    Event::Reply { id: i, reply } if i == id => return Ok(reply),
                    Event::Error { id: Some(i), error } if i == id => return Err(error),
                    _ => {}
                }
            }
            // A stored conversation that was read is put in, as the window and the daemon do.
            let loaded = std::mem::take(&mut self.done.lock().unwrap().loaded);
            for l in loaded {
                self.host(move |h| drop(h.apply_loaded(l.transcripts)));
            }
            assert!(Instant::now() < end, "no answer for {id}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(super) fn ok(&mut self, cmd: Command) {
        assert_eq!(self.ask(cmd), Ok(Reply::Ack));
    }

    pub(super) fn refused(&mut self, cmd: Command, code: ErrorCode, reason: Reason) {
        let e = self.ask(cmd.clone()).expect_err(cmd.kind());
        assert_eq!((e.code, e.reason), (code, Some(reason)), "{}: {e}", cmd.kind());
    }

    pub(crate) fn started(&mut self, cmd: Command) -> String {
        match self.ask(cmd) {
            Ok(Reply::SessionStarted(s)) => s.session_id,
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn host<R: Send + 'static>(&self, f: impl FnOnce(&mut Host) -> R + Send + 'static) -> R {
        self.actor.handle().test_call("test", f).unwrap()
    }

    fn projects(&mut self) -> ProjectsReply {
        match self.ask(Command::ListProjects) {
            Ok(Reply::Projects(p)) => p,
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn path(&self, name: &str) -> String {
        // Piece by piece: Windows keeps a `/` it is given, and what is listed has none.
        self.dir.join(name.split('/').collect::<std::path::PathBuf>()).display().to_string()
    }

    fn effects(&self) -> Vec<UiEffect> {
        std::mem::take(&mut self.done.lock().unwrap().ui_effects)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn s(x: &str) -> String {
    x.to_string()
}

#[test]
fn a_project_has_a_code_that_can_be_edited_and_is_never_shared() {
    let mut r = rig("1123-code", false);
    let (a, b) = (r.path("1123-a/lanterna"), r.path("1123-b/lanterna"));
    for p in [&a, &b] {
        std::fs::create_dir_all(p).unwrap();
        r.ok(Command::AddProject { path: p.clone() });
    }
    let codes = r.projects().codes;
    assert_ne!(codes[&a], codes[&b], "two folders of the same name: {codes:?}");
    let edit = |code: &str| Command::EditProject { project: a.clone(), name: None, icon: None, code: Some(s(code)) };
    r.refused(edit(&codes[&b].to_lowercase()), ErrorCode::Conflict, Reason::CodeTaken);
    r.refused(edit("Z3"), ErrorCode::BadRequest, Reason::CodeInvalid);
    assert_eq!(r.projects().codes[&a], codes[&a], "a refusal changes nothing");
    r.ok(edit("zedx"));
    assert_eq!(r.projects().codes[&a], "ZEDX");
}

#[test]
fn rename_export_and_fork_a_session() {
    for window in [true, false] {
        let name = if window { "1124-ren-w" } else { "1124-ren-d" };
        let mut r = rig(name, window);
        let key = format!("{name}-1");
        r.ok(Command::RenameSession { session_id: key.clone(), title: s("  Parser fix ") });
        let k = key.clone();
        assert_eq!(r.host(move |h| h.sessions.iter().find(|s| s.key == k).map(|s| (s.title.clone(), s.title_locked))), Some((s("Parser fix"), true)));
        r.refused(Command::RenameSession { session_id: key.clone(), title: s("  ") }, ErrorCode::BadRequest, Reason::EmptyName);
        r.refused(Command::RenameSession { session_id: s("nobody"), title: s("x") }, ErrorCode::NotFound, Reason::SessionNotFound);

        let Ok(Reply::Markdown(m)) = r.ask(Command::ExportSession { session_id: key.clone() }) else { panic!("export") };
        assert_eq!(m.markdown, "# Parser fix\n\n**You:** hello\n\nhi there\n\n");
        r.refused(Command::ExportSession { session_id: s("nobody") }, ErrorCode::NotFound, Reason::SessionNotFound);

        let fork = r.started(Command::ForkSession { session_id: key.clone() });
        assert_ne!(fork, key);
        assert_eq!(r.host(move |h| h.sessions.iter().find(|s| s.key == fork).map(|s| (s.title.clone(), s.t.items.len(), s.fork_context))), Some((s("Parser fix (fork)"), 2, true)));
        r.refused(Command::ForkSession { session_id: s("nobody") }, ErrorCode::NotFound, Reason::SessionNotFound);
    }
}

/// MOE-1552: what the + of a project starts is called by a person's name, and what it is about comes after it.
#[test]
fn a_new_conversation_has_a_name_of_its_own_and_then_what_it_is_about() {
    use moe_core::persona::{named, parts};
    let mut r = rig("1552-name", false);
    // The Moe of a person, whose window is only a client.
    r.host(|h| h.headless = false);
    let cwd = r.path("proj-a");
    let new = |title: Option<&str>, prompt: Option<&str>| Command::NewSession { title: title.map(s), prompt: prompt.map(s), agent: None, cwd: cwd.clone(), model: None, effort: None, perm_mode: None };
    let title = |r: &Rig, key: &str| {
        let key = key.to_string();
        r.host(move |h| h.sessions.iter().find(|s| s.key == key).map(|s| s.display_title().to_string())).unwrap()
    };
    let one = r.started(new(None, None));
    let name = title(&r, &one);
    assert_eq!(named(&name), Some(name.as_str()));
    // Its first message, and then what its engine calls it.
    let say = |r: &Rig, key: &str, text: &'static str| {
        let key = key.to_string();
        r.host(move |h| {
            let id = h.sessions.iter().find(|s| s.key == key).unwrap().id;
            h.build_prompt(id, text.into(), vec![], vec![], None, text.into()).is_some()
        })
    };
    assert!(say(&r, &one, "oi\ntudo bem?") && say(&r, &one, "outra coisa"));
    assert_eq!(title(&r, &one), format!("{name} · oi"));
    let key = one.clone();
    r.host(move |h| h.sessions.iter_mut().find(|s| s.key == key).unwrap().is_about("Saudação"));
    assert_eq!(title(&r, &one), format!("{name} · Saudação"));

    // No two have the same one, a copy neither, and a title somebody gave is the title.
    let two = r.started(new(None, Some("conte os arquivos")));
    let copy = r.started(Command::ForkSession { session_id: one.clone() });
    let (two, copy) = (title(&r, &two), title(&r, &copy));
    assert_eq!((parts(&two).1, parts(&copy).1), ("conte os arquivos", "Saudação (fork)"));
    assert!(named(&two).is_some() && named(&copy).is_some());
    let mut all = vec![name.as_str(), parts(&two).0, parts(&copy).0];
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 3, "{all:?}");
    let given = r.started(new(Some("Login"), None));
    assert_eq!(title(&r, &given), "Login");

    // The person's own name for it stays, whatever is said after.
    r.ok(Command::RenameSession { session_id: one.clone(), title: format!("{name} · Meu") });
    let key = one.clone();
    r.host(move |h| h.sessions.iter_mut().find(|s| s.key == key).unwrap().is_about("Outro"));
    assert_eq!(title(&r, &one), format!("{name} · Meu"));
}

#[test]
fn delete_is_all_or_nothing_and_takes_full_keys_only() {
    let mut r = rig("1124-del", false);
    let keys = |r: &Rig| r.host(|h| h.sessions.iter().map(|s| s.key.clone()).collect::<Vec<_>>());
    r.refused(Command::DeleteSessions { session_ids: vec![] }, ErrorCode::BadRequest, Reason::NothingSelected);
    r.refused(Command::DeleteSessions { session_ids: vec![s("1124-del-1"), s("nobody")] }, ErrorCode::NotFound, Reason::SessionNotFound);
    r.refused(Command::DeleteSessions { session_ids: vec![s("Title 1124-del-1")] }, ErrorCode::NotFound, Reason::SessionNotFound);
    assert_eq!(keys(&r), ["1124-del-1", "1124-del-2"]);
    r.ok(Command::DeleteSessions { session_ids: vec![s("1124-del-1"), s("1124-del-2")] });
    assert_eq!(keys(&r), Vec::<String>::new());
}

#[test]
fn a_session_moves_before_another_and_its_folder_opens() {
    let mut r = rig("1124-mov", false);
    r.ok(Command::MoveSession { session_id: s("1124-mov-2"), before: s("1124-mov-1") });
    assert_eq!(r.host(|h| h.sessions.iter().map(|s| s.key.clone()).collect::<Vec<_>>()), ["1124-mov-2", "1124-mov-1"]);
    r.ok(Command::MoveSession { session_id: s("1124-mov-2"), before: s("") });
    assert_eq!(r.host(|h| h.sessions.iter().map(|s| s.key.clone()).collect::<Vec<_>>()), ["1124-mov-1", "1124-mov-2"], "no session named: the end");
    r.refused(Command::MoveSession { session_id: s("1124-mov-2"), before: s("nobody") }, ErrorCode::NotFound, Reason::SessionNotFound);

    // Test builds check everything and open nothing.
    r.ok(Command::OpenFolder { session_id: s("1124-mov-1"), app: None });
    r.ok(Command::OpenFolder { session_id: s("1124-mov-1"), app: Some(s("Terminal")) });
    r.refused(Command::OpenFolder { session_id: s("1124-mov-1"), app: Some(s("/bin/sh")) }, ErrorCode::NotFound, Reason::AppMissing);
    r.refused(Command::OpenFolder { session_id: s("nobody"), app: None }, ErrorCode::NotFound, Reason::SessionNotFound);
    std::fs::remove_dir_all(r.dir.join("proj-a")).unwrap();
    r.refused(Command::OpenFolder { session_id: s("1124-mov-1"), app: None }, ErrorCode::NotFound, Reason::FolderMissing);
}

#[test]
fn a_chat_becomes_the_orchestrator_and_replaces_one_only_when_told() {
    let mut r = rig("1124-pro", false);
    let promote = |k: &str, replace| Command::PromoteOrchestrator { session_id: s(k), replace };
    let state = |r: &Rig| r.host(|h| h.sessions.iter().map(|s| (s.key.clone(), s.role.clone(), s.archived)).collect::<Vec<_>>());
    r.ok(promote("1124-pro-1", false));
    r.refused(promote("1124-pro-1", false), ErrorCode::Conflict, Reason::NotAChat);
    r.refused(promote("1124-pro-2", false), ErrorCode::Conflict, Reason::OrchestratorExists);
    assert_eq!(state(&r)[1], (s("1124-pro-2"), s("chat"), false), "a refusal changes nothing");
    r.ok(promote("1124-pro-2", true));
    assert_eq!(state(&r), [(s("1124-pro-1"), s("coordinator"), true), (s("1124-pro-2"), s("coordinator"), false)]);
    let worktree = moe_host::settings::data_dir().join("worktrees/demo/card-1");
    r.host(move |h| h.sessions.push(chat(next(h), "1124-pro-wt", &worktree)));
    r.refused(promote("1124-pro-wt", false), ErrorCode::Conflict, Reason::WorkerWorktree);
}

#[test]
fn a_project_is_added_edited_and_removed_and_the_settings_keep_it() {
    let mut r = rig("1124-prj", true);
    let (a, b) = (r.path("proj-a"), r.path("proj-b"));
    std::fs::create_dir_all(&b).unwrap();
    r.ok(Command::AddProject { path: b.clone() });
    assert!(matches!(r.effects().as_slice(), [UiEffect::ProjectAdded(p)] if *p == Path::new(&b)), "the window looks for its icon and worktrees");
    r.ok(Command::AddProject { path: b.clone() });
    assert_eq!(r.projects().projects, [a.clone(), b.clone()], "a known project is done, not listed twice");
    r.refused(Command::AddProject { path: r.path("missing") }, ErrorCode::NotFound, Reason::FolderMissing);
    r.refused(Command::AddProject { path: s(".") }, ErrorCode::NotFound, Reason::FolderMissing);
    let worktree = moe_host::settings::data_dir().join("worktrees/1124-prj");
    std::fs::create_dir_all(&worktree).unwrap();
    r.refused(Command::AddProject { path: worktree.display().to_string() }, ErrorCode::Conflict, Reason::WorkerWorktree);
    r.refused(Command::NewProject { path: worktree.display().to_string() }, ErrorCode::Conflict, Reason::WorkerWorktree);

    let icon = r.path("icon.png");
    std::fs::write(&icon, "png").unwrap();
    let edit = |project: &str, name: Option<&str>, icon: Option<&str>| Command::EditProject { project: s(project), name: name.map(s), icon: icon.map(s), code: None };
    r.ok(edit(&b, Some("Demo"), Some(&icon)));
    r.refused(edit(&b, Some("Other"), Some("/nonexistent/1124.png")), ErrorCode::NotFound, Reason::IconMissing);
    r.refused(edit("/nonexistent/1124", Some("x"), None), ErrorCode::NotFound, Reason::ProjectNotFound);
    assert_eq!(r.projects().names.get(&b).map(String::as_str), Some("Demo"), "a refused edit changed nothing");
    let b2 = b.clone();
    assert_eq!(r.host(move |h| h.custom_icons.get(&b2).cloned()), Some(icon));
    moe_host::store::flush();
    // The setting is one row for the whole test process, so only what this test put there is read.
    let saved = moe_host::store::read("test: app", |db| db.setting("app")).flatten().unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&saved).unwrap()["projects"].is_array());
    r.ok(edit(&b, Some(""), Some("")));
    assert!(r.projects().names.is_empty());

    r.ok(Command::RemoveProject { project: b.clone() });
    assert_eq!(r.projects().projects, [a]);
    r.refused(Command::RemoveProject { project: b }, ErrorCode::NotFound, Reason::ProjectNotFound);
}

#[test]
fn a_project_opens_with_its_one_orchestrator() {
    let mut r = rig("1124-orc", false);
    let (a, b) = (r.path("proj-a"), r.path("proj-b"));
    std::fs::create_dir_all(&b).unwrap();
    let boss = r.started(Command::StartOrchestrator { project: a.clone() });
    assert_eq!(r.started(Command::StartOrchestrator { project: a }), boss, "the one it has");
    r.refused(Command::StartOrchestrator { project: b.clone() }, ErrorCode::NotFound, Reason::ProjectNotFound);
    let new = r.started(Command::NewProject { path: b.clone() });
    assert_eq!(r.started(Command::NewProject { path: b.clone() }), new);
    assert!(r.projects().projects.contains(&b));
    assert_eq!(r.host(move |h| h.sessions.iter().find(|s| s.key == new).map(|s| (s.role.clone(), s.title.clone()))).map(|x| x.0), Some(s("coordinator")));
    r.refused(Command::NewProject { path: r.path("missing") }, ErrorCode::NotFound, Reason::FolderMissing);
}

#[test]
fn branches_are_listed_and_switched_and_git_may_refuse() {
    let mut r = rig("1124-git", false);
    let a = r.path("proj-a");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").arg("-C").arg(&a).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    let file = Path::new(&a).join("f");
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(&file, "one").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "one"]);
    git(&["switch", "-qc", "fix/parser"]);
    std::fs::write(&file, "two").unwrap();
    git(&["commit", "-qam", "two"]);

    let list = |r: &mut Rig| match r.ask(Command::ListBranches { project: r.path("proj-a") }) {
        Ok(Reply::Branches(BranchesReply { current, mut branches })) => {
            branches.sort();
            (current, branches)
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(list(&mut r), (Some(s("fix/parser")), vec![s("fix/parser"), s("main")]));
    let switch = |project: &str, branch: &str| Command::SwitchBranch { project: s(project), branch: s(branch) };
    r.ok(switch(&a, "main"));
    assert_eq!(list(&mut r).0, Some(s("main")));
    r.refused(switch(&a, "nope"), ErrorCode::NotFound, Reason::BranchNotFound);
    r.refused(switch(&a, "--detach"), ErrorCode::NotFound, Reason::BranchNotFound);
    std::fs::write(&file, "mine, not committed").unwrap();
    r.refused(switch(&a, "fix/parser"), ErrorCode::Conflict, Reason::GitRefused);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine, not committed");
    r.refused(switch("/nonexistent/1124", "main"), ErrorCode::NotFound, Reason::ProjectNotFound);
    r.refused(Command::ListBranches { project: s("/nonexistent/1124") }, ErrorCode::NotFound, Reason::ProjectNotFound);
}

#[test]
fn the_sidebar_groups_are_edited_with_a_reason_for_each_refusal() {
    let mut r = rig("1124-lay", false);
    let a = r.path("proj-a");
    let edit = |edit| Command::EditSidebar { edit };
    r.ok(edit(LayoutOp::CreateGroup(s("Team"))));
    r.ok(edit(LayoutOp::CreateGroup(s("Home"))));
    r.ok(edit(LayoutOp::MoveProject { project: a.clone(), to: Slot::Group(0), before: None }));
    r.ok(edit(LayoutOp::RenameGroup(0, s("Work"))));
    r.ok(edit(LayoutOp::RenameGroup(0, s("Work"))));
    r.ok(edit(LayoutOp::MoveGroup(0, 1)));
    r.ok(edit(LayoutOp::ToggleFold(Slot::Group(1))));
    let layout = r.projects().layout.unwrap();
    assert_eq!(layout.groups.iter().map(|g| (g.name.as_str(), g.projects.len(), g.folded)).collect::<Vec<_>>(), [("Home", 0, false), ("Work", 1, true)]);

    r.refused(edit(LayoutOp::CreateGroup(s(" "))), ErrorCode::BadRequest, Reason::EmptyName);
    r.refused(edit(LayoutOp::CreateGroup(s("work"))), ErrorCode::Conflict, Reason::NameTaken);
    r.refused(edit(LayoutOp::RenameGroup(0, s("WORK"))), ErrorCode::Conflict, Reason::NameTaken);
    r.refused(edit(LayoutOp::DeleteGroup(9)), ErrorCode::NotFound, Reason::GroupNotFound);
    r.refused(edit(LayoutOp::MoveProject { project: a, to: Slot::Group(9), before: None }), ErrorCode::NotFound, Reason::GroupNotFound);
    r.refused(edit(LayoutOp::SetOpened(s("/nonexistent/1124"), true)), ErrorCode::NotFound, Reason::ProjectNotFound);
    assert_eq!(r.projects().layout, Some(layout), "refusals changed nothing");
    r.ok(edit(LayoutOp::DeleteGroup(1)));
}

/// Card #1101: what the sidebar needs of a session comes with it, a change of it is told, and what the agents read does not grow.
#[test]
fn a_client_learns_where_a_session_goes_in_its_lists_and_an_agent_does_not() {
    let mut r = rig("1101-place", false);
    let all = Command::ListSessions { all: Some(true), status: None, project: None, session_id: None };
    let places = |r: &mut Rig| match r.ask(all.clone()) {
        Ok(Reply::Sessions(l)) => l.sessions.into_iter().map(|i| i.place.unwrap()).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    r.client.follow_sessions();
    let seen = places(&mut r);
    assert!(seen.iter().all(|p| p.role == "chat" && p.card.is_none() && !p.archived && !p.waiting && !p.in_chats), "{seen:?}");
    r.client.poll();
    r.host(|h| h.sessions[0].archived = true);
    let end = Instant::now() + Duration::from_secs(30);
    let told = loop {
        let told = r.client.poll().into_iter().find_map(|e| match e.event {
            Event::SessionUpserted { session } if session.place.as_ref().is_some_and(|p| p.archived) => Some(session.session_id),
            _ => None,
        });
        if let Some(told) = told {
            break told;
        }
        assert!(Instant::now() < end, "archiving was not told");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(told, "1101-place-1");
    let text = r.host(|h| h.session_json(&h.sessions[1], None).to_string());
    assert!(!text.contains("place\":"), "{text}");
}

#[test]
fn a_project_moves_among_the_ones_nobody_ordered() {
    let mut r = rig("1101-order", false);
    let paths: Vec<String> = ["proj-a", "proj-b", "proj-c"].iter().map(|p| r.path(p)).collect();
    let listed = paths.iter().map(Into::into).collect();
    r.host(move |h| h.projects = listed);
    r.ok(Command::EditSidebar { edit: LayoutOp::MoveProject { project: paths[2].clone(), to: Slot::Ungrouped, before: Some(paths[1].clone()) } });
    let reply = r.projects();
    let shown: Vec<String> = reply.layout.unwrap().sections(&reply.projects).into_iter().flat_map(|s| s.projects).collect();
    assert_eq!(shown, [paths[0].clone(), paths[2].clone(), paths[1].clone()]);
}

fn note(title: &str, action: Option<&str>) -> Notification {
    Notification { title: s(title), body: None, color: Color::Accent, progress: Progress::None, sticky: true, buttons: action.map(|a| Button { label: s("Go"), action: s(a) }).into_iter().collect() }
}

#[test]
fn notices_are_listed_dismissed_and_acted_on_once() {
    let mut r = rig("1124-not", true);
    let show = |r: &Rig, v: Vec<(String, String, Notification)>| r.host(move |h| h.notices_shown(v));
    let list = |r: &mut Rig| match r.ask(Command::ListNotices) {
        Ok(Reply::Notices(NoticesReply { notices })) => notices.into_iter().map(|n| (n.id, n.open)).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let (a, b) = ((s(APP), s("a"), note("A", Some("autopilot-postpone"))), (s(APP), s("b"), note("B", None)));
    show(&r, vec![a.clone(), b.clone()]);
    assert_eq!(list(&mut r), [(s("b"), true), (s("a"), true)]);

    let (dismiss, act) = (|id: &str| Command::DismissNotice { owner: s(APP), id: s(id) }, |id: &str, action: &str| Command::ActNotice { owner: s(APP), id: s(id), action: s(action) });
    r.ok(dismiss("b"));
    r.refused(dismiss("b"), ErrorCode::NotFound, Reason::NoticeGone);
    r.refused(act("a", "migrate:claude:codex"), ErrorCode::NotFound, Reason::NoticeGone);
    r.ok(act("a", "autopilot-postpone"));
    r.refused(act("a", "autopilot-postpone"), ErrorCode::NotFound, Reason::NoticeGone);
    assert!(matches!(r.effects().as_slice(), [UiEffect::DismissNotice { id: d, .. }, UiEffect::ActNotice { id, action }] if d == "b" && id == "a" && action == "autopilot-postpone"));
    assert_eq!(list(&mut r), [(s("b"), false), (s("a"), false)], "what passed is still listed");

    // The same notice raised again is a new one; a hundred that came and went leave the last fifty.
    show(&r, vec![a]);
    assert_eq!(list(&mut r)[0], (s("a"), true));
    r.host(|h| (0..100).for_each(|i| h.notices_shown(vec![(s("scm"), format!("n{i}"), note("n", None))])));
    assert_eq!(list(&mut r).len(), 50);

    // With no window nobody can do what the app's button does.
    let mut d = rig("1124-not-d", false);
    show(&d, vec![(s(APP), s("a"), note("A", Some("autopilot-postpone")))]);
    d.refused(act("a", "autopilot-postpone"), ErrorCode::NotAvailable, Reason::NeedsWindow);
}
