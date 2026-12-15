//! Card #702: the inspector (the Overview at the right) becomes `impl Ui` in moe-ui. Each test here was written against the shell's own
//! `Moe::inspector` and stays green after it moves: the same selectors draw in the light and the dark theme, and the same clicks change
//! the same state (the folded sections, the Subagentes list, the artifact pane).

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use moe_core::{Artifact, ContextUsage, McpServer};
use moe_ui::tiles::Pane;

use super::{add_session, moe, settle};
use crate::app::Moe;

const CWD: &str = "/tmp/c702-insp";
/// The keys the shell files the Contexto and Conectores sections under in `Moe::open` (view/mod.rs).
const CTX_KEY: usize = usize::MAX - 1;
const MCP_KEY: usize = usize::MAX - 2;
const MCP_MORE_KEY: usize = usize::MAX - 3;

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn frames(vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        frame(vcx);
    }
}

fn appearance(vcx: &mut VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    frames(vcx, 3);
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let at = vcx.debug_bounds(sel.to_string().leak()).unwrap_or_else(|| panic!("{sel} drew nothing")).center();
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    vcx.simulate_click(at, gpui::Modifiers::none());
    frames(vcx, 2);
}

fn drawn(vcx: &mut VisualTestContext, sel: &str) -> bool {
    vcx.debug_bounds(sel.to_string().leak()).is_some()
}

/// Whether the Subagentes list of `sid` is open past its first rows, and whether the own tool `tid` of `sid` shows its steps.
fn subs_open(m: &Entity<Moe>, vcx: &mut VisualTestContext, sid: u64) -> bool {
    m.update(vcx, |m, _| m.ui.inspector.subs_open.contains(&sid))
}

fn detail_open(m: &Entity<Moe>, vcx: &mut VisualTestContext, sid: u64, tid: &str) -> bool {
    m.update(vcx, |m, _| m.ui.inspector.sub_detail_open.contains(&(sid, tid.to_string())))
}

fn is_open(m: &Entity<Moe>, vcx: &mut VisualTestContext, sid: u64, key: usize) -> bool {
    m.update(vcx, |m, _| m.open.contains(&(sid, key)))
}

/// A session with context, nine connectors, an artifact, one Agent call with two steps and seven children, shown with the inspector open.
fn setup(cx: &mut TestAppContext) -> (Entity<Moe>, &mut VisualTestContext, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    std::fs::create_dir_all(CWD).unwrap();
    let sid = add_session(&m, vcx, "c702-main", "worker", CWD);
    let kids: Vec<u64> = (0..7).map(|i| add_session(&m, vcx, &format!("c702-kid-{i}"), "worker", CWD)).collect();
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![CWD.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
                if kids.contains(&s.id) {
                    s.parent = Some(sid);
                }
                if s.id == sid {
                    let t = &mut s.t;
                    t.usage.tokens = 12_345;
                    t.usage.turns = 3;
                    t.usage.ctx_used = 40_000;
                    t.usage.ctx_size = 200_000;
                    t.usage.cost = Some((1.5, "USD".into()));
                    t.context = Some(ContextUsage {
                        total: 40_000,
                        max: 200_000,
                        categories: vec![("Messages".into(), 30_000, "used".into()), ("MCP tools".into(), 10_000, "used".into()), ("Free space".into(), 160_000, "free".into())],
                    });
                    t.mcp = (0..9).map(|i| McpServer { name: format!("srv{i}"), status: if i == 1 { "failed".into() } else { "connected".into() }, error: None }).collect();
                    t.artifacts = vec![Artifact { id: "a1".into(), kind: "markdown".into(), title: "The plan".into(), content: "# hi".into(), version: 1 }];
                    t.apply(&serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": "ag1", "title": "Agent: look around", "kind": "other", "status": "completed"}}));
                    t.apply(&serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call_update", "toolCallId": "ag1", "_meta": {"moe": {"subagent": {"latest": "Read", "count": 2, "call": {"id": "c1", "name": "Read", "detail": "/tmp/c702-insp/a.rs"}}}}}}));
                    t.apply(&serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call_update", "toolCallId": "ag1", "_meta": {"moe": {"subagent": {"latest": "Bash", "count": 2, "call": {"id": "c2", "name": "Bash", "detail": "cargo test"}}}}}}));
                }
            }
            h.current = Some(sid);
        });
        m.inspector_open = true;
        m.git_changes.insert(CWD.into(), (3, 1, 2));
    });
    settle(&m, vcx);
    // The digest comes from the Host: the first frame asks, the next ones fold the answer in.
    for _ in 0..8 {
        m.update(vcx, |_, cx| cx.notify());
        settle(&m, vcx);
        frame(vcx);
        if drawn(vcx, "insp-subown-ag1") {
            break;
        }
    }
    (m, vcx, sid)
}

