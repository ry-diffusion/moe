//! The review of an issue, in rounds (MOE-1591, ADR 0236, docs/state-machines/review.md): who reads it, what each says, what who made it
//! answers, and how the round ends. Nobody here accepts an impact or a plan: that is the person's (ADR 0229).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use moe_core::member as council;
use moe_db::Card;
use moe_db::comment::{Comment, SAID, THINKING};
use moe_db::review::{APPROVED, CHANGES, CLOSED, DISAGREED, FAILED, FIXED, MOVED, OPEN, PASSED, PERSON, QUEUED, REFUSED, RUNNING, Review, Round, RoundTest, SKIPPED, STOPPED, TESTS};
use moe_proto::Reason;
use serde_json::{Value, json};

use crate::comment::{AGENT, MEMBER_WHO, ORCHESTRATOR, PERSON as PERSON_WHO, comments_of, cut};
use crate::host::Host;
use crate::orchestra::cards::CardMoved;
use crate::orchestra::integrate::Missing;
use crate::orchestra::{GateConfig, Shown, base_branch, git, short};
use crate::relay::quoted;
use crate::store;

/// The one that always reads, with a clean context.
pub const REVIEWER: &str = "reviewer";
/// The one that tries to break the change.
pub const ADVERSARY: &str = "adversary";

/// The rounds one point stays unsettled before the person decides it.
const ROUNDS: usize = 3;
/// The rounds in a row that ask for changes, each for something new, before the person looks: reviewers that always find one more thing cost.
const MOST: usize = 6;
/// How much of a line a comment keeps.
pub(crate) const QUOTE_MAX: usize = 300;
/// The common reviewers of a round that may fail.
const TRIES: usize = 2;
/// The letters of each side when the issue goes to the person.
const SIDE_MAX: usize = 240;
/// The comments one verdict may carry.
const COMMENTS_MAX: usize = 60;
/// The letters of the change that go in the request of a member, which has no shell to read it with.
const DIFF_MAX: usize = 60_000;
/// The letters of what who made it reads at once.
const ALL_MAX: usize = 24_000;

const AGAIN: &str = "[moe] Your turn ended with no verdict, and the round waits for it. Finish what is missing and call board_review once.";

/// The reviewers that were asked once more for their verdict.
#[derive(Default)]
pub struct Asked(HashSet<u64>);

/// A verdict as it came, with the whole commit that was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Given {
    pub commit: String,
    pub verdict: String,
    pub line: String,
    pub proof: String,
    pub comments: Vec<Comment>,
    pub closes: Vec<i64>,
}

/// What who made it says of one comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Fixed(i64, String),
    Disagreed(i64, String),
}

/// Whether the council and the adversary review in this project: read from the base checkout, so a branch does not turn it on for itself.
pub fn more_on(project: &Path) -> bool {
    crate::orchestra::worktree::worktree_scripts(project).and_then(|s| s.review_council) == Some(true)
}

/// A verdict that keeps the issue from going on. The adversary's only does with proof.
fn holds(r: &Review) -> bool {
    matches!(r.verdict.as_str(), CHANGES | REFUSED) && !(r.who == ADVERSARY && r.proof.is_empty())
}

/// How a round ends. `None`: somebody did not answer yet.
pub fn outcome(reviews: &[Review]) -> Option<&'static str> {
    if reviews.is_empty() || reviews.iter().any(|r| r.verdict.is_empty()) {
        return None;
    }
    let held = |verdict: &str| reviews.iter().any(|r| holds(r) && r.verdict == verdict);
    Some(match () {
        () if held(REFUSED) => REFUSED,
        () if held(CHANGES) => CHANGES,
        () if reviews.iter().any(|r| r.who == REVIEWER && r.verdict == APPROVED) => APPROVED,
        () => FAILED,
    })
}

/// The rounds in changes since the last agreement, or since the person decided, from round `first` on.
fn in_a_row(rounds: &[Round], first: i64) -> usize {
    rounds.iter().rev().take_while(|r| !matches!(r.outcome.as_str(), APPROVED | PERSON | REFUSED | SKIPPED | FAILED)).filter(|r| r.outcome == CHANGES && r.n >= first).count()
}

/// Whether a round that asks for changes goes to the person: something asked before it is still not settled after [`ROUNDS`], or there were
/// [`MOST`] in a row. Rounds that settle what was asked and find another thing are the work going on, and no disagreement (MOE-1610).
fn no_agreement(rounds: &[Round], now: i64, comments: &[Comment]) -> bool {
    let oldest = comments.iter().filter(|c| waits(c)).filter_map(|c| c.round).filter(|n| *n < now).min();
    oldest.is_some_and(|n| in_a_row(rounds, n) + 1 >= ROUNDS) || in_a_row(rounds, 0) + 1 >= MOST
}

/// What the last round that judged the issue says against it. `None`: nothing, or nobody judged it.
pub fn against(rounds: &[Round]) -> Option<&Round> {
    let judged = rounds.iter().rev().find(|r| matches!(r.outcome.as_str(), APPROVED | CHANGES | REFUSED | PERSON | SKIPPED))?;
    (!matches!(judged.outcome.as_str(), APPROVED | SKIPPED)).then_some(judged)
}

/// Whether somebody still waits for what becomes of it.
pub fn waits(c: &Comment) -> bool {
    !c.mark.is_empty() && c.mark != CLOSED
}

fn sentence(text: &str) -> String {
    let text = text.trim();
    let end = text.char_indices().find(|(i, c)| *c == '\n' || (matches!(c, '.' | '!' | '?') && text[i + c.len_utf8()..].starts_with([' ', '\n'])));
    let one = end.map_or(text, |(i, c)| &text[..i + if c == '\n' { 0 } else { c.len_utf8() }]);
    short(one, SIDE_MAX)
}

fn place(c: &Comment) -> String {
    match (c.file.is_empty(), c.line) {
        (true, _) => String::new(),
        (false, None) => format!("{}: ", c.file),
        (false, Some(n)) => format!("{}:{n}: ", c.file),
    }
}

/// The comments of earlier rounds that still wait, for who reviews `round`. What another said in this very one is not told: who is called late
/// reads as blind as who was called first.
fn still_open(all: &[Comment], round: &Round) -> String {
    let mut out = String::new();
    for c in all.iter().filter(|c| waits(c) && c.round != Some(round.n)) {
        out += &format!("\n#{} by {} {}\n{}", c.id, c.who, place(c), quoted(&c.text));
        out += &match c.mark.as_str() {
            FIXED => format!("\n  Who made it says it is fixed in {}.", c.answer),
            DISAGREED => format!("\n  Who made it disagrees:\n{}", quoted(&c.answer)),
            _ => "\n  No answer yet.".to_string(),
        };
    }
    if out.is_empty() { out } else { format!("\n\nComments of earlier rounds that are not closed. Begin by them:{out}\nName in closes the ones of yours that are settled. One of yours that you leave out is open again when you ask for changes. The common reviewer also judges the ones of who is not in this round.") }
}

