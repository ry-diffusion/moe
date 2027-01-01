//! What the panes beside a conversation ask of the Host, once each, over the real one (part of `actions.rs`): a real shell and a real repository.

use std::path::Path;

use moe_proto::Command;
use moe_ui::app::Surface;
use moe_ui::bare::Bare;
use moe_ui::model::Event;
use moe_ui::writes::End;

use super::{Moe, Person, folder};

/// The words on the screen of the shell.
fn screen(w: &Bare) -> String {
    let rows = w.model.panes.screen().and_then(|s| s.rows.as_deref());
    let runs = rows.unwrap_or_default().iter().flatten();
    runs.map(|r| r.text.as_str()).collect()
}

fn git(dir: &Path, args: &[&str]) {
    let mut git = std::process::Command::new("git");
    let done = git.arg("-C").arg(dir).args(args).status().unwrap();
    assert!(done.success(), "{args:?}");
}

/// The agent of the open conversation sleeps, so what is sent to it waits. It ends with no pane open and the repository clean.
pub(super) fn panels(p: &mut Person, moe: &Moe, dir: &Path, one: &str) {
    places(p);
    terminal(p);
    changes(p, moe, dir, one);
    p.starts("panel-activity");
    p.until("what the agent did", |w| {
        w.model.panes.digest.shown().is_some()
    });
    p.starts("panel-close");

    p.starts("panel-tasks");
    p.until("the tasks", |w| w.model.panes.tasks.shown().is_some());
    p.starts("tasks-edit");
    let text = "[[task]]\nname = \"greet\"\ncmd = \"echo hi\"\n";
    p.w.save_tasks(text);
    let saves = |c: &Command| matches!(c, Command::SetProjectTasks { .. });
    assert_eq!(moe.times_sent(saves), 1);
    p.taken("tasks-edit");
    p.until("the new task", |w| {
        let all = w.model.panes.tasks.shown();
        all.is_some_and(|t| t.tasks.iter().any(|t| t.name == "greet"))
    });
    p.starts("panel-tasks");
}

fn places(p: &mut Person) {
    for id in [
        "panel-terminal-beside",
        "panel-changes-beside",
        "panel-tasks-beside",
    ] {
        // Each is a tab of its own, about the conversation that was there (MOE-1573).
        p.starts(id);
        assert!(moe_ui::panel::page(&p.w).is_some(), "{id} has a tab");
        p.starts("column-close");
        assert!(moe_ui::panel::page(&p.w).is_none(), "the conversation is there");
    }
    p.starts("panel-side");
    p.starts("panel-activity");
    for id in ["panel-tile", "panel-popup", "panel-dock", "panel-split"] {
        p.starts(id);
    }
    p.starts("panel-hide");
    p.starts("panel-hide");
    p.starts("panel-close");
    p.starts("panel-close");
}

fn terminal(p: &mut Person) {
    p.starts("panel-terminal");
    let shell = |w: &Bare| w.model.panes.tab().is_some_and(|t| t.running);
    p.until("a shell", shell);
    p.w.paste_in_terminal("echo $((40 + 2))-moe\n");
    p.until("what the shell said", |w| screen(w).contains("42-moe"));
    let clipboard = rune::clipboard::memory();
    p.w.runtime().use_clipboard(&clipboard);
    p.starts("term-copy");
    assert!(clipboard.text().unwrap().contains("42-moe"));

    let first = p.w.model.panes.tab().unwrap().tab.clone();
    p.does("term-new");
    let was = first.clone();
    p.until("another shell", move |w| {
        w.model.panes.tab().is_some_and(|t| t.tab != was)
    });
    p.starts("term-close");
    p.w.yes();
    p.taken("term-close");
    p.until("the first one", move |w| {
        w.model.panes.tab().is_some_and(|t| t.tab == first)
    });
    p.starts("term-close");
    p.w.yes();
    p.taken("term-close");
    p.starts("panel-terminal");
}