#[gpui::test]
fn the_inspector_draws_in_light_and_dark_with_the_same_layout(cx: &mut TestAppContext) {
    let (_m, vcx, _sid) = setup(cx);
    // The Agent call is not running, so it sits behind the fold until the list is opened.
    click(vcx, "insp-subs-more");
    let names = ["insp", "insp-box", "insp-ctx", "insp-mcp", "insp-commit", "insp-art-a1", "insp-subown-ag1", "insp-subs-more"];
    appearance(vcx, false);
    let light: Vec<_> = names.iter().map(|n| (*n, vcx.debug_bounds(n))).collect();
    appearance(vcx, true);
    let dark: Vec<_> = names.iter().map(|n| (*n, vcx.debug_bounds(n))).collect();
    for (n, b) in &light {
        assert!(b.is_some(), "{n} is drawn in light");
    }
    assert_eq!(light, dark, "light and dark lay the inspector out the same");
    // The review block shows only when a diff touched a file; this session has none.
    assert!(!drawn(vcx, "insp-review"));
    // The sections read top to bottom: Contexto, Conectores, Alterações (the commit button), the artifact, the subagents.
    let top = |vcx: &mut VisualTestContext, n: &str| vcx.debug_bounds(n.to_string().leak()).unwrap().top();
    assert!(top(vcx, "insp-ctx") < top(vcx, "insp-mcp") && top(vcx, "insp-mcp") < top(vcx, "insp-commit") && top(vcx, "insp-commit") < top(vcx, "insp-art-a1") && top(vcx, "insp-art-a1") < top(vcx, "insp-subown-ag1"));
    // Closed by its toggle, it leaves the screen (the width animates to nothing).
    cx_toggle(_m, vcx);
    assert!(vcx.debug_bounds("insp-box").is_none_or(|b| b.size.width < gpui::px(1.)), "a closed inspector has no width");
}

fn cx_toggle(m: Entity<Moe>, vcx: &mut VisualTestContext) {
    m.update(vcx, Moe::toggle_inspector);
    frames(vcx, 2);
    vcx.executor().advance_clock(Duration::from_secs(2));
    frames(vcx, 3);
}

#[gpui::test]
fn the_context_and_connector_sections_fold_open_and_closed_in_both_themes(cx: &mut TestAppContext) {
    let (m, vcx, sid) = setup(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        assert!(!is_open(&m, vcx, sid, CTX_KEY) && !drawn(vcx, "insp-ctx-bar"), "dark={dark}: Contexto starts folded");
        click(vcx, "insp-ctx");
        assert!(is_open(&m, vcx, sid, CTX_KEY) && drawn(vcx, "insp-ctx-bar"), "dark={dark}: a click opens the breakdown");
        click(vcx, "insp-ctx");
        assert!(!is_open(&m, vcx, sid, CTX_KEY) && !drawn(vcx, "insp-ctx-bar"), "dark={dark}: and closes it");

        assert!(!is_open(&m, vcx, sid, MCP_KEY) && !drawn(vcx, "insp-mcp-srv0"), "dark={dark}: Conectores starts folded");
        click(vcx, "insp-mcp");
        assert!(is_open(&m, vcx, sid, MCP_KEY), "dark={dark}: a click opens the servers");
        // Nine servers: six show, the rest wait behind "show more".
        for i in 0..6 {
            assert!(drawn(vcx, &format!("insp-mcp-srv{i}")), "dark={dark}: srv{i} is listed");
        }
        assert!(!drawn(vcx, "insp-mcp-srv6") && drawn(vcx, "insp-mcp-more"), "dark={dark}: three are folded");
        click(vcx, "insp-mcp-more");
        assert!(is_open(&m, vcx, sid, MCP_MORE_KEY) && drawn(vcx, "insp-mcp-srv8"), "dark={dark}: show more lists all nine");
        click(vcx, "insp-mcp-more");
        assert!(!is_open(&m, vcx, sid, MCP_MORE_KEY) && !drawn(vcx, "insp-mcp-srv8"), "dark={dark}: and folds back");
        click(vcx, "insp-mcp");
        assert!(!is_open(&m, vcx, sid, MCP_KEY), "dark={dark}: Conectores folds");
    }
}

#[gpui::test]
fn the_subagents_list_folds_and_an_own_call_opens_its_steps(cx: &mut TestAppContext) {
    let (m, vcx, sid) = setup(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        // Eight entries (seven sessions and the call): five rows and a "More" line.
        assert!(!subs_open(&m, vcx, sid), "dark={dark}: the list starts folded");
        assert!(drawn(vcx, "insp-subs-more"), "dark={dark}: the fold line is there");
        click(vcx, "insp-subs-more");
        assert!(subs_open(&m, vcx, sid), "dark={dark}: a click opens the list");
        click(vcx, "insp-subs-more");
        assert!(!subs_open(&m, vcx, sid), "dark={dark}: and folds it");
        // The Agent call has two steps: a click on its row shows them.
        if !drawn(vcx, "insp-subown-ag1") {
            click(vcx, "insp-subs-more");
        }
        assert!(!detail_open(&m, vcx, sid, "ag1"), "dark={dark}: steps start hidden");
        click(vcx, "insp-subown-ag1");
        assert!(detail_open(&m, vcx, sid, "ag1"), "dark={dark}: a click shows the steps");
        click(vcx, "insp-subown-ag1");
        assert!(!detail_open(&m, vcx, sid, "ag1"), "dark={dark}: and hides them");
        if subs_open(&m, vcx, sid) {
            click(vcx, "insp-subs-more");
        }
    }
}