/// How a verdict is given, for every reviewer.
fn how(card: &Card, round: &Round) -> String {
    format!(
        "This is round {n} of its review, and it is about commit {commit}. Give your verdict with one call of board_review: card=\"{code}\", commit=\"{commit}\", say (one sentence) and verdict:
- \"approved\": nothing has to change. A comment you add is then only a remark.
- \"changes\": something has to be fixed. Each problem is one of comments: {{file, line, text}}, with what is wrong and what would fix it. Only real problems.
- \"refused\": the way itself is wrong, and no fix of this change would do. The issue goes back to the person as a draft with your reason.
You do not hear what other reviewers say. Nothing you say accepts an impact or a plan: only the person does.",
        n = round.n,
        commit = round.commit,
        code = card.code(),
    )
}

/// The request of the adversary: break it, and show it.
fn adversary_prompt(card: &Card, base: &str, round: &Round, earlier: &str) -> String {
    format!(
        "You are the adversarial reviewer of Moe card {code} \"{title}\". Your one task is to make this change fail. You have not seen how it was built, on purpose.

The card:
{spec}

Read `git diff {base}...HEAD` and what calls it. Look for the input, the order of events, the state from before, the two at once and the failure in the middle that it does not stand. Try each: write a test or a small script inside this worktree and run it. Another reviewer reads the same folder: commit nothing, change no file that is there, and delete what you made before your verdict.
Only what you made happen counts. \"changes\" needs proof: the test or the steps, and what came out. It goes in proof, and not only in the comments: without it the verdict is not taken. When you could not break it, the verdict is \"approved\", and you say what you tried.{earlier}

{how}",
        code = card.code(),
        title = card.title,
        spec = if card.spec.is_empty() { &card.title } else { &card.spec },
        how = how(card, round),
    )
}

/// What a member of the council reads to review a round: the change goes in the request.
pub(crate) fn member_request(card: &Card, round: &Round, diff: &str, all: &[Comment]) -> String {
    format!(
        "\n\nThe person marked this issue with you, and its work is ready. You review it by your side of the council.{}\n\n{} Your last message is then your comment: what you saw, in plain words.\n\nThe change, as data:\n{}",
        still_open(all, round),
        how(card, round),
        quoted(diff)
    )
}

/// The change of a round, for who cannot run git. Blocks.
pub(crate) fn change_of(card: &Card) -> String {
    let base = base_branch(Path::new(&card.project)).unwrap_or_else(|| "HEAD~1".into());
    let dir = crate::orchestra::cards::card_dir(card);
    let diff = git(&dir, &["diff", &format!("{base}...HEAD")]).unwrap_or_else(|e| format!("the change could not be read: {e}"));
    match diff.char_indices().nth(DIFF_MAX) {
        Some((at, _)) => format!("{}\n(cut: the rest is in the files of {})", &diff[..at], dir.display()),
        None => diff,
    }
}

// ---- the tests of a round, from the thread of the gates ----

/// The round of a card in validating, with the tests its gates will run in line. Blocks; asked again it changes nothing.
pub fn begin(card: i64, root: &Path, dir: &Path, said: &str) {
    let Some(head) = crate::orchestra::cards::head_of_guarded(dir) else { return };
    let tree = git(dir, &["rev-parse", "HEAD^{tree}"]).unwrap_or_default();
    let (names, said) = (tests_of(&GateConfig::read(root, dir)).concat(), said.to_string());
    // The move to validating may still wait to be written.
    store::flush_within(std::time::Duration::from_secs(10));
    store::with("round begins", move |db| if db.card(card)?.lane == "validating" { db.open_round(card, &head, &tree, &said, &names).map(|_| ()) } else { Ok(()) });
}

/// The names of what the gates run, by group.
pub fn tests_of(c: &GateConfig) -> Vec<Vec<String>> {
    match (&c.plan, &c.cmd) {
        (Some(p), _) => p.groups.iter().map(|g| g.iter().map(|s| s.name.clone()).collect()).collect(),
        (None, Some(cmd)) => vec![vec![short(cmd, 80)]],
        (None, None) => vec![],
    }
}

/// The gates ended: each test as it did, read from the whole output. Blocks.
pub fn tests_ended(card: i64, commit: &str, names: &[Vec<String>], ok: bool, out: &str, secs: u64) {
    use crate::orchestra::{gate_plan, gates};
    let log = out.lines().rev().find_map(|l| l.strip_prefix("log: ")).unwrap_or_default().to_string();
    let whole = if log.is_empty() { None } else { std::fs::read_to_string(&log).ok() };
    let mut ended = gate_plan::ended(whole.as_deref().unwrap_or(out));
    // What the machine cut judged nothing.
    let judged = !(gates::is_no_space(out) || gates::is_host_down(out) || out.starts_with(gates::TIMED_OUT));
    if ended.is_empty() && judged && let [only] = &names.concat()[..] {
        ended = vec![(only.clone(), ok, i64::try_from(secs).unwrap_or(0))];
    }
    let commit = commit.to_string();
    store::with("round tests", move |db| db.round_tests_end(card, &commit, &ended, &log));
}

// ---- what comes from a tool ----

/// The verdict of a call of `board_review`. The commit is as the agent wrote it.
pub fn given(a: &Value) -> Result<Given, String> {
    let text = |k: &str| a[k].as_str().map_or_default(cut);
    let verdict = match a["verdict"].as_str() {
        Some(v @ (APPROVED | CHANGES | REFUSED)) => v.to_string(),
        _ => return Err("verdict is approved, changes or refused".into()),
    };
    let commit = a["commit"].as_str().map(str::trim).filter(|c| !c.is_empty()).ok_or("commit is required: the one you read")?.to_string();
    let listed = a["comments"].as_array().map_or_default(Vec::as_slice);
    if listed.len() > COMMENTS_MAX {
        return Err(format!("at most {COMMENTS_MAX} comments: keep the ones that matter"));
    }
    let mut comments = Vec::new();
    for c in listed {
        let said = c["text"].as_str().map(cut).filter(|t| !t.is_empty()).ok_or("each comment needs text")?;
        let file = c["file"].as_str().unwrap_or_default().trim().trim_start_matches("./").to_string();
        if file.starts_with('/') || file.split('/').any(|p| p == "..") {
            return Err(format!("{file} is not a file of the project: write it from the project's folder"));
        }
        comments.push(Comment { text: said, line: c["line"].as_i64().filter(|n| *n > 0 && !file.is_empty()), file, ..Comment::default() });
    }
    let line = text("say");
    if line.is_empty() && (verdict == REFUSED || (verdict == CHANGES && comments.is_empty())) {
        return Err("say why, in a sentence".into());
    }
    let closes = a["closes"].as_array().map_or_default(|all| all.iter().filter_map(Value::as_i64).collect());
    Ok(Given { commit, verdict, line, proof: text("proof"), comments, closes })
}

/// The answers of a call of `board_review_answer`.
pub fn answers(a: &Value) -> Result<Vec<Answer>, String> {
    let all = a["answers"].as_array().filter(|l| !l.is_empty()).ok_or("answers is required: one for each comment")?;
    all.iter()
        .map(|one| {
            let id = one["comment"].as_i64().ok_or("each answer needs comment, its number")?;
            let said = |k: &str| one[k].as_str().map(cut).filter(|t| !t.is_empty());
            match (said("fixed"), said("disagree")) {
                (Some(commit), None) => Ok(Answer::Fixed(id, commit)),
                (None, Some(why)) => Ok(Answer::Disagreed(id, why)),
                _ => Err(format!("comment {id}: give fixed with the commit, or disagree with the reason, and not both")),
            }
        })
        .collect()
}

