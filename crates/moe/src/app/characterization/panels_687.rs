//! Card #687: the panels of the dock are `impl Ui` in moe-ui, one at a time. Each test here was written against the shell's own panel
//! and stays green after it moves: the same selectors draw in the light and the dark theme, and the same clicks change the same state.

use gpui::TestAppContext;
use moe_core::{BgTask, TaskStatus};
use moe_ui::tiles::Pane;

use super::{add_session, moe};

fn bg(id: &str, parent: Option<&str>, status: TaskStatus, summary: &str) -> BgTask {
    BgTask { id: id.into(), kind: String::new(), title: format!("title {id}"), status, started_at: 1, ended_at: None, duration_ms: Some(2000), summary: summary.into(), output_file: None, parent: parent.map(str::to_string) }
}

/// A click in the middle of what `sel` drew.
fn click(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drew nothing")).center();
    vcx.simulate_click(at, gpui::Modifiers::none());
}

#[gpui::test]
fn the_tasks_pane_draws_in_light_and_dark_and_its_rows_fold(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c687-tasks";
    let boss = add_session(&m, vcx, "c687-boss", "coordinator", cwd);
    let kid = add_session(&m, vcx, "c687-kid", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
                if s.id == kid {
                    s.parent = Some(boss);
                }
                if s.id == boss {
                    s.t.tasks = vec![bg("run", None, TaskStatus::Running, "doing it"), bg("sub", Some("run"), TaskStatus::Running, ""), bg("end", None, TaskStatus::Failed, "boom")];
                }
            }
            h.current = Some(boss);
        });
    });
    for mode in ["light", "dark"] {
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            m.ui.tasks.open.clear();
            m.ui.tasks.done_closed = false;
            if !m.layout_mut(boss).has(Pane::Tasks) {
                m.toggle_pane(Pane::Tasks, window, cx);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        for sel in ["bg-running", "bg-finished", "bg-row-run", "bg-row-sub", "bg-row-end"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{mode}: {sel} draws");
        }
        assert!(vcx.debug_bounds(format!("task-kid-{kid}").leak()).is_some(), "{mode}: the child session is listed");
        // A click on a task opens its summary; again closes it.
        let before = vcx.debug_bounds("bg-row-end").expect("row").size;
        click(vcx, "bg-row-end");
        vcx.run_until_parked();
        assert!(m.update(vcx, |m, _| m.ui.tasks.open.contains("end")), "{mode}: the click opens the task");
        assert_eq!(vcx.debug_bounds("bg-row-end").expect("row").size, before, "{mode}: the row keeps its size");
        click(vcx, "bg-row-end");
        vcx.run_until_parked();
        assert!(!m.update(vcx, |m, _| m.ui.tasks.open.contains("end")), "{mode}: the second click closes it");
        // "Concluído" folds: its rows leave.
        click(vcx, "bg-finished");
        vcx.run_until_parked();
        assert!(m.update(vcx, |m, _| m.ui.tasks.done_closed), "{mode}: the finished section folds");
        assert!(vcx.debug_bounds("bg-row-end").is_none(), "{mode}: a folded section hides its rows");
        // A click on the child session goes to it.
        click(vcx, format!("task-kid-{kid}").leak());
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| m.current_id()), Some(kid), "{mode}: the click selects the child");
        m.update(vcx, |m, cx| m.select(boss, cx));
        vcx.run_until_parked();
    }
}

#[gpui::test]
fn the_side_pane_draws_in_light_and_dark_empty_and_with_a_conversation(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c687-side";
    let main = add_session(&m, vcx, "c687-main", "worker", cwd);
    let side = add_session(&m, vcx, "c687-side", "side", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(main);
        });
    });
    for mode in ["light", "dark"] {
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            m.panels.sides().remove(&main);
            if !m.layout_mut(main).has(Pane::Side) {
                m.toggle_pane(Pane::Side, window, cx);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        for sel in ["side-scroll", "side-input", "side-empty"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{mode}: {sel} draws with no side conversation");
        }
        m.update(vcx, |m, cx| {
            m.with_host(move |h| {
                let s = h.sessions.iter_mut().find(|s| s.id == side).expect("side session");
                if s.t.items.is_empty() {
                    s.t.push_user("what is this?".into(), vec![]);
                }
            });
            m.panels.sides().insert(main, side);
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("side-empty").is_none(), "{mode}: a conversation replaces the empty text");
        assert!(vcx.debug_bounds("side-user-0").is_some(), "{mode}: the user's message draws");
        assert!(vcx.debug_bounds("side-input").is_some(), "{mode}: the input stays");
    }
}

fn changes_fixture(cx: &mut TestAppContext) -> (gpui::Entity<super::Moe>, &mut gpui::VisualTestContext, u64) {
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c687-changes-none";
    let sid = add_session(&m, vcx, "c687-changes", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(sid);
        });
    });
    (m, vcx, sid)
}

