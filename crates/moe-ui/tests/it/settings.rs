//! The settings: each one reached and written, what is off for another computer, what asks before it is sent, and what must never stay in the
//! window: a token, an address of notices, a pairing code that is over.

use moe_core::permrules::{PermRule, Verdict};
use moe_core::say::TranscriptView;
use moe_i18n::{I18n, Lang};
use moe_kit::IC_SM;
use moe_proto::client::Link;
use moe_proto::{
    AccountEdit, BotEdit, BotView, Command, ConnectionEdit, MachineAddress, MachineEdit,
    Preference, SecretText, WebAccess,
};
use std::cell::Cell;
use std::rc::Rc;

use moe_ui::app::{Connection, State, Surface, app};
use moe_ui::bare::Bare;
use moe_ui::browser::{Engine, EngineHas};
use moe_ui::fixture::settings::CODE;
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::settings::form::{self, PUSH, TOKEN};
use moe_ui::settings::{Page, Paired};
use rune::{ElementInfo, Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const PROJECT: &str = "/exemplo/proj-a";
const RULES: &str = "/exemplo/casa/.claude/CLAUDE.md";

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

/// A window as tall as the longest page, so everything in it is within reach.
fn open_in(connection: Connection) -> Runtime<State> {
    let state = window(vec![connection]);
    let mut rt = app(state).headless_runtime((1200.0, 5000.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt
}

fn remote(host: &TestHost) -> Connection {
    Connection {
        open_host: None,
        peer: None,
        ..host.named("a")
    }
}

fn get(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let there = |e: &ElementInfo| !e.exiting && e.key.as_deref() == Some(key);
    rt.elements().into_iter().find(there)
}

#[track_caller]
fn click(rt: &mut Runtime<State>, key: &str) {
    let it = get(rt, key).unwrap_or_else(|| panic!("no {key}"));
    assert!(!it.disabled, "{key} is off");
    rt.click(key);
    run(rt, 0.4);
}

fn go(rt: &mut Runtime<State>, page: Page) {
    if rt.state.settings.page.is_none() {
        click(rt, "more");
        click(rt, "more-settings");
    }
    click(rt, page.key());
    if page == Page::Devices {
        rt.update(|s, _| moe_ui::fixture::settings::unfolds(s));
        run(rt, 0.3);
    }
}

/// Types this in a field, and lets it be drawn.
fn types(rt: &mut Runtime<State>, field: &str, words: &str) {
    rt.update(|s, _| s.settings.put(field, words));
    run(rt, 0.1);
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    let said = |e: &ElementInfo| {
        [&e.text, &e.label]
            .iter()
            .any(|t| t.as_deref().is_some_and(|t| t.contains(words)))
    };
    rt.elements().iter().any(said)
}

/// MOE-1587: an engine that runs the same on the four profiles says so, and one with a model for each does not.
#[test]
fn an_engine_with_one_model_for_the_four_profiles_says_so() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(host.named("a"));
    go(&mut rt, Page::Engines);
    for (engine, same) in [("claude", false), ("codex", true), ("agy", true)] {
        let said = get(&rt, &format!("set-same-{engine}"));
        assert_eq!(said.is_some(), same, "{engine}");
    }
}

fn set(preference: Preference) -> Command {
    Command::SetPreference { preference }
}

fn oficina() -> MachineAddress {
    MachineAddress {
        name: "oficina".into(),
        address: "ana@example.com".into(),
    }
}

/// What is typed first, what is clicked, and what the Host is asked to do.
type One = (
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
    Command,
);

fn role(role: &str, agent: &str) -> Command {
    set(Preference::RoleAgent {
        role: role.into(),
        agent: Some(agent.into()),
    })
}

fn all(page: Page) -> Vec<One> {
    let machine = || "oficina".to_string();
    match page {
        // Nothing of it is written to the Host.
        Page::Account => vec![],
        Page::General => vec![
            (
                &[],
                &["set-appearance-light"],
                set(Preference::Appearance("light".into())),
            ),
            (
                &[],
                &["set-chat-style-antigravity"],
                set(Preference::ChatStyle("antigravity".into())),
            ),
            (
                &[],
                &["set-keep-awake-always"],
                set(Preference::KeepAwake("always".into())),
            ),
            (
                &[],
                &["set-notifications"],
                set(Preference::Notifications(false)),
            ),
            (
                &[],
                &["set-progress-in-header"],
                set(Preference::ProgressInHeader(false)),
            ),
            (
                &[],
                &["set-language-en"],
                set(Preference::Language("en".into())),
            ),
        ],
        Page::Work => vec![
            (
                &[],
                &["set-thinking-display-omitted"],
                set(Preference::ThinkingDisplay("omitted".into())),
            ),
            (
                &[],
                &["set-orchestrator-lite"],
                set(Preference::OrchestratorLevel("lite".into())),
            ),
            (&[], &["set-thinking"], set(Preference::Thinking(true))),
            (&[], &["set-tasks-full"], set(Preference::TasksFull(true))),
            (
                &[],
                &["set-auto-archive"],
                set(Preference::AutoArchive(false)),
            ),
            (
                &[("notice-minutes", "20")],
                &["set-save-notice-minutes"],
                set(Preference::NoticeMinutes(20)),
            ),
        ],
        Page::Engines => vec![
            (
                &[],
                &["set-default-engine-codex"],
                set(Preference::DefaultAgent("codex".into())),
            ),
            (
                &[],
                &["set-orch-agent-claude"],
                role("orchestrator", "claude"),
            ),
            (&[], &["set-worker-agent-codex"], role("worker", "codex")),
            (
                &[],
                &["set-profile-lite-claude", "set-pick-1"],
                set(Preference::ProfileModel {
                    grade: "lite".into(),
                    engine: "claude".into(),
                    model: Some("claude-sonnet-5".into()),
                }),
            ),
            (
                &[],
                &["set-first-hard", "set-pick-1"],
                set(Preference::ProfileEngine {
                    grade: "hard".into(),
                    spare: false,
                    engine: Some("codex".into()),
                }),
            ),
            (
                &[],
                &["set-limit-mode-migrate"],
                set(Preference::LimitMode("migrate".into())),
            ),
            (
                &[],
                &["set-sign-mode-agent"],
                set(Preference::Signature {
                    project: None,
                    mode: Some("agent".into()),
                }),
            ),
            (
                &[],
                &["set-of-sign-/exemplo/proj-a-custom"],
                set(Preference::Signature {
                    project: Some(PROJECT.into()),
                    mode: Some("custom".into()),
                }),
            ),
            (
                &[("sign/commit", "Feito por Ana")],
                &["set-save-sign/commit"],
                set(Preference::SignatureCommit("Feito por Ana".into())),
            ),
            (
                &[("sign/pr", "Aberto por Ana")],
                &["set-save-sign/pr"],
                set(Preference::SignaturePr("Aberto por Ana".into())),
            ),
            (
                &[],
                &["set-account-add-codex"],
                Command::EditAccounts {
                    edit: AccountEdit::Add {
                        agent: "codex".into(),
                        label: None,
                    },
                },
            ),
            (
                &[],
                &["set-signin-a1"],
                Command::EditAccounts {
                    edit: AccountEdit::SignIn { id: "a1".into() },
                },
            ),
            (
                &[],
                &["set-signout-a1", "set-sure-yes"],
                Command::EditAccounts {
                    edit: AccountEdit::Remove { id: "a1".into() },
                },
            ),
        ],
        Page::Bots => vec![
            (
                &[("bot-/name", "Tradutora")],
                &["set-bot-add", "set-save-bot-/"],
                Command::EditBots {
                    edit: BotEdit::Save {
                        bot: BotView {
                            name: "Tradutora".into(),
                            ..BotView::default()
                        },
                    },
                },
            ),
            (
                &[],
                &["set-drop-bot-b1/", "set-sure-yes"],
                Command::EditBots {
                    edit: BotEdit::Delete { id: "b1".into() },
                },
            ),
        ],
        Page::Rules => vec![(
            &[("file//exemplo/casa/.claude/CLAUDE.md", "Outra regra")],
            &["set-rules-save"],
            Command::SetRuleFile {
                path: RULES.into(),
                text: "Outra regra".into(),
                opened: Some("# Regras\n\nResponda em português.\n".into()),
                force: false,
            },
        )],
        Page::Plugins => vec![
            (
                &[],
                &["set-of-plugin-notas"],
                Command::SetPluginEnabled {
                    name: "notas".into(),
                    on: true,
                },
            ),
            (
                &[],
                &["set-of-plugin-quadro"],
                Command::SetPluginEnabled {
                    name: "quadro".into(),
                    on: false,
                },
            ),
            (
                &[("plugin/name", "relogio")],
                &["set-plugin-add", "set-plugin-create"],
                Command::CreatePlugin {
                    name: "relogio".into(),
                },
            ),
            (&[], &["set-open-plugins"], Command::OpenPluginsFolder),
        ],
        Page::Devices => vec![
            (
                &[],
                &["set-pair-here-as-read", "set-pair-here"],
                Command::PairDevice {
                    scope: "read".into(),
                    machine: None,
                },
            ),
            (&[], &["set-pair-cancel"], Command::StopPairing),
            (
                &[],
                &["set-scope-d1-read"],
                Command::GrantScope {
                    device_id: "d1".into(),
                    scope: "read".into(),
                },
            ),
            (
                &[("web/origins", "https://example.com, https://b.example.com")],
                &["set-web-save"],
                Command::SetWebAccess {
                    access: WebAccess {
                        origins: vec!["https://example.com".into(), "https://b.example.com".into()],
                        ..WebAccess::default()
                    },
                },
            ),
            (
                &[],
                &["set-web"],
                Command::SetWebAccess {
                    access: WebAccess {
                        enabled: true,
                        origins: vec!["https://example.com".into(), "https://b.example.com".into()],
                        ..WebAccess::default()
                    },
                },
            ),
            (
                &[("web/phone", "Mac.example.ts.net/")],
                &["set-phone-save"],
                Command::SetWebAccess {
                    access: WebAccess {
                        enabled: true,
                        origins: vec![
                            "http://mac.example.ts.net:47420".into(),
                            "https://example.com".into(),
                            "https://b.example.com".into(),
                        ],
                        hosts: vec!["mac.example.ts.net:47420".into()],
                    },
                },
            ),
            (
                &[],
                &["set-remote-accept", "set-sure-yes"],
                Command::SetRemoteAccess { on: false },
            ),
            (
                &[],
                &["set-remote-accept"],
                Command::SetRemoteAccess { on: true },
            ),
            (
                &[],
                &["set-revoke-d1", "set-sure-yes"],
                Command::RevokeDevice {
                    device_id: "d1".into(),
                },
            ),
            (
                &[("heavy-slots", "2")],
                &["set-save-heavy-slots"],
                set(Preference::HeavySlots(2)),
            ),
            (
                &[("gate-slots", "2")],
                &["set-save-gate-slots"],
                set(Preference::GateSlots(2)),
            ),
            (
                &[("build-cores", "4")],
                &["set-save-build-cores"],
                set(Preference::BuildCores(4)),
            ),
            (
                &[("workers-local/", "5")],
                &["set-save-workers-local/"],
                Command::SetMachineWorkerLimit {
                    machine: "local".into(),
                    limit: 5,
                },
            ),
            (
                &[],
                &["set-test-machine-oficina"],
                Command::TestMachine { machine: machine() },
            ),
            (
                &[],
                &["set-setup-machine-oficina"],
                Command::GetMachineSetup { machine: machine() },
            ),
            (
                &[
                    ("machine-/name", "sala"),
                    ("machine-/address", "bia@example.com"),
                ],
                &["set-machines-add", "set-save-machine-/"],
                Command::EditMachines {
                    edit: MachineEdit::Add {
                        machine: MachineAddress {
                            name: "sala".into(),
                            address: "bia@example.com".into(),
                        },
                    },
                },
            ),
            (
                &[("machine-oficina/address", "eva@example.com")],
                &["set-edit-machine-oficina", "set-save-machine-oficina/"],
                Command::EditMachines {
                    edit: MachineEdit::Edit {
                        from: oficina(),
                        to: MachineAddress {
                            address: "eva@example.com".into(),
                            ..oficina()
                        },
                    },
                },
            ),
            (
                &[],
                &["set-drop-machine-sala", "set-sure-yes"],
                Command::EditMachines {
                    edit: MachineEdit::Remove {
                        machine: MachineAddress {
                            name: "sala".into(),
                            address: "bia@example.com".into(),
                        },
                    },
                },
            ),
            (
                &[
                    ("connection/address", "sala.example.com:7777"),
                    (TOKEN, "sigilo-1"),
                ],
                &["set-connect-save"],
                Command::EditConnections {
                    edit: ConnectionEdit::Save {
                        address: "sala.example.com:7777".into(),
                        token: SecretText("sigilo-1".into()),
                    },
                },
            ),
            (
                &[],
                &["set-test-moe-sala.example.com:7777"],
                Command::TestConnection {
                    address: "sala.example.com:7777".into(),
                },
            ),
            (
                &[],
                &["set-drop-moe-sala.example.com:7777", "set-sure-yes"],
                Command::EditConnections {
                    edit: ConnectionEdit::Remove {
                        address: "sala.example.com:7777".into(),
                    },
                },
            ),
        ],
        Page::Connections => vec![
            (
                &[(PUSH, "https://example.com/topico")],
                &["set-push-save"],
                set(Preference::PushAddress(Some(SecretText(
                    "https://example.com/topico".into(),
                )))),
            ),
            (
                &[],
                &["set-push-forget"],
                set(Preference::PushAddress(None)),
            ),
        ],
        Page::Permissions => {
            let one = |verdict| PermRule {
                verdict,
                tool: "Bash".into(),
                pattern: Some("git status*".into()),
                project: None,
            };
            vec![
                (
                    &[("rule-0/verdict", "deny")],
                    &["set-edit-rule-0", "set-save-rule-0"],
                    Command::EditPermissions {
                        remove: Some(one(Verdict::Allow)),
                        add: Some(one(Verdict::Deny)),
                    },
                ),
                (
                    &[],
                    &["set-drop-rule-0"],
                    Command::EditPermissions {
                        remove: Some(one(Verdict::Deny)),
                        add: None,
                    },
                ),
            ]
        }
        Page::Advanced => vec![
            (
                &[],
                &["set-of-notices-/exemplo/proj-a"],
                set(Preference::BatchNotices {
                    project: PROJECT.into(),
                    on: false,
                }),
            ),
            (
                &[],
                &["set-blast-radius"],
                Command::SetBlastRadius { on: true },
            ),
            (&[], &["set-run-task"], set(Preference::RunTask(false))),
            (&[], &["set-script-only"], set(Preference::ScriptOnly(true))),
            (
                &[],
                &["set-auto-continue"],
                set(Preference::AutoContinue(true)),
            ),
            (&[], &["set-io-warning"], set(Preference::IoWarning(true))),
            (
                &[],
                &["set-move-conversations"],
                set(Preference::MoveConversations(true)),
            ),
        ],
    }
}

#[test]
fn every_setting_is_two_clicks_from_its_page_and_reaches_the_host() {
    std::thread::scope(|s| {
        for page in Page::all() {
            s.spawn(move || {
                let host = TestHost::new(Scenario::Ready);
                let mut rt = open_in(host.named("a"));
                go(&mut rt, page);
                assert!(host.wrote().is_empty(), "{page:?} writes by opening");
                for (typed, clicks, command) in all(page) {
                    assert!(clicks.len() <= 2);
                    for (field, words) in typed {
                        types(&mut rt, field, words);
                    }
                    run(&mut rt, 0.1);
                    let before = host.wrote().len();
                    let (last, first) = clicks.split_last().unwrap();
                    for key in first {
                        click(&mut rt, key);
                        assert_eq!(host.wrote().len(), before, "{key} only asks");
                    }
                    click(&mut rt, last);
                    assert_eq!(host.wrote()[before..], [command], "{clicks:?}");
                }
            });
        }
    });
}

/// Everything that can be pressed in a page, without its menu and the way out.
fn controls(rt: &Runtime<State>) -> Vec<ElementInfo> {
    let role = |e: &ElementInfo| matches!(e.role, "button" | "switch" | "textbox" | "tab");
    let all = rt.elements().into_iter().filter(role);
    let ours = |e: &ElementInfo| {
        let key = e.key.as_deref().unwrap_or_default();
        key.starts_with("set-") && key != "set-back" && !key.starts_with("set-page-")
    };
    all.filter(ours).collect()
}

#[test]
fn on_another_computer_everything_is_there_and_off_with_one_reason() {
    for page in Page::all() {
        let host = TestHost::new(Scenario::Ready);
        let mut here = open_in(host.named("a"));
        let mut there = open_in(remote(&host));
        go(&mut here, page);
        go(&mut there, page);
        assert!(get(&here, "set-only-here").is_none());
        assert!(get(&there, "set-only-here").is_some(), "{page:?}");
        let keys = |rt| controls(rt).into_iter().map(|e| e.key).collect::<Vec<_>>();
        assert_eq!(keys(&here), keys(&there), "{page:?}");
        let on: Vec<_> = controls(&there)
            .into_iter()
            .filter(|e| !e.disabled && (e.role != "textbox" || e.focusable))
            // A list that opens is read, and what is copied is too: neither changes anything.
            .filter(|e| {
                let key = e.key.as_deref().unwrap_or_default();
                !key.starts_with("set-others-")
                    && !key.starts_with("set-tasks-")
                    && !key.starts_with("set-open-")
                    && !key.starts_with("set-limits-")
                    // The overview is of this window, whoever's computer it looks at.
                    && !["set-phone-copy", "set-ways", "set-overview"].contains(&key)
            })
            .collect();
        assert!(on.is_empty(), "{page:?}: {on:#?}");
    }
}

fn bare(host: &TestHost, page: Page) -> Bare {
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.settings(|s, now| form::open(s, now, Some(page)));
    w
}

#[test]
fn a_refusal_puts_the_setting_back_and_keeps_what_was_typed() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, Page::Devices);
    host.set(Scenario::Refuses);
    w.settings(|s, now| {
        s.settings.put("machine-/name", "sala");
        s.settings.put("machine-/address", "bia@example.com");
        form::save_machine(s, now, None);
        form::write(s, now, set(Preference::Notifications(false)));
    });
    assert!(w.model.preferences().unwrap().notifications);
    assert_eq!(w.settings.now("machine-/name", ""), "sala");
    assert_eq!(w.model.notices.len(), 2, "{:?}", w.model.notices);
    host.set(Scenario::Ready);
    w.settings(|s, now| form::save_machine(s, now, None));
    assert_eq!(w.settings.now("machine-/name", ""), "");
}