/// The whole commit `rev` names in `dir`. Blocks.
pub fn commit_of(dir: &Path, rev: &str) -> Option<String> {
    let plain = rev.len() >= 7 && rev.bytes().all(|b| b.is_ascii_hexdigit());
    plain.then(|| git(dir, &["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")]).ok()).flatten()
}

/// Puts on each comment the words of the line it is about, as they are in `commit`. Blocks.
pub fn quote_lines(dir: &Path, commit: &str, comments: &mut [Comment]) {
    for c in comments {
        let Some(n) = c.line.and_then(|n| usize::try_from(n).ok()) else { continue };
        let text = git(dir, &["show", &format!("{commit}:{}", c.file)]).unwrap_or_default();
        c.quote = text.lines().nth(n.saturating_sub(1)).map_or_default(|l| short(l, QUOTE_MAX));
    }
}

// ---- the round, on the actor ----

fn open_of(card: i64) -> Option<(Round, Vec<Review>)> {
    store::with("open round", |db| db.round_open(card)).flatten()
}

impl Host {
    fn label(&self, who: &str, name: &str) -> String {
        match who {
            MEMBER_WHO => council::handle(name).trim_start_matches('@').to_string(),
            ADVERSARY => self.i18n.t("review-adversary"),
            ORCHESTRATOR => self.i18n.t("orchestrator"),
            _ => self.i18n.t("role-reviewer"),
        }
    }

    /// Who reviews besides the common reviewer: the members the person marked the issue with, and the adversary when it weighs or was asked.
    fn more_reviewers(card: &Card) -> Vec<(&'static str, String)> {
        let marks = store::with("card members", |db| db.card_members(card.id)).unwrap_or_default();
        let weighs = crate::orchestra::consequences::gate_report(card).is_some_and(|r| r.irreversible || r.max_axis() >= moe_core::consequences::GATE_AT);
        let asked = weighs || marks.iter().any(|m| m == ADVERSARY);
        let members = marks.into_iter().filter(|m| council::name_of(m).is_some()).map(|m| (MEMBER_WHO, m));
        members.chain(asked.then(|| (ADVERSARY, String::new()))).collect()
    }

    /// Whether anybody besides the common reviewer is to read this issue.
    pub(crate) fn more_asked(&self, card: &Card) -> bool {
        more_on(Path::new(&card.project)) && !Self::more_reviewers(card).is_empty()
    }

    /// Nobody has to read the change: the round ends with it.
    pub(crate) fn round_skipped(&self, id: i64) {
        store::with("round skipped", move |db| db.end_round(id, SKIPPED));
    }

    /// The tests passed: whoever reviews this round is called. After a restart, only the ones that did not answer and are gone.
    pub(crate) fn call_reviewers(&mut self, card: &Card, dir: &Path, base: &str, frames: &[moe_db::CardFrame]) {
        let id = card.id;
        let head = crate::orchestra::cards::head_of(dir).unwrap_or_default();
        let tree = git(dir, &["rev-parse", "HEAD^{tree}"]).unwrap_or_default();
        let said = card.note.clone().unwrap_or_default();
        let Some(round) = store::with("round", move |db| db.open_round(id, &head, &tree, &said, &[])) else {
            tracing::error!(card = id, "the round was not kept: nobody was called to review");
            return self.move_card_parked(id, "needs_you", Some(&self.i18n.t("review-not-kept")));
        };
        let there = open_of(id).map_or_default(|(_, all)| all);
        let more = if more_on(Path::new(&card.project)) { Self::more_reviewers(card) } else { vec![] };
        for (who, name) in std::iter::once((REVIEWER, String::new())).chain(more) {
            let of = |r: &&Review| r.who == who && r.name == name;
            let answered = there.iter().filter(of).any(|r| !matches!(r.verdict.as_str(), "" | FAILED));
            let at_it = there.iter().filter(of).any(|r| r.verdict.is_empty() && self.reads(&r.session));
            if answered || at_it {
                continue;
            }
            self.call_reviewer(card, &round, who, &name, (dir, base, frames));
        }
        self.board_dirty();
    }

    /// Whether the session of a reviewer is at work, or can go on.
    fn reads(&self, key: &str) -> bool {
        !key.is_empty() && self.sessions.iter().any(|s| s.key == key && !s.archived && (s.client.is_some() || s.connecting || s.working()))
    }

    /// Whether everybody the open round waits for is at work. `None`: no round is open, or it waits for nobody.
    pub(crate) fn round_goes(&self, card: i64) -> Option<bool> {
        let (_, all) = open_of(card)?;
        let mut waits = all.iter().filter(|r| r.verdict.is_empty()).peekable();
        waits.peek()?;
        Some(waits.all(|r| self.reads(&r.session)))
    }

    fn call_reviewer(&mut self, card: &Card, round: &Round, who: &'static str, name: &str, (dir, base, frames): (&Path, &str, &[moe_db::CardFrame])) {
        use crate::edit::{Assign, SessionEdit};
        let (of, n) = (round.id, name.to_string());
        if who == MEMBER_WHO {
            store::with("call member", move |db| db.call_reviewer(of, MEMBER_WHO, &n, ""));
            return self.member_reviews(card, name, round.n);
        }
        let project = PathBuf::from(&card.project);
        let parent = self.coordinator(&project);
        let orch = parent.and_then(|c| self.session(c)).map_or(self.new_session.agent, |s| s.agent);
        let runs = self.role_runs(Some(&project), crate::orchestra::picks::Role::Reviewer, orch);
        let sid = self.create_background_session(runs.agent, dir.to_path_buf(), parent, card.branch.clone());
        let title = if who == ADVERSARY { format!("{} {}", card.code(), self.label(who, "")) } else { format!("{} {}", card.code(), card.title) };
        self.edit(sid, SessionEdit::Assign(Assign { role: Some("reviewer"), model: runs.model, level: Some(moe_core::Level::Off), card_id: Some(card.id), title: Some(title), ..Assign::default() }));
        self.save(sid);
        let key = self.session(sid).map_or_default(|s| s.key.clone());
        store::with("call reviewer", move |db| db.call_reviewer(of, who, "", &key));
        tracing::info!(card = card.id, sid, who, round = round.n, "a reviewer is called to the round");
        let earlier = still_open(&comments_of(card.id), round);
        let prompt = if who == ADVERSARY {
            adversary_prompt(card, base, round, &earlier)
        } else {
            let worker = crate::orchestra::personas::for_card(card.id);
            let asked = crate::orchestra::reviewer_prompt(card, base, &crate::orchestra::consequences::spec_mitigations(card), worker.as_ref().map(|p| p.name.as_str()));
            let bundle = if card.bundle { crate::orchestra::bundle::reviewer_block(&store::read("bundle members", |db| db.bundle_members(card.id)).unwrap_or_default()) } else { String::new() };
            format!("{asked}{}{bundle}{earlier}\n\n{}", crate::design_link::review_instructions(frames), how(card, round))
        };
        self.send_system(sid, prompt, "worker");
    }

