//! The files of a project on its pages: the documents by what they are, the skills and the source. Each is a shelf: a folder of the project
//! that is walked, with one file open beside it. What they look like is in `view/files.rs`.

use moe_proto::SymbolKind;
use rune::{TextEdit, Tx};

use crate::app::State;
use crate::code;
use crate::model::{Event, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shelf {
    Decisions,
    Logbook,
    Machines,
    Source,
    /// The names in its source, and who uses each. The file that is open is one of them, by its id in the map.
    Symbols,
    Skills,
    /// The MCP servers, as the last conversation of the project has them.
    Servers,
    /// What goes on in the project now (MOE-1584). No file is walked there.
    Overview,
}

impl Shelf {
    pub const DOCS: &[Shelf] = &[Shelf::Decisions, Shelf::Logbook, Shelf::Machines];

    pub fn slug(self) -> &'static str {
        match self {
            Shelf::Decisions => "decisions",
            Shelf::Logbook => "logbook",
            Shelf::Machines => "state-machines",
            Shelf::Source => "source",
            Shelf::Symbols => "symbols",
            Shelf::Skills => "skills",
            Shelf::Servers => "mcp",
            Shelf::Overview => "overview",
        }
    }

    /// The one with this slug. The copies had a page of their own, which a window may have kept.
    pub fn of(slug: &str) -> Option<Self> {
        let slug = if slug == "worktrees" { "source" } else { slug };
        let others = [
            Shelf::Source,
            Shelf::Symbols,
            Shelf::Skills,
            Shelf::Servers,
            Shelf::Overview,
        ];
        let mut all = Shelf::DOCS.iter().copied().chain(others);
        all.find(|s| s.slug() == slug)
    }

    /// The folder it is, inside the project.
    pub fn folder(self) -> &'static str {
        match self {
            Shelf::Decisions => "docs/adr/",
            Shelf::Logbook => "docs/logbook/",
            Shelf::Machines => "docs/state-machines/",
            Shelf::Source | Shelf::Symbols | Shelf::Servers | Shelf::Overview => "",
            Shelf::Skills => ".moe/skills/",
        }
    }

    /// The last one written is the one that is looked for.
    fn newest_first(self) -> bool {
        matches!(self, Shelf::Decisions | Shelf::Logbook)
    }
}

#[derive(Default)]
pub struct Files {
    /// The one in the place of what was on the screen.
    pub shelf: Option<Shelf>,
    /// The folder that is open, from the start of the project and with a `/` at its end.
    pub folder: String,
    /// The file that is open.
    pub path: Option<String>,
    /// The line of it that was looked for, from 1, until it is in sight.
    pub line: Option<usize>,
    pub query: TextEdit,
    /// Of the symbols, only the ones of this kind.
    pub kind: Option<SymbolKind>,
    /// How many times more of who uses it was asked for.
    pub pages: usize,
    /// Only who uses it in this part of the project.
    pub part: Option<String>,
    /// Of the diary, only what this one did, and only what is of this kind.
    pub who: Option<String>,
    pub what: Option<String>,
    /// The reading of the map that the open symbol is from.
    pub rev: u64,
    /// Of the overview: the project, and how many of its issues had ended when it was last looked at.
    pub(crate) ended: Option<(String, usize)>,
    /// What was here when something on it was followed: from one symbol to another, or to its source.
    pub from: Option<Box<Files>>,
}

impl Files {
    /// How many times [`leave`] goes back to what was here before.
    pub(crate) fn followed(&self) -> usize {
        std::iter::successors(self.from.as_deref(), |f| f.from.as_deref()).count()
    }
}

/// One line of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Its name, and how many files are in it.
    Folder(String, usize),
    /// Its path.
    File(String),
}

