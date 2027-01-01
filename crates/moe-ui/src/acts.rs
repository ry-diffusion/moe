//! What can be done in the open conversation: to a message, a run, a file, a picture, and the search in it. The words, the shortcuts and the places
//! of these actions are in [`actions`](crate::actions), and what they look like is in `view/talk/acts.rs`.

use std::path::PathBuf;
use std::sync::Arc;

use moe_core::steps::file_name_of;
use moe_core::tasks::card::{Run, run_of};
use moe_core::{Img, present};
use moe_proto::{Command, Item, PlanStep, Watch};
use rune::{FileDialogOptions, FileDialogResult, TextEdit, Tx};

use crate::actions;
use crate::app::{State, Surface};
use crate::columns::Of;
use crate::load::Load;
use crate::model::{Event, Read};
use crate::talk::{Conversation, Picture};
use crate::view::composer::FIELD;
use crate::view::is_group;
use crate::writes::{COPY_PICTURE, OPEN_FILE, SAVE_FILE};

/// What a button in the conversation is about. An action asked for from anywhere else is about the last one that fits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Thing {
    /// The item at this place.
    Item(usize),
    Files(Vec<File>),
    Picture(Picture),
    /// The pull request awaited under this id.
    Watch(String),
}

/// A file the agent delivered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct File {
    pub path: String,
    pub name: String,
}

/// Where a file is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum To {
    At(PathBuf),
    /// In the person's folder of downloads, with this name or the nearest one that is free.
    Downloads(String),
}

/// What only the program around this window can do: it has the disk (ADR 0135).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Opens a file of the session's folder in the system's own program.
    Open {
        root: PathBuf,
        path: String,
    },
    /// The same for what a plugin of this computer opens: the Host checked that it may.
    OpenAt(String),
    /// The same for a picture that may be in no folder.
    Show {
        name: String,
        bytes: Arc<[u8]>,
    },
    /// Copies files of the session's folder.
    Copy {
        root: PathBuf,
        files: Vec<(String, To)>,
    },
    Write {
        bytes: Arc<[u8]>,
        to: To,
    },
}

pub type Does = Arc<dyn Fn(Job) -> Result<(), String> + Send + Sync>;

/// `does` is called on a thread of its own, and says why something could not be done.
#[derive(Clone)]
pub struct Disk {
    pub downloads: Option<PathBuf>,
    pub does: Does,
}

impl Default for Disk {
    fn default() -> Self {
        Self {
            downloads: None,
            does: Arc::new(|_| Err("no disk here".into())),
        }
    }
}

/// Does the action for this thing of the conversation.
pub(crate) fn do_to(s: &mut State, tx: &mut Tx, id: &str, thing: Thing) {
    s.on = Some(thing);
    s.from_keys = false;
    if let Some(a) = actions::find(id).filter(|a| a.blocked(s).is_none()) {
        a.press(s, tx);
    }
    s.on = None;
}

fn write(s: &mut State, tx: &Tx, command: impl FnOnce(String) -> Command) {
    if let Some(session_id) = s.model.open.clone() {
        s.send(tx.clock(), Event::Write(command(session_id)));
    }
}

fn open(s: &State) -> Option<&Conversation> {
    s.model.conversation()?.1.load.shown()
}

/// The items before the one the action is about, itself among them; all of them when it is about none. The last one first.
fn up_to(s: &State) -> impl Iterator<Item = (usize, &Item)> {
    let c = open(s);
    let of = match s.on {
        Some(Thing::Item(at)) => Some(at + 1),
        _ => None,
    };
    c.into_iter().flat_map(move |c| {
        let all = c.items.iter().enumerate().rev();
        let all = all.map(|(at, item)| (c.base + at, item));
        all.filter(move |(at, _)| of.is_none_or(|of| *at < of))
    })
}

/// Only what fits the thing it is about, or the last one that does.
fn one<'a, T: 'a>(s: &'a State, is: impl Fn(usize, &'a Item) -> Option<T> + 'a) -> Option<T> {
    let mut all = up_to(s);
    if matches!(s.on, Some(Thing::Item(_))) {
        let (at, item) = all.next()?;
        return is(at, item);
    }
    all.find_map(|(at, item)| is(at, item))
}

