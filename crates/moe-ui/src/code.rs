//! The page of the code (MOE-1505): whose copy of the project is looked at, the folders and the files that are open, and the text of the one
//! on screen. What it looks like is in `view/code.rs`.

use std::collections::{BTreeMap, BTreeSet};

use moe_core::merge::{Keep, three};
use moe_proto::{CodeAt, Command};
use rune::{TextEdit, Tx, WakeKey};
use rune_kit::FoldRange;
use rune_kit::diff::{DiffMode, DiffState, FileDiff, LineRef, Side};

use moe_kit::PEOPLE;

use crate::app::{State, Surface};
use crate::files::{self, Line, Shelf};
use crate::model::{CODE_AFTER, EDIT_AFTER, Event, KEEP_AFTER, Read};
use crate::sheets::Place;
use crate::tabs;

/// Where the text of the file scrolls, and the line of it the caret is in.
pub(crate) const SCROLL: &str = "code-scroll";
pub(crate) const AT: &str = "code-at";
/// The field of the search in the file.
pub(crate) const FIND: &str = "code-find-words";
const AGAIN: WakeKey = WakeKey::new(6);
const NEXT: WakeKey = WakeKey::new(7);
const KEEP: WakeKey = WakeKey::new(8);

/// What the person wrote in a file and did not save: the text it had when they began, and theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    pub base: String,
    pub text: String,
}

/// By the project, the copy of it and the path.
pub type AllUnsaved = BTreeMap<(String, Option<String>, String), Unsaved>;

/// Whose work the page goes with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Follows {
    #[default]
    Nobody,
    /// The agent of this session, wherever it is.
    One(String),
    /// The last edit of all of them.
    Everybody,
}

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
    /// What the file has, as far as it is known here. With anything else in `text`, the person wrote it.
    pub base: String,
    /// What the file has now, when somebody else changed the lines the person was changing.
    pub clash: Option<String>,
    /// A save was refused because the file had changed: it is asked for again once the two are put together.
    pub(crate) again: bool,
    /// A document is shown as its text, to write in it.
    pub raw: bool,
    /// The tab that is asked about before it closes.
    pub shutting: Option<String>,
    /// The file is shown as what changed of it, while that is known: beside what it was where the page is `wide`.
    pub compare: bool,
    pub wide: std::cell::Cell<bool>,
    pub diff: DiffState,
    /// The text `diff` starts from.
    was: Option<String>,
    /// The blocks of the file, by their lines from 0, and which ones are closed.
    pub folds: Vec<FoldRange>,
    /// The first lines of the closed ones.
    closed: BTreeSet<(String, usize)>,
    /// The words that are looked for in the file, while that is open.
    pub find: Option<Find>,
    /// What `text` is of.
    shown: Option<Place>,
    /// The page goes where they go, and this is where it last went, and when (MOE-1506).
    pub follows: Follows,
    went: Option<CodeAt>,
    went_at: f64,
    /// The tab that is there only because it was passed by.
    passing: Option<String>,
    /// How many times each one wrote in this copy, and when it is read again for that.
    wrote: BTreeMap<String, u32>,
    again_at: Option<f64>,
    /// When something that is not saved changed last, until it is kept.
    typed_at: Option<f64>,
}

/// The search in the file on the screen.
#[derive(Default)]
pub struct Find {
    pub words: TextEdit,
    /// Where each one starts, and the one the person is at.
    pub all: Vec<usize>,
    pub at: usize,
}

/// Where `words` are in `text`, one after the other.
/// shortcut: big and small letters are the same only without accents, until somebody misses it.
fn places(text: &str, words: &str) -> Vec<usize> {
    let (text, words) = (text.as_bytes(), words.as_bytes());
    let (mut all, mut at) = (Vec::new(), 0);
    while let Some(here) = text.get(at..at + words.len()).filter(|h| !h.is_empty()) {
        let is = here.eq_ignore_ascii_case(words);
        if is {
            all.push(at);
        }
        at += if is { words.len() } else { 1 };
    }
    all
}

