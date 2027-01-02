//! The page of an issue in parts, as a pull request (MOE-1592): what is read of its review and its code, what is said at its top, and what
//! the person does from it. `view/pr.rs` draws it. The Host keeps the account of what is missing; nothing here counts it again.

use std::collections::HashMap;

use moe_core::diff::{DLine, parse};
use moe_proto::{
    CardChanges, CardComment, CardLogEntry, CardReviews, Command, FileDiff, Lane, ReviewRound,
    TestLog,
};
use rune::{TextEdit, Tx, WakeKey};

use crate::app::{State, Surface};
use crate::cards::Card;
use crate::model::{Event, Fetch, Read};

/// A file of the branch, parsed once when it came.
#[derive(Debug)]
pub struct Diff {
    pub lines: Vec<DLine>,
    pub truncated: bool,
}

impl Diff {
    pub(crate) fn new(d: FileDiff) -> Self {
        let from = std::time::Instant::now();
        let mut lines = parse(&d.text);
        // The name of the file is over them.
        lines.retain(|l| l.kind != moe_core::diff::Kind::Header);
        tracing::debug!(lines = lines.len(), bytes = d.text.len(), took = ?from.elapsed(), "diff of an issue parsed");
        Self {
            lines,
            truncated: d.truncated,
        }
    }
}

/// What the open issue has for its parts.
#[derive(Debug, Default)]
pub struct Data {
    pub reviews: Fetch<CardReviews>,
    pub changes: Fetch<CardChanges>,
    /// The file that is open in the code, and its lines.
    pub diff: Option<(String, Fetch<Diff>)>,
    /// What one test of a round wrote, while it is shown.
    pub log: Option<((i64, String), Fetch<TestLog>)>,
}

impl Data {
    pub(crate) fn open_file(&self) -> Option<String> {
        self.diff.as_ref().map(|d| d.0.clone())
    }

    /// The lines of this file, which is the open one from now on.
    pub(crate) fn diff_of(&mut self, path: &str) -> &mut Fetch<Diff> {
        if self.diff.as_ref().is_none_or(|d| d.0 != path) {
            self.diff = Some((path.into(), Fetch::default()));
        }
        &mut self.diff.get_or_insert_with(Default::default).1
    }

    pub(crate) fn log_of(&mut self, round: i64, test: &str) -> &mut Fetch<TestLog> {
        let of = (round, test.to_string());
        if self.log.as_ref().is_none_or(|l| l.0 != of) {
            self.log = Some((of, Fetch::default()));
        }
        &mut self.log.get_or_insert_with(Default::default).1
    }

    pub(crate) fn tick(&mut self, now: f64) -> bool {
        let mut changed = self.reviews.tick(now) | self.changes.tick(now);
        changed |= self.diff.as_mut().is_some_and(|d| d.1.tick(now));
        changed |= self.log.as_mut().is_some_and(|l| l.1.tick(now));
        changed
    }

    /// An answer that is late is not of what is open now.
    pub(crate) fn diff_asked(&mut self, path: &str) -> Option<&mut Fetch<Diff>> {
        self.diff.as_mut().filter(|d| d.0 == path).map(|d| &mut d.1)
    }

    pub(crate) fn log_asked(&mut self, round: i64, test: &str) -> Option<&mut Fetch<TestLog>> {
        let open = self
            .log
            .as_mut()
            .filter(|l| l.0.0 == round && l.0.1 == test);
        open.map(|l| &mut l.1)
    }
}

/// A part of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Talk,
    Code,
    Review,
}

impl Part {
    pub const ALL: [Part; 3] = [Part::Talk, Part::Code, Part::Review];

    /// The word it is kept by, which also names its text and its key.
    pub(crate) fn slug(self) -> &'static str {
        match self {
            Part::Talk => "talk",
            Part::Code => "code",
            Part::Review => "review",
        }
    }

    pub(crate) fn of(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.slug() == slug)
    }
}