/// The person's message: the one asked about, or the last one before what was asked about. A chat with several participants has no such actions.
pub(crate) fn message(s: &State) -> Option<usize> {
    let info = s.model.session(s.model.open.as_deref()?);
    if info.is_some_and(is_group) {
        return None;
    }
    let is = |item: &Item| matches!(item, Item::User { system: None, .. });
    up_to(s).find(|(_, item)| is(item)).map(|(at, _)| at)
}

pub(crate) fn fork(s: &mut State, tx: &mut Tx) {
    if let Some(index) = message(s) {
        write(s, tx, |session_id| Command::ForkSessionAt {
            session_id,
            index,
        });
    }
}

pub(crate) fn retry(s: &mut State, tx: &mut Tx) {
    if let Some(index) = message(s) {
        write(s, tx, |session_id| Command::RetryMessage {
            session_id,
            index,
        });
    }
}

/// The Host gives the message back, and it goes in the box before what is being written there: nothing is lost, so nothing is asked.
pub(crate) fn edit(s: &mut State, tx: &mut Tx) {
    if let Some(index) = message(s) {
        write(s, tx, |session_id| Command::EditMessage {
            session_id,
            index,
        });
        to_the_box(s, tx);
    }
}

fn to_the_box(s: &State, tx: &mut Tx) {
    if let Some(open) = &s.model.open {
        tx.focus_when_shown(format!("{FIELD}-{open}"), true);
    }
}

/// Asks before the conversation goes back. A copy of the files may have been made, or lost, since the message came.
pub(crate) fn ask_rewind(s: &mut State, tx: &mut Tx) {
    s.surface = message(s).map(Surface::Rewind);
    if let Some(Surface::Rewind(at)) = s.surface {
        s.send(tx.clock(), Event::Copy(at));
    }
}

/// What the question before it says yes to, with the files or without them.
pub(crate) fn rewind(s: &mut State, tx: &mut Tx, files: bool) {
    if let Some(Surface::Rewind(index)) = s.surface {
        s.surface = None;
        write(s, tx, |session_id| Command::RewindSession {
            session_id,
            index,
            files,
        });
        to_the_box(s, tx);
    }
}

/// The Host still has this run, so the end of its log can be read. It never sends the path of the log.
pub(crate) fn has_log(of: Of<'_>, run: &str) -> bool {
    let mut mine = of.tasks().shown().into_iter().flat_map(|t| &t.mine);
    mine.any(|t| t.id == run && !t.moe)
}

/// The run of `run_task` it is about: one that did not end, or any the Host still has.
pub(crate) fn run(s: &State, live: bool) -> Option<Run> {
    one(s, |_, item| {
        let Item::Tool(tool) = item else { return None };
        let run = run_of(tool)?;
        let fits = if live {
            s.model.goes_on(&run.id)
        } else {
            s.model.here().is_some_and(|c| has_log(c, &run.id))
        };
        fits.then_some(run)
    })
}

pub(crate) fn cancel_command(session_id: String, task: String) -> Command {
    Command::CancelTask { session_id, task }
}

pub(crate) fn cancel_run(s: &mut State, tx: &mut Tx) {
    if let Some(run) = run(s, true) {
        write(s, tx, |session| cancel_command(session, run.id));
    }
}

/// Follows it in a tab of the terminal beside the conversation.
pub(crate) fn read_run(s: &mut State, tx: &mut Tx) {
    if let Some(run) = run(s, false) {
        crate::term::follow_task(s, tx, run.id);
    }
}

pub(crate) fn artifact(s: &State) -> Option<(String, u32)> {
    one(s, |_, item| match item {
        Item::Artifact { id, version, .. } => Some((id.clone(), *version)),
        _ => None,
    })
}

pub(crate) fn open_artifact(s: &mut State, tx: &mut Tx) {
    if let Some((artifact, version)) = artifact(s) {
        write(s, tx, |session_id| Command::OpenArtifact {
            session_id,
            artifact,
            version: Some(version),
        });
    }
}

pub(crate) fn watch(s: &State) -> Option<&Watch> {
    let mut all = s.model.watches().iter();
    match &s.on {
        Some(Thing::Watch(id)) => all.find(|w| w.id == *id),
        _ => all.next_back(),
    }
}

