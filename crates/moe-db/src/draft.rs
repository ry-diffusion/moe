//! An issue in draft (MOE-1588): what the person reads before anything of it runs. It is a mark on the card and no lane, so an older Moe still
//! reads the card. Nothing here trusts who calls: a draft gets no worker and goes to no lane of work, whatever path led to it.

use rusqlite::params;

use crate::{Card, Db, DbError, Result, now};

/// The lanes where a card is worked on, or its work is taken in.
const WORKS: [&str; 3] = ["building", "validating", "ready"];

/// Why `card` does not go to `lane`, or gets no worker (`building`); `None` when it may.
pub fn draft_refusal(card: &Card, lane: &str) -> Option<String> {
    let draft = card.draft && WORKS.contains(&lane);
    draft.then(|| format!("card {} is a draft: only the user starts it, by approving it. Show it to them and end your turn", card.code()))
}

pub(crate) fn refuse(card: &Card, lane: &str) -> Result<()> {
    draft_refusal(card, lane).map_or(Ok(()), |why| Err(DbError::Draft(why)))
}

impl Db {
    /// Puts a card nobody works on in draft, as a part of `of` when it is one. An answer it had is of the text before.
    pub fn draft_card(&self, id: i64, of: Option<i64>) -> Result<Card> {
        let card = self.card(id)?;
        let no = |why: &str| Err(DbError::Draft(format!("card {} {why}", card.code())));
        if card.session_key.is_some() || WORKS.contains(&card.lane.as_str()) || card.lane == "done" {
            return no("is past the draft: it is being worked on, or done. Write the change as a new draft");
        }
        if card.bundle || card.pack_id.is_some() {
            return no("is in a bundle, and a bundle is no draft: its members are approved first");
        }
        if let Some(of) = of {
            // One level: what the person approves is the issue they read.
            if of == id || self.card(of)?.part_of.is_some() || !self.parts_of(id)?.is_empty() {
                return no("cannot be a part of that one: a part has no parts");
            }
        }
        self.conn.execute("UPDATE cards SET draft = 1, answer = NULL, part_of = COALESCE(?2, part_of), queue_pos = NULL, updated_at = ?3 WHERE id = ?1", params![id, of, now()])?;
        self.log(id, "draft", "waits for the user's yes")?;
        self.card(id)
    }

    /// Puts a card of the inbox inside another issue, as it is: what the person said yes to stays said. Inside a draft it waits with it. Nothing
    /// here takes a card out of draft.
    pub fn make_part(&self, id: i64, of: i64) -> Result<Card> {
        let (card, whole) = (self.card(id)?, self.card(of)?);
        let no = |why: &str| Err(DbError::Draft(format!("card {} {why}", card.code())));
        if card.lane != "inbox" || card.session_key.is_some() {
            return no("is not waiting in the inbox: only one that is becomes a part");
        }
        if card.bundle || card.pack_id.is_some() || whole.bundle || whole.pack_id.is_some() {
            return no("is in a bundle or would be in one, and a bundle has no parts");
        }
        // One level: what the person approves is the issue they read.
        if of == id || whole.part_of.is_some() || !self.parts_of(id)?.is_empty() {
            return no("cannot be a part of that one: a part has no parts");
        }
        if whole.lane == "done" {
            return no("cannot be a part of an issue that is done");
        }
        if whole.draft && !card.draft {
            return self.draft_card(id, Some(of));
        }
        self.conn.execute("UPDATE cards SET part_of = ?2, updated_at = ?3 WHERE id = ?1", params![id, of, now()])?;
        self.log(id, "draft", &format!("a part of {}", whole.code()))?;
        self.card(id)
    }

    /// The parts of a draft as the person wants them: these, in this order. One left out is a draft of its own, put off with `answer`; one that was
    /// left out may come back. The cards that changed.
    pub fn order_parts(&mut self, id: i64, parts: &[i64], answer: &str) -> Result<Vec<i64>> {
        let whole = self.card(id)?;
        let no = |card: &Card, why: &str| Err(DbError::Draft(format!("card {} {why}", card.code())));
        if !whole.draft {
            return no(&whole, "is no draft: its steps were approved as they are");
        }
        let held = self.parts_of(id)?;
        let mut codes = Vec::new();
        for (n, part) in parts.iter().enumerate() {
            let card = self.card(*part)?;
            let comes_back = card.draft && card.part_of.is_none() && card.project == whole.project && *part != id && self.parts_of(*part)?.is_empty();
            if parts[..n].contains(part) || !(held.contains(part) || comes_back) {
                return no(&card, "is not a step of it");
            }
            codes.push(card.code());
        }
        let out: Vec<i64> = held.iter().copied().filter(|p| !parts.contains(p)).collect();
        for card in out.iter().map(|p| self.card(*p)) {
            let card = card?;
            if !card.draft {
                return no(&card, "was approved already: it does not leave the issue");
            }
        }
        let tx = self.conn.transaction()?;
        for (at, part) in (1_i64..).zip(parts) {
            let back = !held.contains(part);
            tx.execute("UPDATE cards SET part_of = ?2, part_pos = ?3, answer = CASE WHEN ?4 THEN NULL ELSE answer END, updated_at = ?5 WHERE id = ?1", params![part, id, at, back, now()])?;
        }
        for part in &out {
            tx.execute("UPDATE cards SET part_of = NULL, part_pos = NULL, answer = ?2, updated_at = ?3 WHERE id = ?1", params![part, answer, now()])?;
        }
        tx.commit()?;
        for part in &out {
            self.log(*part, "draft", &format!("taken out of {} by the user", whole.code()))?;
        }
        self.log(id, "draft", &format!("the user put the steps in this order: {}", codes.join(", ")))?;
        Ok(parts.iter().copied().chain(out).collect())
    }