/// What is right inside `folder`: its folders and then its files. With words to look for, every file under it that has them all.
pub fn lines(all: &[String], shelf: Shelf, folder: &str, query: &str) -> Vec<Line> {
    let under = all.iter().filter(|f| f.starts_with(folder));
    let mut files: Vec<Line> = Vec::new();
    let mut folders: Vec<(String, usize)> = Vec::new();
    let finds = crate::actions::has_words(query);
    let looks = !query.trim().is_empty();
    for f in under {
        match f[folder.len()..].split_once('/') {
            _ if looks => {
                if finds(f) {
                    files.push(Line::File(f.clone()));
                }
            }
            // They are in order, so the ones of a folder are together.
            Some((name, _)) => match folders.last_mut() {
                Some((last, n)) if last == name => *n += 1,
                _ => folders.push((name.to_string(), 1)),
            },
            None => files.push(Line::File(f.clone())),
        }
    }
    if shelf.newest_first() {
        files.reverse();
    }
    let folders = folders.into_iter().map(|(name, n)| Line::Folder(name, n));
    folders.chain(files).collect()
}

/// A document's name as words: `0179-the-board-is-a-list.md` is "0179 · The board is a list".
pub fn title(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let Some(name) = name.strip_suffix(".md") else {
        return name.to_string();
    };
    let digits = name
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b'-');
    let (mark, words) = name.split_at(digits.count());
    let mark = mark.trim_end_matches('-');
    let words = words.replace(['-', '_'], " ");
    let mut letters = words.chars();
    let words: String = letters
        .next()
        .map(|c| c.to_uppercase().chain(letters).collect())
        .unwrap_or_default();
    match (mark.is_empty(), words.is_empty()) {
        (true, _) => words,
        (_, true) => mark.to_string(),
        _ => format!("{mark} · {words}"),
    }
}

pub(crate) fn open(s: &mut State, now: f64, shelf: Shelf) {
    let Some(project) = s.model.focused().map(String::from) else {
        return;
    };
    crate::board::leave(s);
    crate::settings::form::close(s);
    s.inbox = false;
    s.home = false;
    s.list = false;
    s.files = Files {
        shelf: Some(shelf),
        folder: shelf.folder().into(),
        ..Files::default()
    };
    let read = match shelf {
        Shelf::Source => return code::enter(s, now, &project),
        Shelf::Servers => match last_talk(s, &project) {
            Some(talk) => Read::Digest(talk.session_id.clone()),
            None => return,
        },
        Shelf::Symbols => Read::CodeMap(project, String::new(), None),
        Shelf::Logbook => Read::Diary(project),
        Shelf::Overview => {
            s.overview.opened.insert(project.clone());
            tracing::debug!(asks = "the diary, once", "the overview opens");
            Read::Diary(project)
        }
        _ => Read::Files(project, None),
    };
    s.send(now, Event::Again(read));
}

/// The same, from a conversation: its project is the one on the screen from then on.
pub(crate) fn open_here(s: &mut State, now: f64, shelf: Shelf) {
    let of = s.model.project_here();
    if of.is_some() && s.model.focused() != of.as_deref() {
        s.send(now, Event::Focus(of));
    }
    open(s, now, shelf);
}

/// The conversation of the project where something happened last: what its agent says of the servers is the newest there is.
pub(crate) fn last_talk<'a>(s: &'a State, project: &str) -> Option<&'a moe_proto::SessionInfo> {
    let of = s.model.grouped();
    let all = s.model.listed().iter();
    let here = all.filter(|i| crate::tree::project_of(i, of) == project);
    here.max_by_key(|i| crate::tree::times_of(i).last)
}

pub(crate) fn enter(s: &mut State, folder: String) {
    s.files.folder = folder;
    s.files.query = TextEdit::default();
}

pub(crate) fn read(s: &mut State, now: f64, path: String) {
    if let Some(project) = s.model.focused().map(String::from) {
        (s.files.path, s.files.line) = (Some(path.clone()), None);
        (s.files.from, s.files.pages, s.files.part) = (None, 0, None);
        s.files.rev = rev(s);
        let read = match s.files.shelf {
            Some(Shelf::Symbols) => Read::Symbol(project, path),
            Some(Shelf::Source) => {
                code::opened(s, &path);
                Read::Source(project, s.code.copy.clone(), path)
            }
            _ => Read::Source(project, None, path),
        };
        s.send(now, Event::Again(read));
    }
}

