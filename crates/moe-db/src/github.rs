//! The board on GitHub (card MOE-1160, ADR 0146): the project's settings and progress, and what a card and its issue last agreed on. The bodies
//! are the Host's JSON, opaque here, as the watchers' are.

use std::collections::HashMap;

use rusqlite::{Connection, params};

use super::{Card, Db, NewCard, Result, add_column, now};

/// The tables of schema 14. The columns of `cards` come first: the index needs one.
const TABLES: &str = "
CREATE UNIQUE INDEX IF NOT EXISTS cards_issue ON cards(project, issue) WHERE issue IS NOT NULL;
CREATE TABLE IF NOT EXISTS github_boards(project TEXT PRIMARY KEY, config TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS github_cards(card_id INTEGER PRIMARY KEY, seen TEXT NOT NULL);
";

pub(crate) fn create(conn: &Connection) -> Result<()> {
    add_column(conn, "cards", "issue", "INTEGER")?;
    add_column(conn, "cards", "person", "TEXT")?;
    add_column(conn, "cards", "public_spec", "INTEGER NOT NULL DEFAULT 0")?;
    Ok(conn.execute_batch(TABLES)?)
}

/// A project's row: `config` is what the user chose, `state` where the rounds are. They are written apart, so a round never undoes a choice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GithubRow {
    pub project: String,
    pub config: String,
    pub state: String,
}