pub(crate) fn cancel_watch(s: &mut State, tx: &mut Tx) {
    if let Some(watch) = watch(s).map(|w| w.id.clone()) {
        write(s, tx, |session_id| Command::CancelWatch {
            session_id,
            watch,
        });
    }
}

// ---- the plan and the chapters

pub(crate) fn steps(s: &State) -> &[PlanStep] {
    let info = s.model.open.as_deref().and_then(|id| s.model.session(id));
    info.map_or(&[], |i| &i.plan)
}

/// The chapters of what is here of the conversation, from the first.
pub(crate) fn chapters(s: &State) -> Vec<(usize, &str)> {
    let mut all: Vec<_> = up_to(s)
        .filter_map(|(at, item)| match item {
            Item::Chapter { title } => Some((at, title.as_str())),
            _ => None,
        })
        .collect();
    all.reverse();
    all
}

pub(crate) fn go_to(s: &mut State, tx: &mut Tx, at: usize) {
    s.surface = None;
    s.send(tx.clock(), Event::Seek(at));
}

// ---- the search

pub(crate) const FIND_FIELD: &str = "find-words";

pub(crate) fn find(s: &mut State, tx: &mut Tx) {
    // What is on the screen is what is searched.
    if crate::code::has_text(s) {
        return crate::code::find(s, tx);
    }
    let Some(open) = s.model.open.clone() else {
        return;
    };
    if s.finding.is_none() {
        s.finding = Some((open, TextEdit::default()));
    }
    // From the search of commands, which gives the focus back first.
    tx.focus_when_shown(FIND_FIELD, true);
}

/// Other words were typed.
pub(crate) fn found_words(s: &mut State, tx: &mut Tx) {
    if let Some((_, edit)) = &s.finding {
        let words = edit.text.clone();
        s.send(tx.clock(), Event::FindHere(words));
    }
}

pub(crate) fn step_find(s: &mut State, tx: &mut Tx, forward: bool) {
    s.send(tx.clock(), Event::Step(forward));
}

pub(crate) fn shut_find(s: &mut State, tx: &mut Tx) {
    s.finding = None;
    s.send(tx.clock(), Event::FindHere(String::new()));
    tx.focus("conversation-find", true);
}

// ---- files

/// The files it is about: the ones of its button, or the last ones the agent delivered.
pub(crate) fn files(s: &State) -> Vec<File> {
    match &s.on {
        Some(Thing::Files(files)) => files.clone(),
        Some(_) => Vec::new(),
        None => one(s, |_, item| match item {
            Item::Files { files, .. } if !files.is_empty() => {
                Some(files.iter().map(File::of).collect())
            }
            _ => None,
        })
        .unwrap_or_default(),
    }
}

impl File {
    pub fn of(f: &moe_core::FileRef) -> Self {
        Self {
            path: f.path.clone(),
            name: f.name.clone(),
        }
    }
}

/// The folder of the open session.
fn root(s: &State) -> Option<PathBuf> {
    let info = s.model.session(s.model.open.as_deref()?)?;
    Some(PathBuf::from(&info.cwd))
}

pub(crate) fn open_file(s: &mut State, tx: &mut Tx) {
    if let (Some(root), Some(file)) = (root(s), files(s).pop()) {
        let path = file.path;
        s.job(tx.clock(), OPEN_FILE, Job::Open { root, path });
    }
}

/// Whether the panel to choose files can be asked for. When it cannot, `what` failed, and why is said.
pub(crate) fn may_pick(s: &mut State, now: f64, what: &'static str) -> bool {
    let may = s.picker.is_none_or(|opens| opens());
    if !may {
        let why = s.i18n.t("why-picker");
        s.send(now, Event::Failed(what, why));
    }
    may
}

