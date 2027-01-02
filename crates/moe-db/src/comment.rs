//! What is said on an issue (MOE-1590): its comments, apart from its log (`card_events`), and the members of the council it is marked with.

use rusqlite::{Row, params};

use crate::{Db, Result, now};

/// A comment as it is kept. An answer still being thought of has no words yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comment {
    pub id: i64,
    pub card_id: i64,
    pub at: i64,
    /// `person`, `orchestrator`, `agent`, `member` or `impact`.
    pub who: String,
    /// The name of the agent, or the code of the member.
    pub name: String,
    pub text: String,
    /// The comment this one answers.
    pub reply_to: Option<i64>,
    /// `said`, `thinking` or `failed`.
    pub state: String,
    /// The key of the session: who asked, or, for an answer, the member that thinks about it (empty: not started yet).
    pub session: String,
    /// For a member the issue is marked with, what it comments on ("draft", "review:2"): once each.
    pub why: String,
    /// The skill a member should have had and was not found.
    pub lacks: String,
    /// The round of the review it is of (MOE-1591, [`crate::review`]), and the file, the line and the words of it when it is about one.
    pub round: Option<i64>,
    pub file: String,
    pub line: Option<i64>,
    pub quote: String,
    /// What became of it: `open`, `fixed`, `disagreed` or `closed`. Empty: nobody waits for an answer.
    pub mark: String,
    /// The commit that fixed it, or the reason not to.
    pub answer: String,
}