    /// The round `from` was called to and did not answer yet.
    fn seat(&self, from: u64, card: i64) -> Result<(Round, Review), String> {
        let key = self.session(from).map(|s| s.key.clone()).ok_or("calling session is gone")?;
        let (round, all) = open_of(card).ok_or("no round of this issue is open: there is nothing to review, end your turn")?;
        let mine = all.into_iter().rfind(|r| r.session == key).ok_or("you were not called to review this round")?;
        if mine.verdict.is_empty() { Ok((round, mine)) } else { Err("you gave your verdict in this round already".into()) }
    }

    /// The folder and the commit of the round `from` reviews.
    pub(crate) fn seat_of(&self, from: u64, card: i64) -> Result<(PathBuf, String), String> {
        let (round, _) = self.seat(from, card)?;
        let c = self.cached_card(card).ok_or("no such card")?;
        Ok((crate::orchestra::cards::card_dir(&c), round.commit))
    }

    /// A reviewer from before the rounds moves its card: it gets a round, of the commit the branch is at.
    pub(crate) fn seat_for_move(&mut self, from: u64, card: i64, head: &str) {
        let Some(key) = self.session(from).map(|s| s.key.clone()).filter(|_| open_of(card).is_none_or(|(_, all)| all.is_empty())) else { return };
        let head = head.to_string();
        store::with("round of a move", move |db| {
            let round = db.open_round(card, &head, "", "", &[])?;
            db.call_reviewer(round.id, REVIEWER, "", &key)
        });
    }

    /// A verdict, whoever gives it and through whatever tool. `head`: where the branch is now.
    pub(crate) fn review_given(&mut self, from: u64, id: i64, g: Given, head: Option<&str>) -> Result<String, String> {
        let (round, seat) = self.seat(from, id)?;
        let card = self.cached_card(id).filter(|c| c.lane == "validating").ok_or("the issue is not being reviewed any more: end your turn")?;
        if g.commit != round.commit {
            return Err(format!("round {} is about commit {}, and you read another one ({}). Read that one and give your verdict again", round.n, round.commit, g.commit));
        }
        if head.is_some_and(|h| h != round.commit) {
            self.round_moved(&card);
            return Err(format!("the code changed since commit {}, so this verdict is of something else and was not kept. A new round begins with the tests: end your turn", round.commit));
        }
        if seat.who == ADVERSARY && g.verdict == REFUSED {
            return Err("the adversary does not refuse: ask for changes, with the proof".into());
        }
        // The first one that ran wrote its proof in the comments, and all it broke became remarks that held nothing (MOE-1592).
        if seat.who == ADVERSARY && g.verdict == CHANGES && g.proof.is_empty() {
            return Err("nothing was kept: \"changes\" needs proof, which is what you ran and what came out of it. Call board_review again with it in proof, and not only in the comments. If you made nothing fail, the verdict is \"approved\", and your comments go with it as remarks".into());
        }
        let all = comments_of(id);
        let mine = |c: &Comment| c.who == seat.who && (seat.who != MEMBER_WHO || c.name == seat.name) && waits(c);
        if let Some(other) = g.closes.iter().find(|of| !all.iter().any(|c| c.id == **of && mine(c))) {
            return Err(format!("comment {other} is not an open one of yours: who opened it closes it"));
        }
        let review = Review { verdict: g.verdict, line: g.line, proof: g.proof, ..seat.clone() };
        let held = holds(&review);
        let closes = if review.verdict == APPROVED { all.iter().filter(|c| mine(c)).map(|c| c.id).collect() } else { g.closes };
        let mut comments = g.comments;
        if comments.is_empty() && held {
            comments.push(Comment { text: review.line.clone(), ..Comment::default() });
        }
        let name = if review.who == MEMBER_WHO { review.name.clone() } else { self.label(&review.who, "") };
        for c in &mut comments {
            (c.card_id, c.who, c.name, c.state, c.session) = (id, review.who.clone(), name.clone(), SAID.into(), review.session.clone());
            (c.round, c.mark) = (Some(round.n), if held { OPEN.into() } else { String::new() });
        }
        // What it did not settle waits for an answer again.
        let again: Vec<(i64, String)> = all.iter().filter(|c| held && mine(c) && !closes.contains(&c.id)).map(|c| (c.id, c.answer.clone())).collect();
        let (kept, verdict) = (review.clone(), review.verdict.clone());
        let saved = store::with("verdict", move |db| {
            let given = db.give_review(&kept, &comments, &closes)?;
            for (id, answer) in again.iter().filter(|_| given) {
                db.mark_comment(*id, OPEN, answer)?;
            }
            Ok(given)
        });
        if saved != Some(true) {
            return Err("the verdict was not saved: try again".into());
        }
        tracing::info!(card = id, round = round.n, who = review.who, verdict, "a verdict is given");
        self.talk_changed(id);
        Ok(if let Some(end) = self.round_settle(id) {
            let lane = self.cached_card(id).map_or_default(|c| c.lane);
            format!("your verdict is kept. Round {} ended: {end}. card {} is now in {lane}", round.n, card.code())
        } else {
            let left = open_of(id).map_or(0, |(_, all)| all.iter().filter(|r| r.verdict.is_empty()).count());
            format!("your verdict is kept. The round waits for {left} more: nothing of it is told before. End your turn")
        })
    }

    /// The branch moved under a round: it ends with no judgement, and the tests run on what is there now.
    fn round_moved(&mut self, card: &Card) {
        let id = card.id;
        store::with("round moved", move |db| db.end_round(id, MOVED));
        store::log_card("round moved", id, "gate", "the code changed while it was reviewed: a new round begins with the tests");
        self.run_card_gates(card.clone());
    }

    /// A reviewer that cannot answer any more. A common one is called again once.
    fn seat_failed(&mut self, id: i64, review: &Review, why: &str) {
        let failed = Review { verdict: FAILED.into(), line: cut(why), ..review.clone() };
        if store::with("reviewer failed", move |db| db.give_review(&failed, &[], &[])) != Some(true) {
            return;
        }
        tracing::warn!(card = id, who = review.who, why, "a reviewer ended with no verdict");
        let Some((round, all)) = open_of(id) else { return };
        let tries = all.iter().filter(|r| r.who == REVIEWER && r.verdict == FAILED).count();
        let card = self.cached_card(id).filter(|_| review.who == REVIEWER && tries < TRIES);
        match card.as_ref().and_then(|c| c.worktree.clone().map(|w| (c, PathBuf::from(w)))) {
            Some((card, dir)) => {
                let base = base_branch(Path::new(&card.project)).unwrap_or_else(|| "HEAD~1".into());
                let frames = store::read("card frames", |db| db.card_frames(id)).unwrap_or_default();
                self.call_reviewer(card, &round, REVIEWER, "", (&dir, &base, &frames));
            }
            None => drop(self.round_settle(id)),
        }
        self.talk_changed(id);
    }

