//! The page of the code (MOE-1505): whose copy of the project is looked at, the folders and the files that are open, and the text of the one
//! on screen. What it looks like is in `view/code.rs`.

use std::collections::BTreeSet;

use rune::{TextEdit, Tx};

use crate::app::State;
use crate::files::{self, Line, Shelf};
use crate::model::{Event, Read};
use crate::sheets::Place;

/// Where the text of the file scrolls, and the line of it the caret is in.
pub(crate) const SCROLL: &str = "code-scroll";
pub(crate) const AT: &str = "code-at";

#[derive(Default)]
pub struct Code {
    /// The project all this is of.
    of: Option<String>,
    /// The copy, by its name in `ListWorktrees`. `None`: the project's own.
    pub copy: Option<String>,
    /// The files that are open, in the order they were opened.
    pub tabs: Vec<String>,
    pub folders: BTreeSet<String>,
    /// The copies are in the place of the files, to choose one.
    pub picks: bool,
    /// A conversation of the project is beside the file.
    pub talk: bool,
    pub text: TextEdit,
    /// What `text` is of.
    shown: Option<Place>,
}

impl Code {
    /// The text of this file is here.
    pub(crate) fn has(&self, path: &str) -> bool {
        (self.shown.as_ref()).is_some_and(|(copy, at)| *copy == self.copy && at == path)
    }
}

/// The page was opened: what was open in this project the last time is still there.
pub(crate) fn enter(s: &mut State, now: f64, project: &str) {
    if s.code.of.as_deref() != Some(project) {
        s.code = Code {
            of: Some(project.into()),
            ..Code::default()
        };
    }
    s.send(now, Event::Again(Read::Trees(project.into())));
    let all = Read::Files(project.into(), s.code.copy.clone());
    s.send(now, Event::Again(all));
}

/// A file goes on the screen: it has a tab, and the folders it is in are open.
pub(crate) fn opened(s: &mut State, path: &str) {
    if !s.code.tabs.iter().any(|t| t == path) {
        s.code.tabs.push(path.into());
    }
    let parents = path
        .match_indices('/')
        .map(|(at, _)| path[..at].to_string());
    s.code.folders.extend(parents);
    s.code.picks = false;
}

/// Closes a tab. The one beside it comes when it was on the screen.
pub(crate) fn shut(s: &mut State, now: f64, path: &str) {
    let Some(at) = s.code.tabs.iter().position(|t| t == path) else {
        return;
    };
    s.code.tabs.remove(at);
    if s.files.path.as_deref() == Some(path) {
        s.files.path = None;
        let next = at.min(s.code.tabs.len().saturating_sub(1));
        if let Some(next) = s.code.tabs.get(next).cloned() {
            files::read(s, now, next);
        }
    }
}

/// Looks at another copy of the project. The file on the screen is the one of that copy from then on.
pub(crate) fn choose(s: &mut State, now: f64, copy: Option<String>) {
    let Some(project) = s.model.focused().map(String::from) else {
        return;
    };
    (s.code.copy, s.code.picks) = (copy, false);
    enter(s, now, &project);
    if let Some(path) = s.files.path.clone() {
        files::read(s, now, path);
    }
}

/// Shows or hides the conversation beside the file: the one that is open, when it is of this project, or else the orchestrator's.
pub(crate) fn talk(s: &mut State, now: f64) {
    s.code.talk = !s.code.talk;
    let project = s.model.focused().map(String::from);
    if !s.code.talk || s.model.project_here() == project {
        return;
    }
    let first = |project: &String| {
        let of = crate::project::orchestrator(s, project).or_else(|| files::last_talk(s, project));
        of.map(|t| t.session_id.clone())
    };
    if let Some(id) = project.as_ref().and_then(first) {
        // A conversation takes the place of the page it is asked from. This one comes beside it.
        let page = std::mem::take(&mut s.files);
        s.send(now, Event::Open(id));
        s.files = page;
    }
}

