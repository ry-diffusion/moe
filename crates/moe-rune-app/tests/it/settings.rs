//! The settings over the local channel, taken or refused by the real Host and the real daemon. HOME is the test's own.

use std::os::unix::fs::PermissionsExt as _;
use std::time::{Duration, Instant};

use moe_i18n::Lang;
use moe_proto::{Command, Preference, Reason, SecretText};
use moe_rune::app::State;
use moe_rune::bare::Bare;
use moe_rune::settings::form::{self, TOKEN};
use moe_rune::settings::{Ask, Known, OTHER_MOES, Page};
use moe_rune::writes::End;
use moe_rune_app::this_computer;

use crate::common::alone;
use crate::local_channel::moe_with;

#[test]
fn the_settings_are_read_from_a_real_host_and_written_there() {
    alone(
        "settings::the_settings_are_read_from_a_real_host_and_written_there",
        scenario,
    );
}

#[track_caller]
fn until(w: &mut Bare, what: &str, so: impl Fn(&State) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !so(w) {
        let (m, set) = (&w.model, &w.model.set);
        // Which of the reads did not come, and whether the Moe is still there.
        assert!(
            Instant::now() < end,
            "{what}: {:?} {:?} {:?} {set:?}",
            m.link,
            m.pending,
            m.notices
        );
        std::thread::sleep(Duration::from_millis(5));
        w.wait(0.005);
    }
}

fn goes(w: &mut Bare, page: Page) {
    w.settings(|s, now| form::open(s, now, Some(page)));
}

/// Sends it, waits for the answer, and gives the reason when it was refused.
#[track_caller]
fn does(w: &mut Bare, act: impl FnOnce(&mut State, f64)) -> Option<Reason> {
    w.settings(act);
    until(w, "the answer", |s| s.model.pending.is_empty());
    let told = std::mem::take(&mut w.model.notices);
    told.iter().find_map(|n| match &n.end {
        End::Refused(e) => Some(e.reason.expect("a refusal has its reason")),
        End::Done { .. } => None,
        other => panic!("{other:?}"),
    })
}

fn names(set: &Known) -> Vec<&str> {
    let all = set.machines.shown().into_iter().flat_map(|m| &m.machines);
    all.map(|m| m.name.as_str()).collect()
}

fn scenario() {
    let moe = moe_with(&["Um"]);
    let here = this_computer("Este computador".into(), moe_host::local::my_socket());
    let w = &mut Bare::new(State::new(Lang::PtBr, vec![here]));
    until(w, "the sessions", |s| !s.model.listed().is_empty());

    // Every page has all it is made of.
    for page in Page::all() {
        goes(w, page);
        until(w, page.name(), |s| {
            let set = &s.model.set;
            let mut left = page.asks().iter().map(|ask| match ask {
                Ask::Preferences => set.prefs.shown().is_some(),
                Ask::Accounts => set.accounts.shown().is_some(),
                Ask::Rules => set.rules.shown().is_some(),
                Ask::Rule(_) => set.rule.shown().is_some(),
                Ask::Plugins => set.plugins.shown().is_some(),
                Ask::Remote => set.remote.shown().is_some(),
                Ask::Devices => set.devices.shown().is_some(),
                Ask::History => set.history.shown().is_some(),
                Ask::Connections => set.connections.shown().is_some(),
                Ask::Machines => set.machines.shown().is_some(),
                Ask::Workers => set.workers.shown().is_some(),
            });
            left.all(|there| there)
        });
    }

    let write = |preference| {
        move |s: &mut State, now| form::write(s, now, Command::SetPreference { preference })
    };
    assert_eq!(does(w, write(Preference::NoticeMinutes(20))), None);
    until(w, "the setting", |s| {
        s.model
            .preferences()
            .is_some_and(|p| p.notice_minutes == 20)
    });
    let refused = does(w, write(Preference::DefaultAgent("nobody".into())));
    assert!(refused.is_some());
    assert_ne!(w.model.preferences().unwrap().default_agent, "nobody");

    // The language of this computer's Moe is the one of the window.
    assert_eq!(does(w, write(Preference::Language("en".into()))), None);
    until(w, "the language", |s| s.i18n.lang == Lang::En);

    // The address is told only as one that is there.
    let address = SecretText("https://example.com/segredo".into());
    assert_eq!(does(w, write(Preference::PushAddress(Some(address)))), None);
    until(w, "the phone", |s| {
        s.model.preferences().is_some_and(|p| p.push)
    });
    assert!(!format!("{:?}", w.model.set).contains("segredo"));

    goes(w, Page::Machines);
    let types = |s: &mut State, name: &str| {
        s.settings.put("machine-/name", name);
        s.settings.put("machine-/address", "ana@example.com");
    };
    let added = does(w, |s, now| {
        types(s, "oficina");
        form::save_machine(s, now, None);
    });
    assert_eq!(added, None);
    until(w, "the machine", |s| names(&s.model.set) == ["oficina"]);
    let again = does(w, |s, now| {
        types(s, "oficina");
        form::save_machine(s, now, None);
    });
    assert_eq!(again, Some(Reason::NameTaken));
    assert_eq!(w.settings.now("machine-/name", ""), "oficina");

    // The test connects once, and the setup only tells what is missing.
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
    let (ssh, called) = (home.join("ssh"), home.join("called"));
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\necho moe-probe; echo moe-git; echo 'moe-system Linux x86_64'\n",
        called.display()
    );
    std::fs::write(&ssh, script).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    moe.remote.set_ssh(&ssh.display().to_string());
    let machine = || "oficina".to_string();
    let test = Command::TestMachine { machine: machine() };
    assert_eq!(does(w, |s, now| form::write(s, now, test)), None);
    let found = &w.model.set.tests["oficina"];
    assert!(found.git && !found.cargo, "{found:?}");
    let setup = Command::GetMachineSetup { machine: machine() };
    assert_eq!(does(w, |s, now| form::write(s, now, setup)), None);
    let steps = &w.model.set.setups["oficina"].steps;
    assert!(steps.iter().any(|s| !s.done && !s.command.is_empty()));
    let called = std::fs::read_to_string(called).unwrap();
    assert!(!called.contains("enable-linger"), "{called}");

    if OTHER_MOES {
        goes(w, Page::Connections);
        let saved = does(w, |s, now| {
            s.settings.put("connection/address", "127.0.0.1:7777");
            s.settings.put(TOKEN, "segredo-longo");
            form::save_connection(s, now);
        });
        assert_eq!(saved, None);
        until(w, "the connection", |s| {
            let all = s.model.set.connections.shown();
            all.is_some_and(|c| c.connections.iter().any(|c| c.token))
        });
        assert!(!format!("{:?}", w.model.set).contains("segredo"));
    }

    // A Moe with no window has nobody to ask, and nothing is opened.
    goes(w, Page::Remote);
    let on = does(w, |s, now| {
        form::write(s, now, Command::SetRemoteAccess { on: true });
    });
    assert!(on.is_some());
    assert!(w.model.set.remote.shown().unwrap().address.is_none());

    goes(w, Page::Plugins);
    let mut makes = || {
        does(w, |s, now| {
            let name = "relogio".to_string();
            form::write(s, now, Command::CreatePlugin { name });
        })
    };
    assert_eq!(makes(), None);
    assert_eq!(makes(), Some(Reason::NameTaken));
}