    /// A member ended its turn: with no verdict in an open round, it failed.
    pub(crate) fn member_seat_over(&mut self, id: i64, key: &str, why: &str) {
        let seat = open_of(id).and_then(|(_, all)| all.into_iter().find(|r| r.who == MEMBER_WHO && r.session == key && r.verdict.is_empty()));
        if let Some(seat) = seat {
            self.seat_failed(id, &seat, why);
        }
    }

    /// The turn of a reviewer ended. With no verdict, and nothing of it that goes on, it is asked once more, and then it failed.
    pub(crate) fn reviewer_turn_done(&mut self, sid: u64) {
        let Some((key, card)) = self.session(sid).and_then(|s| Some((s.key.clone(), s.card_id?))) else { return };
        let Ok((_, seat)) = self.seat(sid, card) else { return };
        let waits = self.session(sid).is_some_and(|s| !s.queued.is_empty() || s.t.tasks_running() || s.t.awake.is_some());
        if waits || self.helper_goes(sid) || crate::run_task::live_sessions().contains(&key) {
            return;
        }
        if self.review_asked.0.insert(sid) {
            return self.send_system(sid, AGAIN.into(), "note");
        }
        self.seat_failed(card, &seat, "its turn ended with no verdict");
    }

    /// Runs on every change of the board: a round does not wait for somebody whose conversation is gone.
    pub(crate) fn rounds_ensure(&mut self) {
        // Before the conversations are loaded, all would look gone.
        if self.sessions.is_empty() {
            return;
        }
        for id in store::with("cards in review", |db| db.cards_in_review()).unwrap_or_default() {
            let Some((_, all)) = open_of(id) else { continue };
            let gone: Vec<Review> = all.into_iter().filter(|r| r.verdict.is_empty() && !r.session.is_empty() && !self.sessions.iter().any(|s| s.key == r.session)).collect();
            for r in &gone {
                self.seat_failed(id, r, "its conversation is gone");
            }
        }
    }