#[test]
fn a_setting_is_shown_as_it_was_put_before_the_host_answers() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, Page::General);
    host.set(Scenario::HoldsWrites);
    w.settings(|s, now| form::write(s, now, set(Preference::Notifications(false))));
    assert!(!w.model.preferences().unwrap().notifications);
}

#[test]
fn the_switch_of_moves_is_as_it_was_put_and_then_as_the_computer_says() {
    use moe_ui::moving::is_allowed;
    let host = TestHost::new(Scenario::Ready).moves_as("aaaa");
    host.moves_off(true);
    let mut w = bare(&host, Page::Advanced);
    w.turn();
    assert!(!is_allowed(&w, 0));
    host.set(Scenario::HoldsWrites);
    w.settings(|s, now| form::write(s, now, set(Preference::MoveConversations(true))));
    assert!(is_allowed(&w, 0), "before the answer");
    host.release(false);
    for _ in 0..4 {
        w.turn();
    }
    assert!(is_allowed(&w, 0), "after it");
    // Somebody puts it off from elsewhere.
    host.moves_off(true);
    for _ in 0..4 {
        w.turn();
    }
    assert!(!is_allowed(&w, 0));
}

#[test]
fn the_window_follows_its_own_settings() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, Page::Work);
    w.settings(|s, now| {
        form::write(s, now, set(Preference::Thinking(true)));
        form::write(s, now, set(Preference::Language("en".into())));
    });
    w.turn();
    assert_eq!(w.model.view, TranscriptView::Thinking);
    assert_eq!(w.i18n.lang, Lang::En);
    // What is picked in a conversation stays until the setting changes.
    w.send(moe_ui::model::Event::View(TranscriptView::Normal));
    assert_eq!(w.model.view, TranscriptView::Normal);
}