/// The file on the screen is one whose text is there, to write and to search in: a document is read as its words, and one that somebody else
/// changed at the same lines is decided first.
pub(crate) fn has_text(s: &State) -> bool {
    let path = s.files.path.as_deref();
    s.files.shelf == Some(Shelf::Source)
        && s.code.clash.is_none()
        && path.is_some_and(|p| s.code.has(p) && (s.code.raw || !p.ends_with(".md")))
}

/// The file on the screen changed, and what it was is here.
pub(crate) fn can_compare(s: &State) -> bool {
    let file = s.model.sheets.file.as_ref();
    let file = file.filter(|_| has_text(s)).and_then(|f| f.1.shown());
    file.is_some_and(|f| f.was.is_some())
}

/// It is shown as what changed now.
pub(crate) fn compares(s: &State) -> bool {
    s.code.compare && s.code.was.is_some() && can_compare(s)
}

/// Opens the search, with the words that are selected. It is of the whole text.
pub(crate) fn find(s: &mut State, tx: &mut Tx) {
    s.code.compare = false;
    let said = s.code.text.selected();
    let said = (!said.is_empty() && !said.contains('\n')).then(|| TextEdit::new(said));
    let find = s.code.find.get_or_insert_default();
    if let Some(words) = said {
        find.words = words;
    }
    look(s, tx);
    tabs::focus_when_shown(s, tx, FIND, true);
}

/// Other words were typed: the first one from the caret on is shown.
pub(crate) fn look(s: &mut State, tx: &mut Tx) {
    let from = s.code.text.range().0;
    refind(s);
    if let Some(find) = &mut s.code.find {
        find.at = find.all.iter().position(|at| *at >= from).unwrap_or(0);
    }
    show(s, tx);
}

/// The text is another one: the places are of it.
fn refind(s: &mut State) {
    if let Some(find) = &mut s.code.find {
        find.all = places(&s.code.text.text, &find.words.text);
        find.at = find.at.min(find.all.len().saturating_sub(1));
    }
}

/// The next one, or the one before. After the last comes the first. In a file that just came, or after the person went elsewhere in it, the one
/// that is counted is shown first.
pub(crate) fn step(s: &mut State, tx: &mut Tx, forward: bool) {
    let on = s.code.text.range().0;
    if let Some(find) = s.code.find.as_mut().filter(|f| !f.all.is_empty()) {
        let n = find.all.len();
        if find.all[find.at] == on && !s.code.text.selected().is_empty() {
            find.at = (find.at + if forward { 1 } else { n - 1 }) % n;
        }
        show(s, tx);
    }
}

fn show(s: &mut State, tx: &mut Tx) {
    let find = s.code.find.as_ref();
    let place = find.and_then(|f| Some((*f.all.get(f.at)?, f.words.text.len())));
    if let Some((at, long)) = place {
        s.code.text.set_selection(at, at + long);
        let line = s.code.text.text[..at].matches('\n').count();
        unfold(&mut s.code.folds, line);
        s.code.follows = Follows::Nobody;
        tx.scroll_center_in(tabs::part(s, SCROLL), AT);
    }
}

pub(crate) fn shut_find(s: &mut State, tx: &mut Tx) {
    s.code.find = None;
    tabs::focus(s, tx, "code-find", true);
}

/// An agent at work in the code of the project on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Who {
    pub id: String,
    /// The one of its card, or what its conversation is called.
    pub name: String,
    pub n: u8,
    pub at: CodeAt,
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
        // What was not saved is still open.
        let mine = s.unsaved.keys();
        let mine = mine.filter(|(of, copy, _)| of == project && copy.is_none());
        s.code = Code {
            of: Some(project.into()),
            tabs: mine.map(|(_, _, path)| path.clone()).collect(),
            // What was typed just before is still to be kept.
            typed_at: s.code.typed_at,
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
    (s.code.picks, s.code.follows) = (false, Follows::Nobody);
    s.code.raw &= s.code.has(path);
    s.code.passing.take_if(|p| p == path);
}