/// Asks where, and then `then` has the place that was picked.
fn ask_where(
    s: &mut State,
    tx: &mut Tx,
    name: String,
    then: impl FnOnce(&mut State, f64, PathBuf) + 'static,
) {
    if !may_pick(s, tx.clock(), SAVE_FILE) {
        return;
    }
    let options = FileDialogOptions {
        title: s.i18n.t("present-download"),
        directory: s.disk.downloads.clone(),
        file_name: Some(name),
        ..FileDialogOptions::default()
    };
    tx.save_file(
        options,
        move |s: &mut State, answer: FileDialogResult, tx| match answer {
            Ok(Some(to)) => then(s, tx.clock(), to),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, "no file dialog");
                s.send(tx.clock(), Event::Failed(SAVE_FILE, error.to_string()));
            }
        },
    );
}

/// Saves the last of them where the person says.
pub(crate) fn save_file(s: &mut State, tx: &mut Tx) {
    let (Some(session), Some(file)) = (s.model.open.clone(), files(s).pop()) else {
        return;
    };
    let name = file.name.clone();
    ask_where(s, tx, name, move |s, now, to| {
        keep(s, now, &session, vec![(file.path, To::At(to))]);
    });
}

/// Saves all of them in the folder of downloads, over nothing that is there.
pub(crate) fn save_files(s: &mut State, tx: &mut Tx) {
    let Some(session) = s.model.open.clone() else {
        return;
    };
    let files = files(s).into_iter();
    let files = files.map(|f| (f.path, To::Downloads(f.name))).collect();
    keep(s, tx.clock(), &session, files);
}

/// On the computer of the Host they are copied; from another one they come by the connection first.
fn keep(s: &mut State, now: f64, session: &str, files: Vec<(String, To)>) {
    if s.model.local {
        let info = s.model.session(session);
        if let Some(root) = info.map(|i| PathBuf::from(&i.cwd)) {
            s.job(now, SAVE_FILE, Job::Copy { root, files });
        }
        return;
    }
    for (path, to) in files {
        let picture = Picture::file(session, &path);
        s.saving.push((picture.clone(), to));
        s.send(now, Event::Again(Read::File(picture)));
    }
}

/// The delivered file came by the connection, or why it did not.
pub(crate) fn came(s: &mut State, now: f64, file: &Picture, bytes: Result<Vec<u8>, String>) {
    let Some(at) = s.saving.iter().position(|(f, _)| f == file) else {
        return;
    };
    let (_, to) = s.saving.remove(at);
    match bytes {
        Ok(bytes) => {
            let bytes = bytes.into();
            s.job(now, SAVE_FILE, Job::Write { bytes, to });
        }
        Err(why) => {
            let why = if why.is_empty() {
                s.i18n.t("write-not-sent")
            } else {
                why
            };
            s.send(now, Event::Failed(SAVE_FILE, why));
        }
    }
}

// ---- pictures

/// The pictures of what is here of the conversation, in its order, each once, with the name of its file when it has one.
pub(crate) fn gallery(s: &State) -> Vec<(Picture, Option<String>)> {
    if let Some(v) = s.views.saved.as_ref().filter(|_| s.views.page) {
        let of = |s: &moe_proto::SavedStep| {
            let picture = Picture::Content(s.picture.clone()?);
            Some((picture, Some(s.label.clone())))
        };
        let steps = s.model.saved_steps(v.id).and_then(|l| l.shown());
        return steps.into_iter().flatten().filter_map(of).collect();
    }
    let (Some(c), Some(session)) = (open(s), &s.model.open) else {
        return Vec::new();
    };
    let mut all: Vec<(Picture, Option<String>)> = Vec::new();
    let add = |all: &mut Vec<(Picture, Option<String>)>, of: Picture, name: Option<String>| {
        if !all.iter().any(|(p, _)| *p == of) {
            all.push((of, name));
        }
    };
    for item in &c.items {
        match item {
            Item::User { images, .. } | Item::Agent { images, .. } => {
                for i in images {
                    add(&mut all, Picture::of(i), None);
                }
            }
            Item::Tool(t) => {
                let name = file_name_of(&t.title).filter(|n| present::is_image(n));
                for i in &t.images {
                    add(&mut all, Picture::of(i), name.clone());
                }
            }
            Item::View { steps, .. } => {
                let all_of = steps
                    .iter()
                    .filter_map(|s| Some((Picture::of(s.picture.as_ref()?), s.label.clone())));
                let all_of: Vec<_> = all_of.collect();
                // The agent may have opened the same file before: the steps still go one after the other, here.
                all.retain(|(p, _)| all_of.iter().all(|(of, _)| of != p));
                for (of, label) in all_of {
                    add(&mut all, of, Some(label));
                }
            }
            Item::Files { files, .. } => {
                for f in files.iter().filter(|f| present::is_image(&f.name)) {
                    let of = Picture::file(session, &f.path);
                    let load = s.model.pictures.get(&of);
                    if load.is_none_or(|p| p.error().is_none()) {
                        add(&mut all, of, Some(f.name.clone()));
                    }
                }
            }
            _ => {}
        }
    }
    all
}

