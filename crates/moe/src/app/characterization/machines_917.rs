//! Card #917: Settings → Machines, the computers that run tasks over SSH. The list is the file, a change made here lands in it, what the
//! reader refuses is not written, a connection is tested only when asked, a running task shows, and every control fits in the page.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Bounds, Entity, Pixels, VisualTestContext};
use moe_core::tasks::Kind;
use moe_core::tasks::record::State;
use moe_core::tasks::view::{TaskItem, TasksView};
use moe_host::run_task::remote::{Probe, ProbeError};
use moe_ui::settings::PAGE_MACHINES;

use super::moe_rooted;
use crate::app::Moe;
use crate::settings_machines::Source;

fn frames(vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
    }
}

fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    let sel: &'static str = sel.to_string().leak();
    vcx.debug_bounds(sel)
}

fn b(vcx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
    at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let at = b(vcx, sel).center();
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    vcx.simulate_click(at, gpui::Modifiers::none());
    frames(vcx, 5);
}

/// The page next reads the file (and the tasks) after its refresh time.
fn refresh(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(std::time::Duration::from_secs(3));
    frames(vcx, 5);
}

fn a_task() -> TasksView {
    let item = |host: Option<&str>, state| TaskItem {
        id: "x".into(),
        label: host.map_or("build".into(), |h| format!("nextest · {h}")),
        args: String::new(),
        kind: Kind::Test,
        state,
        why: None,
        progress: None,
        secs: 3,
        ended_ago: None,
        session: None,
        card: Some(7),
        host: host.map(String::from),
        slot: None,
        moe: false,
        log: None,
        result: None,
        errors: vec![],
    };
    TasksView { items: vec![item(Some("devbox-1"), State::Running), item(None, State::Running), item(Some("devbox-2"), State::Done)], ..TasksView::default() }
}

/// Settings on the Machines page over a file in `dir`; the count is how many times a machine was reached.
fn machines<'a>(cx: &'a mut gpui::TestAppContext, dir: &moe_tmp::TempPath, answer: Result<Probe, ProbeError>) -> (Entity<Moe>, &'a mut VisualTestContext, Arc<AtomicUsize>) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe_rooted(cx);
    let asked = Arc::new(AtomicUsize::new(0));
    m.update(vcx, |m, _| {
        let _ = m.remote.set(Err("test".into()));
        m.i18n = moe_i18n::I18n::new(moe_i18n::Lang::En);
    });
    vcx.update(|window, cx| m.update(cx, |m, cx| m.open_settings(window, cx)));
    frames(vcx, 5);
    let ui = m.read_with(vcx, |m, _| m.settings_shell.machines_ui.clone()).expect("the section exists");
    let count = asked.clone();
    let path = dir.path().join("task-hosts.toml");
    ui.update(vcx, |s, _| {
        s.source = Source {
            path,
            tasks: a_task,
            probe: Arc::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                answer.clone()
            }),
        };
    });
    vcx.update(|window, cx| m.update(cx, |m, cx| m.open_settings_page(PAGE_MACHINES, window, cx)));
    frames(vcx, 10);
    (m, vcx, asked)
}

const OK: Result<Probe, ProbeError> = Ok(Probe { git: true, cargo: true, free: Some(120_000_000_000) });

