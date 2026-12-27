//! One short walk through the main menus and dialogs: each is opened, looked at and closed, and the screen keeps its rules (`moe_kit::check`) at
//! every stop. A button needs no test of its own for that. What an action does is tested without a window.

use moe_kit::WINDOW;
use moe_kit::check::hold;
use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::parts::part;
use rune::{ElementInfo, Env, Key, KeyEvent, Runtime};

const FRAME: f64 = 1.0 / 30.0;
const SHEETS: [&str; 5] = [
    "board-team",
    "board-rules",
    "board-base",
    "board-watch",
    "board-decisions",
];

fn get(rt: &Runtime<State>, is: impl Fn(&ElementInfo) -> bool) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && is(e))
}

fn is_open(rt: &Runtime<State>) -> bool {
    get(rt, |e| ["menu", "dialog", "alertdialog"].contains(&e.role)).is_some()
}

/// Lets it get still, and looks.
fn stop(rt: &mut Runtime<State>, at: &str) {
    for _ in 0..30 {
        rt.frame(FRAME);
    }
    hold(rt, part, at);
}

fn click(rt: &mut Runtime<State>, key: &str, at: &str) {
    let there = get(rt, |e| e.key.as_deref() == Some(key));
    assert!(there.is_some(), "{at}: no {key}");
    rt.click(key);
    stop(rt, at);
}

#[test]
fn the_menus_and_dialogs_open_and_close_and_keep_the_rules_of_the_screen() {
    let project = "project-more-/exemplo/proj-a";
    let stops: [&[&str]; 21] = [
        &["filter"],
        &["search"],
        &["more", "more-help"],
        &["more"],
        &["more", "more-notices"],
        &["new"],
        &["new", "new-group"],
        &["open-in"],
        &["detail"],
        &["conversation-plan"],
        &["talk-more"],
        &["talk-more", "talk-delete"],
        &["talk-more", "talk-github"],
        &[project],
        &[project, "project-move"],
        &[project, "project-branch"],
        &[project, "project-edit"],
        &[project, "project-remove"],
        &[project, "project-migrate"],
        &["group-more-0"],
        &["group-more-0", "group-rename"],
    ];
    std::thread::scope(|s| {
        for dark in [false, true] {
            s.spawn(move || {
                let host = TestHost::new(Scenario::Ready);
                let mut rt = app(window(vec![host.named("a")]))
                    .headless_runtime(WINDOW, Env::new(dark, 1.0));
                stop(&mut rt, "the window");
                click(&mut rt, "session-s0", "a conversation");
                // Closed, so the group is on screen.
                click(&mut rt, "fold-/exemplo/proj-a", "a closed project");
                for path in stops {
                    let at = format!("{path:?}, dark: {dark}");
                    for key in path {
                        click(&mut rt, key, &at);
                        assert!(is_open(&rt), "{at}: {key} opened nothing");
                    }
                    rt.key(KeyEvent::from(Key::Escape));
                    stop(&mut rt, &format!("{at}, closed"));
                    assert!(!is_open(&rt), "{at} stays open");
                }
                click(&mut rt, "board-in-/exemplo/proj-a", "the board");
                click(&mut rt, "board-queue", "the settings of the project");
                for key in SHEETS {
                    let at = format!("{key}, dark: {dark}");
                    click(&mut rt, key, &at);
                }
                click(&mut rt, "project-back", "the cards again");
                click(&mut rt, "more", "the menu of the account");
                click(&mut rt, "more-settings", "the settings");
                for path in [["set-page-devices", "set-revoke-d1"]] {
                    let at = format!("{path:?}, dark: {dark}");
                    for key in path {
                        // The devices are under the account and the computers: below the edge of the window.
                        rt.wheel(700.0, 500.0, -2000.0);
                        stop(&mut rt, &at);
                        click(&mut rt, key, &at);
                    }
                    assert!(is_open(&rt), "{at} opened nothing");
                    rt.key(KeyEvent::from(Key::Escape));
                    stop(&mut rt, &format!("{at}, closed"));
                    assert!(!is_open(&rt), "{at} stays open");
                }
                click(&mut rt, "set-back", "the settings, closed");
                click(&mut rt, "filter", "the filter");
                click(&mut rt, "filter-running", "a filtered list");
                assert!(!is_open(&rt), "a choice closes the menu");
                assert_eq!(host.wrote().len(), 1, "only the closed project is written");
            });
        }
    });
}