impl Db {
    pub fn github_boards(&self) -> Result<Vec<GithubRow>> {
        let mut st = self.conn.prepare("SELECT project, config, state FROM github_boards ORDER BY project")?;
        let rows = st.query_map([], |r| Ok(GithubRow { project: r.get(0)?, config: r.get(1)?, state: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_github_config(&self, project: &str, config: &str) -> Result<()> {
        self.conn.execute("INSERT INTO github_boards(project, config) VALUES(?1, ?2) ON CONFLICT(project) DO UPDATE SET config = ?2", params![project, config])?;
        Ok(())
    }

    pub fn set_github_state(&self, project: &str, state: &str) -> Result<()> {
        self.conn.execute("INSERT INTO github_boards(project, state) VALUES(?1, ?2) ON CONFLICT(project) DO UPDATE SET state = ?2", params![project, state])?;
        Ok(())
    }

    /// Another repository: its issues are not the ones the cards had.
    pub fn forget_github(&mut self, project: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM github_cards WHERE card_id IN (SELECT id FROM cards WHERE project = ?1)", [project])?;
        tx.execute("UPDATE cards SET issue = NULL, person = NULL WHERE project = ?1", [project])?;
        tx.execute("UPDATE github_boards SET state = '' WHERE project = ?1", [project])?;
        Ok(tx.commit()?)
    }

    /// What each card of the project and its issue last agreed on.
    pub fn github_seen(&self, project: &str) -> Result<HashMap<i64, String>> {
        let mut st = self.conn.prepare("SELECT g.card_id, g.seen FROM github_cards g JOIN cards c ON c.id = g.card_id WHERE c.project = ?1")?;
        let rows = st.query_map([project], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves the card's issue and what both sides agree on.
    pub fn set_github_seen(&self, card: i64, issue: Option<i64>, seen: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("UPDATE cards SET issue = ?2 WHERE id = ?1", params![card, issue])?;
        self.conn.execute("INSERT INTO github_cards(card_id, seen) VALUES(?1, ?2) ON CONFLICT(card_id) DO UPDATE SET seen = ?2", params![card, seen])?;
        Ok(tx.commit()?)
    }

    /// The card of a new issue. One transaction: an issue never gets a second card.
    pub fn add_card_of_issue(&self, new: &NewCard, issue: i64, seen: &str) -> Result<Card> {
        let tx = self.conn.unchecked_transaction()?;
        let id = self.add_card(new)?;
        self.conn.execute("UPDATE cards SET issue = ?2 WHERE id = ?1", params![id, issue])?;
        self.conn.execute("INSERT INTO github_cards(card_id, seen) VALUES(?1, ?2)", params![id, seen])?;
        tx.commit()?;
        self.card(id)
    }

    /// Who works on the card outside Moe; `None` gives it back.
    pub fn set_card_person(&self, card: i64, person: Option<&str>) -> Result<Card> {
        self.card(card)?;
        self.conn.execute("UPDATE cards SET person = ?2, updated_at = ?3 WHERE id = ?1", params![card, person, now()])?;
        self.card(card)
    }

    /// Every card of the project is Moe's again. Returns the ones that had a person.
    pub fn clear_card_people(&self, project: &str) -> Result<Vec<Card>> {
        let had: Vec<i64> = self.cards(Some(project))?.into_iter().filter(|c| c.person.is_some()).map(|c| c.id).collect();
        had.into_iter().map(|id| self.set_card_person(id, None)).collect()
    }

    /// Whether the card's spec may be shown outside.
    pub fn set_card_public(&self, card: i64, public: bool) -> Result<Card> {
        self.card(card)?;
        self.conn.execute("UPDATE cards SET public_spec = ?2, updated_at = ?3 WHERE id = ?1", params![card, public, now()])?;
        self.log(card, "note", if public { "spec marked public" } else { "spec no longer public" })?;
        self.card(card)
    }

    /// When `field` (`lane`, `title`, `spec`, `urgent`) of the card last changed, from its log; the card's last change of any kind when the log
    /// does not say.
    pub fn field_changed_at(&self, card: i64, field: &str) -> Result<i64> {
        let of = "SELECT COALESCE((SELECT MAX(at) FROM card_events WHERE card_id = ?1 AND";
        let last = "), (SELECT updated_at FROM cards WHERE id = ?1), 0)";
        Ok(match field {
            "lane" => self.conn.query_row(&format!("{of} kind IN ('move', 'lease'){last}"), [card], |r| r.get(0))?,
            _ => self.conn.query_row(&format!("{of} kind = 'note' AND text LIKE 'edited by the user:%' || ?2 || '%'{last}"), params![card, field], |r| r.get(0))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CardEdit;

    fn new(title: &str) -> NewCard {
        NewCard { project: "p".into(), title: title.into(), ..Default::default() }
    }

    #[test]
    fn settings_and_progress_do_not_overwrite_each_other_and_another_repository_starts_clean() {
        let mut db = Db::memory().unwrap();
        let id = db.add_card(&new("a")).unwrap();
        db.set_github_config("p", "c1").unwrap();
        db.set_github_state("p", "s1").unwrap();
        db.set_github_config("p", "c2").unwrap();
        assert_eq!(db.github_boards().unwrap(), [GithubRow { project: "p".into(), config: "c2".into(), state: "s1".into() }]);
        db.set_github_seen(id, Some(7), "{}").unwrap();
        db.set_card_person(id, Some("ana")).unwrap();
        assert_eq!((db.card(id).unwrap().issue, db.github_seen("p").unwrap().len()), (Some(7), 1));
        db.forget_github("p").unwrap();
        let c = db.card(id).unwrap();
        assert_eq!((c.issue, c.person, db.github_seen("p").unwrap().len()), (None, None, 0));
        assert_eq!(db.github_boards().unwrap()[0].state, "");
    }

    #[test]
    fn an_issue_never_has_two_cards() {
        let db = Db::memory().unwrap();
        assert_eq!(db.add_card_of_issue(&new("a"), 7, "{}").unwrap().issue, Some(7));
        assert!(db.add_card_of_issue(&new("again"), 7, "{}").is_err());
        assert_eq!(db.cards(Some("p")).unwrap().len(), 1, "the refused card is not left behind");
    }

    #[test]
    fn a_card_with_a_person_does_not_expire_in_building() {
        let db = Db::memory().unwrap();
        let (mine, left) = (db.add_card(&new("a")).unwrap(), db.add_card(&new("b")).unwrap());
        db.set_card_person(mine, Some("ana")).unwrap();
        for id in [mine, left] {
            db.move_card(id, "building", None, None).unwrap();
        }
        assert_eq!(db.expire_leases(now() + 100_000).unwrap(), [left]);
        db.set_card_person(mine, None).unwrap();
        assert_eq!(db.expire_leases(now() + 100_000).unwrap(), [mine], "given back, it is a card like the others");
    }

    #[test]
    fn a_new_card_is_private_and_each_field_knows_when_it_changed() {
        let mut db = Db::memory().unwrap();
        let id = db.add_card(&new("a")).unwrap();
        let c = db.card(id).unwrap();
        assert_eq!((c.issue, c.person, c.public_spec), (None, None, false));
        assert!(db.set_card_public(id, true).unwrap().public_spec);
        db.edit_card(id, &CardEdit { title: Some("b".into()), ..Default::default() }).unwrap();
        db.conn.execute_batch("UPDATE card_events SET at = 50 WHERE kind = 'move'; UPDATE card_events SET at = 60 WHERE text LIKE 'edited%'; UPDATE cards SET updated_at = 70").unwrap();
        let at = |f| db.field_changed_at(id, f).unwrap();
        assert_eq!((at("lane"), at("title"), at("spec")), (50, 60, 70));
    }
}