/// The picture it is about: the one of its button, the large one, or the last of the conversation.
pub(crate) fn picture(s: &State) -> Option<Picture> {
    match &s.on {
        Some(Thing::Picture(p)) => Some(p.clone()),
        Some(_) => None,
        None if s.surface == Some(Surface::Picture) => s.viewing.clone(),
        None => gallery(s).pop().map(|(p, _)| p),
    }
}

/// The same once its bytes are here.
pub(crate) fn bytes(s: &State) -> Option<Img> {
    let load = s.model.pictures.get(&picture(s)?);
    load.and_then(Load::shown).cloned()
}

pub(crate) fn show_picture(s: &mut State, tx: &mut Tx) {
    if let Some(picture) = picture(s) {
        s.zoom.reset();
        s.viewing = Some(picture.clone());
        s.surface = Some(Surface::Picture);
        s.send(tx.clock(), Event::Show(picture));
    }
}

/// Its place in the gallery, and how many there are.
pub(crate) fn place(s: &State) -> Option<(usize, usize)> {
    let (all, now) = (gallery(s), s.viewing.as_ref()?);
    Some((all.iter().position(|(p, _)| p == now)?, all.len()))
}

/// The one after the large picture, or the one before it. It stops at the ends.
pub(crate) fn turn_picture(s: &mut State, tx: &mut Tx, forward: bool) {
    let Some((at, _)) = place(s) else { return };
    let to = if forward {
        Some(at + 1)
    } else {
        at.checked_sub(1)
    };
    let next = to.and_then(|to| gallery(s).into_iter().nth(to));
    if let Some((next, _)) = next {
        s.on = Some(Thing::Picture(next));
        show_picture(s, tx);
        s.on = None;
    }
}

/// The name a copy of it is offered under.
fn name_of(s: &State, picture: &Picture, img: &Img) -> String {
    let named = gallery(s).into_iter().find(|(p, _)| p == picture);
    named.and_then(|(_, name)| name).unwrap_or_else(|| {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        present::suggested_image_name(&img.mime, now.as_secs())
    })
}

/// The original goes to the clipboard, once it is decoded.
pub(crate) fn copy_picture(s: &mut State, _: &mut Tx) {
    if let Some(image) = picture(s).and_then(|p| s.original(&p)) {
        s.copying_picture = Some(image);
    }
}

pub(crate) fn copy_decoded(tx: &mut Tx, image: &rune::Image) {
    tx.copy_image_then(image, |s: &mut State, done, tx| {
        let event = match done {
            Ok(()) => Event::Did(COPY_PICTURE),
            Err(error) => Event::Failed(COPY_PICTURE, error.to_string()),
        };
        s.send(tx.clock(), event);
    });
}

pub(crate) fn save_picture(s: &mut State, tx: &mut Tx) {
    if let (Some(picture), Some(img)) = (picture(s), bytes(s)) {
        let name = name_of(s, &picture, &img);
        ask_where(s, tx, name, move |s, now, to| {
            let (bytes, to) = (img.bytes, To::At(to));
            s.job(now, SAVE_FILE, Job::Write { bytes, to });
        });
    }
}

/// Opens it in the system's own program.
pub(crate) fn open_picture(s: &mut State, tx: &mut Tx) {
    if let (Some(picture), Some(img)) = (picture(s), bytes(s)) {
        let (name, bytes) = (name_of(s, &picture, &img), img.bytes);
        s.job(tx.clock(), OPEN_FILE, Job::Show { name, bytes });
    }
}

#[cfg(test)]
#[path = "acts_tests.rs"]
mod tests;