/// What the window remembers of these pages.
#[derive(Default)]
pub struct Form {
    /// The part each issue was left at. Kept by the window.
    pub(crate) part: HashMap<i64, Part>,
    /// The older round that was opened: of which issue and which one.
    pub(crate) unfolded: Option<(i64, i64)>,
    /// The line a comment is being written on: of which issue, file and line, and its words.
    pub(crate) line: Option<(i64, String, u32)>,
    pub words: TextEdit,
    /// The issue whose change is being asked, and what is asked of it.
    pub(crate) asking: Option<i64>,
    pub note: TextEdit,
    /// Why it is refused.
    pub why: TextEdit,
    /// The person pressed to integrate and it cannot: what is missing is said.
    pub(crate) told: Option<i64>,
    /// The issue whose first file was opened: one the person closed does not come back by itself.
    pub(crate) first_opened: Option<i64>,
    /// When the log of an integration that runs is read again.
    pub(crate) again_at: f64,
}

/// The key of the box of a comment on a line, which has the keyboard when it opens.
pub(crate) const LINE_FIELD: &str = "issue-line-words";
/// The key of the box of the change that is asked for.
pub(crate) const NOTE_FIELD: &str = "issue-change-words";

const WAKE: WakeKey = WakeKey::new(10);

/// The parts are drawn for an issue that has a review to show. One without, as the old ones, has the page it had.
pub(crate) fn has_parts(s: &State, id: i64) -> bool {
    s.model.issue_parts && reviews(s, id).is_some_and(|r| !r.rounds.is_empty())
}

pub(crate) fn data(s: &State, id: i64) -> Option<&Data> {
    s.model.card.as_ref().filter(|o| o.id == id).map(|o| &o.pr)
}

pub(crate) fn reviews(s: &State, id: i64) -> Option<&CardReviews> {
    data(s, id)?.reviews.shown()
}

pub(crate) fn changes(s: &State, id: i64) -> Option<&CardChanges> {
    data(s, id)?.changes.shown()
}

pub(crate) fn comments(s: &State, id: i64) -> &[CardComment] {
    let open = s.model.card.as_ref().filter(|o| o.id == id);
    open.and_then(|o| o.talk.shown())
        .map_or(&[], |t| &t.comments)
}

fn log(s: &State, id: i64) -> &[CardLogEntry] {
    let open = s.model.card.as_ref().filter(|o| o.id == id);
    open.and_then(|o| o.log.shown()).map_or(&[], |l| l)
}

pub(crate) fn part(s: &State, id: i64) -> Part {
    s.pr.part.get(&id).copied().unwrap_or_default()
}

pub(crate) fn pick(s: &mut State, id: i64, part: Part) {
    s.pr.part.insert(id, part);
    (s.pr.line, s.pr.told) = (None, None);
}

/// Whether the parts are on.
pub(crate) fn turn(s: &mut State, now: f64) {
    let on = !s.model.issue_parts;
    s.send(now, Event::IssueParts(on));
}

/// How an integration of this issue stands, as its log says it. The Host writes no steps: only that it began and how it ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Merge<'a> {
    None,
    /// It runs, and this is the last that was noted since it began.
    Runs(&'a str),
    Failed(&'a str),
}

const STARTED: &str = "integrate started ";
const FINISHED: &str = "integrate finished";
const FAILED: &str = "integration failed: ";

pub(crate) fn merge(log: &[CardLogEntry]) -> Merge<'_> {
    let gate = |e: &&CardLogEntry| e.kind == "gate";
    let Some(from) = log
        .iter()
        .rposition(|e| gate(&e) && e.text.starts_with(STARTED))
    else {
        return Merge::None;
    };
    let after = || log[from + 1..].iter().filter(gate);
    if !after().any(|e| e.text.starts_with(FINISHED)) {
        let last = after().next_back().map_or("", |e| &e.text);
        return Merge::Runs(last);
    }
    // A worker that took it back did not leave it failing.
    let moved = log[from + 1..].iter().any(|e| e.kind == "move");
    let failed = after().find_map(|e| e.text.strip_prefix(FAILED));
    failed.filter(|_| !moved).map_or(Merge::None, Merge::Failed)
}

pub(crate) fn merge_of(s: &State, id: i64) -> Merge<'_> {
    merge(log(s, id))
}

/// The comments of a review that wait for who made it: how many are open, and how many there were.
pub(crate) fn open_comments(all: &[CardComment]) -> (usize, usize) {
    let of = || {
        all.iter()
            .filter(|c| c.reply_to.is_none() && !c.mark.is_empty())
    };
    (of().filter(|c| c.mark == "open").count(), of().count())
}