/// What a git read would have left in the pane: no git runs (the data is fresh, and the open file's diff is already there).
fn seed_changes(m: &gpui::Entity<super::Moe>, vcx: &mut gpui::VisualTestContext, sid: u64, branch: &str, staged: &[&str]) {
    let (branch, staged) = (branch.to_string(), staged.iter().map(ToString::to_string).collect::<std::collections::HashSet<_>>());
    m.update(vcx, |m, cx| {
        let scope = (sid, m.sessions().get(sid).map(|s| s.cwd().to_path_buf()).expect("session"));
        m.panels.set_changes_for_test(scope, vec![("a.rs".into(), 3, 1), ("b.rs".into(), 0, 5), ("new.md".into(), 0, 0)], branch, staged, vec!["new.md".into()]);
        cx.notify();
    });
}

#[gpui::test]
fn the_changes_pane_draws_in_light_and_dark_and_its_rows_answer(cx: &mut TestAppContext) {
    let (m, vcx, sid) = changes_fixture(cx);
    for mode in ["light", "dark"] {
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            if !m.layout_mut(sid).has(Pane::Changes) {
                m.toggle_pane(Pane::Changes, window, cx);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        seed_changes(&m, vcx, sid, "feat/x", &["a.rs"]);
        m.update(vcx, |m, _| m.ui.changes.open = None);
        vcx.run_until_parked();
        for sel in ["chg-header", "chg-commit-box", "chg-row-a.rs", "chg-row-b.rs", "chg-row-new.md", "chg-stage-a.rs"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{mode}: {sel} draws");
        }
        assert!(vcx.debug_bounds("chg-diff").is_none(), "{mode}: no diff before a file is open");
        // A click on a row opens its file; the diff the shell read of that file (already there: no git runs) is on screen with its lines.
        m.update(vcx, |m, _| m.panels.set_change_diff_for_test("a.rs", "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n x\n-old\n+new\n"));
        click(vcx, "chg-row-a.rs");
        assert_eq!(m.update(vcx, |m, _| m.ui.changes.open.clone()).as_deref(), Some("a.rs"), "{mode}: the click opens the file");
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("chg-diff").is_some(), "{mode}: the diff draws");
        let lines = (0..9).filter(|i| vcx.debug_bounds(format!("chg-line-{i}").leak()).is_some()).count();
        assert_eq!(lines, 7, "{mode}: one row per diff line");
        // A pending review comment sits under its line, the send bar shows, and the editor opens on another line.
        let comment = |kind, no, line: &str, body: &str| moe_ui::diff::Comment { file: "a.rs".into(), kind, no, line: line.into(), body: body.into() };
        m.update(vcx, |m, cx| {
            m.ui.changes.comments.entry(sid).or_default().push(comment(moe_ui::diff::Kind::Add, 2, "+new", "rename"));
            m.ui.changes.comment_edit = Some(comment(moe_ui::diff::Kind::Del, 2, "-old", ""));
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("chg-send").is_some(), "{mode}: a pending comment shows the send bar");
        assert!(vcx.debug_bounds("chg-comment-marker").is_some(), "{mode}: the comment sits under its line");
        assert!(vcx.debug_bounds("chg-comment-editor").is_some(), "{mode}: the editor opens under the line being commented");
        m.update(vcx, |m, cx| {
            m.ui.changes.comments.remove(&sid);
            m.ui.changes.comment_edit = None;
            cx.notify();
        });
        vcx.run_until_parked();
        // The second click closes it.
        click(vcx, "chg-row-a.rs");
        assert_eq!(m.update(vcx, |m, _| m.ui.changes.open.clone()), None, "{mode}: the second click closes the file");
    }
}
