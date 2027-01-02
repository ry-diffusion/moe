//! Card MOE-1224: every command of the settings through a real client of the hub, once done and once refused with its reason. The rig is
//! stage 2's; the database and the user's folder are the tests' own. Who may send which command is the daemon's policy
//! (`moe-daemon/tests/it/writes_634.rs`).

use moe_host::agent_event::UiEffect;
use moe_host::hub::Client as _;
use moe_host::settings::{Settings, home_dir};
use moe_proto::{AccountEdit, Accounts, BotEdit, BotView, Command, ErrorCode, Event, PermRule, Preference, Preferences, Reason, Reply, RuleFileText, SecretText, Verdict};

use crate::stage2_1124::{Rig, rig, s};

const BAD: ErrorCode = ErrorCode::BadRequest;

fn prefs(r: &mut Rig) -> Preferences {
    match r.ask(Command::GetPreferences) {
        Ok(Reply::Preferences(p)) => p,
        other => panic!("{other:?}"),
    }
}

fn accounts(r: &mut Rig) -> Accounts {
    match r.ask(Command::ListAccounts) {
        Ok(Reply::Accounts(a)) => a,
        other => panic!("{other:?}"),
    }
}

fn file(r: &mut Rig, path: &str) -> RuleFileText {
    match r.ask(Command::GetRuleFile { path: s(path) }) {
        Ok(Reply::RuleFile(f)) => f,
        other => panic!("{other:?}"),
    }
}

fn set(preference: Preference) -> Command {
    Command::SetPreference { preference }
}

/// Every setting, with a value that is not the one the app starts with.
fn changes(project: &str) -> Vec<Preference> {
    vec![
        Preference::Language(s("pt-BR")),
        Preference::Appearance(s("dark")),
        Preference::ChatStyle(s("antigravity")),
        Preference::GroupColumn(true),
        Preference::KeepAwake(s("off")),
        Preference::Thinking(true),
        Preference::ThinkingDisplay(s("omitted")),
        Preference::TasksFull(true),
        Preference::ProgressInHeader(false),
        Preference::OrchestratorLevel(s("ultra")),
        Preference::AutoArchive(false),
        Preference::Notifications(false),
        Preference::DefaultAgent(s("codex")),
        Preference::RoleAgent { role: s("worker"), agent: Some(s("claude")) },
        Preference::RoleModel { role: s("worker"), model: Some(s("some-model")) },
        Preference::LimitMode(s("migrate")),
        Preference::Signature { project: None, mode: Some(s("custom")) },
        Preference::Signature { project: Some(s(project)), mode: Some(s("none")) },
        Preference::SignatureCommit(s("Signed-off")),
        Preference::SignaturePr(s("Made with care")),
        Preference::RunTask(false),
        Preference::ScriptOnly(true),
        Preference::AutoContinue(true),
        Preference::IoWarning(true),
        Preference::BatchNotices { project: s(project), on: false },
        Preference::NoticeMinutes(7),
        Preference::PushAddress(Some(SecretText(s("https://ntfy.example.com/a-topic")))),
        Preference::HeavySlots(3),
        Preference::GateSlots(2),
        Preference::BuildCores(5),
        Preference::MoveConversations(true),
    ]
}

#[test]
fn every_setting_is_read_and_written_in_the_window_and_in_the_daemon() {
    for window in [true, false] {
        let mut r = rig(&format!("1224-set-{window}"), window);
        let project = r.path("proj-a");
        assert!(moe_host::moving::on(), "on until somebody turns it off");
        for p in changes(&project) {
            r.ok(set(p));
        }
        let p = prefs(&mut r);
        let texts = [&p.language, &p.appearance, &p.chat_style, &p.keep_awake, &p.thinking_display, &p.orchestrator_level, &p.default_agent, &p.limit_mode, &p.signature, &p.signature_commit, &p.signature_pr].map(String::as_str);
        assert_eq!(texts, ["pt-BR", "dark", "antigravity", "off", "omitted", "ultra", "codex", "migrate", "custom", "Signed-off", "Made with care"]);
        assert_eq!([p.group_column, p.thinking, p.tasks_full, p.auto_continue, p.io_warning, p.push, p.script_only], [true; 7]);
        assert_eq!([p.progress_in_header, p.auto_archive, p.notifications, p.run_task], [false; 4]);
        let worker = &p.roles["worker"];
        assert_eq!((worker.agent.as_deref(), worker.model.as_deref()), (Some("claude"), Some("some-model")));
        assert_eq!((p.project_signatures[&project].as_str(), &p.unbatched_projects, p.notice_minutes), ("none", &vec![project.clone()], 7));
        use moe_host::{jobserver, orchestra, store};
        assert_eq!((orchestra::heavy::heavy_slots(), orchestra::gates::gate_slots(), store::setting(jobserver::TOKENS_KEY).as_deref()), (3, 2, Some("5")));
        assert!(moe_host::moving::on());
        r.ok(set(Preference::MoveConversations(false)));
        assert!(!moe_host::moving::on());
        r.ok(set(Preference::MoveConversations(true)));
        // The window hears of what it keeps in memory.
        let told = std::mem::take(&mut r.done.lock().unwrap().ui_effects).into_iter().filter(|e| matches!(e, UiEffect::Preference(_))).count();
        assert!(!window || told >= 14, "{told}");
        // Back to following the global one.
        r.ok(set(Preference::Signature { project: Some(project.clone()), mode: None }));
        r.ok(set(Preference::BatchNotices { project: project.clone(), on: true }));
        r.ok(set(Preference::RoleAgent { role: s("worker"), agent: None }));
        r.ok(set(Preference::PushAddress(None)));
        let p = prefs(&mut r);
        assert!(p.project_signatures.is_empty() && p.unbatched_projects.is_empty() && !p.push && p.roles["worker"].agent.is_none(), "{p:?}");
    }
}