    /// Ends the open round when everybody answered, and does what follows. The one place with the rules of the end: refused, three in a row and
    /// what goes to the person.
    fn round_settle(&mut self, id: i64) -> Option<&'static str> {
        let (round, reviews) = open_of(id)?;
        let mut end = outcome(&reviews)?;
        let rounds = store::with("rounds", |db| db.rounds(id)).unwrap_or_default();
        let comments = comments_of(id);
        if end == CHANGES && no_agreement(&rounds, round.n, &comments) {
            end = PERSON;
        }
        let said = self.summary(&round, &reviews, &comments);
        if store::with("round ends", move |db| db.end_round(id, end)) != Some(true) {
            tracing::error!(card = id, "the end of the round was not kept");
            return None;
        }
        store::log_card("round ended", id, "note", &self.i18n.ta("review-round-ended", &[("n", round.n.into()), ("how", self.i18n.t(&format!("review-end-{end}")).into())]));
        match end {
            APPROVED => self.move_card_parked(id, "ready", Some(&said)),
            CHANGES => self.move_card_parked(id, "building", Some(&said)),
            PERSON => {
                let note = self.two_sides(&round, in_a_row(&rounds, 0) + 1, &reviews, &comments);
                self.move_card_parked(id, "needs_you", Some(&format!("{note}\n\n{said}")));
            }
            REFUSED => self.card_refused(id, &said),
            _ => self.move_card_parked(id, "needs_you", Some(&self.i18n.t("review-nobody"))),
        }
        self.talk_changed(id);
        Some(end)
    }

    /// The round in a note, as the reviewer's always was: with one reviewer and one comment, its very words.
    fn summary(&self, round: &Round, reviews: &[Review], comments: &[Comment]) -> String {
        let one = reviews.len() == 1;
        let mut out: Vec<String> = Vec::new();
        for r in reviews.iter().filter(|r| r.verdict != FAILED && !r.line.is_empty()) {
            out.push(if one { r.line.clone() } else { format!("{}: {}", self.label(&r.who, &r.name), r.line) });
        }
        let lines: HashSet<&str> = reviews.iter().map(|r| r.line.as_str()).collect();
        let of_round = comments.iter().filter(|c| c.round == Some(round.n) && c.reply_to.is_none() && !lines.contains(c.text.as_str()));
        out.extend(of_round.map(|c| format!("- {}{}", place(c), c.text)));
        out.join("\n")
    }

    /// Each side in a sentence, when the rounds did not agree.
    fn two_sides(&self, round: &Round, n: usize, reviews: &[Review], comments: &[Comment]) -> String {
        let asked = reviews.iter().filter(|r| holds(r)).map(|r| if r.line.is_empty() { comments.iter().find(|c| c.round == Some(round.n) && c.who == r.who).map_or_default(|c| c.text.clone()) } else { r.line.clone() });
        let asks = asked.map(|t| sentence(&t)).collect::<Vec<_>>().join(" ");
        let made = comments.iter().rev().find(|c| c.round == Some(round.n) && c.who == AGENT && c.reply_to.is_some()).or_else(|| comments.iter().rev().find(|c| c.who == AGENT && c.round.is_some()));
        let made = sentence(made.map_or(round.said.as_str(), |c| &c.text));
        self.i18n.ta("review-two-sides", &[("n", n.into()), ("review", asks.into()), ("made", if made.is_empty() { self.i18n.t("review-said-nothing") } else { made }.into())])
    }

    /// The way is wrong: a draft again, and who made it stops. A bundle is no draft, so it waits for the person as it is.
    fn card_refused(&mut self, id: i64, why: &str) {
        let Some(before) = self.cached_card(id) else { return };
        let note = why.to_string();
        let done = store::with("refuse card", move |db| Ok(db.refuse_card(id, &note).map_err(|e| e.to_string())));
        let card = match done {
            Some(Ok(card)) => card,
            other => {
                tracing::warn!(card = id, error = ?other.and_then(Result::err), "a refused issue could not be a draft again");
                return self.move_card_parked(id, "needs_you", Some(why));
            }
        };
        self.put_card_in_cache(&card);
        let plan = self.plan_card_move(&before, &card, Some(why));
        self.apply_move_plan(&before, &card, plan, Some(why));
        let view = self.card_view(&card, &Shown::Lean);
        self.park_card_moved(CardMoved { view, card: card.clone() });
        let text = format!("card {} \"{}\" was refused in its review: the way is wrong, and it is a draft again. The yes the person gave was to the old way. Write another with board_add (card and spec), show it to them and wait for their answer. The reason:\n{}", card.code(), card.title, quoted(why));
        self.notify_coordinator(Path::new(&card.project), text, true);
    }

    /// The person refuses an issue: as when a reviewer does, and it is theirs to say at any time before it is done.
    pub(crate) fn refuse_by_person(&mut self, id: i64, why: &str) -> Result<moe_proto::Reply, moe_proto::ProtoError> {
        use crate::client_write::refuse;
        use moe_proto::ErrorCode::{BadRequest, Conflict};
        let card = self.card(id)?;
        let why = cut(why);
        if why.is_empty() {
            return Err(refuse(BadRequest, Reason::EmptyName, "say why: who makes the next one reads it"));
        }
        if !matches!(card.lane.as_str(), "building" | "validating" | "needs_you" | "ready") || card.bundle || card.pack_id.is_some() {
            return Err(refuse(Conflict, Reason::CardWrongLane, format!("card {} is in {} and cannot be refused", card.code(), card.lane)));
        }
        if self.integrating.is_some() {
            return Err(refuse(Conflict, Reason::IntegrateBusy, "a card is being integrated: try again when it is done"));
        }
        self.add_comment(&Comment { card_id: id, who: PERSON_WHO.into(), text: why.clone(), state: SAID.into(), ..Comment::default() });
        self.round_left(id);
        self.card_refused(id, &why);
        self.talk_changed(id);
        Ok(moe_proto::Reply::Ack)
    }

    /// An issue left validating by another hand than the round's: the round ends as it is, and judges nothing.
    pub(crate) fn round_left(&self, id: i64) {
        store::with("round left", move |db| {
            let Some((round, _)) = db.round_open(id)? else { return Ok(false) };
            let failed = db.round_tests(id)?.iter().any(|t| t.round_id == round.id && t.commit == round.commit && t.state == FAILED);
            db.end_round(id, if failed { TESTS } else { STOPPED })
        });
    }

    /// The orchestrator or the person sends an issue back with a note: a round of that one comment, which ends where it moves. What the person
    /// wrote on lines of the code since the last round is asked for with it.
    pub(crate) fn sent_back_by_hand(&mut self, before: &Card, note: &str, who: &'static str) {
        let (id, text) = (before.id, cut(note));
        let row = Comment { card_id: id, who: who.into(), text: text.clone(), state: SAID.into(), mark: OPEN.into(), ..Comment::default() };
        store::with("sent back", move |db| {
            let round = if let Some((round, _)) = db.round_open(id)? {
                round
            } else {
                let last = db.rounds(id)?.pop().unwrap_or_default();
                db.open_round(id, &last.commit, &last.tree, "", &[])?
            };
            let seat = db.call_reviewer(round.id, who, "", "")?;
            db.give_review(&Review { id: seat, verdict: CHANGES.into(), line: text, ..Review::default() }, &[Comment { round: Some(round.n), ..row }], &[])?;
            if who == PERSON_WHO {
                db.ask_for_remarks(id, PERSON_WHO)?;
            }
            db.end_round(id, CHANGES)
        });
    }

    /// Whether a note that takes an issue out of needs_you is a change the person asks for: the review put it there, or they wrote on lines
    /// of the code what nobody was asked to do yet. Any other note answers a question of who made it.
    pub(crate) fn change_is_asked(&self, id: i64) -> bool {
        store::read("asked from needs_you", |db| {
            let Some(last) = db.rounds(id)?.pop() else { return Ok(false) };
            let remark = |c: &Comment| c.who == PERSON_WHO && c.mark.is_empty() && !c.file.is_empty() && c.reply_to.is_none() && c.round == Some(last.n);
            Ok(matches!(last.outcome.as_str(), PERSON | FAILED) || db.comments(id)?.iter().any(remark))
        })
        .unwrap_or_default()
    }

    /// The orchestrator moved an issue to ready: what it asked for itself is settled, and what a reviewer asked for is not. What is left.
    pub(crate) fn readied_by_hand(&mut self, id: i64) -> Vec<String> {
        store::with("readied", move |db| {
            for c in db.comments(id)?.iter().filter(|c| c.who == ORCHESTRATOR && waits(c)) {
                db.mark_comment(c.id, CLOSED, &c.answer)?;
            }
            let rounds = db.rounds(id)?;
            let by_it = against(&rounds).is_some_and(|r| db.reviews(id).is_ok_and(|all| all.iter().filter(|v| v.round_id == r.id && holds(v)).all(|v| v.who == ORCHESTRATOR)));
            if by_it && !db.comments(id)?.iter().any(waits) { db.close_review(id) } else { Ok(()) }
        });
        self.talk_changed(id);
        self.review_lacks(id).into_iter().map(|l| l.1).collect()
    }

    /// The person took the issue as it is.
    pub(crate) fn readied_by_person(&mut self, id: i64) {
        store::with("readied by the person", move |db| db.close_review(id));
        self.talk_changed(id);
    }

    /// What the review has against the issue: the last judgement, and the comments nobody closed. A round that cannot be read holds it.
    pub(crate) fn review_lacks(&self, id: i64) -> Vec<(&'static str, String)> {
        let code = store::code_of(id);
        let Some((rounds, comments)) = store::read("review state", |db| Ok((db.rounds(id)?, db.comments(id)?))) else {
            return vec![("review", format!("the review of card {code} could not be read"))];
        };
        let mut out = Vec::new();
        if let Some(r) = against(&rounds) {
            out.push(("review", format!("round {} of the review of card {code} did not approve it: move it to validating for a new round. Only the person takes it as it is", r.n)));
        }
        let open: Vec<String> = comments.iter().filter(|c| waits(c)).map(|c| format!("#{}", c.id)).collect();
        if !open.is_empty() {
            out.push(("comments", format!("card {code} has comments of its review that are not closed: {}", open.join(", "))));
        }
        out
    }

    /// Who made the issue answers comments of its review. `commits`: the whole commit of each fix, and whether the branch has it.
    pub(crate) fn review_answered(&mut self, from: u64, id: i64, answers: Vec<Answer>) -> Result<String, String> {
        let card = self.cached_card(id).ok_or("no such card")?;
        let s = self.session(from).ok_or("calling session is gone")?;
        let (key, name) = (s.key.clone(), self.name_of(s).unwrap_or_default());
        if card.session_key.as_deref() != Some(key.as_str()) {
            return Err(format!("only who has {} answers its review", card.code()));
        }
        let all = comments_of(id);
        for a in &answers {
            let (Answer::Fixed(of, _) | Answer::Disagreed(of, _)) = a;
            if !all.iter().any(|c| c.id == *of && waits(c)) {
                return Err(format!("comment {of} waits for no answer here. The open ones: {}", all.iter().filter(|c| waits(c)).map(|c| c.id.to_string()).collect::<Vec<_>>().join(", ")));
            }
        }
        let count = answers.len();
        let saved = store::with("review answered", move |db| {
            for a in &answers {
                match a {
                    Answer::Fixed(of, commit) => drop(db.mark_comment(*of, FIXED, commit)?),
                    Answer::Disagreed(of, why) => {
                        db.mark_comment(*of, DISAGREED, why)?;
                        // Said under the comment too: the next answer takes the place of this one on it.
                        let round = all.iter().find(|c| c.id == *of).and_then(|c| c.round);
                        db.add_comment(&Comment { card_id: id, who: AGENT.into(), name: name.clone(), text: why.clone(), reply_to: Some(*of), state: SAID.into(), session: key.clone(), round, ..Comment::default() })?;
                    }
                }
            }
            db.comments(id)
        });
        let now = saved.ok_or("the answers were not saved")?;
        self.talk_changed(id);
        let left: Vec<String> = now.iter().filter(|c| c.mark == OPEN).map(|c| c.id.to_string()).collect();
        let rest = if left.is_empty() { "every comment has an answer: move the card to validating for the next round".to_string() } else { format!("with no answer yet: {}", left.join(", ")) };
        Ok(format!("{count} answered on {}; {rest}", card.code()))
    }

    /// Sends who made the issue what its last round asked for.
    pub(crate) fn tell_maker(&mut self, card: &Card) {
        let worker = card.session_key.as_ref().and_then(|k| self.sessions.iter().find(|s| &s.key == k && s.role == "worker")).map(|s| s.id);
        if let Some((worker, message)) = worker.zip(self.asked_of_maker(card)) {
            self.send_system(worker, message, "note");
        }
    }

    /// Everything the last round asked for, for who made the issue. `None`: it did not ask for changes.
    pub(crate) fn asked_of_maker(&self, card: &Card) -> Option<String> {
        let id = card.id;
        let (rounds, comments, reviews) = store::with("asked", |db| Ok((db.rounds(id)?, db.comments(id)?, db.reviews(id)?)))?;
        let round = rounds.last().filter(|r| r.outcome == CHANGES)?;
        let mut out = format!("[moe] Round {} of the review of {} asks for changes. All of it, each comment with its number:", round.n, card.code());
        for r in reviews.iter().filter(|r| r.round_id == round.id && !r.line.is_empty() && !comments.iter().any(|c| c.text == r.line)) {
            let who = if r.who == MEMBER_WHO { self.label(&r.who, &r.name) } else { r.who.clone() };
            out += &format!("\n({who}, {})\n{}", r.verdict, quoted(&r.line));
        }
        for c in comments.iter().filter(|c| waits(c)) {
            let who = if c.who == MEMBER_WHO { self.label(&c.who, &c.name) } else { c.who.clone() };
            out += &format!("\n#{} {}({who})\n{}", c.id, place(c), quoted(&c.text));
            if c.mark == OPEN && !c.answer.is_empty() {
                out += "\n  You answered this one before, and it was not settled.";
            }
        }
        let out = short(&out, ALL_MAX);
        Some(format!("{out}\n\nFix each, or disagree when you have a reason, and say it with board_review_answer: card=\"{}\", answers=[{{comment, fixed: \"<commit>\"}} or {{comment, disagree: \"<why>\"}}]. Then move the card to validating again (epoch {}).", card.code(), card.lease_epoch))
    }

    /// The tool `board_ask_review`: the adversary is called by whoever works on it; a member of the council is the person's to call, so they
    /// are asked on the issue.
    pub(crate) fn ask_review(&mut self, from: u64, a: &Value) -> Result<String, String> {
        let id = a["card"].as_i64().ok_or("card is required")?;
        let card = store::with("ask review: card", |db| db.card(id)).ok_or("no such card")?;
        let (role, key) = self.session(from).map(|s| (s.role.clone(), s.key.clone())).ok_or("calling session is gone")?;
        if self.project_of(from).is_none_or(|p| crate::orchestra::project_key(&p) != card.project) {
            return Err(format!("{} is of another project", card.code()));
        }
        if !more_on(Path::new(&card.project)) {
            return Err("this project has only the common review: review_council = true in .moe/worktree.toml turns the council and the adversary on".into());
        }
        let who = a["who"].as_str().unwrap_or_default();
        if who == ADVERSARY {
            store::with("ask adversary", move |db| db.mark_card(id, ADVERSARY, true)).ok_or("it was not saved")?;
            store::log_card("adversary asked", id, "note", &self.i18n.t("review-adversary-asked"));
            return Ok(format!("the next round of {} also has an adversary", card.code()));
        }
        let Some(name) = council::name_of(who) else { return Err("who is adversary, product, engineering, risk or ux".into()) };
        if role != "coordinator" {
            return Err("only the orchestrator asks the person for a member of the council: tell it with send_message".into());
        }
        let why = a["why"].as_str().map(cut).filter(|w| !w.is_empty()).ok_or("why is required: the person decides by it")?;
        if store::with("card members", |db| db.card_members(id)).unwrap_or_default().iter().any(|m| m == who) {
            return Ok(format!("{name} is marked on {} already and reviews its next round", card.code()));
        }
        if let Some(c) = comments_of(id).into_iter().rev().find(|c| asks(c).is_some_and(|(m, _)| m == who)) {
            return Ok(match asks(&c) {
                Some((_, Some(false))) => format!("the person said no to {name} on {}", card.code()),
                _ => format!("the person was asked for {name} on {} and did not answer: the common review goes on without it", card.code()),
            });
        }
        let text = self.i18n.ta("review-ask-member", &[("member", format!("Conselho/{name}").into()), ("why", why.into())]);
        let row = Comment { card_id: id, who: ORCHESTRATOR.into(), text, state: SAID.into(), session: key, why: format!("{ASKS}{who}"), ..Comment::default() };
        self.add_comment(&row).ok_or("the question was not saved")?;
        Ok(format!("the person is asked on {}. Do not wait: with no answer the common review goes on without {name}", card.code()))
    }

    /// The person marked the issue with a member, or took the mark out: the question about it, when there is one, has its answer.
    pub(crate) fn ask_answered(&mut self, id: i64, member: &str, yes: bool) {
        let Some(c) = comments_of(id).into_iter().rev().find(|c| asks(c).is_some_and(|(m, _)| m == member)) else { return };
        let why = format!("{ASKS}{member}{}", if yes { ":yes" } else { ":no" });
        store::with("ask answered", move |db| db.set_comment_why(c.id, &why));
    }

    /// The row of the answer of a member in a round, and its start. After a restart, the one there is starts again.
    fn member_reviews(&mut self, card: &Card, member: &str, n: i64) {
        let why = format!("{ROUND_WHY}{n}");
        let there = comments_of(card.id).into_iter().rev().find(|c| c.who == MEMBER_WHO && c.name == member && c.why == why);
        match there {
            Some(mut row) => {
                (row.state, row.text, row.session, row.at) = (THINKING.into(), String::new(), String::new(), moe_db::now());
                store::with("member again", move |db| db.update_comment(&row));
                self.talk_changed(card.id);
            }
            None => drop(self.add_comment(&Comment { card_id: card.id, who: MEMBER_WHO.into(), name: member.into(), state: THINKING.into(), why, ..Comment::default() })),
        }
        self.member_next(card.id, member);
    }

    /// Whether a comment was made in this round, by a verdict or as the last message of a member.
    pub(crate) fn said_in(c: &Comment, round: &Round) -> bool {
        c.round == Some(round.n) || c.why.strip_prefix(ROUND_WHY).is_some_and(|n| n.parse() == Ok(round.n))
    }

    /// The round a row of a member is its verdict in, while it is open.
    pub(crate) fn round_of_row(row: &Comment) -> Option<Round> {
        let n: i64 = row.why.strip_prefix(ROUND_WHY)?.parse().ok()?;
        open_of(row.card_id).map(|(r, _)| r).filter(|r| r.n == n)
    }

    /// A member took its place in the round.
    pub(crate) fn member_seated(row: &Comment) {
        if let Some(round) = Self::round_of_row(row) {
            let (name, key) = (row.name.clone(), row.session.clone());
            store::with("member seated", move |db| db.call_reviewer(round.id, MEMBER_WHO, &name, &key));
        }
    }
}

