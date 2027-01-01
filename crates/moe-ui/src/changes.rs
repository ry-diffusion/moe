//! What a person does with the changes of a conversation's folder: staging, committing, commenting lines and seeing what else they touch. What is
//! typed and not sent is kept for each conversation.

use std::collections::HashMap;

use moe_core::blast_radius::BlastReport;
use moe_core::changes::{Deny, commit_gate};
use moe_core::diff::{Comment, DLine, Kind};
use moe_proto::{ChangedFile, Changes, Command, LineComment};
use rune::{TextEdit, Tx};

use crate::app::{State, Surface};
use crate::model::Event;

pub(crate) const NOTE_FIELD: &str = "changes-note";

/// What was typed about the changes of one conversation.
#[derive(Default)]
pub struct Draft {
    pub message: TextEdit,
    pub comments: Vec<Comment>,
}

#[derive(Default)]
pub struct Form {
    /// By session.
    pub(crate) of: HashMap<String, Draft>,
    /// The line being commented, and the words so far.
    pub(crate) editing: Option<Comment>,
    pub(crate) words: TextEdit,
    /// The lines are only to be read and selected, not commented.
    pub(crate) plain: bool,
    /// Why the last commit did not leave.
    pub(crate) missing: Option<&'static str>,
}

impl Form {
    /// What is being written about a line is of the tab it is written in. What is of a conversation is the same in all of them.
    pub(crate) fn trade(&mut self, other: &mut Self) {
        use std::mem::swap;
        swap(&mut self.editing, &mut other.editing);
        swap(&mut self.words, &mut other.words);
        swap(&mut self.plain, &mut other.plain);
        swap(&mut self.missing, &mut other.missing);
    }
}

pub(crate) fn draft(s: &State) -> Option<&Draft> {
    s.changes.of.get(s.model.open.as_ref()?)
}

pub(crate) fn draft_mut(s: &mut State) -> &mut Draft {
    let open = s.model.open.clone().unwrap_or_default();
    s.changes.of.entry(open).or_default()
}

pub(crate) fn shown(s: &State) -> Option<&Changes> {
    s.model.panes.changes.shown()
}

pub(crate) fn files(s: &State) -> &[ChangedFile] {
    shown(s).map_or(&[], |c| &c.files)
}

/// Something that changes the folder is on its way.
pub(crate) fn busy(s: &State) -> bool {
    s.model.is_leaving(|c| {
        matches!(
            c,
            Command::StageChanges { .. }
                | Command::CommitChanges { .. }
                | Command::PushChanges { .. }
        )
    })
}

/// Whether this file goes in the next commit, with what was asked and not answered yet.
pub(crate) fn staged(s: &State, f: &ChangedFile) -> bool {
    let mut all = s.model.pending.iter().rev();
    let asked = all.find_map(|p| match &p.command {
        Command::StageChanges { paths, staged, .. }
            if paths.is_empty() || paths.contains(&f.path) =>
        {
            Some(*staged)
        }
        _ => None,
    });
    asked.unwrap_or(f.staged)
}

fn write(s: &mut State, now: f64, command: impl FnOnce(String) -> Command) {
    if let Some(open) = s.model.open.clone() {
        s.send(now, Event::Write(command(open)));
    }
}

/// Puts these files in the next commit, or takes them out. None is all of them.
pub(crate) fn stage(s: &mut State, now: f64, paths: Vec<String>, staged: bool) {
    s.changes.missing = None;
    write(s, now, |session_id| Command::StageChanges {
        session_id,
        paths,
        staged,
    });
}

pub(crate) fn all_staged(s: &State) -> bool {
    files(s).iter().all(|f| staged(s, f))
}

pub(crate) fn stage_all(s: &mut State, tx: &mut Tx) {
    let to = !all_staged(s);
    stage(s, tx.clock(), Vec::new(), to);
}

/// Commits what is staged, or says what is missing. On a base branch it asks first.
pub(crate) fn commit(s: &mut State, tx: &mut Tx) {
    send_commit(s, tx, false);
}

pub(crate) fn commit_on_base(s: &mut State, tx: &mut Tx) {
    s.surface = None;
    send_commit(s, tx, true);
}

fn send_commit(s: &mut State, tx: &mut Tx, confirmed: bool) {
    let Some(c) = shown(s) else { return };
    let some = c.files.iter().any(|f| staged(s, f));
    let message = draft(s).map_or("", |d| d.message.text.trim()).to_string();
    let (branch, on_base) = (c.branch.clone(), c.on_base);
    let yes = confirmed.then_some(branch.as_str());
    s.changes.missing = None;
    match commit_gate(some, &message, on_base, yes, &branch) {
        Ok(()) => write(s, tx.clock(), |session_id| Command::CommitChanges {
            session_id,
            message,
            confirm: on_base.then_some(branch),
        }),
        Err(Deny::NoStaged) => s.changes.missing = Some("changes-stage-needed"),
        Err(Deny::NoMessage) => s.changes.missing = Some("changes-msg-needed"),
        Err(Deny::ConfirmBase) => s.surface = Some(Surface::CommitBase),
    }
}

/// The Host made this commit: what was typed for it goes, unless something else was typed since.
pub(crate) fn committed(s: &mut State, session: &str, message: &str) {
    if let Some(d) = s.changes.of.get_mut(session)
        && d.message.text.trim() == message
    {
        d.message.replace_text("");
    }
}