/// MOE-1610: who shows the switch of the moves, or a conversation that may go, is told that it changed.
#[test]
fn the_switch_of_the_moves_is_told_to_every_window() {
    let mut r = rig("1610-switch", true);
    r.client.follow_sessions();
    let id = r.client.send(set(Preference::MoveConversations(true)));
    let (mut done, mut told) = (false, false);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !(done && told) {
        for e in r.client.poll() {
            done |= matches!(e.event, Event::Reply { id: i, reply: Reply::Ack } if i == id);
            told |= matches!(e.event, Event::MovesChanged);
        }
        assert!(std::time::Instant::now() < end, "done {done}, told {told}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// MOE-1553: an agent asks for a grade, and the person says which engine and model it is, and which takes over near the end of that plan.
#[test]
fn a_grade_is_the_engine_the_person_chose_and_the_spare_one_near_the_end_of_its_plan() {
    use moe_acp::AgentKind::{self, Agy, Claude, Codex};
    use moe_host::limits::{LimitWindow, PlanLimits};
    let mut r = rig("1553-grade", false);
    let choose = |spare, agent: Option<&str>, model: Option<&str>| set(Preference::Grade { grade: s("normal"), spare, agent: agent.map(s), model: model.map(s) });
    let runs = |r: &Rig, asked: &'static str, asks| r.host(move |h| h.grade(Some(asked), asks).map(|g| {
        let why = g.why();
        (g.agent, g.model, why)
    }));
    let on = |agent: AgentKind, model: Option<&str>| Some((agent, model.map(s), None));
    // From 0 to 1 of the five hours of each.
    let used = |r: &Rig, all: Vec<(AgentKind, f32)>| {
        r.host(move |h| {
            for (agent, utilization) in all {
                let five_hour = Some(LimitWindow { utilization, resets_at: Some(moe_db::now() + 600), status: None });
                h.profile_limits.insert((agent, None), PlanLimits { five_hour, ..PlanLimits::default() });
            }
        });
    };
    used(&r, vec![(Claude, 0.9), (Codex, 0.1), (Agy, 0.1)]);
    assert_eq!((runs(&r, "normal", Claude), runs(&r, " Normal ", Codex)), (on(Claude, Some("sonnet")), on(Codex, None)), "nobody chose, so there is no spare");
    assert_eq!((runs(&r, "sonnet", Claude), runs(&r, "extreme", Claude)), (None, on(Claude, Some("claude-fable-5-2"))));

    // What one runs on says its grade back, for one that works for another.
    let reads = |r: &Rig, role: &'static str, agent, model: Option<&'static str>| {
        r.host(move |h| {
            let mut s = moe_host::session::Session::new(77, agent, "/tmp".into(), moe_core::Level::Off);
            (s.role, s.model) = (role.into(), model.map(Into::into));
            h.sessions.push(s);
            let place = h.session_data(77).unwrap().place.unwrap();
            h.sessions.pop();
            place.grade
        })
    };
    assert_eq!((reads(&r, "worker", Claude, Some("opus")), reads(&r, "worker", Claude, Some("odd"))), (Some(s("hard")), None));
    assert_eq!(reads(&r, "chat", Claude, Some("opus")), None, "the person chose it by its name");

    r.ok(choose(false, Some("codex"), None));
    assert_eq!((reads(&r, "worker", Codex, None), reads(&r, "worker", Claude, Some("sonnet"))), (Some(s("normal")), Some(s("normal"))), "the spare one too");
    used(&r, vec![(Claude, 0.2), (Codex, 0.8)]);
    assert_eq!(runs(&r, "normal", Claude), on(Codex, None));
    used(&r, vec![(Codex, 0.83)]);
    assert_eq!(runs(&r, "normal", Claude), Some((Claude, Some(s("sonnet")), Some(s("Codex is at 83% of its plan")))));
    // The spare one has less left: the first goes on.
    used(&r, vec![(Claude, 0.9)]);
    assert_eq!(runs(&r, "normal", Claude), on(Codex, None));
    r.ok(choose(true, Some("agy"), Some("gemini-flash")));
    let (agent, model, _) = runs(&r, "normal", Claude).unwrap();
    assert_eq!((agent, model.as_deref()), (Agy, Some("gemini-flash")));
    // Its window began again.
    r.host(|h| h.profile_limits.get_mut(&(Codex, None)).unwrap().five_hour.as_mut().unwrap().resets_at = Some(moe_db::now() - 1));
    assert_eq!(runs(&r, "normal", Claude), on(Codex, None));

    let p = prefs(&mut r);
    assert_eq!((p.roles["normal"].agent.as_deref(), p.roles["normal-spare"].model.as_deref(), p.roles["hard"].agent.as_deref()), (Some("codex"), Some("gemini-flash"), None));
    r.refused(choose(false, None, Some("m")), BAD, Reason::ModelNeedsEngine);
    r.refused(choose(false, Some("nobody"), None), BAD, Reason::EngineUnknown);
    r.refused(set(Preference::Grade { grade: s("most"), spare: false, agent: None, model: None }), BAD, Reason::RoleUnknown);
    r.ok(choose(false, None, None));
    r.ok(choose(true, None, None));
    assert_eq!(prefs(&mut r).roles["normal-spare"], moe_proto::TeamPick::default());
}