/// The tests of the open round as they are now: what the gate that runs said already, and the group it is at.
fn tests_now(tests: &mut [RoundTest], commit: &str, groups: &[Vec<String>], out: &str) {
    let ended = crate::orchestra::gate_plan::ended(out);
    let at = groups.iter().find(|g| g.iter().any(|n| !ended.iter().any(|e| e.0 == *n)));
    for t in tests.iter_mut().filter(|t| t.commit == commit && matches!(t.state.as_str(), QUEUED | RUNNING)) {
        if let Some((_, ok, secs)) = ended.iter().find(|e| e.0 == t.name) {
            (t.state, t.secs) = (if *ok { PASSED } else { FAILED }.into(), Some(*secs));
        } else if at.is_some_and(|g| g.contains(&t.name)) {
            t.state = RUNNING.into();
        }
    }
}

/// `GetCardReviews`: the rounds, and the one account of what is missing. Git and the log of the gate are read off the actor.
pub(crate) async fn card_reviews(h: &crate::actor::HostHandle, id: i64) -> Result<moe_proto::CardReviews, moe_proto::ProtoError> {
    use moe_proto::{CardMissing, CardReviews, ReviewRound, ReviewTest, ReviewVerdict};
    let (card, missing, adversary) = crate::client_board::on(h, move |h| {
        let card = h.card(id)?;
        let adversary = Host::more_reviewers(&card).iter().any(|m| m.0 == ADVERSARY);
        Ok((card.clone(), h.integrate_missing(&card), adversary))
    })
    .await?;
    let read = smol::unblock(move || {
        let (rounds, reviews, mut tests) = store::read("rounds", |db| Ok((db.rounds(id)?, db.reviews(id)?, db.round_tests(id)?)))?;
        let (root, dir) = (PathBuf::from(&card.project), crate::orchestra::cards::card_dir(&card));
        if let Some(open) = rounds.last().filter(|r| r.outcome.is_empty())
            && let Some(out) = crate::orchestra::gate_holder::so_far(id)
        {
            tests_now(&mut tests, &open.commit, &tests_of(&GateConfig::read(&root, &dir)), &out);
        }
        let mut missing = missing;
        let passed = rounds.last().is_some_and(|r| {
            // One that ran again counts by its last time.
            let of: Vec<&RoundTest> = tests.iter().filter(|t| t.round_id == r.id && t.commit == r.commit).collect();
            !of.is_empty() && of.iter().enumerate().all(|(i, t)| t.state == PASSED || of[i + 1..].iter().any(|later| later.name == t.name))
        });
        // Of a ready one the integration runs them on the whole.
        if card.lane != "ready" && !passed {
            let text = format!("the tests of card {} did not pass on its last commit", card.code());
            let at = missing.iter().position(|m| matches!(m.what, "review" | "comments")).unwrap_or(missing.len());
            missing.insert(at, Missing { what: "tests", reason: Reason::TestsMissing, text });
        }
        if let (Some(branch), Some(base)) = (&card.branch, base_branch(&root))
            && conflicts(&root, &base, branch)
        {
            missing.push(Missing { what: "conflict", reason: Reason::MergeConflict, text: format!("the branch of card {} conflicts with {base}", card.code()) });
        }
        let last = rounds.last().map(|r| r.id);
        let why = |t: &RoundTest| if t.state == FAILED && Some(t.round_id) == last { read::why(&t.log, &t.name) } else { vec![] };
        let of_round = |r: &Round| ReviewRound {
            round: r.n,
            commit: r.commit.clone(),
            said: r.said.clone(),
            started_at: r.started_at,
            ended_at: r.ended_at,
            outcome: r.outcome.clone(),
            reviews: reviews.iter().filter(|v| v.round_id == r.id).map(|v| ReviewVerdict { who: v.who.clone(), name: v.name.clone(), verdict: v.verdict.clone(), line: v.line.clone(), proof: v.proof.clone(), at: (!v.verdict.is_empty()).then_some(v.at) }).collect(),
            tests: tests.iter().filter(|t| t.round_id == r.id).map(|t| ReviewTest { name: t.name.clone(), state: t.state.clone(), secs: t.secs, commit: t.commit.clone(), log: t.log.clone(), why: why(t) }).collect(),
        };
        let council = more_on(&root);
        Some(CardReviews {
            card: id,
            rounds: rounds.iter().map(of_round).collect(),
            missing: missing.into_iter().map(|m| CardMissing { what: m.what.into(), reason: m.reason, text: m.text }).collect(),
            council,
            adversary: council && adversary,
        })
    });
    read.await.ok_or_else(|| crate::client_write::refuse(moe_proto::ErrorCode::Internal, Reason::SystemFailed, "the review could not be read"))
}