#[gpui::test]
fn machines_are_added_edited_and_removed_in_the_file(cx: &mut gpui::TestAppContext) {
    let dir = moe_tmp::TempPath::dir("machines-917-ui");
    let file = dir.path().join("task-hosts.toml");
    let read = || std::fs::read_to_string(&file).unwrap_or_default();
    let (_m, vcx, asked) = machines(cx, &dir, OK);
    assert!(at(vcx, "machines-none").is_some(), "an empty list says so");

    // A name and an address the reader refuses are told, and nothing is written.
    click(vcx, "machines-add");
    vcx.simulate_input("local");
    click(vcx, "machines-save");
    assert!(at(vcx, "machines-error").is_some() && !file.exists());
    click(vcx, "machines-cancel");
    assert!(at(vcx, "machines-error").is_none() && at(vcx, "machines-name").is_none());

    click(vcx, "machines-add");
    vcx.simulate_input("devbox-1");
    click(vcx, "machines-address");
    let input = b(vcx, "machines-address");
    vcx.simulate_click(gpui::point(input.center().x, input.bottom() - gpui::px(8.)), gpui::Modifiers::none());
    vcx.simulate_input("user@example.com");
    click(vcx, "machines-save");
    assert_eq!(read(), "devbox-1 = \"user@example.com\"\n");
    assert!(at(vcx, "machine-row-devbox-1").is_some() && at(vcx, "machines-name").is_none(), "it is in the list and the form is closed");

    // Edited: the name field has the focus, at the end of what is there.
    click(vcx, "machine-edit-devbox-1");
    vcx.simulate_keystrokes("end");
    vcx.simulate_input("0");
    click(vcx, "machines-save");
    assert_eq!(read(), "devbox-10 = \"user@example.com\"\n");

    // A change made by hand shows by itself, and a removal asks first and keeps the comment.
    std::fs::write(&file, "# mine\ndevbox-10 = \"user@example.com\"\ndevbox-2 = \"example.org\"\n").unwrap();
    refresh(vcx);
    assert!(at(vcx, "machine-row-devbox-2").is_some());
    click(vcx, "machine-remove-devbox-10");
    assert!(read().contains("devbox-10"), "not before the yes");
    click(vcx, "machines-remove-yes");
    assert_eq!(read(), "# mine\ndevbox-2 = \"example.org\"\n");
    assert!(at(vcx, "machine-row-devbox-10").is_none() && at(vcx, "machine-row-devbox-2").is_some());

    // A file the reader refuses offers nothing to change, until it is fixed.
    std::fs::write(&file, "devbox-2 = 5\n").unwrap();
    refresh(vcx);
    assert!(at(vcx, "machines-broken").is_some() && at(vcx, "machines-add").is_none() && at(vcx, "machine-row-devbox-2").is_none());
    std::fs::write(&file, "devbox-2 = \"example.org\"\n").unwrap();
    refresh(vcx);
    assert!(at(vcx, "machine-row-devbox-2").is_some() && at(vcx, "machines-add").is_some());
    assert_eq!(asked.load(Ordering::SeqCst), 0, "no machine was reached: nobody asked for a test");
}

#[gpui::test]
fn a_machine_is_tested_only_when_asked_and_a_running_task_shows(cx: &mut gpui::TestAppContext) {
    let dir = moe_tmp::TempPath::dir("machines-917-test");
    std::fs::write(dir.path().join("task-hosts.toml"), "devbox-1 = \"user@example.com\"\ndevbox-2 = \"example.org\"\n").unwrap();
    // The test runs on a thread of its own.
    cx.executor().allow_parking();
    let (_m, vcx, asked) = machines(cx, &dir, OK);
    refresh(vcx);
    assert!(at(vcx, "machine-task-devbox-1").is_some() && at(vcx, "machine-task-devbox-2").is_none(), "only where a task runs now");
    assert_eq!(asked.load(Ordering::SeqCst), 0, "opening the page reaches no machine");
    assert!(at(vcx, "machine-result-devbox-1").is_none());
    click(vcx, "machine-test-devbox-1");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while asked.load(Ordering::SeqCst) == 0 {
        assert!(std::time::Instant::now() < end, "the test never ran");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    frames(vcx, 5);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert!(at(vcx, "machine-result-devbox-1").is_some() && at(vcx, "machine-result-devbox-2").is_none());
}

/// Card MOE-1167: a project that runs on a machine has its number of tasks at once there, one until the user raises it.
#[gpui::test]
fn the_slots_of_a_project_are_set_under_its_machine(cx: &mut gpui::TestAppContext) {
    let dir = moe_tmp::TempPath::dir("machines-1167");
    std::fs::write(dir.path().join("task-hosts.toml"), "devbox-1 = \"user@example.com\"\ndevbox-2 = \"example.org\"\n").unwrap();
    let project = dir.path().join("proj-a");
    moe_host::orchestra::set_environment(&project, Some("devbox-1"));
    let (m, vcx, _) = machines(cx, &dir, OK);
    super::set_projects(&m, vcx, std::slice::from_ref(&project));
    refresh(vcx);
    let sel = |what: &str, machine: &str| format!("machine-slots-{what}-{machine}-{}", moe_host::run_task::slug(&project));
    let slots = || moe_host::run_task::remote::slots(&project, "devbox-1");
    assert!(at(vcx, &sel("more", "devbox-1")).is_some() && at(vcx, &sel("more", "devbox-2")).is_none(), "only under the machine it runs on");
    click(vcx, &sel("less", "devbox-1"));
    assert_eq!(slots(), 1, "never under one");
    click(vcx, &sel("more", "devbox-1"));
    assert_eq!(slots(), 2);
    click(vcx, &sel("less", "devbox-1"));
    assert_eq!(slots(), 1);
}

/// Card MOE-1175: this computer and each machine have a worker limit of their own; under one there is no limit, and a renamed machine keeps its own.
#[gpui::test]
fn each_machine_has_its_worker_limit(cx: &mut gpui::TestAppContext) {
    use moe_host::orchestra::{machine_limit, set_machine_limit};
    let dir = moe_tmp::TempPath::dir("machines-1175");
    let file = dir.path().join("task-hosts.toml");
    std::fs::write(&file, "limit-1 = \"user@example.com\"\n").unwrap();
    set_machine_limit("limit-1", 2);
    set_machine_limit("local", 4);
    let (_m, vcx, _) = machines(cx, &dir, OK);
    refresh(vcx);
    click(vcx, "machine-workers-more-local");
    assert_eq!((machine_limit("local"), machine_limit("limit-1")), (Some(5), Some(2)), "one machine at a time");
    click(vcx, "machine-workers-less-limit-1");
    assert_eq!(machine_limit("limit-1"), Some(1));
    click(vcx, "machine-workers-less-limit-1");
    assert_eq!(machine_limit("limit-1"), None, "zero is no limit");
    click(vcx, "machine-workers-less-limit-1");
    assert_eq!(machine_limit("limit-1"), None, "never under zero");
    click(vcx, "machine-workers-more-limit-1");
    click(vcx, "machine-edit-limit-1");
    vcx.simulate_keystrokes("end");
    vcx.simulate_input("0");
    click(vcx, "machines-save");
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("limit-10 "));
    assert_eq!(machine_limit("limit-10"), Some(1));
    // With a list that cannot be read, this computer's limit can still be set.
    std::fs::write(&file, "limit-10 = 5\n").unwrap();
    refresh(vcx);
    assert!(at(vcx, "machines-broken").is_some() && at(vcx, "machine-workers-more-local").is_some());
    set_machine_limit("local", 4);
}