/// MOE-1550: a window begins by how to begin where nobody chose an engine or added a project, and until the person goes on from it.
#[test]
fn only_a_moe_nobody_used_is_shown_how_to_begin() {
    let mut r = rig("1550-welcome", false);
    assert!(!prefs(&mut r).welcome, "it has a project");
    r.host(|h| h.projects.clear());
    assert!(prefs(&mut r).welcome);
    r.ok(set(Preference::Welcomed(true)));
    assert!(!prefs(&mut r).welcome);
    r.ok(set(Preference::Welcomed(false)));
    assert!(prefs(&mut r).welcome, "asked for again");
}

#[test]
fn a_conversation_keeps_the_tools_it_began_with() {
    use moe_host::script_only::{keep, of};
    let mut r = rig("1466-script", false);
    assert!(prefs(&mut r).script_only && of("nova", true), "on until somebody turns it off");
    assert!(!of("antiga", false), "one from before it");
    keep("nova", true);
    r.ok(set(Preference::ScriptOnly(false)));
    assert!(of("nova", false) && !of("outra", true));
    r.ok(set(Preference::ScriptOnly(true)));
    assert!(!of("antiga", false) && of("outra", true));
}

#[test]
fn a_value_a_setting_does_not_take_is_refused_and_nothing_is_written() {
    let mut r = rig("1224-bad", false);
    let before = prefs(&mut r);
    let bad = [
        Preference::Language(s("xx")),
        Preference::Appearance(s("pink")),
        Preference::ChatStyle(s("")),
        Preference::KeepAwake(s("sometimes")),
        Preference::ThinkingDisplay(s("all")),
        Preference::OrchestratorLevel(s("most")),
        Preference::LimitMode(s("stop")),
        Preference::Signature { project: None, mode: None },
        Preference::Signature { project: None, mode: Some(s("follow")) },
    ];
    for p in bad {
        r.refused(set(p), BAD, Reason::ValueInvalid);
    }
    let role = |role: &str, agent: &str| Preference::RoleAgent { role: s(role), agent: Some(s(agent)) };
    for bad in ["ntfy.example.com/t", "https://ntfy.example.com", "http://ntfy.example.com/t"] {
        r.refused(set(Preference::PushAddress(Some(SecretText(s(bad))))), BAD, Reason::AddressInvalid);
    }
    r.refused(set(Preference::DefaultAgent(s("nobody"))), BAD, Reason::EngineUnknown);
    r.refused(set(role("worker", "nobody")), BAD, Reason::EngineUnknown);
    r.refused(set(role("reviewer", "claude")), BAD, Reason::RoleUnknown);
    r.refused(set(Preference::RoleModel { role: s("worker"), model: Some(s("m")) }), BAD, Reason::ModelNeedsEngine);
    let limits = [Preference::NoticeMinutes(0), Preference::NoticeMinutes(1441), Preference::HeavySlots(0), Preference::HeavySlots(65), Preference::GateSlots(0), Preference::GateSlots(5), Preference::BuildCores(1025)];
    for p in limits {
        r.refused(set(p), BAD, Reason::LimitInvalid);
    }
    r.refused(set(Preference::Signature { project: Some(s("/nowhere")), mode: Some(s("none")) }), ErrorCode::NotFound, Reason::ProjectNotFound);
    r.refused(set(Preference::BatchNotices { project: s("/nowhere"), on: false }), ErrorCode::NotFound, Reason::ProjectNotFound);
    assert_eq!(prefs(&mut r), before);
}