#[test]
fn a_gesture_is_never_repeated_by_the_connection() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut w = bare(&host, Page::Devices);
    let machine = || "oficina".to_string();
    w.settings(|s, now| {
        form::write(s, now, Command::TestMachine { machine: machine() });
        let on = true;
        form::write(s, now, Command::SetRemoteAccess { on });
    });
    assert_eq!(host.wrote().len(), 0, "the Host still holds them");
    host.set(Scenario::Ready);
    host.link(Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    });
    w.wait(1.0);
    host.link(Link::Connected { head_seq: 1 });
    w.wait(60.0);
    assert!(host.wrote().is_empty(), "{:?}", host.wrote());
    assert!(w.model.pending.is_empty());
}

#[test]
fn a_secret_leaves_the_window_when_it_is_sent_and_when_the_page_closes() {
    let host = TestHost::new(Scenario::Refuses);
    let mut w = bare(&host, Page::Connections);
    w.settings(|s, now| {
        s.settings
            .put("connection/address", "sala.example.com:7777");
        s.settings.put(TOKEN, "sigilo-1");
        s.settings.put(PUSH, "https://example.com/sigilo-2");
        form::save_connection(s, now);
        form::save_push(s, now);
    });
    // Refused or not, it is typed again.
    assert_eq!(w.settings.now(TOKEN, ""), "");
    assert_eq!(w.settings.now(PUSH, ""), "");
    let kept = format!(
        "{:?}{:?}{:?}",
        w.model.set, w.model.pending, w.model.notices
    );
    assert!(!kept.contains("sigilo"), "{kept}");

    w.settings(|s, _| {
        s.settings.put(TOKEN, "sigilo-3");
        form::close(s);
    });
    assert_eq!(w.settings.now(TOKEN, ""), "");
}