pub(crate) fn push(s: &mut State, tx: &mut Tx) {
    write(s, tx.clock(), |session_id| Command::PushChanges {
        session_id,
    });
}

/// The page that opens a pull request comes, and then the browser of this computer.
pub(crate) fn pull_request(s: &mut State, tx: &mut Tx) {
    write(s, tx.clock(), |session_id| Command::GetPullRequestPage {
        session_id,
    });
}

/// Asks the agent for the words of the commit, as a message in the conversation.
pub(crate) fn suggest(s: &mut State, tx: &mut Tx) {
    const ASK: &str = "Suggest a concise, clear git commit message (one subject line, optional short body) for the current changes in this repository. Reply with only the commit message.";
    write(s, tx.clock(), |session_id| Command::Send {
        session_id,
        message: ASK.into(),
        priority: None,
        images: vec![],
        files: vec![],
        uploads: vec![],
    });
}

pub(crate) fn open_file(s: &mut State, path: Option<String>) {
    s.changes.editing = None;
    s.model.panes.show_file(path);
}

/// Where the lines after `@@ -1,3 +10,6 @@ fn total()` are in the file as it is now, and what they are in.
pub(crate) fn place(hunk: &str) -> Option<(u64, &str)> {
    let (_, now) = hunk.strip_prefix("@@")?.split_once('+')?;
    let (at, of) = now.split_once("@@")?;
    let line = at.trim().split(',').next()?.parse().ok()?;
    Some((line, of.trim()))
}

/// All of the open diff, as git writes it.
pub(crate) fn copy(s: &mut State, tx: &mut Tx) {
    if let Some(d) = s.model.panes.diff.shown() {
        tx.copy(d.text.clone());
    }
}

// ---- the comments

pub(crate) fn comment_at<'a>(s: &'a State, file: &str, l: &DLine) -> Option<&'a Comment> {
    draft(s)?.comments.iter().find(|c| c.at(file, l))
}

pub(crate) fn edit_comment(s: &mut State, tx: &mut Tx, file: String, l: DLine) {
    let known = comment_at(s, &file, &l).cloned();
    let comment = known.unwrap_or(Comment {
        file,
        kind: l.kind,
        no: l.no,
        line: l.text,
        body: String::new(),
    });
    s.changes.words = TextEdit::new(comment.body.clone());
    s.changes.editing = Some(comment);
    tx.focus_when_shown(NOTE_FIELD, true);
}

/// Keeps the comment being written. With no words it is taken away.
pub(crate) fn keep_comment(s: &mut State) {
    let Some(mut c) = s.changes.editing.take() else {
        return;
    };
    c.body = s.changes.words.text.trim().to_string();
    remove_comment(s, &c);
    if c.body.is_empty() {
        return;
    }
    let all = &mut draft_mut(s).comments;
    all.push(c);
    all.sort_by(|a, b| (&a.file, a.no, a.kind as u8).cmp(&(&b.file, b.no, b.kind as u8)));
}

pub(crate) fn remove_comment(s: &mut State, c: &Comment) {
    let same = |o: &Comment| o.file == c.file && o.kind == c.kind && o.no == c.no;
    draft_mut(s).comments.retain(|o| !same(o));
}

/// Sends the comments to the agent. They stay until the Host has them.
pub(crate) fn review(s: &mut State, tx: &mut Tx) {
    let all = draft(s).into_iter().flat_map(|d| &d.comments);
    let all: Vec<LineComment> = all.map(told).collect();
    if !all.is_empty() {
        write(s, tx.clock(), |session_id| Command::ReviewChanges {
            session_id,
            comments: all,
        });
    }
}

fn told(c: &Comment) -> LineComment {
    LineComment {
        path: c.file.clone(),
        line: c.no,
        removed: c.kind == Kind::Del,
        text: c.line.clone(),
        comment: c.body.clone(),
    }
}

/// The agent has these comments; the ones written since stay.
pub(crate) fn reviewed(s: &mut State, session: &str, sent: &[LineComment]) {
    if let Some(d) = s.changes.of.get_mut(session) {
        d.comments.retain(|c| !sent.contains(&told(c)));
    }
}

// ---- what else they touch

/// Shows it or hides it. Turned off in the settings, it is offered to be turned on.
pub(crate) fn blast(s: &mut State) {
    let panes = &mut s.model.panes;
    panes.blast_open = !panes.blast_open;
}

pub(crate) fn turn_blast_on(s: &mut State, tx: &mut Tx) {
    s.send(
        tx.clock(),
        Event::Write(Command::SetBlastRadius { on: true }),
    );
}

/// The question for the agent goes to the box, after what is already there, for the person to send.
pub(crate) fn audit(s: &mut State, tx: &mut Tx) {
    let report = s.model.panes.blast.shown().map(BlastReport::audit_prompt);
    if report.is_some_and(|words| s.model.add_words(&words)) {
        crate::view::composer::focus_box(s, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hunk_says_the_line_and_what_it_is_in() {
        assert_eq!(
            place("@@ -1,3 +10,6 @@ fn total()"),
            Some((10, "fn total()"))
        );
        assert_eq!(place("@@ -1 +2 @@"), Some((2, "")));
        assert_eq!(place("@@@ odd"), None);
    }
}