/// The sentence at the top: its text id with what goes in it, and whose turn it is.
pub(crate) struct Headline {
    pub words: String,
    pub turn: String,
}

pub(crate) fn headline(s: &State, c: &Card) -> Headline {
    let i = &s.i18n;
    let id = c.id;
    let who = crate::board::who(s, c).unwrap_or_else(|| i.t("comment-by-agent"));
    let say = |words: String, turn: String| Headline { words, turn };
    let you = || i.t("issue-turn-you");
    let theirs = || i.ta("issue-turn-of", &[("who", who.clone().into())]);
    let reviews = reviews(s, id);
    let round = reviews.and_then(|r| r.rounds.last());
    if c.lane == Lane::Done {
        let base = changes(s, id)
            .filter(|ch| ch.landed.is_some())
            .map(|ch| ch.base.clone());
        let words = match base {
            Some(base) => i.ta("issue-head-landed", &[("base", base.into())]),
            None => i.t("issue-head-done"),
        };
        return say(words, i.t("issue-turn-nobody"));
    }
    if matches!(merge_of(s, id), Merge::Runs(_)) {
        return say(i.t("issue-head-merging"), i.t("issue-turn-moe"));
    }
    if c.draft {
        let refused = round.is_some_and(|r| r.outcome == "refused");
        let words = if refused {
            "issue-head-refused"
        } else {
            "issue-head-draft"
        };
        return say(i.t(words), you());
    }
    match c.lane {
        Lane::NeedsYou => {
            let split = round.is_some_and(|r| r.outcome == "person");
            let words = if split {
                "issue-head-no-agreement"
            } else {
                "issue-head-needs-you"
            };
            say(i.t(words), you())
        }
        Lane::Ready => {
            let missing = reviews.map_or(0, |r| r.missing.len());
            let words = match (merge_of(s, id), missing) {
                (Merge::Failed(_), _) => i.t("issue-head-merge-failed"),
                (_, 0) => i.t("issue-head-ready"),
                (_, n) => i.ta("issue-head-ready-lacks", &[("n", n.into())]),
            };
            say(words, you())
        }
        Lane::Building => {
            let (open, all) = open_comments(comments(s, id));
            let words = match open {
                0 => i.ta("issue-head-building", &[("who", who.clone().into())]),
                _ => i.ta(
                    "issue-head-fixing",
                    &[
                        ("who", who.clone().into()),
                        ("open", open.into()),
                        ("all", all.into()),
                    ],
                ),
            };
            say(words, theirs())
        }
        Lane::Validating => {
            let Some(r) = round.filter(|r| r.outcome.is_empty()) else {
                return say(i.t("issue-head-checking"), i.t("issue-turn-moe"));
            };
            let said = r.reviews.iter().filter(|v| !v.verdict.is_empty()).count();
            if said == 0 && running(r) {
                return say(i.t("issue-head-tests"), i.t("issue-turn-moe"));
            }
            let words = i.ta(
                "issue-head-reviewing",
                &[("said", said.into()), ("all", r.reviews.len().into())],
            );
            say(words, i.t("issue-turn-reviewers"))
        }
        _ => say(String::new(), you()),
    }
}

pub(crate) fn running(r: &ReviewRound) -> bool {
    r.tests
        .iter()
        .any(|t| matches!(t.state.as_str(), "running" | "queued"))
}

/// A change can be asked of it, and it can be refused: it has work, and nothing of it is in the base.
pub(crate) fn reviewable(s: &State, c: &Card) -> bool {
    let open = matches!(c.lane, Lane::Validating | Lane::Ready | Lane::NeedsYou);
    open && !c.draft && c.branch.is_some() && has_parts(s, c.id)
}

/// It can be accepted over its reviewer: something of the review is missing, which is the only time this is offered.
pub(crate) fn approvable(s: &State, c: &Card) -> bool {
    let lacks = |m: &moe_proto::CardMissing| m.what == "review" || m.what == "comments";
    let lacks = reviews(s, c.id).is_some_and(|r| r.missing.iter().any(lacks));
    reviewable(s, c) && c.lane != Lane::Ready && lacks
}