#[test]
fn a_token_is_not_drawn_while_it_is_typed() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(host.named("a"));
    go(&mut rt, Page::Connections);
    types(&mut rt, TOKEN, "sigilo-1");
    types(&mut rt, PUSH, "https://example.com/sigilo-2");
    run(&mut rt, 0.2);
    let all = format!("{:?}", rt.elements());
    assert!(!all.contains("sigilo"));
}

fn pairs(w: &mut Bare) {
    let scope = "control".to_string();
    w.settings(|s, now| {
        form::write(
            s,
            now,
            Command::PairDevice {
                scope,
                machine: None,
            },
        )
    });
    assert_eq!(w.model.set.code.as_ref().unwrap().it.code, CODE);
}

#[test]
fn a_code_is_shown_only_while_it_is_worth_something() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, Page::Devices);
    pairs(&mut w);
    assert!(!format!("{:?}", w.model.set).contains(CODE));
    w.wait(200.0);
    assert!(w.model.set.code.is_none());
    assert_eq!(w.model.set.paired, Some(Paired::Expired));

    // Given up.
    pairs(&mut w);
    w.settings(|s, now| form::write(s, now, Command::StopPairing));
    assert!(w.model.set.code.is_none() && w.model.set.paired.is_none());

    // Left behind: the Host is told that it is over.
    pairs(&mut w);
    w.settings(|s, now| form::open(s, now, Some(Page::General)));
    w.turn();
    assert!(w.model.set.code.is_none());
    assert_eq!(host.wrote().last(), Some(&Command::StopPairing));

    // Used.
    w.settings(|s, now| form::open(s, now, Some(Page::Devices)));
    pairs(&mut w);
    host.pairs();
    w.wait(2.5);
    w.wait(0.1);
    assert!(w.model.set.code.is_none());
    assert!(matches!(&w.model.set.paired, Some(Paired::Done(d)) if d.device_id == "d3"));
}

/// Card MOE-1370: in the mesh a phone enters by the server, so the button asks for the code of the server.
#[test]
fn in_the_mesh_the_code_is_of_the_machine_the_phone_enters_by() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(host.named("a"));
    go(&mut rt, Page::Devices);
    let machine = || Some("oficina".to_string());
    click(&mut rt, "set-through-oficina");
    run(&mut rt, 0.5);
    click(&mut rt, "set-pair");
    let scope = || "control".to_string();
    let asked = Command::PairDevice {
        scope: scope(),
        machine: machine(),
    };
    assert_eq!(host.wrote().last(), Some(&asked));
    assert!(says(&rt, "abra o Moe de oficina e digite este código"));
    assert!(get(&rt, "set-pair-text").is_some());
    // It is in the list of the other machine: the Host says who it was.
    host.pairs_there("Celular da Ana");
    run(&mut rt, 6.0);
    assert!(get(&rt, "set-pair-text").is_none());
    assert!(says(&rt, "Celular da Ana pareado"));
    // The one of this computer alone is another, and is not mixed with it.
    click(&mut rt, "set-pair-here");
    let here = Command::PairDevice {
        scope: scope(),
        machine: None,
    };
    assert_eq!(host.wrote().last(), Some(&here));
    assert!(!says(&rt, "abra o Moe de oficina"));
}