fn changes(p: &mut Person, moe: &Moe, dir: &Path, one: &str) {
    std::fs::write(dir.join("vitrine.rs"), "pub fn vitrine() {}\n").unwrap();
    p.starts("panel-changes");
    let files = |n: usize| {
        move |w: &Bare| {
            let all = w.model.panes.changes.shown();
            all.is_some_and(|c| c.files.len() == n)
        }
    };
    // Loading, failed or ready, and which files.
    p.until_telling("the new file", files(1), |w| {
        format!("{:?}", w.model.panes.changes.load)
    });
    p.w.open_change("vitrine.rs");
    p.until("its lines", |w| !w.model.panes.lines.is_empty());
    p.starts("changes-select");
    p.starts("changes-select");
    let clipboard = rune::clipboard::memory();
    p.w.runtime().use_clipboard(&clipboard);
    p.starts("changes-copy");
    assert!(clipboard.text().unwrap().contains("+pub fn vitrine() {}"));

    let line = p.w.model.panes.lines.iter().position(|l| l.commentable());
    p.w.comment(line.unwrap(), "Falta um teste.");
    p.w.review();
    p.taken("the comments");
    assert_eq!(p.w.comments(), 0);
    p.does("changes-suggest");
    let key = one.to_string();
    let forget = move |h: &mut moe_host::host::Host| {
        let s = h.sessions.iter_mut().find(|s| s.key == key).unwrap();
        std::mem::take(&mut s.queued).len()
    };
    let waited = moe.actor.handle().test_call("queued", forget).unwrap();
    assert_eq!(waited, 2, "the comments and the question for the words");

    p.w.send(Event::Write(Command::SetBlastRadius { on: false }));
    p.taken("the blast radius is off");
    p.starts("changes-blast");
    p.does("changes-blast-on");
    let audit = moe_ui::actions::find("changes-audit").unwrap();
    p.until("what else it touches", |w| audit.blocked(w).is_none());
    p.starts("changes-audit");
    let words = p.w.model.draft().unwrap().text.text.clone();
    assert!(words.contains("vitrine.rs"), "{words}");
    p.w.write("");

    p.does("changes-stage-all");
    p.until("staged", |w| {
        let all = w.model.panes.changes.shown();
        all.is_some_and(|c| c.files.iter().all(|f| f.staged))
    });
    p.w.commit_message("Uma vitrine");
    p.starts("changes-commit");
    assert_eq!(p.w.surface, Some(Surface::CommitBase), "it is on the base");
    p.w.yes();
    p.taken("changes-commit");
    p.until("nothing to commit", files(0));

    let far = folder("longe", false);
    git(&far, &["init", "-q", "--bare"]);
    let web = "https://github.com/exemplo/loja.git";
    git(dir, &["remote", "add", "origin", web]);
    let to = far.to_str().unwrap();
    git(dir, &["remote", "set-url", "--push", "origin", to]);
    p.does("changes-push");
    let site = |w: &Bare| {
        let all = w.model.panes.changes.shown();
        all.is_some_and(|c| c.has_upstream && c.site.as_deref() == Some("github"))
    };
    p.until("the branch is there", site);
    p.starts("changes-pr");
    let page = |c: &Command| matches!(c, Command::GetPullRequestPage { .. });
    assert_eq!(moe.times_sent(page), 1);
    // The Host gives the page; a test has no browser to open it in.
    p.until("the page", |w| w.model.pending.is_empty());
    let refused = |n: &moe_ui::writes::Notice| matches!(n.end, End::Refused(_));
    let told = &p.w.model.notices;
    assert!(!told.iter().any(refused), "{told:?}");
    for id in told.iter().map(|n| n.id).collect::<Vec<_>>() {
        p.w.send(Event::Dismiss(id));
    }
    git(dir, &["remote", "remove", "origin"]);
    std::fs::remove_dir_all(far).unwrap();
    p.starts("panel-changes");
}
