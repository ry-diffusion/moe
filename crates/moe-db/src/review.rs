//! The rounds of the review of an issue (MOE-1591, docs/state-machines/review.md): the commit, its tests and what each reviewer said. What is
//! said of a piece of code is a comment of the issue ([`crate::comment`]) with the number of its round.

use rusqlite::{OptionalExtension as _, Row, params};

use crate::comment::Comment;
use crate::{Card, Db, DbError, Result, now};

/// How a round ends.
pub const APPROVED: &str = "approved";
pub const CHANGES: &str = "changes";
pub const REFUSED: &str = "refused";
pub const FAILED: &str = "failed";
/// The third in changes: the person decides.
pub const PERSON: &str = "person";
pub const TESTS: &str = "tests";
pub const MOVED: &str = "moved";
pub const SKIPPED: &str = "skipped";
pub const STOPPED: &str = "stopped";

/// How a test of a round is.
pub const QUEUED: &str = "queued";
pub const RUNNING: &str = "running";
pub const PASSED: &str = "passed";
pub const CANCELLED: &str = "cancelled";

/// What became of a comment of a round. One with none of them is a remark and holds nothing.
pub const OPEN: &str = "open";
pub const FIXED: &str = "fixed";
pub const DISAGREED: &str = "disagreed";
pub const CLOSED: &str = "closed";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Round {
    pub id: i64,
    pub card_id: i64,
    /// 1 for the first of the issue.
    pub n: i64,
    pub commit: String,
    pub tree: String,
    /// What who made it said when it asked for the round.
    pub said: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    /// Empty while it is open.
    pub outcome: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Review {
    pub id: i64,
    pub round_id: i64,
    /// `reviewer`, `member`, `adversary` or `orchestrator`.
    pub who: String,
    /// The code of the member.
    pub name: String,
    /// The key of its session; empty while none was started.
    pub session: String,
    /// Empty while it reads; else [`APPROVED`], [`CHANGES`], [`REFUSED`] or [`FAILED`].
    pub verdict: String,
    pub line: String,
    /// What the adversary ran, and what came out.
    pub proof: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoundTest {
    pub id: i64,
    pub round_id: i64,
    pub name: String,
    pub state: String,
    pub secs: Option<i64>,
    pub commit: String,
    /// The file with all it wrote.
    pub log: String,
}

/// How a test ended: its name, whether it passed and the seconds it took.
pub type Ended = (String, bool, i64);

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS review_rounds(
  id INTEGER PRIMARY KEY AUTOINCREMENT, card_id INTEGER NOT NULL, n INTEGER NOT NULL, commit_id TEXT NOT NULL, tree TEXT NOT NULL DEFAULT '',
  said TEXT NOT NULL DEFAULT '', started_at INTEGER NOT NULL, ended_at INTEGER, outcome TEXT NOT NULL DEFAULT '', UNIQUE(card_id, n));
CREATE INDEX IF NOT EXISTS review_rounds_open ON review_rounds(card_id) WHERE outcome = '';
CREATE TABLE IF NOT EXISTS card_reviews(
  id INTEGER PRIMARY KEY AUTOINCREMENT, round_id INTEGER NOT NULL, who TEXT NOT NULL, name TEXT NOT NULL DEFAULT '', session TEXT NOT NULL DEFAULT '',
  verdict TEXT NOT NULL DEFAULT '', line TEXT NOT NULL DEFAULT '', proof TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS card_reviews_round ON card_reviews(round_id);
CREATE TABLE IF NOT EXISTS review_tests(
  id INTEGER PRIMARY KEY AUTOINCREMENT, round_id INTEGER NOT NULL, name TEXT NOT NULL, state TEXT NOT NULL, secs INTEGER,
  commit_id TEXT NOT NULL, log TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS review_tests_round ON review_tests(round_id);
";

const ROUND: &str = "SELECT id, card_id, n, commit_id, tree, said, started_at, ended_at, outcome FROM review_rounds";
const REVIEW: &str = "SELECT r.id, r.round_id, r.who, r.name, r.session, r.verdict, r.line, r.proof, r.at FROM card_reviews r";

fn round_row(r: &Row<'_>) -> rusqlite::Result<Round> {
    Ok(Round { id: r.get(0)?, card_id: r.get(1)?, n: r.get(2)?, commit: r.get(3)?, tree: r.get(4)?, said: r.get(5)?, started_at: r.get(6)?, ended_at: r.get(7)?, outcome: r.get(8)? })
}

fn review_row(r: &Row<'_>) -> rusqlite::Result<Review> {
    Ok(Review { id: r.get(0)?, round_id: r.get(1)?, who: r.get(2)?, name: r.get(3)?, session: r.get(4)?, verdict: r.get(5)?, line: r.get(6)?, proof: r.get(7)?, at: r.get(8)? })
}

impl Db {
    /// The open round of an issue, for `commit`: the one there is, when nobody was called to read another commit in it, else a new one. Each of
    /// `tests` waits in line unless it does already. Asked again for the same commit, it changes nothing.
    pub fn open_round(&mut self, card: i64, commit: &str, tree: &str, said: &str, tests: &[String]) -> Result<Round> {
        let tx = self.conn.transaction()?;
        let last = tx.query_row(&format!("{ROUND} WHERE card_id = ?1 ORDER BY n DESC LIMIT 1"), [card], round_row).optional()?;
        let n = last.as_ref().map_or(0, |r| r.n) + 1;
        let mut kept = None;
        if let Some(r) = last.filter(|r| r.outcome.is_empty()) {
            let read: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM card_reviews WHERE round_id = ?1)", [r.id], |x| x.get(0))?;
            if r.commit == commit || !read {
                tx.execute("UPDATE review_tests SET state = ?2 WHERE round_id = ?1 AND commit_id <> ?3 AND state IN (?4, ?5)", params![r.id, CANCELLED, commit, QUEUED, RUNNING])?;
                tx.execute("UPDATE review_rounds SET commit_id = ?2, tree = ?3 WHERE id = ?1", params![r.id, commit, tree])?;
                kept = Some(r.id);
            } else {
                end(&tx, r.id, MOVED)?;
            }
        }
        let id = if let Some(id) = kept {
            id
        } else {
            tx.execute("INSERT INTO review_rounds(card_id, n, commit_id, tree, said, started_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)", params![card, n, commit, tree, said, now()])?;
            tx.last_insert_rowid()
        };
        for name in tests {
            tx.execute(
                "INSERT INTO review_tests(round_id, name, state, commit_id) SELECT ?1, ?2, ?3, ?4
                 WHERE NOT EXISTS (SELECT 1 FROM review_tests WHERE round_id = ?1 AND name = ?2 AND commit_id = ?4 AND state IN (?3, ?5))",
                params![id, name, QUEUED, commit, RUNNING],
            )?;
        }
        let round = tx.query_row(&format!("{ROUND} WHERE id = ?1"), [id], round_row)?;
        tx.commit()?;
        Ok(round)
    }

    /// The rounds of an issue, the first one first.
    pub fn rounds(&self, card: i64) -> Result<Vec<Round>> {
        let mut st = self.conn.prepare_cached(&format!("{ROUND} WHERE card_id = ?1 ORDER BY n"))?;
        Ok(st.query_map([card], round_row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// The round of an issue that is open, with who reviews in it.
    pub fn round_open(&self, card: i64) -> Result<Option<(Round, Vec<Review>)>> {
        let round = self.conn.query_row(&format!("{ROUND} WHERE card_id = ?1 AND outcome = ''"), [card], round_row).optional()?;
        round.map(|r| self.reviews_of(r.id).map(|all| (r, all))).transpose()
    }

    /// The issues with a round that is open.
    pub fn cards_in_review(&self) -> Result<Vec<i64>> {
        let mut st = self.conn.prepare_cached("SELECT card_id FROM review_rounds WHERE outcome = '' ORDER BY card_id")?;
        Ok(st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    fn reviews_of(&self, round: i64) -> Result<Vec<Review>> {
        let mut st = self.conn.prepare_cached(&format!("{REVIEW} WHERE r.round_id = ?1 ORDER BY r.id"))?;
        Ok(st.query_map([round], review_row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Who reviewed in each round of an issue, by round.
    pub fn reviews(&self, card: i64) -> Result<Vec<Review>> {
        let mut st = self.conn.prepare_cached(&format!("{REVIEW} JOIN review_rounds o ON o.id = r.round_id WHERE o.card_id = ?1 ORDER BY r.id"))?;
        Ok(st.query_map([card], review_row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// The tests of each round of an issue, in the order they were asked for.
    pub fn round_tests(&self, card: i64) -> Result<Vec<RoundTest>> {
        let mut st = self.conn.prepare_cached(
            "SELECT t.id, t.round_id, t.name, t.state, t.secs, t.commit_id, t.log FROM review_tests t JOIN review_rounds o ON o.id = t.round_id WHERE o.card_id = ?1 ORDER BY t.id",
        )?;
        let row = |r: &Row<'_>| Ok(RoundTest { id: r.get(0)?, round_id: r.get(1)?, name: r.get(2)?, state: r.get(3)?, secs: r.get(4)?, commit: r.get(5)?, log: r.get(6)? });
        Ok(st.query_map([card], row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// The tests in line of the open round began.
    pub fn round_tests_run(&self, card: i64, names: &[String]) -> Result<()> {
        for name in names {
            self.conn.execute("UPDATE review_tests SET state = ?3 WHERE name = ?2 AND state = ?4 AND round_id IN (SELECT id FROM review_rounds WHERE card_id = ?1 AND outcome = '')", params![card, name, RUNNING, QUEUED])?;
        }
        Ok(())
    }

    /// The run of the tests of the open round ended, on `commit`: each of `ended` as it did, and the ones it did not get to are cancelled.
    pub fn round_tests_end(&self, card: i64, commit: &str, ended: &[Ended], log: &str) -> Result<()> {
        const OF: &str = "commit_id = ?2 AND state IN ('queued', 'running') AND round_id IN (SELECT id FROM review_rounds WHERE card_id = ?1 AND outcome = '')";
        for (name, ok, secs) in ended {
            self.conn.execute(&format!("UPDATE review_tests SET state = ?4, secs = ?5, log = ?6 WHERE name = ?3 AND {OF}"), params![card, commit, name, if *ok { PASSED } else { FAILED }, secs, log])?;
        }
        self.conn.execute(&format!("UPDATE review_tests SET state = ?3, log = ?4 WHERE {OF}"), params![card, commit, CANCELLED, log])?;
        Ok(())
    }

    /// Calls a reviewer to a round, or puts another session in the place of one that did not answer.
    pub fn call_reviewer(&self, round: i64, who: &str, name: &str, session: &str) -> Result<i64> {
        let there = self.conn.query_row("SELECT id FROM card_reviews WHERE round_id = ?1 AND who = ?2 AND name = ?3 AND verdict = ''", params![round, who, name], |r| r.get(0)).optional()?;
        if let Some(id) = there {
            self.conn.execute("UPDATE card_reviews SET session = ?2 WHERE id = ?1", params![id, session])?;
            return Ok(id);
        }
        self.conn.execute("INSERT INTO card_reviews(round_id, who, name, session, at) VALUES(?1, ?2, ?3, ?4, ?5)", params![round, who, name, session, now()])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Keeps a verdict with its comments, and closes the ones before it that its author names in `closes`. False: it had given one, or the
    /// round ended, and nothing changes.
    pub fn give_review(&mut self, review: &Review, comments: &[Comment], closes: &[i64]) -> Result<bool> {
        let tx = self.conn.transaction()?;
        let kept = tx.execute(
            "UPDATE card_reviews SET verdict = ?2, line = ?3, proof = ?4, at = ?5 WHERE id = ?1 AND verdict = '' AND round_id IN (SELECT id FROM review_rounds WHERE outcome = '')",
            params![review.id, review.verdict, review.line, review.proof, now()],
        )?;
        if kept == 0 {
            return Ok(false);
        }
        for id in closes {
            tx.execute("UPDATE card_comments SET mark = ?2 WHERE id = ?1 AND mark <> ''", params![id, CLOSED])?;
        }
        for c in comments {
            crate::comment::insert(&tx, c)?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// Ends the open round of an issue. An agreement closes every comment, and so does a refusal: another way is another work. False: none was open.
    pub fn end_round(&mut self, card: i64, outcome: &str) -> Result<bool> {
        let tx = self.conn.transaction()?;
        let open = tx.query_row("SELECT id FROM review_rounds WHERE card_id = ?1 AND outcome = ''", [card], |r| r.get(0)).optional()?;
        let Some(id) = open else { return Ok(false) };
        end(&tx, id, outcome)?;
        if matches!(outcome, APPROVED | REFUSED) {
            tx.execute("UPDATE card_comments SET mark = ?2 WHERE card_id = ?1 AND mark <> ''", params![card, CLOSED])?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// The person took the issue as it is: every comment is closed, and the last round that judged it says so.
    pub fn close_review(&mut self, card: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE card_comments SET mark = ?2 WHERE card_id = ?1 AND mark <> ''", params![card, CLOSED])?;
        tx.execute(
            "INSERT INTO review_rounds(card_id, n, commit_id, tree, started_at, ended_at, outcome)
             SELECT card_id, n + 1, commit_id, tree, ?2, ?2, ?3 FROM review_rounds WHERE card_id = ?1 AND n = (SELECT MAX(n) FROM review_rounds WHERE card_id = ?1) AND outcome NOT IN ('', 'approved', 'skipped')",
            params![card, now(), SKIPPED],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// What `who` wrote on lines of the code in the last rounds, and nobody was asked to do, is asked for now.
    pub fn ask_for_remarks(&self, card: i64, who: &str) -> Result<usize> {
        let sql = "UPDATE card_comments SET mark = ?3 WHERE card_id = ?1 AND who = ?2 AND mark = '' AND file <> '' AND reply_to IS NULL
                   AND round >= (SELECT MAX(n) - 1 FROM review_rounds WHERE card_id = ?1)";
        Ok(self.conn.execute(sql, params![card, who, OPEN])?)
    }

    /// What became of a comment of a round, with the commit that fixed it or the reason not to.
    pub fn mark_comment(&self, id: i64, mark: &str, answer: &str) -> Result<bool> {
        Ok(self.conn.execute("UPDATE card_comments SET mark = ?2, answer = ?3 WHERE id = ?1 AND mark NOT IN ('', ?4)", params![id, mark, answer, CLOSED])? > 0)
    }

    /// The way of an issue is wrong: it leaves who had it and is a draft again, with no answer, in one step, so nothing starts it in between.
    pub fn refuse_card(&mut self, id: i64, why: &str) -> Result<Card> {
        let card = self.card(id)?;
        if card.bundle || card.pack_id.is_some() {
            return Err(DbError::Draft(format!("card {} is in a bundle, and a bundle is no draft", card.code())));
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE cards SET lane = 'inbox', note = ?2, draft = 1, answer = NULL, session_key = NULL, lease_until = NULL, lease_epoch = lease_epoch + 1, queue_pos = NULL, paused_session = NULL, updated_at = ?3 WHERE id = ?1",
            params![id, why, now()],
        )?;
        let log = "INSERT INTO card_events(card_id, at, kind, text) VALUES(?1, ?2, ?3, ?4)";
        tx.execute(log, params![id, now(), "move", format!("{} → inbox: {why}", card.lane)])?;
        tx.execute(log, params![id, now(), "draft", "refused in its review: waits for the user's yes to another way"])?;
        tx.commit()?;
        self.card(id)
    }
}

fn end(tx: &rusqlite::Connection, round: i64, outcome: &str) -> Result<()> {
    tx.execute("UPDATE review_rounds SET outcome = ?2, ended_at = ?3 WHERE id = ?1", params![round, outcome, now()])?;
    tx.execute("UPDATE review_tests SET state = ?2 WHERE round_id = ?1 AND state IN (?3, ?4)", params![round, CANCELLED, QUEUED, RUNNING])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewCard;
    use crate::comment::SAID;

    fn names(all: &[&str]) -> Vec<String> {
        all.iter().map(|n| (*n).to_string()).collect()
    }

    fn states(db: &Db, card: i64) -> Vec<(String, String)> {
        db.round_tests(card).unwrap().into_iter().map(|t| (t.name, t.state)).collect()
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn a_round_keeps_its_tests_and_follows_the_commit_until_somebody_reads_it() {
        let mut db = Db::memory().unwrap();
        let first = db.open_round(7, "aaa", "t1", "done", &names(&["lint", "test"])).unwrap();
        assert_eq!((first.n, first.said.as_str()), (1, "done"));
        // Asked again when the run begins: the same round, with no test twice.
        assert_eq!(db.open_round(7, "aaa", "t1", "", &names(&["lint", "test"])).unwrap(), first);
        db.round_tests_run(7, &names(&["lint"])).unwrap();
        assert_eq!(states(&db, 7), [pair("lint", RUNNING), pair("test", QUEUED)]);
        // The code moved: the same round, and the tests of before did not end.
        let moved = db.open_round(7, "bbb", "t2", "", &names(&["lint", "test"])).unwrap();
        assert_eq!((moved.id, moved.commit.as_str()), (first.id, "bbb"));
        assert_eq!(states(&db, 7), [pair("lint", CANCELLED), pair("test", CANCELLED), pair("lint", QUEUED), pair("test", QUEUED)]);
        // One that fails leaves the next one not run.
        db.round_tests_end(7, "bbb", &[("lint".into(), false, 12)], "/log").unwrap();
        let all = db.round_tests(7).unwrap();
        assert_eq!((all[2].state.as_str(), all[2].secs, all[2].log.as_str()), (FAILED, Some(12), "/log"));
        assert_eq!(all[3].state, CANCELLED);
        // Somebody reads it: another commit is another round.
        db.call_reviewer(first.id, "reviewer", "", "k").unwrap();
        let second = db.open_round(7, "ccc", "t3", "", &[]).unwrap();
        assert_eq!(second.n, 2);
        assert_eq!(db.rounds(7).unwrap()[0].outcome, MOVED);
    }

    #[test]
    fn a_verdict_is_given_once_and_an_agreement_closes_the_comments() {
        let mut db = Db::memory().unwrap();
        let round = db.open_round(7, "aaa", "", "", &[]).unwrap();
        let id = db.call_reviewer(round.id, "reviewer", "", "k1").unwrap();
        assert_eq!(db.call_reviewer(round.id, "reviewer", "", "k2").unwrap(), id, "another session in its place");
        let asks = Review { id, verdict: CHANGES.into(), line: "one thing".into(), ..Review::default() };
        let on = |text: &str, mark: &str| Comment { card_id: 7, who: "reviewer".into(), text: text.into(), state: SAID.into(), round: Some(1), file: "a.rs".into(), line: Some(3), quote: "let x;".into(), mark: mark.into(), ..Comment::default() };
        assert!(db.give_review(&asks, &[on("wrong", OPEN), on("nice", "")], &[]).unwrap());
        assert!(!db.give_review(&asks, &[on("again", OPEN)], &[]).unwrap());
        let kept = db.comments(7).unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!((kept[0].file.as_str(), kept[0].line, kept[0].quote.as_str(), kept[0].round), ("a.rs", Some(3), "let x;", Some(1)));
        assert!(db.mark_comment(kept[0].id, FIXED, "bbb").unwrap());
        assert!(!db.mark_comment(kept[1].id, FIXED, "bbb").unwrap(), "a remark has no answer to wait for");
        assert!(db.end_round(7, APPROVED).unwrap() && !db.end_round(7, APPROVED).unwrap());
        let marks: Vec<_> = db.comments(7).unwrap().into_iter().map(|c| (c.mark, c.answer)).collect();
        assert_eq!(marks, [pair(CLOSED, "bbb"), pair("", "")]);
        assert!(!db.mark_comment(kept[0].id, DISAGREED, "no").unwrap(), "it is closed");
    }

    #[test]
    fn a_refused_issue_is_a_draft_with_no_yes_and_no_worker() {
        let mut db = Db::memory().unwrap();
        let id = db.add_card(&NewCard { project: "/p".into(), title: "x".into(), ..NewCard::default() }).unwrap();
        db.draft_card(id, None).unwrap();
        db.answer_draft(id, true, r#"{"go":true}"#).unwrap();
        let epoch = db.lease(id, "k", None, None, std::time::Duration::from_secs(60)).unwrap();
        db.move_card(id, "validating", Some(epoch), None).unwrap();
        let c = db.refuse_card(id, "the wrong way").unwrap();
        assert_eq!((c.lane.as_str(), c.draft, c.answer, c.session_key, c.note.as_deref()), ("inbox", true, None, None, Some("the wrong way")));
        assert!(c.lease_epoch > epoch && db.move_card(id, "building", None, None).is_err());
    }
}