#[test]
fn a_code_left_behind_with_no_connection_is_given_up_once() {
    for page in [Some(Page::General), None] {
        let host = TestHost::new(Scenario::Ready);
        let mut w = bare(&host, Page::Devices);
        pairs(&mut w);
        host.link(Link::Reconnecting {
            attempt: 1,
            reason: "gone".into(),
        });
        w.turn();
        assert!(w.model.set.code.is_some(), "it is still worth something");
        let before = w.model.notices.len();
        w.settings(|s, now| match page {
            Some(page) => form::open(s, now, Some(page)),
            None => form::close(s),
        });
        for _ in 0..5 {
            w.turn();
        }
        assert!(w.model.set.code.is_none());
        assert_eq!(w.model.notices.len(), before + 1, "{page:?}");
    }
}

#[test]
fn a_new_app_takes_the_place_of_the_settings() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, Page::General);
    for _ in 0..2 {
        w.send(moe_ui::model::Event::Create);
        assert!(w.settings.page.is_none() && w.model.create.shown);
        // The settings over it, and back to it again.
        w.settings(|s, now| form::open(s, now, None));
        assert!(w.settings.page.is_some());
    }
}

#[test]
fn a_question_sends_nothing_until_the_person_is_sure() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, Page::Devices);
    w.settings(|s, _| form::doubt(s, Command::RevokeAllDevices));
    assert_eq!(w.surface, Some(Surface::Sure));
    w.surface = None;
    w.wait(1.0);
    assert!(host.wrote().is_empty());
    w.settings(|s, _| form::doubt(s, Command::RevokeAllDevices));
    w.yes();
    assert_eq!(host.wrote(), [Command::RevokeAllDevices]);
    assert!(w.model.set.devices.shown().unwrap().is_empty());
}

#[test]
fn what_somebody_else_wrote_in_a_file_is_not_lost() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, Page::Rules);
    let had = w.model.set.rule.shown().unwrap().text.clone();
    let types = |s: &mut State| {
        let edit = s.settings.edit_file(RULES, had.as_deref());
        edit.replace_text("meu texto");
    };
    w.settings(|s, _| types(s));
    host.touches_rules();
    w.settings(|s, now| form::save_file(s, now, false));
    assert_eq!(
        w.settings.text(&format!("file/{RULES}"), "").text,
        "meu texto"
    );
    // The person writes over it, and the page has the new text at once.
    w.settings(|s, now| form::save_file(s, now, true));
    let now = w.model.set.rule.shown().unwrap().text.clone();
    assert_eq!(now.as_deref(), Some("meu texto"));
    assert!(!w.settings.is_changed(RULES, "meu texto"));
    let forced = |c: &Command| matches!(c, Command::SetRuleFile { force: true, .. });
    assert_eq!(host.wrote().iter().filter(|c| forced(c)).count(), 1);
}

#[test]
fn each_machine_says_what_runs_there_and_what_waits() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(host.named("a"));
    go(&mut rt, Page::Devices);
    assert!(says(&rt, "Compilações e testes: 1 rodando, 1 na fila"));
    assert!(!says(&rt, "EXA-12"), "the list is closed");
    click(&mut rt, "set-tasks-oficina");
    assert!(says(&rt, "Rodando agora: test EXA-12"));
    assert!(says(&rt, "Esperando para rodar: gate EXA-16"));
    // No event tells that it changed, so the open page looks again by itself, and only that page.
    host.tasks(&[("gate EXA-16", false)]);
    run(&mut rt, 2.5);
    assert!(says(&rt, "Rodando agora: gate EXA-16"));
    assert!(!says(&rt, "EXA-12"));
    host.tasks(&[]);
    run(&mut rt, 2.5);
    assert!(get(&rt, "set-tasks-oficina").is_none());
    go(&mut rt, Page::Plugins);
    run(&mut rt, 2.5);
    assert_eq!(rt.state.model.set.due(), None, "nothing is awaited");
}

#[test]
fn preparing_a_machine_only_shows_the_commands() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(host.named("a"));
    go(&mut rt, Page::Devices);
    click(&mut rt, "set-setup-machine-oficina");
    assert!(says(&rt, "loginctl enable-linger"));
    click(&mut rt, "set-copy-oficina-2");
    assert_eq!(host.wrote().len(), 1, "copying asks nothing of the Host");
}

#[test]
fn the_search_finds_a_page_by_what_is_in_it() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(host.named("a"));
    go(&mut rt, Page::General);
    let words = rt.state.i18n.t("set-heavy-slots");
    rt.update(|s, _| s.settings.find.replace_text(&words));
    run(&mut rt, 0.3);
    assert!(get(&rt, Page::Devices.key()).is_some());
    assert!(get(&rt, Page::Plugins.key()).is_none());
    rt.update(|s, _| s.settings.find.replace_text("zzzz"));
    run(&mut rt, 0.3);
    assert!(get(&rt, "set-search-none").is_some());
}