/// The push topic and the devices' tokens are in the same database: no reading command returns them.
#[test]
fn no_secret_leaves_with_the_settings() {
    const SECRET: &str = "s3cret-1224";
    let mut r = rig("1224-secret", false);
    let settings = Settings { push_url: Some(format!("https://ntfy.example.com/{SECRET}")), ..Settings::default() };
    moe_host::store::set_setting("test", "app", &serde_json::to_string(&settings).unwrap());
    moe_host::store::set_setting("test", "remote.token", SECRET);
    let home = home_dir();
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    std::fs::write(home.join(".claude.json"), format!(r#"{{"oauthAccount":{{"emailAddress":"ana@example.com"}},"primaryApiKey":"{SECRET}"}}"#)).unwrap();
    std::fs::write(home.join(".codex/auth.json"), format!(r#"{{"OPENAI_API_KEY":"{SECRET}"}}"#)).unwrap();
    r.ok(set(Preference::Thinking(true)));
    for cmd in [Command::GetPreferences, Command::ListAccounts, Command::ListRuleFiles, set(Preference::Appearance(s("pink"))), set(Preference::PushAddress(Some(SecretText(format!("not a url {SECRET}"))))), Command::GetRuleFile { path: home.join(".codex/auth.json").display().to_string() }] {
        let answer = r.ask(cmd.clone());
        let wire = answer.as_ref().map(|a| serde_json::to_string(a).unwrap()).unwrap_or_default();
        assert!(!format!("{answer:?}{wire}").contains(SECRET), "{}", cmd.kind());
    }
    // It was only left out: the write beside it kept it.
    let stored = moe_host::store::read("test", |db| db.setting("app")).flatten().unwrap();
    assert!(stored.contains(SECRET) && stored.contains(r#""thinking":true"#), "{stored}");
}

#[test]
fn an_account_is_added_signed_in_and_removed() {
    let mut r = rig("1224-accounts", false);
    r.ok(Command::EditAccounts { edit: AccountEdit::Add { agent: s("claude"), label: Some(s(" Work ")) } });
    let list = accounts(&mut r);
    assert_eq!(list.engines.iter().map(|e| (e.agent.as_str(), e.many)).collect::<Vec<_>>(), [("claude", true), ("codex", true), ("agy", false)]);
    let account = list.engines[0].accounts[0].clone();
    assert_eq!((account.label.as_str(), account.signed_in), ("Work", None));
    r.ok(Command::EditAccounts { edit: AccountEdit::SignIn { id: account.id.clone() } });
    let bot = BotView { name: s("Ana"), agent: Some(s("claude")), account: Some(account.id.clone()), ..BotView::default() };
    r.ok(Command::EditBots { edit: BotEdit::Save { bot } });
    r.ok(Command::EditAccounts { edit: AccountEdit::Remove { id: account.id.clone() } });
    assert!(accounts(&mut r).engines[0].accounts.is_empty());
    for edit in [AccountEdit::SignIn { id: account.id.clone() }, AccountEdit::Remove { id: account.id }] {
        r.refused(Command::EditAccounts { edit }, ErrorCode::NotFound, Reason::AccountNotFound);
    }
    r.refused(Command::EditAccounts { edit: AccountEdit::Add { agent: s("agy"), label: None } }, BAD, Reason::OneAccountOnly);
    r.refused(Command::EditAccounts { edit: AccountEdit::Add { agent: s("nobody"), label: None } }, BAD, Reason::EngineUnknown);
}

#[test]
fn a_bot_is_saved_edited_and_deleted() {
    let mut r = rig("1224-bots", false);
    let save = |bot: BotView| Command::EditBots { edit: BotEdit::Save { bot } };
    let new = |name: &str| BotView { name: s(name), ..BotView::default() };
    let builtin = prefs(&mut r).bots;
    r.ok(save(BotView { board: true, instructions: s("Be brief."), ..new("Ana") }));
    let ana = prefs(&mut r).bots.into_iter().find(|b| b.name == "Ana").unwrap();
    assert!(ana.board && !ana.builtin && !ana.id.is_empty(), "{ana:?}");
    r.refused(save(new("")), BAD, Reason::EmptyName);
    r.refused(save(new("Ana")), ErrorCode::Conflict, Reason::NameTaken);
    r.refused(save(BotView { agent: Some(s("nobody")), ..new("Bia") }), BAD, Reason::EngineUnknown);
    r.refused(save(BotView { agent: Some(s("claude")), account: Some(s("claude-9")), ..new("Bia") }), ErrorCode::NotFound, Reason::AccountNotFound);
    for b in &builtin {
        r.refused(save(b.clone()), ErrorCode::NotFound, Reason::BotNotFound);
        r.refused(Command::EditBots { edit: BotEdit::Delete { id: b.id.clone() } }, ErrorCode::NotFound, Reason::BotNotFound);
    }
    assert!(!builtin.is_empty());
    r.ok(save(BotView { instructions: s("Be kind."), ..ana.clone() }));
    let edited = prefs(&mut r).bots.into_iter().find(|b| b.name == "Ana").unwrap();
    assert_eq!(edited.instructions, "Be kind.");
    r.ok(Command::EditBots { edit: BotEdit::Delete { id: edited.id } });
    assert_eq!(prefs(&mut r).bots, builtin);
}

#[test]
fn a_permission_rule_is_added_changed_in_place_and_removed() {
    let mut r = rig("1224-rules", false);
    let project = r.path("proj-a");
    let rule = |tool: &str, verdict| PermRule { verdict, tool: s(tool), pattern: None, project: Some(project.clone()) };
    let edit = |remove: Option<PermRule>, add: Option<PermRule>| Command::EditPermissions { remove, add };
    let (a, b, c) = (rule("Bash", Verdict::Allow), rule("Read", Verdict::Allow), rule("Bash", Verdict::Deny));
    r.ok(edit(None, Some(a.clone())));
    r.ok(edit(None, Some(b.clone())));
    r.ok(edit(Some(a.clone()), Some(c.clone())));
    assert_eq!(prefs(&mut r).permissions, [c.clone(), b.clone()]);
    r.refused(edit(Some(a.clone()), None), ErrorCode::NotFound, Reason::PermissionNotFound);
    r.refused(edit(None, None), BAD, Reason::NothingToChange);
    r.refused(edit(None, Some(rule(" ", Verdict::Allow))), BAD, Reason::EmptyName);
    r.refused(edit(None, Some(PermRule { project: Some(s("/nowhere")), ..a })), ErrorCode::NotFound, Reason::ProjectNotFound);
    r.ok(edit(Some(c), None));
    assert_eq!(prefs(&mut r).permissions, [b]);
}

#[test]
fn a_rules_file_is_read_and_saved_and_no_other_file_is() {
    let mut r = rig("1224-files", false);
    let path = r.path("proj-a/CLAUDE.md");
    let save = |text: &str, opened: Option<&str>, force| Command::SetRuleFile { path: path.clone(), text: s(text), opened: opened.map(s), force };
    let listed = |r: &mut Rig| match r.ask(Command::ListRuleFiles) {
        Ok(Reply::RuleFiles(f)) => f.files.into_iter().find(|f| f.path == path).unwrap(),
        other => panic!("{other:?}"),
    };
    assert!(!listed(&mut r).exists);
    assert_eq!(file(&mut r, &path).text, None);
    r.ok(save("one", None, false));
    assert!(listed(&mut r).exists);
    assert_eq!(file(&mut r, &path).text.as_deref(), Some("one"));
    r.refused(save("two", None, false), ErrorCode::Conflict, Reason::FileChanged);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one");
    r.ok(save("two", None, true));
    r.refused(save(&"x".repeat(384 * 1024 + 1), None, true), BAD, Reason::FileTooLarge);
    let secret = r.path("proj-a/secret.txt");
    std::fs::write(&secret, "x").unwrap();
    for other in [secret, r.path("proj-a/../proj-a/CLAUDE.md"), s("")] {
        r.refused(Command::GetRuleFile { path: other.clone() }, ErrorCode::NotFound, Reason::FileNotListed);
        r.refused(Command::SetRuleFile { path: other, text: s("y"), opened: None, force: true }, ErrorCode::NotFound, Reason::FileNotListed);
    }
}