    /// The cards that are a part of this one: in the order the person gave them, and then the oldest first.
    pub fn parts_of(&self, id: i64) -> Result<Vec<i64>> {
        let mut all = self.conn.prepare_cached("SELECT id FROM cards WHERE part_of = ?1 ORDER BY part_pos IS NULL, part_pos, id")?;
        Ok(all.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps the person's `answer` (the Host's JSON) on a draft. A yes ends the draft, of its parts too. The cards that left it.
    pub fn answer_draft(&mut self, id: i64, go: bool, answer: &str) -> Result<Vec<i64>> {
        let card = self.card(id)?;
        if !card.draft {
            return Err(DbError::Draft(format!("card {} is no draft: it was approved already", card.code())));
        }
        let parts = self.parts_of(id)?;
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE cards SET answer = ?2, updated_at = ?3 WHERE id = ?1", params![id, answer, now()])?;
        let mut left = Vec::new();
        for of in std::iter::once(id).chain(parts).filter(|_| go) {
            if tx.execute("UPDATE cards SET draft = 0, updated_at = ?2 WHERE id = ?1 AND draft = 1", params![of, now()])? == 1 {
                left.push(of);
            }
        }
        tx.commit()?;
        self.log(id, "draft", if go { "approved by the user" } else { "put off by the user" })?;
        Ok(left)
    }

    /// What an agent writes again in a draft, or in an issue the person approved and nobody started: it waits for their yes, as it is now.
    pub fn rewrite_draft(&self, id: i64, title: Option<&str>, spec: &str) -> Result<Card> {
        let card = self.draft_card(id, None)?;
        let title = title.unwrap_or(&card.title);
        self.conn.execute("UPDATE cards SET title = ?2, spec = ?3, updated_at = ?4 WHERE id = ?1", params![id, title, spec, now()])?;
        // Only over a stored brief, as when the person edits it.
        self.conn.execute("INSERT INTO card_events(card_id, at, kind, text) SELECT ?1, ?2, 'brief', ?3 WHERE EXISTS (SELECT 1 FROM card_events WHERE card_id = ?1 AND kind = 'brief')", params![id, now(), format!("{title}\n\n{spec}")])?;
        self.card(id)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::NewCard;

    fn card(db: &Db, title: &str) -> i64 {
        db.add_card(&NewCard { project: "/p".into(), title: title.into(), spec: "do it".into(), ..NewCard::default() }).unwrap()
    }

    #[test]
    fn nothing_starts_a_draft_and_a_yes_ends_it_with_its_parts() {
        let mut db = Db::memory().unwrap();
        let (whole, a, b) = (card(&db, "whole"), card(&db, "a"), card(&db, "b"));
        db.draft_card(whole, None).unwrap();
        for part in [a, b] {
            db.draft_card(part, Some(whole)).unwrap();
        }
        assert_eq!(db.parts_of(whole).unwrap(), [a, b]);
        for id in [whole, a] {
            for lane in WORKS {
                assert!(matches!(db.move_card(id, lane, None, None), Err(DbError::Draft(_))), "{lane}");
            }
            assert!(matches!(db.lease(id, "k", None, None, Duration::from_secs(9)), Err(DbError::Draft(_))));
            let c = db.card(id).unwrap();
            assert_eq!((c.lane.as_str(), c.session_key, c.lease_epoch, c.attempts), ("inbox", None, 0, 0), "a refusal leaves nothing behind");
        }
        assert_eq!(crate::queue_order(&db.cards(Some("/p")).unwrap()), Vec::<i64>::new(), "nor is it in line");
        // Not now is an answer, and it may still become a yes.
        assert_eq!(db.answer_draft(whole, false, "{}").unwrap(), Vec::<i64>::new());
        assert!(db.card(whole).unwrap().draft);
        assert_eq!(db.answer_draft(whole, true, r#"{"go":true}"#).unwrap(), [whole, a, b]);
        assert_eq!(db.card(whole).unwrap().answer.as_deref(), Some(r#"{"go":true}"#));
        assert!(db.answer_draft(whole, true, "{}").is_err(), "a yes is given once");
        assert_eq!(db.lease(a, "k", None, None, Duration::from_secs(9)).unwrap(), 1);
        assert!(db.draft_card(a, None).is_err(), "somebody works on it");
    }

    #[test]
    fn a_card_that_exists_becomes_a_part_and_never_leaves_the_draft_by_it() {
        let mut db = Db::memory().unwrap();
        let (draft, approved) = (card(&db, "draft"), card(&db, "approved"));
        db.draft_card(draft, None).unwrap();
        db.draft_card(approved, None).unwrap();
        db.answer_draft(approved, true, r#"{"go":true}"#).unwrap();

        // Inside a draft it waits with it.
        let plain = card(&db, "plain");
        let is = db.make_part(plain, draft).unwrap();
        assert!(is.draft && is.part_of == Some(draft));
        // Inside an approved issue nothing of either changes.
        let free = card(&db, "free");
        let is = db.make_part(free, approved).unwrap();
        assert!(!is.draft && is.part_of == Some(approved));
        assert_eq!(db.card(approved).unwrap().answer.as_deref(), Some(r#"{"go":true}"#));
        assert!(!db.card(approved).unwrap().draft);
        // A draft stays one wherever it goes.
        let waiting = card(&db, "waiting");
        db.draft_card(waiting, None).unwrap();
        db.answer_draft(waiting, false, r#"{"go":false}"#).unwrap();
        let is = db.make_part(waiting, approved).unwrap();
        assert!(is.draft && is.answer.as_deref() == Some(r#"{"go":false}"#));
        assert!(db.make_part(plain, approved).unwrap().draft);

        assert!(db.make_part(draft, draft).is_err());
        assert!(db.make_part(card(&db, "deep"), free).is_err(), "a part has no parts");
        assert!(db.make_part(approved, draft).is_err(), "nor does an issue with parts become one");
        let done = card(&db, "done");
        db.move_card(done, "done", None, None).unwrap();
        assert!(db.make_part(done, draft).is_err() && db.make_part(card(&db, "late"), done).is_err());
    }

    #[test]
    fn the_person_orders_the_steps_of_a_draft_and_takes_one_out() {
        let mut db = Db::memory().unwrap();
        let (whole, a, b, c, other) = (card(&db, "whole"), card(&db, "a"), card(&db, "b"), card(&db, "c"), card(&db, "other"));
        db.draft_card(whole, None).unwrap();
        for part in [a, b, c] {
            db.draft_card(part, Some(whole)).unwrap();
        }
        assert_eq!(db.order_parts(whole, &[c, a], r#"{"go":false}"#).unwrap(), [c, a, b]);
        assert_eq!(db.parts_of(whole).unwrap(), [c, a]);
        let out = db.card(b).unwrap();
        assert_eq!((out.draft, out.part_of, out.part_pos, out.answer.as_deref()), (true, None, None, Some(r#"{"go":false}"#)), "a draft of its own, for later");
        // One that is added later goes last, and what was taken out may come back, with no answer.
        db.draft_card(card(&db, "late"), Some(whole)).unwrap();
        let late = *db.parts_of(whole).unwrap().last().unwrap();
        db.order_parts(whole, &[b, c, a, late], "{}").unwrap();
        assert_eq!((db.parts_of(whole).unwrap(), db.card(b).unwrap().answer), (vec![b, c, a, late], None));
        // What is no draft, is twice in the list or is of another issue changes nothing.
        for wrong in [vec![b, other], vec![b, b], vec![whole]] {
            assert!(db.order_parts(whole, &wrong, "{}").is_err(), "{wrong:?}");
        }
        assert_eq!(db.parts_of(whole).unwrap(), [b, c, a, late]);
        // A yes is to what is in it, in that order.
        db.order_parts(whole, &[c, b, a], "{}").unwrap();
        assert_eq!(db.answer_draft(whole, true, "{}").unwrap(), [whole, c, b, a]);
        assert!(db.card(late).unwrap().draft, "what was taken out is not approved with it");
        assert!(db.order_parts(whole, &[a, b, c], "{}").is_err(), "approved as it is");
    }

    #[test]
    fn a_part_that_comes_later_waits_for_a_yes_of_its_own_and_parts_are_one_level() {
        let mut db = Db::memory().unwrap();
        let (whole, a, late) = (card(&db, "whole"), card(&db, "a"), card(&db, "late"));
        db.draft_card(whole, None).unwrap();
        db.draft_card(a, Some(whole)).unwrap();
        db.answer_draft(whole, true, "{}").unwrap();
        db.draft_card(late, Some(whole)).unwrap();
        assert!(db.card(late).unwrap().draft && !db.card(a).unwrap().draft);
        assert!(db.draft_card(card(&db, "deep"), Some(a)).is_err());
        assert!(db.draft_card(whole, Some(late)).is_err());
        // A draft that is dropped or put aside goes there as any card.
        assert_eq!(db.move_card(late, "paused", None, Some("not this")).unwrap().lane, "paused");
        // What was approved and changes waits again, and the answer of the text before goes.
        let again = db.rewrite_draft(whole, None, "do it another way").unwrap();
        assert!(again.draft && again.answer.is_none());
        assert_eq!((again.title.as_str(), again.spec.as_str()), ("whole", "do it another way"));
    }
}