/// On a phone the conversation is over the file.
pub(crate) fn talk_is_over(s: &State) -> bool {
    s.phone.get() && s.code.talk && s.files.shelf == Some(Shelf::Source)
}

/// The text that came goes in the editor, and the line that was looked for comes in sight.
pub(crate) fn follow(s: &mut State, tx: &mut Tx) -> bool {
    if s.files.shelf != Some(Shelf::Source) {
        return false;
    }
    let Some((place, file)) = &s.model.sheets.file else {
        return false;
    };
    let Some(file) = file.shown() else {
        return false;
    };
    let other = s.code.shown.as_ref() != Some(place);
    let new = other || s.code.text.text != file.text;
    if new {
        // The same file, as an agent left it: the caret stays where it was.
        let at = if other { 0 } else { s.code.text.focus };
        s.code.text = TextEdit::new(file.text.clone());
        s.code.text.set_caret(file.text.floor_char_boundary(at));
        s.code.shown = Some(place.clone());
    }
    let here = s.files.path.as_deref().is_some_and(|p| s.code.has(p));
    if let Some(line) = s.files.line.take_if(|_| here) {
        let text = &s.code.text.text;
        let mut ends = text.match_indices('\n').map(|(at, _)| at + 1);
        let at = line
            .checked_sub(2)
            .map_or(0, |n| ends.nth(n).unwrap_or(text.len()));
        s.code.text.set_caret(at);
        tx.scroll_center_in(SCROLL, AT);
        return true;
    }
    new
}

/// The files as a tree: each line with how deep it is, and only what is in the folders that are `open`. A folder is said by its whole path.
pub(crate) fn tree(all: &[String], open: &BTreeSet<String>) -> Vec<(u8, Line)> {
    fn under(all: &[String], open: &BTreeSet<String>, to: &mut Vec<(u8, Line)>, at: (&str, u8)) {
        let (folder, deep) = at;
        for line in files::lines(all, Shelf::Source, folder, "") {
            let Line::Folder(name, n) = line else {
                to.push((deep, line));
                continue;
            };
            let path = format!("{folder}{name}");
            let is_open = open.contains(&path);
            let inside = format!("{path}/");
            to.push((deep, Line::Folder(path, n)));
            if is_open {
                under(all, open, to, (&inside, deep.saturating_add(1)));
            }
        }
    }
    let mut lines = Vec::new();
    under(all, open, &mut lines, ("", 0));
    lines
}

/// The line and the letter of it where the caret is, from 1.
pub(crate) fn caret(edit: &TextEdit) -> (usize, usize) {
    let before = &edit.text[..edit.focus];
    let line = before.rsplit('\n').next().unwrap_or_default();
    (before.matches('\n').count() + 1, line.chars().count() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_is_open_has_its_own_under_it() {
        let all = ["Cargo.toml", "docs/a.md", "src/loja/x.rs", "src/loja.rs"];
        let all = all.map(String::from);
        let said = |open: &[&str]| -> Vec<String> {
            let open = open.iter().map(|f| (*f).to_string()).collect();
            let line = |(deep, l): (u8, Line)| match l {
                Line::Folder(path, n) => format!("{deep} {path}/ {n}"),
                Line::File(path) => format!("{deep} {path}"),
            };
            tree(&all, &open).into_iter().map(line).collect()
        };
        assert_eq!(said(&[]), ["0 docs/ 1", "0 src/ 2", "0 Cargo.toml"]);
        assert_eq!(
            said(&["src", "src/loja"]),
            [
                "0 docs/ 1",
                "0 src/ 2",
                "1 src/loja/ 1",
                "2 src/loja/x.rs",
                "1 src/loja.rs",
                "0 Cargo.toml"
            ]
        );
    }

    #[test]
    fn the_caret_is_told_by_its_line_and_its_letter() {
        let mut edit = TextEdit::new("a\nção\n");
        edit.set_caret(0);
        assert_eq!(caret(&edit), (1, 1));
        edit.set_caret("a\nçã".len());
        assert_eq!(caret(&edit), (2, 3));
    }
}