/// In both languages, with the form and the question open, nothing leaves the page.
#[gpui::test]
fn the_controls_fit_in_the_page(cx: &mut gpui::TestAppContext) {
    let dir = moe_tmp::TempPath::dir("machines-917-fit");
    let long = "a-rather-long-name-for-a-machine-that-somebody-typed-in-full";
    std::fs::write(dir.path().join("task-hosts.toml"), format!("devbox-1 = \"user@example.com\"\n{long} = \"someone@{long}.{long}.example.com\"\n")).unwrap();
    let (m, vcx, _) = machines(cx, &dir, OK);
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        m.update(vcx, |m, cx| {
            m.i18n = moe_i18n::I18n::new(lang);
            cx.notify();
        });
        frames(vcx, 5);
        let fits = |vcx: &mut VisualTestContext, sels: &[String]| {
            let page = b(vcx, "settings-page");
            for sel in sels {
                let c = b(vcx, sel);
                assert!(c.left() >= page.left() && c.right() <= page.right(), "{sel} fits in {page:?}: {c:?} ({})", lang.code());
            }
        };
        let mut sels = vec!["machines-card".to_string(), "machines-add".into(), "machine-row-local".into(), "machine-workers-more-local".into()];
        for name in ["devbox-1", long] {
            sels.extend(["row", "test", "edit", "remove", "workers-less", "workers-more"].map(|w| format!("machine-{w}-{name}")));
        }
        fits(vcx, &sels);
        let (page, card) = (b(vcx, "settings-page"), b(vcx, "machines-card"));
        assert!(card.size.width > page.size.width * 0.9, "the card uses the width ({})", lang.code());
        click(vcx, "machine-remove-devbox-1");
        fits(vcx, &["machines-remove-yes".into(), "machines-cancel".into()]);
        click(vcx, "machine-edit-devbox-1");
        fits(vcx, &["machines-name", "machines-address", "machines-save", "machines-cancel"].map(String::from));
        click(vcx, "machines-cancel");
    }
}

/// The offscreen renderer names every page of the panel, in its order: a page missing there shifts the ones after it.
#[test]
fn the_snapshot_renderer_knows_the_pages() {
    use moe_snapshot::scene::SettingsPage;
    use moe_ui::settings::{PAGE_CONNECTIONS, PAGE_REMOTE};
    assert_eq!((SettingsPage::Remote.index(), SettingsPage::Connections.index(), SettingsPage::Machines.index()), (PAGE_REMOTE, PAGE_CONNECTIONS, PAGE_MACHINES));
}