/// Card MOE-1415: a machine is named as people write a name, and has it everywhere; what the tasks know it by is not shown.
#[test]
fn a_machine_has_the_name_the_person_gives_it_everywhere() {
    let host = TestHost::new(Scenario::Ready);
    host.tasks_at("oficina");
    let mut state = window(vec![host.named("a")]);
    let other = host.clone();
    state.goes_through(Box::new(move |_| other.named("").connect));
    let mut rt = app(state).headless_runtime((1200.0, 2400.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt.update(|s, tx| {
        moe_ui::settings::form::open(s, tx.clock(), Some(Page::Devices));
        moe_ui::fixture::settings::unfolds(s);
    });
    run(&mut rt, 0.5);
    click(&mut rt, "set-edit-machine-oficina");
    rt.update(|s, _| s.settings.put("machine-oficina/name", "Oficina SP"));
    run(&mut rt, 0.3);
    host.calls("oficina", "Oficina SP");
    click(&mut rt, "set-save-machine-oficina/");
    let wrote = host.wrote();
    let Some(Command::EditMachines {
        edit: MachineEdit::Edit { from, to },
    }) = wrote.last()
    else {
        panic!("{wrote:?}");
    };
    assert_eq!(
        (from.name.as_str(), to.name.as_str()),
        ("oficina", "Oficina SP")
    );
    run(&mut rt, 1.0);
    let whole = |rt: &Runtime<State>| {
        let all = rt.elements();
        let all = all.iter().flat_map(|e| [e.text.clone(), e.label.clone()]);
        all.flatten().collect::<Vec<_>>().join("\n")
    };
    assert!(whole(&rt).contains("Oficina SP"), "in the settings");
    rt.update(|s, tx| moe_ui::settings::form::open(s, tx.clock(), None));
    click(&mut rt, "set-back");
    click(&mut rt, "session-s0");
    run(&mut rt, 0.5);
    click(&mut rt, "composer-machine");
    run(&mut rt, 0.5);
    let said = whole(&rt);
    assert!(said.contains("tarefas em Oficina SP"), "{said}");
    assert!(!said.lines().any(|l| l == "oficina"), "{said}");
}

#[test]
fn the_machine_menu_of_the_box_leads_to_the_settings() {
    let (a, b) = (
        TestHost::new(Scenario::Ready),
        TestHost::new(Scenario::Ready),
    );
    let state = window(vec![a.named("a"), b.named("b")]);
    let mut rt = app(state).headless_runtime((1200.0, 900.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    click(&mut rt, "session-s0");
    let pick = |rt: &mut Runtime<State>, key: &str| {
        click(rt, "composer-machine");
        click(rt, key);
    };
    pick(&mut rt, "machine-set");
    assert_eq!(rt.state.settings.page, Some(Page::Devices));
    click(&mut rt, "set-back");
    assert_eq!(rt.state.settings.page, None);
    // Whose settings they are is chosen there, and the page stays.
    pick(&mut rt, "machine-set");
    click(&mut rt, "set-of-1");
    assert_eq!(
        (rt.state.settings.page, rt.state.model.connection),
        (Some(Page::Devices), 1)
    );
}

#[test]
fn another_connection_forgets_what_was_typed_for_the_last_one() {
    let (a, b) = (
        TestHost::new(Scenario::Ready),
        TestHost::new(Scenario::Ready),
    );
    let mut w = Bare::new(window(vec![a.named("a"), b.named("b")]));
    w.settings(|s, now| form::open(s, now, Some(Page::Devices)));
    w.settings(|s, _| s.settings.put("machine-/name", "sala"));
    w.send(moe_ui::model::Event::Connect(1));
    assert_eq!(w.settings.now("machine-/name", ""), "");
    assert_eq!(w.settings.page, Some(Page::Devices));
    assert!(w.model.set.machines.shown().is_some());
}

/// A message that is missing is shown by its name.
#[test]
fn every_word_of_the_settings_is_written_in_both_languages() {
    for lang in [Lang::En, Lang::PtBr] {
        let host = TestHost::new(Scenario::Ready);
        let mut rt = open_in(remote(&host));
        rt.update(|s, _| s.i18n = I18n::new(lang));
        for page in Page::all() {
            go(&mut rt, page);
            let open = match page {
                Page::Bots => "bot-/".into(),
                Page::Permissions => "rule-0/".into(),
                _ => "machine-/".into(),
            };
            rt.update(|s, _| s.settings.open = Some(open));
            run(&mut rt, 0.2);
            for e in rt.elements() {
                for words in [e.text, e.label].into_iter().flatten() {
                    let bare = |start| words.starts_with(start) && !words.contains(' ');
                    let is_name = [
                        "set-",
                        "why-",
                        "write-",
                        "act-",
                        "gh-",
                        "bot-",
                        "thinking-",
                        "lvl-",
                        "orch-",
                        "model-",
                    ];
                    assert!(!is_name.into_iter().any(bare), "{lang:?} {page:?}: {words}");
                }
            }
        }
    }
}

#[test]
fn what_is_typed_while_a_save_is_on_its_way_stays_in_its_field() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, Page::Devices);
    host.set(Scenario::HoldsWrites);
    w.settings(|s, now| {
        s.settings.put("machine-/name", "sala");
        s.settings.put("machine-/address", "bia@example.com");
        form::save_machine(s, now, None);
    });
    w.settings(|s, _| s.settings.put("machine-/name", "sala de cima"));
    host.set(Scenario::Ready);
    host.release(false);
    w.turn();
    assert_eq!(w.settings.now("machine-/name", ""), "sala de cima");

    let mut w = bare(&host, Page::Rules);
    let had = w.model.set.rule.shown().and_then(|r| r.text.clone());
    host.set(Scenario::HoldsWrites);
    w.settings(|s, now| {
        s.settings
            .edit_file(RULES, had.as_deref())
            .replace_text("um\n");
        form::save_file(s, now, false);
    });
    w.settings(|s, _| {
        s.settings.edit_file(RULES, None).replace_text("um\ndois\n");
    });
    host.set(Scenario::Ready);
    host.release(false);
    w.turn();
    assert!(w.settings.is_changed(RULES, "um\n"), "not saved yet");
    // The next save starts from what the last one wrote, so the Host does not see a change of somebody else.
    w.settings(|s, now| form::save_file(s, now, false));
    let last = host.wrote().pop();
    assert!(
        matches!(&last, Some(Command::SetRuleFile { opened: Some(o), text, .. }) if o == "um\n" && text == "um\ndois\n"),
        "{last:?}"
    );
    assert!(!w.settings.is_changed(RULES, "um\ndois\n"));
}

/// The window on a conversation, with something that reports its progress.
fn talking(host: &TestHost) -> Runtime<State> {
    host.tells("Traduzindo", "0.5");
    let mut rt = open_in(host.named("a"));
    click(&mut rt, "session-s0");
    run(&mut rt, 4.0);
    rt
}

/// Writes it as its page does, and lets the window follow.
fn written(rt: &mut Runtime<State>, preference: Preference) {
    rt.update(|s, tx| form::write(s, tx.clock(), set(preference)));
    run(rt, 4.0);
}

#[test]
fn the_tasks_line_is_whole_with_its_setting() {
    let host = TestHost::new(Scenario::Cards);
    let mut rt = talking(&host);
    let line = |rt: &Runtime<State>| get(rt, "composer-tasks").and_then(|e| e.label);
    let short = line(&rt).expect("no tasks chip");
    written(&mut rt, Preference::TasksFull(true));
    assert_ne!(line(&rt).expect("no tasks line"), short);
    // The line takes the room: the branch is only its sign, and no letter of it is cut.
    let it = get(&rt, "composer-branch").expect("no branch");
    assert!(it.rect[2] < 2.0 * IC_SM, "it is {} wide", it.rect[2]);
}

#[test]
fn progress_is_on_the_title_bar_only_with_its_setting() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = talking(&host);
    assert!(get(&rt, "tb-progress").is_some());
    written(&mut rt, Preference::ProgressInHeader(false));
    assert!(get(&rt, "tb-progress").is_none());
    written(&mut rt, Preference::ProgressInHeader(true));
    assert!(get(&rt, "tb-progress").is_some());
}

#[test]
fn the_chat_takes_the_picked_style_at_once() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = talking(&host);
    // The sizes of the words of the conversation: the style writes them with its own letters.
    let words = |rt: &Runtime<State>| {
        let column = get(rt, "talk-column").expect("no conversation").rect;
        let inside = |e: &ElementInfo| e.rect[0] >= column[0] && e.rect[1] >= column[1];
        let all = rt.elements().into_iter().filter(inside);
        all.filter_map(|e| e.text_size).collect::<Vec<_>>()
    };
    let before = words(&rt);
    written(&mut rt, Preference::ChatStyle("antigravity".into()));
    assert_ne!(words(&rt), before, "the words keep the old letters");
    written(&mut rt, Preference::ChatStyle("claude".into()));
    assert_eq!(words(&rt), before);
}