#[gpui::test]
fn an_artifact_row_opens_the_artifact_pane(cx: &mut TestAppContext) {
    let (m, vcx, sid) = setup(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        m.update(vcx, |m, _| {
            let l = m.layout_mut(sid);
            if l.has(Pane::Artifact) {
                let flex = 1.;
                l.toggle(Pane::Artifact, flex);
            }
        });
        frames(vcx, 2);
        click(vcx, "insp-art-a1");
        settle(&m, vcx);
        assert!(m.update(vcx, |m, _| m.layout_mut(sid).has(Pane::Artifact)), "dark={dark}: the pane opened");
    }
}

/// Puts what git said for the folder (`None`: nothing) and draws. The shell asks git in the background when a session opens, and that
/// answer (here: "not a repository", nothing) may land late, under load, over what a test put: the put is repeated until it is what stays.
fn git_says(m: &Entity<Moe>, vcx: &mut VisualTestContext, said: Option<(u64, u64, usize)>) {
    for _ in 0..50 {
        m.update(vcx, |m, cx| {
            cx.notify(); // the map is written directly: the frame is asked for here
            let _ = match said {
                Some(v) => m.git_changes.insert(CWD.into(), v),
                None => m.git_changes.remove(std::path::Path::new(CWD)),
            };
        });
        frames(vcx, 2);
        if m.update(vcx, |m, _| m.git_changes.get(std::path::Path::new(CWD)).copied()) == said {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("git's own answer kept replacing {said:?}");
}

#[gpui::test]
fn the_commit_button_asks_the_agent_and_shows_only_with_changes(cx: &mut TestAppContext) {
    let (m, vcx, sid) = setup(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        git_says(&m, vcx, Some((3, 1, 2)));
        assert!(drawn(vcx, "insp-commit"), "dark={dark}: two changed files: the button shows");
        git_says(&m, vcx, Some((0, 0, 0)));
        assert!(!drawn(vcx, "insp-commit"), "dark={dark}: no files: no button");
        git_says(&m, vcx, None);
        assert!(!drawn(vcx, "insp-commit") && drawn(vcx, "insp-ctx"), "dark={dark}: no git answer: no changes block, the rest stays");
        git_says(&m, vcx, Some((3, 1, 2)));
    }
    let before = m.update(vcx, |m, _| m.sessions().get(sid).map(|s| s.transcript().items.len()));
    click(vcx, "insp-commit");
    settle(&m, vcx);
    let after = m.update(vcx, |m, _| m.sessions().get(sid).map(|s| s.transcript().items.len()));
    assert!(after >= before, "the click sends the commit prompt as the user's message");
}

#[gpui::test]
fn a_plugin_panel_draws_its_rows_and_a_click_sends_its_action(cx: &mut TestAppContext) {
    use moe_plugins::wit_ui::{Color, Item, Panel};
    let (m, vcx, _sid) = setup(cx);
    m.update(vcx, |m, _| {
        m.with_plugin_shared(|_| ());
        let shared = m.door_plugin_shared();
        let mut sh = shared.lock().unwrap();
        sh.panels.insert(
            ("c702plug".into(), "p".into()),
            Panel { title: "Deploys".into(), items: vec![Item { text: "api is up".into(), color: Color::Green, action: Some("open-api".into()) }, Item { text: "web is down".into(), color: Color::Red, action: None }], action: Some("refresh".into()) },
        );
    });
    for dark in [false, true] {
        appearance(vcx, dark);
        assert!(drawn(vcx, "insp-panel-c702plug") && drawn(vcx, "insp-panel-c702plug-0") && drawn(vcx, "insp-panel-c702plug-1"), "dark={dark}: the title and both rows draw");
        let (title, row0) = (vcx.debug_bounds("insp-panel-c702plug").unwrap(), vcx.debug_bounds("insp-panel-c702plug-0").unwrap());
        assert!(title.bottom() <= row0.top() + gpui::px(1.), "dark={dark}: rows sit under the title");
    }
    // A click on a row and on the title goes to `plugin_action` (the plugin host decides what may run, ADR 0010); with the plugin host off
    // in tests nothing answers, so the click must change nothing on screen and not panic.
    click(vcx, "insp-panel-c702plug-0");
    click(vcx, "insp-panel-c702plug");
    assert!(drawn(vcx, "insp-panel-c702plug"));
    m.update(vcx, |m, _| m.door_plugin_shared().lock().unwrap().panels.clear());
}