/// Whether merging `branch` into `base` would stop at a conflict. Changes no checkout. Blocks.
fn conflicts(root: &Path, base: &str, branch: &str) -> bool {
    let out = std::process::Command::new("git").arg("-C").arg(root).args(["merge-tree", "--write-tree", "--name-only", base, branch]).output();
    // 1 is a conflict; anything else that is not 0 is git that could not tell.
    out.is_ok_and(|o| o.status.code() == Some(1))
}

/// How the `why` of a comment begins when it is the verdict of a member in a round, and when it asks the person for a member.
const ROUND_WHY: &str = "round:";
const ASKS: &str = "asks:";

/// The member a comment asks the person for, and what they said.
pub fn asks(c: &Comment) -> Option<(&str, Option<bool>)> {
    let rest = c.why.strip_prefix(ASKS)?;
    Some(match rest.split_once(':') {
        Some((member, said)) => (member, Some(said == "yes")),
        None => (rest, None),
    })
}

/// The rounds of an issue for an agent that reads it: of the one that is open, only who did not answer yet and nothing that was said.
pub fn for_agents(card: i64) -> Option<Value> {
    let (rounds, reviews, comments) = store::read("rounds", |db| Ok((db.rounds(card)?, db.reviews(card)?, db.comments(card)?)))?;
    let list = rounds.iter().map(|r| {
        let of: Vec<&Review> = reviews.iter().filter(|v| v.round_id == r.id).collect();
        if r.outcome.is_empty() {
            return json!({"round": r.n, "commit": r.commit, "open": true, "reviewers": of.len()});
        }
        let said: Vec<Value> = of.iter().map(|v| json!({"who": v.who, "name": v.name, "verdict": v.verdict, "say": v.line})).collect();
        let on = comments.iter().filter(|c| c.round == Some(r.n) && c.reply_to.is_none() && c.why.is_empty());
        let on: Vec<Value> = on.map(|c| json!({"comment": c.id, "who": c.who, "file": c.file, "line": c.line, "text": short(&c.text, 1_000), "state": c.mark, "answer": c.answer})).collect();
        json!({"round": r.n, "commit": r.commit, "ended": r.outcome, "reviews": said, "comments": on})
    });
    let list: Vec<Value> = list.collect();
    (!list.is_empty()).then(|| json!(list))
}

pub(crate) mod read;
#[cfg(test)]
mod tests;