#[test]
fn the_slow_disk_warning_is_on_the_title_bar_only_with_its_setting() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = talking(&host);
    let words = I18n::new(Lang::PtBr);
    let tell = |rt: &mut Runtime<State>, slow: bool| {
        let slowest = slow.then(|| vec![("save transcript".to_string(), 4200, 3)]);
        rt.update(|s, _| s.slow_io(slowest));
        run(rt, 0.5);
    };
    written(&mut rt, Preference::IoWarning(true));
    assert!(get(&rt, "tb-slow-io").is_none(), "nothing is slow");
    tell(&mut rt, true);
    click(&mut rt, "tb-slow-io");
    for said in ["slow-io-body", "slow-io-slowest"] {
        assert!(says(&rt, &words.t(said)), "{said}");
    }
    assert!(says(&rt, "save transcript") && says(&rt, "4200 ms"));
    written(&mut rt, Preference::IoWarning(false));
    assert!(get(&rt, "tb-slow-io").is_none());
    written(&mut rt, Preference::IoWarning(true));
    assert!(get(&rt, "tb-slow-io").is_some());
    tell(&mut rt, false);
    assert!(get(&rt, "tb-slow-io").is_none());
}

#[test]
fn the_other_moes_on_the_line_of_the_first_are_opened_through_it() {
    let (hub, laptop) = (
        TestHost::new(Scenario::Ready),
        TestHost::new(Scenario::Ready),
    );
    hub.on_the_line(&[("d-1", "Notebook")]);
    let to = laptop.clone();
    let mut state = window(vec![remote(&hub)]);
    state.goes_through(Box::new(move |id| {
        assert_eq!(id, "d-1");
        to.named("").connect
    }));
    let mut rt = app(state).headless_runtime((1200.0, 4000.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    // It is connected by itself, and its name is in the list.
    assert_eq!((laptop.connected(), hub.connected()), (1, 1));
    click(&mut rt, "machine-1");
    assert_eq!(rt.state.model.connection, 1);
    // The one that was opened has a line of its own, or none: the way back stays.
    run(&mut rt, 25.0);
    click(&mut rt, "machine-0");
    assert_eq!(rt.state.model.connection, 0);
    assert_eq!((laptop.connected(), hub.connected()), (1, 1));
    // Off the line for a while (card MOE-1361): it stays there, and says so.
    hub.away("d-1", true);
    laptop.link(Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    });
    run(&mut rt, 25.0);
    assert!(says(&rt, "Sem ligação agora"));
    assert!(get(&rt, "machine-1").is_some());
    hub.away("d-1", false);
    laptop.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 25.0);
    assert!(!says(&rt, "Sem ligação agora"));
    assert_eq!((laptop.connected(), hub.connected()), (1, 1));
    // It is no computer of the account any more: the list is as it is with one.
    hub.on_the_line(&[]);
    run(&mut rt, 25.0);
    assert!(get(&rt, "machine-0").is_none() && get(&rt, "machine-1").is_none());
    assert!(get(&rt, "session-s0").is_some());
}

#[test]
fn this_computer_is_opened_through_one_machine_at_a_time_and_only_from_here() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(host.named("a"));
    go(&mut rt, Page::Devices);
    let keys = |rt: &Runtime<State>| -> Vec<String> {
        let all = rt.elements().into_iter().filter_map(|e| e.key);
        let mut all: Vec<_> = all.filter(|k| k.starts_with("set-through-")).collect();
        all.dedup();
        all
    };
    let all = keys(&rt);
    let one = all.first().expect("a machine").clone();
    let name = one.trim_start_matches("set-through-").to_string();
    click(&mut rt, &one);
    let on = Command::OfferThrough {
        machine: Some(name),
    };
    assert_eq!(host.wrote().last(), Some(&on));
    assert!(says(&rt, "Na malha: abre em qualquer aparelho"));
    click(&mut rt, &one);
    let off = Command::OfferThrough { machine: None };
    assert_eq!(host.wrote().last(), Some(&off));
    // Whoever is at another computer only looks.
    let mut far = open_in(remote(&TestHost::new(Scenario::Ready)));
    go(&mut far, Page::Devices);
    assert!(get(&far, &one).is_some_and(|e| e.disabled));
}

/// Card MOE-1378.
#[test]
fn this_computer_goes_into_the_account_of_the_person_and_waits_for_their_yes() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(host.named("a"));
    go(&mut rt, Page::Devices);
    click(&mut rt, "set-account-join");
    let on = Command::OfferThrough {
        machine: Some(moe_proto::ACCOUNT_SERVER.into()),
    };
    assert_eq!(host.wrote().last(), Some(&on));
    assert!(says(&rt, "Confirme no navegador"));
    assert!(get(&rt, "set-account-open").is_some());
    // No machine of the list is the way in then.
    let through = |k: &str| k.starts_with("set-through-");
    let keys = rt.elements().into_iter().filter_map(|e| e.key);
    assert!(!keys.into_iter().any(|k| through(&k)));
    click(&mut rt, "set-account-leave");
    let off = Command::OfferThrough { machine: None };
    assert_eq!(host.wrote().last(), Some(&off));
    assert!(get(&rt, "set-account-join").is_some());
    let mut far = open_in(remote(&TestHost::new(Scenario::Ready)));
    go(&mut far, Page::Devices);
    assert!(get(&far, "set-account-join").is_some_and(|e| e.disabled));
}

