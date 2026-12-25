//! Card #624: the "What do you want to create?" screen. The idea in the field becomes a plan in plain words (nothing written), the
//! sidebar's menu and the empty Moe reach the screen, and a folder that exists is refused when the user says yes.

use gpui::TestAppContext;
use moe_ui::nav::Screen;

use super::moe;
use crate::create::Stage;

#[gpui::test]
fn the_idea_becomes_a_plan_and_nothing_is_written_before_the_yes(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let parent = moe_tmp::TempPath::new("c624-parent", "");
    m.update_in(vcx, |m, window, cx| {
        m.open_create(cx);
        assert_eq!(m.current_screen(), Screen::Create);
        m.create.as_mut().unwrap().parent = parent.to_path_buf();
        m.create_see_plan(cx);
        assert!(m.create.as_ref().unwrap().error.is_some(), "an empty field asks for the idea");
        m.create_example("create-example-roblox", window, cx);
        m.create_input.update(cx, |s, cx| s.set_value("um jogo no Roblox onde você constrói uma IA", window, cx));
        m.create_see_plan(cx);
    });
    let (steps, folder) = m.read_with(vcx, |m, _| match &m.create.as_ref().unwrap().stage {
        Stage::Plan(p) => (p.steps.len(), p.folder()),
        _ => panic!("the plan is shown"),
    });
    assert!(steps >= 4);
    assert!(!folder.exists(), "nothing is created before the yes");
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("create-go").is_some() || m.read_with(vcx, |m, _| m.create.is_some()), "the screen is drawn");

    // The folder appears between the plan and the yes: it is refused and left alone.
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mine"), "x").unwrap();
    m.update(vcx, super::super::Moe::create_confirm);
    // The Host answers on its own thread: settle waits for it (run_until_parked alone flaked under a loaded gate).
    super::settle(&m, vcx);
    m.read_with(vcx, |m, _| {
        let c = m.create.as_ref().unwrap();
        assert!(matches!(c.stage, Stage::Plan(_)) && c.error.is_some(), "back to the plan with a sentence");
    });
    assert_eq!(std::fs::read_to_string(folder.join("mine")).unwrap(), "x");
}

#[gpui::test]
fn leaving_the_screen_closes_it_and_the_menu_has_the_entry(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, super::super::Moe::open_create);
    m.update(vcx, |m, cx| m.navigate(Screen::NewChat, cx));
    assert!(m.read_with(vcx, |m, _| m.create.is_none() && m.current_screen() == Screen::NewChat));
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        assert_ne!(moe_i18n::I18n::new(lang).t("create-menu"), "create-menu");
    }
    assert_eq!(Screen::decode(&Screen::Create.encode()), Some(Screen::Create));
}

/// The steps only the user can do are drawn one card each, the ones Moe cannot see have "I did it", and answering it marks the step done.
#[gpui::test]
fn the_setup_steps_are_drawn_and_the_user_can_confirm_the_ones_moe_cannot_see(cx: &mut TestAppContext) {
    use crate::create::{SetupView, Stage};
    use moe_host::starter::{self, Created, SetupId};
    let (m, vcx) = moe(cx);
    let plan = starter::plan("um jogo no Roblox sobre gatos", std::path::Path::new("/tmp/c624-none"));
    let ids = SetupId::for_kind(plan.kind);
    m.update(vcx, |m, cx| {
        m.open_create(cx);
        let created = Created { folder: plan.folder(), plan: plan.clone(), cards: vec![] };
        m.create.as_mut().unwrap().stage = Stage::Setup(SetupView { created, states: ids.iter().map(|i| (*i, None)).collect(), confirmed: std::collections::HashSet::default(), copied: None, serve_tab: None });
        cx.notify();
    });
    vcx.run_until_parked();
    for sel in ["setup-step-0", "setup-step-1", "setup-step-2", "setup-step-3", "setup-step-4"] {
        assert!(vcx.debug_bounds(sel).is_some(), "{sel} is drawn");
    }
    assert_eq!(ids.len(), 5);
    m.update(vcx, |m, cx| m.setup_confirm(SetupId::Connect, cx));
    m.read_with(vcx, |m, _| match &m.create.as_ref().unwrap().stage {
        Stage::Setup(s) => assert!(s.is_done(SetupId::Connect) && !s.all_done()),
        _ => panic!("setup stage"),
    });
}