/// Writes what is typed on the line that was picked.
pub(crate) fn comment_line(s: &mut State, tx: &mut Tx) {
    let words = s.pr.words.text.trim().to_string();
    let Some((card, file, line)) = s.pr.line.clone() else {
        return;
    };
    if words.is_empty() || s.model.cut_off() {
        return;
    }
    let command = Command::CommentCard {
        card,
        text: words,
        reply_to: None,
        file: Some(file),
        line: Some(line.into()),
    };
    crate::board::write(s, tx.clock(), command);
    (s.pr.line, s.pr.words) = (None, TextEdit::default());
}

/// Opens the box on a line. What was typed on another one is not lost: it is where the box is.
pub(crate) fn edit_line(s: &mut State, tx: &mut Tx, card: i64, file: String, line: u32) {
    s.pr.line = Some((card, file, line));
    tx.focus(LINE_FIELD, true);
}

/// Asks who made it for a change: the note is a round of the review, and takes the comments on the lines with it.
pub(crate) fn ask_change(s: &mut State, tx: &mut Tx) {
    let note = s.pr.note.text.trim().to_string();
    let Some(card) = s.pr.asking else { return };
    if note.is_empty() || s.model.cut_off() {
        return;
    }
    let command = Command::MoveCard {
        card,
        lane: Lane::Building,
        note: Some(note),
        depends_on: None,
        project: None,
    };
    crate::board::write(s, tx.clock(), command);
    (s.pr.asking, s.pr.note) = (None, TextEdit::default());
}

/// Opens the box of the change that is asked for, of the open issue.
pub(crate) fn asks_change(s: &mut State, tx: &mut Tx) {
    if let Some(id) = crate::board::card(s).map(|c| c.id) {
        s.pr.asking = Some(id);
        tx.focus(NOTE_FIELD, true);
    }
}

/// The way of it is wrong: it is a draft again, with the reason.
pub(crate) fn refuse(s: &mut State, now: f64) {
    let why = s.pr.why.text.trim().to_string();
    if why.is_empty() {
        return;
    }
    crate::board::write_one(s, now, |c| Command::RefuseCard { card: c.id, why });
    s.pr.why = TextEdit::default();
    crate::board::shut(s);
}

/// Integrates it, or says what is missing when it cannot.
pub(crate) fn integrate(s: &mut State, id: i64) {
    let lacks = reviews(s, id).is_none_or(|r| !r.missing.is_empty());
    if lacks || !s.model.local || s.model.cut_off() {
        s.pr.told = Some(id);
    } else {
        crate::board::show(s, Surface::CardIntegrate);
    }
}

/// Taking it out is the orchestrator's work: the words of the request are written for the person to send.
pub(crate) fn undo(s: &mut State, tx: &mut Tx, id: i64) {
    let Some(c) = s.model.card_of(id).cloned() else {
        return;
    };
    let commit = changes(s, id)
        .and_then(|ch| ch.landed.as_ref())
        .map(|l| l.commit.clone());
    let Some(commit) = commit else { return };
    let short = commit.chars().take(7).collect::<String>();
    let words = s.i18n.ta(
        "issue-undo-ask",
        &[("code", c.code.clone().into()), ("commit", short.into())],
    );
    crate::board::leave(s);
    crate::board::open(s, tx.clock(), c.project);
    s.board.ask = TextEdit::new(&words);
    tx.focus(crate::board::ASK, true);
}

/// Reads the log of an integration that runs again, while its page is on the screen.
pub(crate) fn follow(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let shown = crate::board::page(s).filter(|id| has_parts(s, *id));
    let Some(id) = shown else { return false };
    let mut changed = false;
    // The first file of the code that is shown opens by itself.
    let first = (part(s, id) == Part::Code && s.pr.first_opened != Some(id))
        .then(|| data(s, id).filter(|d| d.diff.is_none()))
        .flatten()
        .and_then(|d| d.changes.shown()?.files.first().map(|f| f.path.clone()));
    if let Some(path) = first {
        s.pr.first_opened = Some(id);
        changed |= s.send(now, Event::CardFile(Some(path)));
    }
    if !matches!(merge_of(s, id), Merge::Runs(_)) {
        return changed;
    }
    if now >= s.pr.again_at {
        s.pr.again_at = now + moe_kit::INTEGRATION_READ_AGAIN;
        changed |= s.send(now, Event::Again(Read::CardLog(id)));
        changed |= s.send(now, Event::Again(Read::CardReviews(id)));
    }
    tx.wake_at_key(WAKE, s.pr.again_at);
    changed
}

#[cfg(test)]
mod tests;
