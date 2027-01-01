//! Worker personas wired into the board (ADR 0046, card #293): who works a card, what a finished or
//! bounced card teaches them, and the views the UI reads. The rules (assignment, lessons, the prompt
//! cap) are pure and live in `moe_core::persona`; this file only reads and writes them.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use moe_core::persona::{self, Outcome, Persona};
use moe_db::{Card, PersonaRow};

use crate::store;

pub fn from_row(r: &PersonaRow) -> Persona {
    Persona {
        id: r.id,
        name: r.name.clone(),
        character: r.character.clone(),
        lessons: serde_json::from_str(&r.lessons).unwrap_or_default(),
        areas: serde_json::from_str::<BTreeMap<String, u32>>(&r.areas).unwrap_or_default(),
        last_used: r.last_used,
        card_id: r.card_id,
    }
}

/// What the UI shows for a persona: its name, and the tooltip facts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonaView {
    pub name: String,
    pub character: String,
    pub lessons: usize,
}

/// The persona working each card, for the board snapshot.
pub fn views_by_card(db: &moe_db::Db) -> Result<HashMap<i64, PersonaView>, moe_db::DbError> {
    Ok(db
        .personas(None)?
        .iter()
        .filter_map(|r| {
            let p = from_row(r);
            Some((p.card_id?, PersonaView { name: p.name, character: p.character, lessons: p.lessons.len() }))
        })
        .collect())
}

/// Gives the card its persona: the one it already holds, else the best match for the paths its spec names, else somebody new, with a name
/// drawn by chance. `None` when no name is left: the worker then runs without one.
/// The assignment itself, for a caller that runs it on moe-io (`store::call`) instead of the UI thread.
pub fn assign_in(db: &mut moe_db::Db, card: &Card) -> moe_db::Result<Option<Persona>> {
    {
        let here = |db: &moe_db::Db| Ok::<_, moe_db::DbError>(db.personas(Some(&card.project))?.iter().map(from_row).collect::<Vec<Persona>>());
        let areas = persona::areas_in(&format!("{}\n{}", card.title, card.spec));
        let mut all = here(db)?;
        if persona::assign(&all, card.id, &areas).is_none() {
            let taken: Vec<String> = all.iter().map(|p| p.name.clone()).collect();
            let Some(name) = persona::draw(&taken) else { return Ok(None) };
            db.seed_personas(&card.project, &[(name, persona::CHARACTERS[all.len() % persona::CHARACTERS.len()])])?;
            all = here(db)?;
        }
        let Some(id) = persona::assign(&all, card.id, &areas) else { return Ok(None) };
        if !db.claim_persona(id, card.id)? {
            return Ok(None);
        }
        // One from before the register takes a name of it with its next card; the one it works on now knows it by the name it has.
        let taken: Vec<String> = all.iter().map(|p| p.name.clone()).collect();
        let Some(mut is) = all.into_iter().find(|p| p.id == id) else { return Ok(None) };
        if is.card_id.is_none()
            && persona::named(&is.name).is_none()
            && let Some(name) = persona::draw(&taken)
            && db.rename_persona(id, name)?
        {
            is.name = name.into();
        }
        Ok(Some(is))
    }
}

/// The persona holding the card, if any.
pub fn for_card(card: i64) -> Option<Persona> {
    store::read("persona", |db| Ok(db.personas(None)?.iter().find(|r| r.card_id == Some(card)).map(from_row))).flatten()
}

/// Which outcome a move out of validation is, or `None` when it teaches nothing.
pub fn outcome_of(before: &str, after: &str, note: Option<&str>) -> Option<Outcome> {
    match (before, after) {
        ("validating" | "ready", "building") => {
            let n = note?;
            Some(if n.trim_start().to_lowercase().starts_with("gates failed") { Outcome::GateBounce } else { Outcome::ReviewBounce })
        }
        (b, "done") if b != "done" => Some(Outcome::Done),
        _ => None,
    }
}