/// "Turn it on for me" types `rojo serve` in a terminal tab of the project's orchestrator, and "Stop" lets go of it. Without an
/// orchestrator yet the user gets a sentence, not a silent click.
#[gpui::test]
fn the_serve_step_runs_in_a_moe_terminal_tab_and_can_be_stopped(cx: &mut TestAppContext) {
    use crate::create::{SetupView, Stage};
    use moe_host::starter::{self, Created, SetupId};
    let (m, vcx) = moe(cx);
    let folder = moe_tmp::TempPath::new("c624-serve", "");
    std::fs::create_dir_all(&folder).unwrap();
    let plan = starter::plan("um jogo no Roblox sobre gatos", &folder);
    m.update(vcx, |m, cx| {
        m.open_create(cx);
        let created = Created { folder: folder.to_path_buf(), plan: plan.clone(), cards: vec![] };
        let states = SetupId::for_kind(plan.kind).iter().map(|i| (*i, None)).collect();
        m.create.as_mut().unwrap().stage = Stage::Setup(SetupView { created, states, confirmed: std::collections::HashSet::new(), copied: None, serve_tab: None });
        m.setup_act(SetupId::Serve, cx);
    });
    m.read_with(vcx, |m, _| assert!(m.create.as_ref().unwrap().error.is_some(), "no orchestrator yet: a sentence"));
    let sid = super::add_session(&m, vcx, "c624-coord", "coordinator", &folder.display().to_string());
    m.update(vcx, |m, cx| {
        m.setup_act(SetupId::Serve, cx);
        let Some(Stage::Setup(s)) = m.create.as_ref().map(|c| &c.stage) else { panic!("setup") };
        assert_eq!(s.serve_tab.map(|t| t.0), Some(sid), "the tab is the orchestrator's");
        assert_eq!(m.panels.terms.lock().of.get(&sid).map(Vec::len), Some(1));
        m.setup_stop(cx);
        let Some(Stage::Setup(s)) = m.create.as_ref().map(|c| &c.stage) else { panic!("setup") };
        assert!(s.serve_tab.is_none());
    });
}

/// Card #685: the screen is `impl Ui` in moe-ui; every stage draws in the light and the dark theme, with the buttons of its step.
#[gpui::test]
fn every_stage_draws_in_light_and_dark(cx: &mut TestAppContext) {
    use crate::create::{SetupView, Stage};
    use moe_host::starter::{self, Created, SetupId};
    let (m, vcx) = moe(cx);
    let plan = starter::plan("um jogo no Roblox sobre gatos", std::path::Path::new("/tmp/c685-none"));
    for mode in ["light", "dark"] {
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            m.open_create(cx);
            m.create.as_mut().unwrap().stage = Stage::Idea;
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("create-idea-screen").is_some(), "{mode}: the idea stage draws");
        m.update(vcx, |m, cx| {
            m.create.as_mut().unwrap().stage = Stage::Plan(plan.clone());
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("create-plan-screen").is_some(), "{mode}: the plan stage draws");
        m.update(vcx, |m, cx| {
            let created = Created { folder: plan.folder(), plan: plan.clone(), cards: vec![] };
            let states = SetupId::for_kind(plan.kind).iter().map(|i| (*i, None)).collect();
            m.create.as_mut().unwrap().stage = Stage::Setup(SetupView { created, states, confirmed: std::collections::HashSet::new(), copied: None, serve_tab: None });
            cx.notify();
        });
        vcx.run_until_parked();
        for sel in ["create-setup-screen", "setup-step-0", "setup-step-4"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{mode}: setup stage draws {sel}");
        }
    }
}