pub const SAID: &str = "said";
pub const THINKING: &str = "thinking";
pub const FAILED: &str = "failed";

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS card_comments(
  id INTEGER PRIMARY KEY AUTOINCREMENT, card_id INTEGER NOT NULL, at INTEGER NOT NULL, who TEXT NOT NULL, name TEXT NOT NULL DEFAULT '',
  text TEXT NOT NULL DEFAULT '', reply_to INTEGER, state TEXT NOT NULL, session TEXT NOT NULL DEFAULT '', why TEXT NOT NULL DEFAULT '',
  lacks TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS card_comments_card ON card_comments(card_id);
CREATE INDEX IF NOT EXISTS card_comments_thinking ON card_comments(card_id) WHERE state = 'thinking';
CREATE TABLE IF NOT EXISTS card_members(card_id INTEGER NOT NULL, member TEXT NOT NULL, PRIMARY KEY(card_id, member));
";

/// What a comment of a review has more.
pub(crate) const REVIEW_COLS: [(&str, &str); 6] =
    [("round", "INTEGER"), ("file", "TEXT NOT NULL DEFAULT ''"), ("line", "INTEGER"), ("quote", "TEXT NOT NULL DEFAULT ''"), ("mark", "TEXT NOT NULL DEFAULT ''"), ("answer", "TEXT NOT NULL DEFAULT ''")];

const COLS: &str = "id, card_id, at, who, name, text, reply_to, state, session, why, lacks, round, file, line, quote, mark, answer";

pub(crate) fn insert(conn: &rusqlite::Connection, c: &Comment) -> Result<i64> {
    conn.execute(
        "INSERT INTO card_comments(card_id, at, who, name, text, reply_to, state, session, why, lacks, round, file, line, quote, mark, answer)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![c.card_id, now(), c.who, c.name, c.text, c.reply_to, c.state, c.session, c.why, c.lacks, c.round, c.file, c.line, c.quote, c.mark, c.answer],
    )?;
    Ok(conn.last_insert_rowid())
}

fn row(r: &Row<'_>) -> rusqlite::Result<Comment> {
    Ok(Comment {
        id: r.get(0)?,
        card_id: r.get(1)?,
        at: r.get(2)?,
        who: r.get(3)?,
        name: r.get(4)?,
        text: r.get(5)?,
        reply_to: r.get(6)?,
        state: r.get(7)?,
        session: r.get(8)?,
        why: r.get(9)?,
        lacks: r.get(10)?,
        round: r.get(11)?,
        file: r.get(12)?,
        line: r.get(13)?,
        quote: r.get(14)?,
        mark: r.get(15)?,
        answer: r.get(16)?,
    })
}

impl Db {
    /// Keeps a comment; `id` and `at` of what is given are not read.
    pub fn add_comment(&self, c: &Comment) -> Result<i64> {
        insert(&self.conn, c)
    }

    /// Writes again what of a comment changes: its words, its state, who thinks about it, the skill it lacked and its hour.
    pub fn update_comment(&self, c: &Comment) -> Result<()> {
        self.conn.execute("UPDATE card_comments SET text = ?2, state = ?3, session = ?4, lacks = ?5, at = ?6 WHERE id = ?1", params![c.id, c.text, c.state, c.session, c.lacks, c.at])?;
        Ok(())
    }

    pub fn set_comment_why(&self, id: i64, why: &str) -> Result<()> {
        self.conn.execute("UPDATE card_comments SET why = ?2 WHERE id = ?1", params![id, why])?;
        Ok(())
    }

    /// The comments of an issue, the oldest first.
    pub fn comments(&self, card: i64) -> Result<Vec<Comment>> {
        let mut st = self.conn.prepare(&format!("SELECT {COLS} FROM card_comments WHERE card_id = ?1 ORDER BY id"))?;
        Ok(st.query_map([card], row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Every answer still being thought of, in any issue.
    pub fn thinking_comments(&self) -> Result<Vec<Comment>> {
        let mut st = self.conn.prepare(&format!("SELECT {COLS} FROM card_comments WHERE state = '{THINKING}' ORDER BY id"))?;
        Ok(st.query_map([], row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// The members each marked issue has, by issue.
    pub fn marked_cards(&self) -> Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare("SELECT card_id, member FROM card_members ORDER BY card_id, member")?;
        Ok(st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn card_members(&self, card: i64) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT member FROM card_members WHERE card_id = ?1 ORDER BY member")?;
        Ok(st.query_map([card], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_card(&self, card: i64, member: &str, on: bool) -> Result<()> {
        let sql = if on { "INSERT OR IGNORE INTO card_members(card_id, member) VALUES(?1, ?2)" } else { "DELETE FROM card_members WHERE card_id = ?1 AND member = ?2" };
        self.conn.execute(sql, params![card, member])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_keeps_its_question_and_its_state_and_a_mark_is_once() {
        let db = Db::memory().unwrap();
        let ask = Comment { card_id: 3, who: "person".into(), text: "@Conselho/UX?".into(), state: SAID.into(), ..Comment::default() };
        let q = db.add_comment(&ask).unwrap();
        let answer = Comment { card_id: 3, who: "member".into(), name: "ux".into(), reply_to: Some(q), state: THINKING.into(), ..Comment::default() };
        let a = db.add_comment(&answer).unwrap();
        assert_eq!(db.thinking_comments().unwrap().len(), 1);
        let mut kept = db.comments(3).unwrap().remove(1);
        assert_eq!((kept.id, kept.reply_to), (a, Some(q)));
        (kept.text, kept.state, kept.session, kept.lacks) = ("Cabe.".into(), SAID.into(), "k".into(), "gud-ux".into());
        db.update_comment(&kept).unwrap();
        assert_eq!(db.comments(3).unwrap()[1], kept);
        assert!(db.thinking_comments().unwrap().is_empty() && db.comments(4).unwrap().is_empty());
        db.mark_card(3, "ux", true).unwrap();
        db.mark_card(3, "ux", true).unwrap();
        db.mark_card(3, "risk", true).unwrap();
        db.mark_card(3, "risk", false).unwrap();
        assert_eq!((db.card_members(3).unwrap(), db.marked_cards().unwrap()), (vec!["ux".to_string()], vec![(3, "ux".to_string())]));
    }
}