/// Who is in the code now. No two have the same colour while there are colours.
pub(crate) fn who(s: &State) -> Vec<Who> {
    let (of, here) = (s.model.grouped(), s.model.focused());
    let mut all: Vec<Who> = Vec::new();
    for t in s.model.listed() {
        let at = t.place.as_ref().and_then(|p| p.code.as_ref());
        let Some(at) = at.filter(|_| Some(&*crate::tree::project_of(t, of)) == here) else {
            continue;
        };
        let card = crate::tree::card_of(t, s.model.cards.shown());
        let person = card
            .and_then(|c| c.persona.as_ref())
            .map(|p| p.name.clone());
        let mut n = moe_core::code::colour_of(&t.session_id, PEOPLE);
        while all.len() < PEOPLE && all.iter().any(|w| usize::from(w.n) == n) {
            n = (n + 1) % PEOPLE;
        }
        all.push(Who {
            id: t.session_id.clone(),
            name: person.unwrap_or_else(|| {
                let who = moe_core::persona::parts(&t.title).0;
                let who = if crate::tree::helper(t) {
                    who
                } else {
                    &t.title
                };
                who.to_string()
            }),
            n: u8::try_from(n).unwrap_or_default(),
            at: at.clone(),
        });
    }
    all
}

/// Goes to where this one is, and with it from then on, until the person goes somewhere else.
pub(crate) fn go(s: &mut State, now: f64, who: Who) {
    visit(s, now, who.at);
    s.code.follows = Follows::One(who.id);
}

/// Goes to what any of them wrote last, and to each edit after it.
pub(crate) fn go_with_all(s: &mut State, now: f64) {
    if let Some(at) = last_edit(s) {
        visit(s, now, at);
    }
    s.code.follows = Follows::Everybody;
}

fn last_edit(s: &State) -> Option<CodeAt> {
    let (of, here) = (s.model.grouped(), s.model.focused());
    let all = s.model.listed().iter();
    let all = all.filter(|t| Some(&*crate::tree::project_of(t, of)) == here);
    let edits = all.filter_map(|t| t.place.as_ref()?.edited.as_ref());
    edits.max_by_key(|e| e.1).map(|e| e.0.clone())
}

/// Shows this place. The page follows nobody after it: who called says whom.
fn visit(s: &mut State, now: f64, at: CodeAt) {
    if s.code.copy != at.copy {
        choose(s, now, at.copy.clone());
    }
    let path = &at.path;
    if let Some(old) = s.code.passing.take_if(|p| p != path) {
        s.code.tabs.retain(|t| *t != old);
    }
    let passes = s.code.passing.is_some() || !s.code.tabs.contains(path);
    files::read(s, now, path.clone());
    s.files.line = usize::try_from(at.from).ok().filter(|n| *n > 0);
    if passes {
        s.code.passing = Some(path.clone());
    }
    (s.code.went, s.code.went_at) = (Some(at), now);
}

/// Goes with this one from anywhere in the app. One that was in no file yet is waited for on the page.
pub(crate) fn go_with(s: &mut State, now: f64, session: &str) {
    if s.files.shelf != Some(Shelf::Source) {
        files::open_here(s, now, Shelf::Source);
    }
    match who(s).into_iter().find(|w| w.id == session) {
        Some(who) => go(s, now, who),
        None => (s.code.follows, s.code.went) = (Follows::One(session.into()), None),
    }
}

/// What the agents wrote in this copy is read again, once for all that comes together.
fn keep_up(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let here = who(s).into_iter().filter(|w| w.at.copy == s.code.copy);
    let wrote = here
        .filter(|w| w.at.writes > 0)
        .map(|w| (w.id, w.at.writes));
    let wrote = wrote.collect();
    // One that is not here any more ended its turn: what it did last counts too.
    if s.code.wrote != wrote {
        s.code.wrote = wrote;
        s.code.again_at.get_or_insert(now + CODE_AFTER);
    }
    let Some(at) = s.code.again_at else {
        return false;
    };
    if now < at {
        tx.wake_at_key(AGAIN, at);
        return false;
    }
    s.code.again_at = None;
    let Some(project) = s.model.focused().map(String::from) else {
        return false;
    };
    let copy = s.code.copy.clone();
    let file = s.files.path.clone();
    let file = file.map(|path| Read::Source(project.clone(), copy.clone(), path));
    let all = std::iter::once(Read::Files(project, copy)).chain(file);
    all.fold(false, |is, read| is | s.send(now, Event::Again(read)))
}