/// Appends the lesson of `outcome` to the card's persona (areas from the spec, the note and, for a
/// finished card, the files the branch touched), and frees the persona when the card is finished.
pub fn learn(card: &Card, outcome: Outcome, detail: &str, touched: &[String]) {
    let Some(mut p) = for_card(card.id) else { return };
    let mut areas = persona::areas_in(&format!("{}\n{detail}", card.spec));
    for t in touched {
        areas.extend(persona::areas_in(t));
    }
    areas.sort();
    areas.dedup();
    persona::record(&mut p, persona::lesson(outcome, &card.title, detail), &areas);
    let (lessons, counts) = (serde_json::to_string(&p.lessons).unwrap_or_default(), serde_json::to_string(&p.areas).unwrap_or_default());
    let pid = p.id;
    store::send("persona learn", move |db| db.save_persona_experience(pid, &lessons, &counts));
    tracing::info!(card = card.id, persona = %p.name, ?outcome, lessons = p.lessons.len(), "persona learned from the card");
}

/// The files a card's branch changed against the base: of one that moved, both names.
pub fn touched_files(worktree: &Path, base: &str) -> Result<Vec<String>, String> {
    let all = super::worktree::git(worktree, &["diff", "--name-only", "--no-renames", "-z", &format!("{base}...HEAD")])?;
    Ok(all.split('\0').filter(|f| !f.is_empty()).map(str::to_string).collect())
}

/// Frees the persona of a card that is finished or went back to the inbox.
pub fn release(card: i64) {
    store::send("persona release", move |db| db.release_persona(card));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The person saw workers called Juno and Wren beside agents with names of the register.
    #[test]
    fn one_from_before_the_register_takes_a_name_of_it_with_its_next_card() {
        let mut db = moe_db::Db::memory().unwrap();
        let card = |id| Card { id, project: "/p".into(), title: "t".into(), ..Card::default() };
        db.seed_personas("/p", &[("Wren", "Quick."), ("Juno", "Calm.")]).unwrap();
        let wren = db.personas(Some("/p")).unwrap()[0].id;
        assert!(db.claim_persona(wren, 1).unwrap());
        // It is in the middle of a card: everybody knows it by that name.
        assert_eq!(assign_in(&mut db, &card(1)).unwrap().unwrap().name, "Wren");
        let juno = assign_in(&mut db, &card(2)).unwrap().unwrap();
        assert!(persona::named(&juno.name).is_some() && juno.character == "Calm.", "{juno:?}");
        assert_eq!(assign_in(&mut db, &card(2)).unwrap().unwrap().name, juno.name, "and it keeps it");
        let all: Vec<String> = db.personas(Some("/p")).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(all, ["Wren".to_string(), juno.name], "nobody was added");
    }

    #[test]
    fn moves_out_of_validation_are_the_lessons() {
        assert_eq!(outcome_of("validating", "building", Some("gates failed (auto-heal 1/2):\nx")), Some(Outcome::GateBounce));
        assert_eq!(outcome_of("validating", "building", Some("forgot the caller")), Some(Outcome::ReviewBounce));
        assert_eq!(outcome_of("ready", "building", Some("x")), Some(Outcome::ReviewBounce));
        assert_eq!(outcome_of("validating", "building", None), None);
        assert_eq!(outcome_of("needs_you", "building", Some("x")), None);
        assert_eq!(outcome_of("ready", "done", None), Some(Outcome::Done));
        assert_eq!(outcome_of("done", "done", None), None);
    }

    #[test]
    fn a_row_round_trips_and_bad_json_is_an_empty_experience() {
        let r = PersonaRow { id: 3, name: "W".into(), lessons: r#"["a","b"]"#.into(), areas: r#"{"crates/x":2}"#.into(), card_id: Some(9), ..PersonaRow::default() };
        let p = from_row(&r);
        assert_eq!((p.lessons.len(), p.areas["crates/x"], p.card_id), (2, 2, Some(9)));
        let bad = from_row(&PersonaRow { lessons: "nope".into(), areas: "{".into(), ..PersonaRow::default() });
        assert!(bad.lessons.is_empty() && bad.areas.is_empty());
    }
}