#[test]
fn on_a_phone_each_control_is_inside_of_its_own_line() {
    for page in Page::all().chain([Page::Account]) {
        let host = TestHost::new(Scenario::Ready);
        let mut state = window(vec![host.named("a")]);
        moe_ui::fixture::settings::account(&mut state);
        // As tall as the longest page, so nothing is out of the screen.
        let mut rt = app(state).headless_runtime((390.0, 9000.0), Env::new(true, 1.0));
        run(&mut rt, 0.5);
        rt.update(|s, tx| form::open(s, tx.clock(), None));
        run(&mut rt, 0.5);
        click(&mut rt, page.key());
        run(&mut rt, 0.6);
        let all = rt.elements();
        let named = |e: &&ElementInfo| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("line-") && k.contains("-of-"))
        };
        let lines: Vec<_> = all.iter().filter(named).collect();
        assert!(!lines.is_empty(), "{page:?} has no lines");
        let ends = |e: &ElementInfo| (e.rect[1], e.rect[1] + e.rect[3]);
        let pressed = ["button", "switch", "tab", "textbox", "radio"];
        for e in all.iter().filter(|e| pressed.contains(&e.role)) {
            let (top, end) = ends(e);
            let right = e.rect[0] + e.rect[2];
            assert!(
                e.role != "button" || right <= 390.0,
                "{page:?}: {:?}",
                e.key
            );
            for l in &lines {
                let (from, to) = ends(l);
                let touches = top < to - 0.5 && end > from + 0.5;
                let inside = top >= from - 0.5 && end <= to + 0.5;
                assert!(
                    !touches || inside,
                    "{page:?}: {:?} is at {top}..{end}, across the edge of {:?} ({from}..{to})",
                    e.key,
                    l.key
                );
            }
        }
    }
}

/// The engine of the agents' browser, as a test says it is.
#[derive(Default)]
struct Kept {
    on: Cell<bool>,
    installs: Cell<u32>,
    there: Cell<bool>,
}

impl Engine for Kept {
    fn has(&self) -> EngineHas {
        if self.there.get() {
            return EngineHas::Installed {
                version: "1".into(),
            };
        }
        EngineHas::Absent {
            download: 141_000_000,
            disk: 359_000_000,
        }
    }
    fn on(&self) -> bool {
        self.on.get()
    }
    fn set_on(&self, on: bool) {
        self.on.set(on);
    }
    fn install(&self, _: rune::Waker) {
        self.installs.set(self.installs.get() + 1);
    }
    fn cancel(&self) {}
    fn remove(&self) {
        self.there.set(false);
    }
}

#[test]
fn the_browser_engine_starts_on_and_downloads_only_when_pressed() {
    let host = TestHost::new(Scenario::Ready).at_rest();
    let kept = Rc::new(Kept {
        on: Cell::new(true),
        ..Kept::default()
    });
    let mut state = window(vec![host.named("a")]);
    state.browser.engine = Some(kept.clone());
    let mut rt = app(state).headless_runtime((moe_kit::WINDOW.0, 2400.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    go(&mut rt, Page::General);
    assert!(says(&rt, "141") && says(&rt, "359"));
    assert!(kept.on.get() && kept.installs.get() == 0);
    click(&mut rt, "set-browser-engine");
    assert!(!kept.on.get() && kept.installs.get() == 0);
    click(&mut rt, "set-browser-engine");
    assert!(kept.on.get());
    assert_eq!(kept.installs.get(), 0, "the switch downloads nothing");
    click(&mut rt, "set-browser-engine-get");
    assert_eq!(kept.installs.get(), 1);
    kept.there.set(true);
    rt.update(|_, _| {});
    run(&mut rt, 0.5);
    click(&mut rt, "set-browser-engine-remove");
    assert!(!kept.there.get());
}

/// Card MOE-1387: at the address of the account the person changes it in the app, far from the Host as they are.
#[test]
fn the_account_is_changed_in_the_app_and_what_does_not_come_back_is_asked_first() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(remote(&host));
    click(&mut rt, "more");
    click(&mut rt, "more-settings");
    assert!(get(&rt, "set-page-account").is_none(), "no server, no page");
    let went = Rc::new(std::cell::RefCell::new(Vec::new()));
    let goes = went.clone();
    let go = move |to: &str| goes.borrow_mut().push(to.to_string());
    let of = "https://moe.example.com".to_string();
    rt.state.opens_pages(of, Box::new(go));
    let asked = moe_ui::fixture::settings::account(&mut rt.state);
    // It is drawn again.
    rt.update(|_, _| {});
    let last = || {
        asked
            .borrow()
            .iter()
            .rev()
            .find(|a| !a.starts_with("GET"))
            .cloned()
    };
    run(&mut rt, 0.1);
    click(&mut rt, "set-page-account");
    assert_eq!(asked.borrow()[..], ["GET /api/me", "GET /api/accounts"]);
    assert!(get(&rt, "set-only-here").is_none(), "it is not of the Host");
    // The last way in stays.
    assert!(says(&rt, "único jeito de entrar") && get(&rt, "set-own-way-github").is_none());

    types(&mut rt, "own/name", " Marina A. ");
    click(&mut rt, "set-own-save");
    assert_eq!(
        last().as_deref(),
        Some(r#"PATCH /api/me {"name":"Marina A."}"#)
    );
    assert!(get(&rt, "set-own-save").is_none(), "it was saved");
    assert!(
        asked
            .borrow()
            .ends_with(&["GET /api/me".into(), "GET /api/accounts".into()])
    );

    click(&mut rt, "set-own-photo");
    assert!(says(&rt, "não é uma foto JPEG"), "why it did not change");

    click(&mut rt, "set-own-computer-vps");
    assert_ne!(
        last().as_deref(),
        Some("DELETE /api/machines/vps"),
        "it asks first"
    );
    assert!(says(&rt, "oficina some dos seus aparelhos"));
    click(&mut rt, "doubt-yes");
    assert_eq!(last().as_deref(), Some("DELETE /api/machines/vps"));

    click(&mut rt, "set-own-code-bia");
    assert!(says(&rt, "EXEMP-LOABC") && says(&rt, "mais de uma vez"));
    click(&mut rt, "set-own-invite");
    assert!(says(&rt, "EXEMP-LOABC") && says(&rt, "Vale uma vez"));
    click(&mut rt, "set-own-add-google");
    assert_eq!(last().as_deref(), Some("go /go/google"));

    assert!(went.borrow().is_empty());
    click(&mut rt, "set-own-device-este");
    assert_eq!(last().as_deref(), Some("DELETE /api/devices/este"));
    assert_eq!(went.borrow()[..], ["/"]);
    assert_eq!(host.wrote(), [], "nothing of it is the Host's");
}