/// Closes a tab, or asks first when something in it was not saved.
pub(crate) fn leave(s: &mut State, now: f64, path: &str) {
    if is_unsaved(s, path) {
        (s.code.shutting, s.surface) = (Some(path.into()), Some(Surface::CodeShut));
    } else {
        shut(s, now, path);
    }
}

/// The person said yes: what they wrote there is gone.
pub(crate) fn drop_it(s: &mut State, now: f64) {
    s.surface = None;
    let Some(path) = s.code.shutting.take() else {
        return;
    };
    if let Some(key) = key(s, &path) {
        s.unsaved.remove(&key);
        s.code.typed_at = Some(now);
    }
    if s.code.has(&path) {
        s.code.shown = None;
    }
    shut(s, now, &path);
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
    (s.code.copy, s.code.picks, s.code.follows) = (copy, false, Follows::Nobody);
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

/// The lines that are selected in the file, from 1, the last one included. `None`: nothing is.
pub(crate) fn selected(s: &State) -> Option<(usize, usize)> {
    let ((a, b), text) = (s.code.text.range(), &s.code.text.text);
    let line = |at: usize| text[..at].matches('\n').count() + 1;
    // A selection that ends where a line starts has nothing of it.
    let end = if text[a..b].ends_with('\n') { b - 1 } else { b };
    (a < b && has_text(s)).then(|| (line(a), line(end)))
}

/// The file and those lines go to the box of the conversation beside it, for the person to ask. `branch`: of the copy that is looked at.
pub(crate) fn ask(s: &mut State, now: f64, branch: Option<&str>) {
    let (Some((from, to)), Some(path)) = (selected(s), s.files.path.clone()) else {
        return;
    };
    if !s.code.talk {
        talk(s, now);
    }
    let lines = match to {
        _ if from == to => from.to_string(),
        to => format!("{from}-{to}"),
    };
    let copy = branch.map_or_default(|b| format!(" (branch `{b}`)"));
    s.model.add_words(&format!("`{path}:{lines}`{copy}: "));
}

/// On a phone the conversation is over the file.
pub(crate) fn talk_is_over(s: &State) -> bool {
    s.phone.get() && s.code.talk && s.files.shelf == Some(Shelf::Source)
}

/// The text that came goes in the editor, and the line that was looked for comes in sight.
pub(crate) fn follow(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if s.files.shelf != Some(Shelf::Source) {
        return false;
    }
    let agreed = agree(s);
    let mut changed = keep_up(s, now, tx) || agreed;
    // One that rests is nowhere: the page stays where it was last.
    let next = match &s.code.follows {
        Follows::Nobody => None,
        Follows::One(id) => who(s).into_iter().find(|w| w.id == *id).map(|w| w.at),
        Follows::Everybody => last_edit(s),
    };
    if let Some(at) = next.filter(|at| s.code.went.as_ref() != Some(at)) {
        // Several who write at once would take the page away before it is read.
        let stays = s.code.went_at + EDIT_AFTER;
        if s.code.follows == Follows::Everybody && s.code.went.is_some() && now < stays {
            tx.wake_at_key(NEXT, stays);
        } else {
            let on = s.code.follows.clone();
            visit(s, now, at);
            s.code.follows = on;
            changed = true;
        }
    }
    let Some((place, file)) = &s.model.sheets.file else {
        return changed;
    };
    let Some(file) = file.shown() else {
        return changed;
    };
    let other = s.code.shown.as_ref() != Some(place);
    // While both changed the same lines, what is there is known and waits for the person.
    let known = s.code.clash.as_ref().unwrap_or(&s.code.base);
    let new = other || *known != file.text;
    if new {
        let (place, now_there) = (place.clone(), file.text.clone());
        take(s, place, now_there, other);
        s.code.typed_at.get_or_insert(now);
        if std::mem::take(&mut s.code.again) && !other && can_save(s) {
            save(s, now);
        }
    }
    let Some((place, file)) = &s.model.sheets.file else {
        return changed;
    };
    let Some(file) = file.shown() else {
        return changed;
    };
    if let Some(theirs) = s.code.clash.as_ref().filter(|_| new) {
        let both = FileDiff::from_texts(place.1.clone(), &s.code.text.text, theirs);
        (s.code.diff, s.code.was) = (DiffState::new(vec![both]), None);
    } else if s.code.clash.is_none() && s.code.compare && (new || s.code.was != file.was) {
        s.code.was.clone_from(&file.was);
        let all = file.was.as_ref();
        let all = all.map(|was| FileDiff::from_texts(place.1.clone(), was, &file.text));
        s.code.diff = DiffState::new(all.into_iter().collect());
    }
    if new {
        refind(s);
    }
    let mode = if s.code.wide.get() {
        DiffMode::Split
    } else {
        DiffMode::Unified
    };
    if s.code.diff.mode() != mode {
        s.code.diff.set_mode(mode);
    }
    let here = s.files.path.as_deref().is_some_and(|p| s.code.has(p));
    if let Some(line) = s.files.line.take_if(|_| here) {
        if s.code.compare && s.code.was.is_some() {
            let line = u32::try_from(line).unwrap_or(u32::MAX);
            let at = LineRef::new(Side::New, line);
            s.code.diff.scroll_to_line(0, at, tx);
        }
        let text = &s.code.text.text;
        let mut ends = text.match_indices('\n').map(|(at, _)| at + 1);
        let at = line
            .checked_sub(2)
            .map_or(0, |n| ends.nth(n).unwrap_or(text.len()));
        s.code.text.set_caret(at);
        unfold(&mut s.code.folds, line.saturating_sub(1));
        tx.scroll_center_in(tabs::part(s, SCROLL), AT);
        return true;
    }
    new || changed
}

/// What was written and not saved is of the file, and the same in every tab: one that has it open too shows what was written, saved or dropped in
/// another. Without this the next key here would be about the text from before.
fn agree(s: &mut State) -> bool {
    let (Some(of), Some((copy, path))) = (s.code.of.clone(), s.code.shown.clone()) else {
        return false;
    };
    let mine = s.unsaved.get(&(of, copy, path));
    let base = mine.map_or(&s.code.base, |m| &m.base);
    let text = mine.map_or(base, |m| &m.text);
    if *text == s.code.text.text && *base == s.code.base {
        return false;
    }
    let (base, text) = (base.clone(), text.clone());
    if mine.is_none() || base != s.code.base {
        s.code.clash = None;
    }
    s.code.base = base;
    put(s, text, false);
    refind(s);
    true
}

fn key(s: &State, path: &str) -> Option<(String, Option<String>, String)> {
    Some((s.code.of.clone()?, s.code.copy.clone(), path.into()))
}

/// The person wrote in this file, and it is not on the disk.
pub(crate) fn is_unsaved(s: &State, path: &str) -> bool {
    key(s, path).is_some_and(|k| s.unsaved.contains_key(&k))
}

/// The file on the screen has something to save, and nothing to decide first.
pub(crate) fn can_save(s: &State) -> bool {
    let path = s.files.path.as_deref();
    has_text(s) && path.is_some_and(|p| is_unsaved(s, p))
}

/// What the file has is `there` now. With nothing of the person's in it, that is what is shown; else the two are put together, and where both
/// changed the same lines the person says whose stay.
fn take(s: &mut State, place: Place, there: String, other: bool) {
    let (copy, path) = place.clone();
    let mine = s.code.of.clone().map(|of| (of, copy, path));
    let mine = mine.and_then(|k| s.unsaved.get(&k).cloned());
    let (text, base, clash) = match mine {
        None => (there.clone(), there, None),
        Some(m) => match three(&m.base, &m.text, &there, Keep::Mine) {
            (text, 0) => (text, there, None),
            _ => (m.text, m.base, Some(there)),
        },
    };
    (s.code.base, s.code.clash) = (base, clash);
    if other {
        s.code.closed.clear();
    }
    put(s, text, other);
    s.code.shown = Some(place);
    if let Some(find) = s.code.find.as_mut().filter(|_| other) {
        find.at = 0;
    }
    note(s);
    refind(s);
}

/// Another text in the editor. In the same file the caret stays by the words it was at. What was done before is not undone past this: that
/// would take away what somebody else wrote.
fn put(s: &mut State, text: String, other: bool) {
    if s.code.text.text != text || other {
        let at = if other {
            0
        } else {
            moved(&s.code.text.text, &text, s.code.text.focus)
        };
        let at = text.floor_char_boundary(at);
        s.code.text = TextEdit::new(text);
        s.code.text.set_caret(at);
    }
    refold(s);
}

/// Where a place of a text is in another one that has the same words before it, or after it.
fn moved(was: &str, is: &str, at: usize) -> usize {
    let same = was.bytes().zip(is.bytes()).take_while(|(a, b)| a == b);
    if at <= same.count() {
        return at;
    }
    let after = was.len() - at;
    let same = was.bytes().rev().zip(is.bytes().rev());
    if after <= same.take_while(|(a, b)| a == b).count() {
        is.len() - after
    } else {
        at.min(is.len())
    }
}

fn refold(s: &mut State) {
    s.code.folds = blocks(&s.code.text.text);
    shut_again(&s.code.text.text, &mut s.code.folds, &s.code.closed);
}

/// Closes the block of this line, or opens it.
pub(crate) fn fold(s: &mut State, line: usize) {
    rune_kit::code_editor::toggle_fold(&mut s.code.folds, line);
    s.code.closed = closed(&s.code.text.text, &s.code.folds);
}

/// Takes note of what is not saved in the file on the screen.
fn note(s: &mut State) {
    let (Some(of), Some((copy, path))) = (s.code.of.clone(), s.code.shown.clone()) else {
        return;
    };
    let key = (of, copy, path);
    if s.code.text.text == s.code.base {
        s.unsaved.remove(&key);
    } else {
        let (base, text) = (s.code.base.clone(), s.code.text.text.clone());
        s.unsaved.insert(key, Unsaved { base, text });
    }
}

/// The person wrote: the page stays where they are.
pub(crate) fn typed(s: &mut State, tx: &mut Tx) {
    s.code.follows = Follows::Nobody;
    s.code.passing = None;
    refold(s);
    refind(s);
    note(s);
    s.code.typed_at = Some(tx.clock());
    tx.scroll_into_view_in(tabs::part(s, SCROLL), AT);
}

/// `text` with the ends of lines of Windows, when `base` has only those.
fn with_ends(base: &str, text: &str) -> String {
    let windows = base.contains("\r\n") && !base.replace("\r\n", "").contains('\n');
    if windows {
        text.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        text.into()
    }
}

pub(crate) fn save(s: &mut State, now: f64) {
    let (true, Some(path)) = (can_save(s), s.files.path.clone()) else {
        return;
    };
    let Some((project, copy, path)) = key(s, &path) else {
        return;
    };
    // What was typed ends its lines as the file does.
    let text = with_ends(&s.code.base, &s.code.text.text);
    if text != s.code.text.text {
        put(s, text.clone(), false);
        note(s);
    }
    let opened = s.code.base.clone();
    let save = Command::SaveSourceFile {
        project,
        copy,
        path,
        opened,
        text,
    };
    s.send(now, Event::Write(save));
}

/// This is what the file has now: what was written after it was sent is all that is left to save.
pub(crate) fn saved(s: &mut State, now: f64, done: Command) {
    let Command::SaveSourceFile {
        project,
        copy,
        path,
        text,
        ..
    } = done
    else {
        return;
    };
    let key = (project, copy, path);
    // Another tab may have the same file.
    for code in std::iter::once(&mut s.code).chain(s.tabs.codes()) {
        let shown = code.shown.as_ref();
        let here = shown.is_some_and(|(copy, path)| (copy, path) == (&key.1, &key.2));
        if here && code.of.as_ref() == Some(&key.0) {
            code.base.clone_from(&text);
        }
    }
    if let Some(left) = s.unsaved.remove(&key).filter(|m| m.text != text) {
        s.unsaved.insert(key, Unsaved { base: text, ..left });
    }
    s.code.typed_at.get_or_insert(now);
}

/// Whose lines stay where both changed them. It is saved by the person, as anything else.
pub(crate) fn settle(s: &mut State, now: f64, keep: Keep) {
    let Some(there) = s.code.clash.take() else {
        return;
    };
    let (text, _) = three(&s.code.base, &s.code.text.text, &there, keep);
    s.code.base = there;
    put(s, text, false);
    note(s);
    refind(s);
    s.code.typed_at = Some(now);
}

/// What is not saved goes to who keeps it for the next run, a while after the last key.
pub(crate) fn keep(s: &mut State, now: f64, tx: &mut Tx) {
    let Some(at) = s.code.typed_at.map(|at| at + KEEP_AFTER) else {
        return;
    };
    if now < at {
        tx.wake_at_key(KEEP, at);
        return;
    }
    keep_now(s);
}

/// The same, without the wait: another machine is put in use.
pub(crate) fn keep_now(s: &mut State) {
    if s.code.typed_at.take().is_none() {
        return;
    }
    let one = |on: Option<&str>, of: &AllUnsaved| {
        let one = |((of, copy, path), u): (&(String, Option<String>, String), &Unsaved)| serde_json::json!({"on": on, "of": of, "copy": copy, "path": path, "base": u.base, "text": u.text});
        of.iter().map(one).collect::<Vec<_>>()
    };
    let here = s.left_of().into_iter().map(|m| one(m.0, m.3));
    // The ones that did not come yet are kept as they were.
    let others = s.left.iter().map(|(on, left)| one(Some(on), &left.unsaved));
    let all: Vec<_> = here.chain(others).flatten().collect();
    s.unsaved_kept = Some(serde_json::Value::from(all).to_string().into());
}

/// Puts back what [`keep`] kept. What it cannot read is left out.
pub fn read_unsaved(s: &mut State, kept: &str) {
    let all: Vec<serde_json::Value> = serde_json::from_str(kept).unwrap_or_default();
    let one = |v: &serde_json::Value| {
        let said = |key: &str| v[key].as_str().map(String::from);
        let (base, text) = (said("base")?, said("text")?);
        let of = (said("of")?, said("copy"), said("path")?);
        Some((said("on"), of, Unsaved { base, text }))
    };
    s.unsaved.clear();
    for (on, of, text) in all.iter().filter_map(one) {
        let there = match on {
            None => &mut s.unsaved,
            Some(on) => &mut s.left.entry(on).or_default().unsaved,
        };
        there.insert(of, text);
    }
}

/// The blocks of a text: a line, and all after it that is further in. It goes by the spaces before the words, so it is the same for every
/// language; what closes a block is where its first line is, and stays in sight.
fn blocks(text: &str) -> Vec<FoldRange> {
    // How far in: a tab is four.
    let depth = |l: &str| -> usize {
        let space = l.chars().take_while(|c| matches!(c, ' ' | '\t'));
        space.map(|c| if c == '\t' { 4 } else { 1 }).sum()
    };
    let (mut all, mut open) = (Vec::new(), Vec::<(usize, usize)>::new());
    let mut last = 0;
    for (n, l) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let deep = depth(l);
        while let Some((_, from)) = open.pop_if(|(d, _)| *d >= deep) {
            if last > from {
                all.push(FoldRange::expanded(from, last));
            }
        }
        open.push((deep, n));
        last = n;
    }
    let rest = open.into_iter().filter(|(_, from)| last > *from);
    all.extend(rest.map(|(_, from)| FoldRange::expanded(from, last)));
    all.sort_by_key(|f| f.start_line);
    all
}

