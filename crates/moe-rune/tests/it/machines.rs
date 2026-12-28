//! The page of the machines and the card that waits for a place (card MOE-1233): what is said is what `moe_core::machines` says, and the person
//! changes it from where it is said.

use moe_proto::Command;
use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::settings::Page;
use rune::{ElementInfo, Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const A: &str = "/exemplo/proj-a";

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn opened(scenario: Scenario) -> (TestHost, Runtime<State>) {
    let host = TestHost::new(scenario);
    let state = window(vec![host.named("a")]);
    let mut rt = app(state).headless_runtime((1200.0, 5000.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    (host, rt)
}

fn on_page(scenario: Scenario) -> (TestHost, Runtime<State>) {
    let (host, mut rt) = opened(scenario);
    click(&mut rt, "more");
    click(&mut rt, "more-settings");
    click(&mut rt, Page::Devices.key());
    rt.update(|s, _| moe_rune::fixture::settings::unfolds(s));
    run(&mut rt, 0.3);
    (host, rt)
}

fn get(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let there = |e: &ElementInfo| !e.exiting && e.key.as_deref() == Some(key);
    rt.elements().into_iter().find(there)
}

#[track_caller]
fn click(rt: &mut Runtime<State>, key: &str) {
    assert!(get(rt, key).is_some(), "no {key}");
    rt.click(key);
    run(rt, 0.5);
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    let is = |t: &Option<_>| t.as_deref().is_some_and(|t: &str| t.contains(words));
    rt.elements().iter().any(|e| is(&e.text) || is(&e.label))
}

fn types(rt: &mut Runtime<State>, field: &str, words: &str) {
    rt.update(|s, _| s.settings.put(field, words));
    run(rt, 0.1);
}

#[test]
fn a_limit_nobody_uses_says_that_it_changes_nothing() {
    let (host, mut rt) = on_page(Scenario::MachinesFull);
    assert!(says(&rt, "Livre: nenhum projeto usa este Mac."));
    assert!(says(
        &rt,
        "Cheia: 7 agentes, o limite é 6. Nenhum novo começa."
    ));
    assert!(says(&rt, "4 rodando, 13 na fila"));
    // Nobody uses this Mac, so its list does not say that others do.
    assert!(says(&rt, "Projetos em outra máquina ("));
    types(&mut rt, "workers-local/", "8");
    assert!(says(
        &rt,
        "Não muda nada agora: nenhum projeto usa este Mac."
    ));
    types(&mut rt, "workers-oficina/", "8");
    assert!(says(&rt, "Começa mais 1 agente."));
    click(&mut rt, "set-open-oficina-/exemplo/proj-a");
    assert_eq!(rt.state.settings.page, None, "it is of the project");
    types(&mut rt, "limit-/exemplo/proj-a/", "6");
    assert!(says(
        &rt,
        "Não muda nada agora: oficina está no limite, 7 de 6."
    ));
    assert_eq!(host.wrote(), [], "saying it changes nothing");
}

#[test]
fn a_project_with_nothing_going_on_is_folded() {
    let (_, mut rt) = on_page(Scenario::MachinesFull);
    let there = |rt: &Runtime<State>, p: &str| {
        get(rt, &format!("set-project-oficina-/exemplo/{p}")).is_some()
    };
    assert!(there(&rt, "proj-a") && there(&rt, "proj-b"));
    assert!(!there(&rt, "proj-c") && !there(&rt, "proj-d"));
    click(&mut rt, "set-others-oficina");
    assert!(there(&rt, "proj-c") && there(&rt, "proj-d"));
}

#[test]
fn a_project_changes_machine_on_its_own_settings_and_asks_when_workers_are_at_work() {
    let (host, mut rt) = on_page(Scenario::MachinesFull);
    let place = |p: &str| format!("set-of-place-oficina-/exemplo/{p}");
    click(&mut rt, "set-open-oficina-/exemplo/proj-a");
    // A computer that is only in the account is one more place, with no address to type (card MOE-1385).
    assert!(get(&rt, &format!("{}-estudio", place("proj-a"))).is_some());
    click(&mut rt, &format!("{}-local", place("proj-a")));
    assert_eq!(host.wrote(), [], "it asks first");
    assert!(says(&rt, "4 agentes estão trabalhando. Eles não param"));
    click(&mut rt, "set-sure-yes");
    let home = |project: &str| Command::SetTaskPlace {
        project: project.into(),
        machine: None,
    };
    assert_eq!(host.wrote(), [home(A)]);
    click(&mut rt, "project-back");
    click(&mut rt, "more");
    click(&mut rt, "more-settings");
    click(&mut rt, Page::Devices.key());
    rt.update(|s, _| moe_rune::fixture::settings::unfolds(s));
    run(&mut rt, 0.3);
    assert!(get(&rt, "set-project-local-/exemplo/proj-a").is_some());
    assert!(says(&rt, "Com vaga: 3 agentes, o limite é 6."));

    click(&mut rt, "set-others-oficina");
    click(&mut rt, "set-open-oficina-/exemplo/proj-c");
    click(&mut rt, &format!("{}-local", place("proj-c")));
    let wrote = host.wrote();
    assert_eq!(wrote.last(), Some(&home("/exemplo/proj-c")), "nobody works");
}

/// Card MOE-1411: the menu under the conversation asks the same.
#[test]
fn the_menu_of_a_conversation_asks_too_when_workers_are_at_work() {
    let (host, mut rt) = opened(Scenario::MachinesFull);
    click(&mut rt, "session-s0");
    run(&mut rt, 0.5);
    let pick = |rt: &mut Runtime<State>| {
        click(rt, "composer-machine");
        click(rt, "tasks-on-1");
        run(rt, 0.5);
    };
    pick(&mut rt);
    assert!(says(&rt, "4 agentes estão trabalhando. Eles não param"));
    click(&mut rt, "set-sure-no");
    assert_eq!(host.wrote(), []);
    pick(&mut rt);
    click(&mut rt, "set-sure-yes");
    let there = Command::SetTaskPlace {
        project: A.into(),
        machine: Some("oficina".into()),
    };
    assert_eq!(host.wrote(), [there]);
}

#[test]
fn a_card_that_waits_says_which_limit_holds_it_and_leads_there() {
    let (_, mut rt) = opened(Scenario::MachinesFull);
    click(&mut rt, "board-in-/exemplo/proj-a");
    assert!(says(
        &rt,
        "Espera vaga: o proj-a está no limite dele, 4 de 4"
    ));
    click(&mut rt, "card-limit-40");
    run(&mut rt, 0.5);
    assert!(rt.state.settings.page.is_none() && rt.state.board.settings.is_some());
    let all = rt.elements();
    let on: Vec<_> = all.iter().filter(|e| e.focused).map(|e| &*e.path).collect();
    let field = "set-in-limit-%2Fexemplo%2Fproj-a%2F/";
    assert!(
        on.iter().any(|p| p.contains(field)),
        "under the keyboard: {on:?}"
    );
}

#[test]
fn a_card_with_room_says_nothing_of_a_limit() {
    let (_, mut rt) = opened(Scenario::MachinesFree);
    click(&mut rt, "board-in-/exemplo/proj-a");
    assert!(get(&rt, "card-at-40").is_some());
    assert!(!says(&rt, "Espera vaga"));
}

#[test]
fn how_many_builds_of_a_project_run_at_once_is_set_on_the_project() {
    let (host, mut rt) = opened(Scenario::MachinesFull);
    click(&mut rt, "board-in-/exemplo/proj-a");
    click(&mut rt, "board-queue");
    types(&mut rt, "slots-oficina-/exemplo/proj-a/", "3");
    click(&mut rt, "set-save-slots-oficina-/exemplo/proj-a/");
    let slots = Command::SetMachineSlots {
        project: A.into(),
        machine: "oficina".into(),
        slots: 3,
    };
    assert_eq!(host.wrote(), [slots]);
}