fn rev(s: &State) -> u64 {
    s.model.sheets.map.shown().map_or(0, |m| m.rev)
}

/// The map follows the files while it is on the screen. When it was read again, so is the symbol that is open.
pub(crate) fn follow_map(s: &mut State, now: f64) -> bool {
    if s.files.shelf != Some(Shelf::Symbols) {
        s.model.sheets.leave_map();
        return false;
    }
    let rev = rev(s);
    let was = std::mem::replace(&mut s.files.rev, rev);
    match (&s.files.path, s.model.focused()) {
        (Some(id), Some(project)) if was != rev => {
            let read = Read::Symbol(project.into(), id.clone());
            s.send(now, Event::Again(read))
        }
        _ => false,
    }
}

/// Goes from the symbol that is open to another one, and [`leave`] comes back.
pub(crate) fn follow(s: &mut State, now: f64, id: String) {
    let from = std::mem::take(&mut s.files);
    s.files = Files {
        shelf: from.shelf,
        query: from.query.clone(),
        kind: from.kind,
        ..Files::default()
    };
    read(s, now, id);
    s.files.from = Some(Box::new(from));
}

/// Shows this line of the source, and [`leave`] comes back.
pub(crate) fn source(s: &mut State, now: f64, path: String, line: u32) {
    let from = std::mem::take(&mut s.files);
    // The symbols and what changed are said by the lines of the project's own files.
    s.code.copy = None;
    open_here(s, now, Shelf::Source);
    read(s, now, path);
    s.files.line = usize::try_from(line).ok();
    s.files.from = from.shelf.is_some().then(|| Box::new(from));
}

/// Other words or another kind are looked for in the map.
pub(crate) fn look(s: &mut State, tx: &mut Tx) {
    let words = s.files.query.text.trim().to_string();
    s.send(tx.clock(), Event::LookInMap(words, s.files.kind));
}

/// Back to what was here before; or else the file closes, or the shelf when none is open. Whether there was one.
pub(crate) fn leave(s: &mut State) -> bool {
    if code::talk_is_over(s) {
        s.code.talk = false;
        return true;
    }
    if let Some(mut from) = s.files.from.take() {
        // The list beside it is the one that is there now.
        if from.shelf == s.files.shelf {
            (from.query, from.kind) = (std::mem::take(&mut s.files.query), s.files.kind);
        }
        s.files = *from;
        return true;
    }
    s.files.path.take().is_some() || s.files.shelf.take().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_has_its_folders_first_and_its_newest_decision_on_top() {
        let all: Vec<String> = [
            "Cargo.toml",
            "docs/adr/0001-a.md",
            "docs/adr/0002-b.md",
            "src/a/x.rs",
            "src/a/y.rs",
            "src/lib.rs",
        ]
        .map(String::from)
        .into();
        let file = |p: &str| Line::File(p.into());
        let folder = |p: &str, n| Line::Folder(p.into(), n);
        assert_eq!(
            lines(&all, Shelf::Source, "", ""),
            [folder("docs", 2), folder("src", 3), file("Cargo.toml")]
        );
        assert_eq!(
            lines(&all, Shelf::Source, "src/", ""),
            [folder("a", 2), file("src/lib.rs")]
        );
        assert_eq!(
            lines(&all, Shelf::Decisions, "docs/adr/", ""),
            [file("docs/adr/0002-b.md"), file("docs/adr/0001-a.md")]
        );
        assert_eq!(lines(&all, Shelf::Source, "", "a y"), [file("src/a/y.rs")]);
    }

    #[test]
    fn the_name_of_a_document_is_words() {
        assert_eq!(title("docs/adr/0179-the-board.md"), "0179 · The board");
        assert_eq!(
            title("docs/logbook/2026-12-26-noite.md"),
            "2026-12-26 · Noite"
        );
        assert_eq!(title("docs/plans/plano.md"), "Plano");
        assert_eq!(title("src/lib.rs"), "lib.rs");
    }
}