/// Each first line as it is written, and which one of the same words it is.
fn firsts<'a>(text: &'a str, folds: &[FoldRange]) -> Vec<(&'a str, usize)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let one = |f: &FoldRange| {
        let line = lines.get(f.start_line).copied().unwrap_or_default();
        let n = seen.entry(line).or_default();
        *n += 1;
        (line, *n)
    };
    folds.iter().map(one).collect()
}

fn closed(text: &str, folds: &[FoldRange]) -> BTreeSet<(String, usize)> {
    let all = firsts(text, folds).into_iter().zip(folds);
    let all = all.filter(|(_, f)| f.collapsed);
    all.map(|((l, n), _)| (l.to_string(), n)).collect()
}

fn shut_again(text: &str, folds: &mut [FoldRange], shut: &BTreeSet<(String, usize)>) {
    if shut.is_empty() {
        return;
    }
    let all = firsts(text, folds);
    for ((l, n), f) in all.into_iter().zip(folds) {
        f.collapsed = shut.contains(&(l.to_string(), n));
    }
}

/// A line that is shown is in no closed block.
fn unfold(folds: &mut [FoldRange], line: usize) {
    for f in folds.iter_mut().filter(|f| f.contains_body_line(line)) {
        f.collapsed = false;
    }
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
    fn a_file_keeps_the_ends_of_its_lines() {
        let file = "um\r\ndois\r\n";
        assert_eq!(
            with_ends(file, "um\r\nmeio\ndois\r\n"),
            "um\r\nmeio\r\ndois\r\n"
        );
        assert_eq!(with_ends("um\n", "um\ndois\n"), "um\ndois\n");
        // One that has both stays as it is written.
        assert_eq!(with_ends("um\r\ndois\n", "tres\n"), "tres\n");
    }

    #[test]
    fn the_caret_stays_by_its_words_when_the_text_changes_around_it() {
        assert_eq!(moved("ab\ncd\n", "ab\nnew\ncd\n", 6), 10);
        assert_eq!(moved("ab\ncd\n", "ab\ncd\nnew\n", 2), 2);
        assert_eq!(moved("abcdef", "x", 3), 1);
    }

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
    fn a_block_goes_from_its_first_line_to_the_last_one_further_in() {
        let of = |text: &str| -> Vec<(usize, usize)> {
            let all = blocks(text).into_iter();
            all.map(|f| (f.start_line, f.end_line)).collect()
        };
        let rust = "fn a() {\n    if b {\n        c();\n    }\n\n    d();\n}\n\nfn e() {}\n";
        assert_eq!(of(rust), [(0, 5), (1, 2)], "what closes it stays in sight");
        assert_eq!(of("def a():\n\treturn 1\n\nb = 2\n"), [(0, 1)]);
        assert_eq!(of("a\nb\n"), []);
        assert_eq!(of(""), []);
    }

    #[test]
    fn a_closed_block_stays_closed_where_it_goes_and_opens_for_a_line_in_it() {
        let was = "a:\n  1\nb:\n  2\na:\n  3\n";
        let mut folds = blocks(was);
        folds[2].collapsed = true;
        let shut = closed(was, &folds);
        let is = "novo:\n  0\na:\n  1\nb:\n  2\na:\n  3\n";
        let mut folds = blocks(is);
        shut_again(is, &mut folds, &shut);
        let of = |f: &[FoldRange]| -> Vec<bool> { f.iter().map(|f| f.collapsed).collect() };
        assert_eq!(
            of(&folds),
            [false, false, false, true],
            "the second of that name"
        );
        unfold(&mut folds, 6);
        assert_eq!(
            of(&folds),
            [false, false, false, true],
            "its first line is in sight"
        );
        unfold(&mut folds, 7);
        assert_eq!(of(&folds), [false; 4]);
    }

    #[test]
    fn words_are_found_one_after_the_other_whatever_their_letters() {
        assert_eq!(places("Aa aA ção AAa", "aa"), [0, 3, 12]);
        assert_eq!(places("ação", "ção"), ["a".len()]);
        assert_eq!((places("abc", ""), places("", "a")), (vec![], vec![]));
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
