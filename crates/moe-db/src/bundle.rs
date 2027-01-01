//! Card bundles (card #696, ADR 0095): a bundle is a card whose members are the cards with `pack_id` = its id. The members stay visible with
//! their own spec and log but do not run alone; the bundle takes one worker, one branch, one gate and one integrate for all of them.
//!
//! The bundle's dependencies are *derived*: the union of its members' dependencies that are not members themselves, written into
//! `card_deps` so every reader of ADR 0019 (spawn, integrate, Autopilot, the board) sees them with no new code. A write that would make a
//! cycle through a bundle is refused and rolled back.

use std::collections::{BTreeSet, HashSet, VecDeque};

use rusqlite::{Connection, OptionalExtension, params};

use super::{CARD_COLS, Card, Db, DbError, Result, card_row, now};

pub use moe_core::bundle::MAX_MEMBERS;

impl moe_core::bundle::Packed for Card {
    fn id(&self) -> i64 {
        self.id
    }
    fn project(&self) -> &str {
        &self.project
    }
    fn lane(&self) -> &str {
        &self.lane
    }
    fn held(&self) -> bool {
        self.session_key.is_some()
    }
    fn is_bundle(&self) -> bool {
        self.bundle
    }
    fn pack_id(&self) -> Option<i64> {
        self.pack_id
    }
}

/// Where the members' list starts in a bundle's spec; everything above it is the orchestrator's own text.
pub const SPEC_MARK: &str = "\n\n---\nMembros do pacote:";

fn bad(text: String) -> DbError {
    DbError::Bundle(text)
}

fn get(conn: &Connection, id: i64) -> Result<Card> {
    conn.query_row(&format!("SELECT {CARD_COLS} FROM cards WHERE id = ?1"), [id], card_row).optional()?.ok_or(DbError::NoCard(id))
}

/// How card `id` is written in a text: `MOE-1099`.
pub(crate) fn code(conn: &Connection, id: i64) -> String {
    get(conn, id).map_or_else(|_| moe_core::code::write(None, id), |c| c.code())
}

fn members_of(conn: &Connection, pack: i64) -> Result<Vec<Card>> {
    let mut st = conn.prepare(&format!("SELECT {CARD_COLS} FROM cards WHERE pack_id = ?1 ORDER BY id ASC"))?;
    let rows = st.query_map([pack], card_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn deps_of(conn: &Connection, id: i64) -> Result<Vec<i64>> {
    let mut st = conn.prepare("SELECT depends_on FROM card_deps WHERE card_id = ?1 ORDER BY depends_on ASC")?;
    let rows = st.query_map([id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn log(conn: &Connection, id: i64, kind: &str, text: &str) -> Result<()> {
    conn.execute("INSERT INTO card_events(card_id, at, kind, text) VALUES(?1, ?2, ?3, ?4)", params![id, now(), kind, text])?;
    Ok(())
}

/// Why a member cannot be moved by itself: its bundle is open. `pack_lane` is the bundle's lane (`None`: it is gone). A member of a bundle that
/// landed follows it to done, so that is allowed. The one rule the database and the Host's cache both apply.
pub fn member_move_refusal(card: &Card, pack_lane: Option<&str>) -> Option<String> {
    let pack = card.pack_id?;
    if matches!(pack_lane, Some("done") | None) {
        return None;
    }
    let (me, pack_code) = (card.code(), moe_core::code::write(card.project_code.as_deref(), pack));
    Some(format!("card {me} is a member of bundle {pack_code}: move the bundle ({pack_code}), or take the card out of it first with board_bundle (bundle={pack}, remove=[{}])", card.id))
}

pub(crate) fn refuse_member_move(conn: &Connection, card: &Card) -> Result<()> {
    let Some(pack) = card.pack_id else { return Ok(()) };
    let lane: Option<String> = conn.query_row("SELECT lane FROM cards WHERE id = ?1", [pack], |r| r.get(0)).optional()?;
    member_move_refusal(card, lane.as_deref()).map_or(Ok(()), |e| Err(bad(e)))
}

/// What `set_card_deps` must refuse about the card itself: a bundle's dependencies come from its members, and a member cannot wait on its own bundle.
pub(crate) fn check_deps_target(conn: &Connection, card_id: i64, deps: &[i64]) -> Result<()> {
    let card = get(conn, card_id)?;
    if card.bundle {
        return Err(DbError::BadDep { card: card.code(), depends_on: code(conn, deps.first().copied().unwrap_or(0)), reason: "a bundle's dependencies come from its members: set them on the members" });
    }
    if let Some(pack) = card.pack_id
        && deps.contains(&pack)
    {
        return Err(DbError::BadDep { card: card.code(), depends_on: code(conn, pack), reason: "a member cannot depend on its own bundle" });
    }
    Ok(())
}

/// Rewrites the bundle's `card_deps` from its members. `Err` when an outside dependency leads (through any chain) back into the bundle:
/// the bundle would wait for itself.
fn refresh_deps(conn: &Connection, pack: i64) -> Result<()> {
    let members = members_of(conn, pack)?;
    let inside: HashSet<i64> = members.iter().map(|m| m.id).chain([pack]).collect();
    let mut outside = BTreeSet::new();
    for m in &members {
        for d in deps_of(conn, m.id)? {
            if !inside.contains(&d) {
                outside.insert(d);
            }
        }
    }
    for &start in &outside {
        let (mut seen, mut queue) = (HashSet::new(), VecDeque::from([start]));
        while let Some(cur) = queue.pop_front() {
            if inside.contains(&cur) {
                return Err(bad(format!("bundle {} would wait for itself: a member depends on {}, which depends (through {}) on the bundle", code(conn, pack), code(conn, start), code(conn, cur))));
            }
            if seen.insert(cur) {
                queue.extend(deps_of(conn, cur)?);
            }
        }
    }
    conn.execute("DELETE FROM card_deps WHERE card_id = ?1", [pack])?;
    for d in outside {
        conn.execute("INSERT INTO card_deps(card_id, depends_on) VALUES(?1, ?2)", params![pack, d])?;
    }
    Ok(())
}

/// [`refresh_deps`] for every bundle still open: after any dependency write, since it may close a cycle through one.
pub(crate) fn refresh_all_deps(conn: &Connection) -> Result<()> {
    let mut st = conn.prepare("SELECT id FROM cards WHERE bundle = 1 AND lane != 'done'")?;
    let packs: Vec<i64> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for p in packs {
        refresh_deps(conn, p)?;
    }
    Ok(())
}

/// The bundle's spec: the orchestrator's text, then each member's title and spec, so the consequences report reads the members together.
pub fn compose_spec(own: &str, members: &[Card]) -> String {
    let own = own.split(SPEC_MARK).next().unwrap_or_default().trim_end();
    if members.is_empty() {
        return own.to_string();
    }
    let mut out = format!("{own}{SPEC_MARK}");
    for m in members {
        out += &format!("\n\n### {} {}\n{}", m.code(), m.title, m.spec.trim());
    }
    out
}

pub(crate) fn refresh_spec(conn: &Connection, pack: i64) -> Result<()> {
    let spec = compose_spec(&get(conn, pack)?.spec, &members_of(conn, pack)?);
    conn.execute("UPDATE cards SET spec = ?2, updated_at = ?3 WHERE id = ?1", params![pack, spec, now()])?;
    Ok(())
}

/// Each id is a card that may join `pack`'s project now: in the inbox, held by nobody, no bundle itself, in no bundle.
/// `gate_parked` names the ids the caller proved to be held in `needs_you` by the consequences gate alone (card #865); they may join too.
fn check_joinable(conn: &Connection, project: &str, pack: i64, ids: &[i64], gate_parked: &HashSet<i64>) -> Result<()> {
    for &id in ids {
        let c = get(conn, id)?;
        crate::draft::refuse(&c, "building")?;
        if let Some(why) = moe_core::bundle::join_check_gated(&c, project, pack, gate_parked.contains(&id)) {
            return Err(bad(why.text(|id| code(conn, id))));
        }
    }
    let mut once = HashSet::new();
    if let Some(d) = ids.iter().find(|i| !once.insert(**i)) {
        return Err(bad(format!("card {} is listed twice", code(conn, *d))));
    }
    Ok(())
}

/// A member joins: a card the gate parked in `needs_you` leaves it for the inbox first (logged, its decision log stays), then takes the bundle.
fn join(conn: &Connection, pack: i64, m: i64) -> Result<()> {
    let card = get(conn, m)?;
    if card.lane == "needs_you" {
        conn.execute("UPDATE cards SET lane = 'inbox', updated_at = ?2 WHERE id = ?1", params![m, now()])?;
        log(conn, m, "move", &format!("needs_you → inbox: joined bundle {}, held by the consequences gate only", code(conn, pack)))?;
    }
    conn.execute("UPDATE cards SET pack_id = ?2 WHERE id = ?1", params![m, pack])?;
    log(conn, m, "note", &format!("joined bundle {}", code(conn, pack)))
}

impl Db {
    /// The members of a bundle, by id.
    pub fn bundle_members(&self, pack: i64) -> Result<Vec<Card>> {
        members_of(&self.conn, pack)
    }

    /// Creates a bundle of `members` (1 to [`MAX_MEMBERS`] inbox cards of `project`) and returns its id. The bundle lands in the inbox, urgent when a
    /// member is, with the members' specs under `spec`. All or nothing: a refused member or a dependency cycle leaves nothing behind.
    pub fn create_bundle(&self, project: &str, title: &str, spec: &str, members: &[i64]) -> Result<i64> {
        self.create_bundle_with(project, title, spec, members, &HashSet::new())
    }

    /// [`Self::create_bundle`] where `gate_parked` members (in `needs_you`, the consequences gate their only holder) may join and leave `needs_you`.
    pub fn create_bundle_with(&self, project: &str, title: &str, spec: &str, members: &[i64], gate_parked: &HashSet<i64>) -> Result<i64> {
        if members.is_empty() || members.len() > MAX_MEMBERS {
            return Err(bad(format!("a bundle holds 1 to {MAX_MEMBERS} cards, not {}", members.len())));
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut cards = vec![];
        for &m in members {
            cards.push(get(&self.conn, m)?);
        }
        let pack = self.add_card(&super::NewCard { project: project.into(), title: title.into(), spec: spec.into(), urgent: cards.iter().any(|c| c.urgent), ..Default::default() })?;
        check_joinable(&self.conn, project, pack, members, gate_parked)?;
        self.conn.execute("UPDATE cards SET bundle = 1 WHERE id = ?1", [pack])?;
        for &m in members {
            join(&self.conn, pack, m)?;
        }
        log(&self.conn, pack, "note", &format!("bundle of {}", members.iter().map(|m| code(&self.conn, *m)).collect::<Vec<_>>().join(", ")))?;
        refresh_deps(&self.conn, pack)?;
        refresh_spec(&self.conn, pack)?;
        tx.commit()?;
        tracing::info!(pack, members = members.len(), "bundle created");
        Ok(pack)
    }

    /// Adds inbox cards to a bundle that has not started (it is in the inbox), up to [`MAX_MEMBERS`].
    pub fn bundle_add_members(&self, pack: i64, ids: &[i64]) -> Result<()> {
        self.bundle_add_members_with(pack, ids, &HashSet::new())
    }

    /// [`Self::bundle_add_members`] with the `gate_parked` ids allowed in (see [`Self::create_bundle_with`]).
    pub fn bundle_add_members_with(&self, pack: i64, ids: &[i64], gate_parked: &HashSet<i64>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let bundle = get(&self.conn, pack)?;
        if !bundle.bundle {
            return Err(bad(format!("card {} is not a bundle", bundle.code())));
        }
        if bundle.lane != "inbox" {
            return Err(bad(format!("bundle {} is in {}: members join only while it is in the inbox", bundle.code(), bundle.lane)));
        }
        let have = members_of(&self.conn, pack)?.len();
        if have + ids.len() > MAX_MEMBERS {
            return Err(bad(format!("bundle {} holds {have} cards; {MAX_MEMBERS} is the most, so {} more do not fit", bundle.code(), ids.len())));
        }
        check_joinable(&self.conn, &bundle.project, pack, ids, gate_parked)?;
        for &m in ids {
            join(&self.conn, pack, m)?;
        }
        refresh_deps(&self.conn, pack)?;
        refresh_spec(&self.conn, pack)?;
        tx.commit()?;
        Ok(())
    }

    /// Takes members out of a bundle: they are plain cards again, in the lane they were (the inbox), with `note` on them.
    pub fn bundle_remove_members(&self, pack: i64, ids: &[i64], note: Option<&str>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let bundle = get(&self.conn, pack)?;
        if !bundle.bundle {
            return Err(bad(format!("card {} is not a bundle", bundle.code())));
        }
        for &m in ids {
            let c = get(&self.conn, m)?;
            if c.pack_id != Some(pack) {
                return Err(bad(format!("card {} is not a member of bundle {}", c.code(), bundle.code())));
            }
        }
        for &m in ids {
            self.conn.execute("UPDATE cards SET pack_id = NULL, note = COALESCE(?2, note), updated_at = ?3 WHERE id = ?1", params![m, note, now()])?;
            log(&self.conn, m, "note", &match note {
                Some(n) => format!("left bundle {}: {n}", bundle.code()),
                None => format!("left bundle {}", bundle.code()),
            })?;
        }
        refresh_deps(&self.conn, pack)?;
        refresh_spec(&self.conn, pack)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewCard;

    fn card(db: &Db, title: &str) -> i64 {
        db.add_card(&NewCard { project: "p".into(), title: title.into(), spec: format!("spec of {title}"), ..Default::default() }).unwrap()
    }

    #[test]
    fn a_bundle_holds_its_members_and_composes_their_specs() {
        let db = Db::memory().unwrap();
        let (a, b) = (card(&db, "a"), card(&db, "b"));
        let pack = db.create_bundle("p", "pacote", "goal", &[a, b]).unwrap();
        let p = db.card(pack).unwrap();
        assert!(p.bundle && p.pack_id.is_none() && p.lane == "inbox");
        assert!(p.spec.starts_with("goal") && p.spec.contains(&format!("### PAA-{a} a\nspec of a")) && p.spec.contains(&format!("### PAA-{b} b")));
        assert_eq!(db.card(a).unwrap().pack_id, Some(pack));
        assert!(!db.card(a).unwrap().bundle);
        assert_eq!(db.bundle_members(pack).unwrap().iter().map(|m| m.id).collect::<Vec<_>>(), [a, b]);
        // Removing one rewrites the spec: the orchestrator's own text stays, the removed member goes.
        db.bundle_remove_members(pack, &[b], Some("left over")).unwrap();
        let p = db.card(pack).unwrap();
        assert!(p.spec.starts_with("goal") && !p.spec.contains("spec of b") && p.spec.contains("spec of a"));
        assert_eq!(db.card(b).unwrap().pack_id, None);
        assert_eq!(db.card(b).unwrap().note.as_deref(), Some("left over"));
    }

    #[test]
    fn a_card_that_never_joined_a_bundle_is_unchanged() {
        let db = Db::memory().unwrap();
        let a = card(&db, "a");
        let c = db.card(a).unwrap();
        assert_eq!((c.pack_id, c.bundle), (None, false));
        assert_eq!(db.move_card(a, "building", None, None).unwrap().lane, "building");
    }

    #[test]
    fn at_most_six_members_and_only_free_inbox_cards_of_the_same_project() {
        let db = Db::memory().unwrap();
        let ids: Vec<i64> = (0..7).map(|i| card(&db, &format!("c{i}"))).collect();
        assert!(db.create_bundle("p", "t", "", &ids).unwrap_err().to_string().contains("1 to 6"));
        assert!(db.create_bundle("p", "t", "", &[]).is_err());
        let pack = db.create_bundle("p", "t", "", &ids[..6]).unwrap();
        assert!(db.bundle_add_members(pack, &ids[6..]).unwrap_err().to_string().contains("6 is the most"));
        // A card in a bundle cannot join another; a busy, foreign or bundle card cannot join at all.
        let busy = card(&db, "busy");
        db.move_card(busy, "building", None, None).unwrap();
        let other = db.add_card(&NewCard { project: "q".into(), title: "o".into(), ..Default::default() }).unwrap();
        for bad_id in [busy, other, ids[0], pack] {
            assert!(db.create_bundle("p", "t2", "", &[bad_id]).is_err(), "#{bad_id}");
        }
        // Nothing was left behind by the refused ones: no second bundle card.
        assert_eq!(db.cards(Some("p")).unwrap().iter().filter(|c| c.bundle).count(), 1);
    }

    /// Mitigation: a member cannot be moved by itself while its bundle is open; the bundle moves, or the member leaves first.
    #[test]
    fn a_member_move_is_refused_with_the_way_out_until_the_bundle_is_done() {
        let db = Db::memory().unwrap();
        let (a, b) = (card(&db, "a"), card(&db, "b"));
        let pack = db.create_bundle("p", "t", "", &[a, b]).unwrap();
        let e = db.move_card(a, "building", None, None).unwrap_err().to_string();
        assert!(e.contains(&format!("member of bundle PAA-{pack}")) && e.contains("board_bundle"), "{e}");
        assert_eq!(db.card(a).unwrap().lane, "inbox");
        db.move_card(pack, "building", None, None).unwrap();
        assert!(db.move_card(a, "done", None, None).is_err(), "still refused while the bundle builds");
        db.move_card(pack, "done", None, None).unwrap();
        assert_eq!(db.move_card(a, "done", None, Some("landed with the bundle")).unwrap().lane, "done", "the bundle landed: the members follow");
        assert_eq!(db.card(a).unwrap().pack_id, Some(pack), "the bundle stays on the done member as history");
        // A member the bundle landed without leaves it, and is a plain card again.
        db.bundle_remove_members(pack, &[b], Some("not completed")).unwrap();
        assert_eq!(db.card(b).unwrap().pack_id, None);
        assert_eq!(db.move_card(b, "building", None, None).unwrap().lane, "building");
    }

    #[test]
    fn the_bundle_waits_on_what_its_members_wait_on_outside_it() {
        let mut db = Db::memory().unwrap();
        let (a, b, x, y) = (card(&db, "a"), card(&db, "b"), card(&db, "x"), card(&db, "y"));
        db.set_card_deps(a, &[x]).unwrap();
        db.set_card_deps(b, &[a, y]).unwrap();
        let pack = db.create_bundle("p", "t", "", &[a, b]).unwrap();
        assert_eq!(db.card_deps(pack).unwrap(), [x, y], "a→x and b→y, the b→a edge is inside");
        assert_eq!(db.open_blockers(pack).unwrap().iter().map(|b| b.0).collect::<Vec<_>>(), [x, y]);
        // Changing a member's dependency moves the bundle's with it.
        db.set_card_deps(b, &[a]).unwrap();
        assert_eq!(db.card_deps(pack).unwrap(), [x]);
        db.move_card(x, "done", None, None).unwrap();
        assert!(db.open_blockers(pack).unwrap().is_empty(), "done outside cards stop blocking");
        // Leaving takes the member's dependencies with it; a left member that another member waits on is an outside dependency now.
        db.bundle_remove_members(pack, &[a], None).unwrap();
        assert_eq!(db.card_deps(pack).unwrap(), [a]);
        // A bundle's own dependencies are derived: setting them is refused.
        assert!(db.set_card_deps(pack, &[y]).is_err());
        assert!(db.set_card_deps(b, &[pack]).is_err(), "a member cannot wait on its own bundle");
    }

    #[test]
    fn a_dependency_cycle_through_the_bundle_is_refused_and_leaves_nothing() {
        let mut db = Db::memory().unwrap();
        let (a, b, x) = (card(&db, "a"), card(&db, "b"), card(&db, "x"));
        // a waits for x; x waits for b: the bundle {a, b} would wait for itself.
        db.set_card_deps(a, &[x]).unwrap();
        db.set_card_deps(x, &[b]).unwrap();
        let before = db.cards(Some("p")).unwrap().len();
        let e = db.create_bundle("p", "t", "", &[a, b]).unwrap_err().to_string();
        assert!(e.contains("wait for itself"), "{e}");
        assert_eq!(db.cards(Some("p")).unwrap().len(), before, "the bundle card was rolled back too");
        assert_eq!(db.card(a).unwrap().pack_id, None);
        // The other order: the bundle exists first, then a write closes the cycle.
        let (c, d, y) = (card(&db, "c"), card(&db, "d"), card(&db, "y"));
        let pack = db.create_bundle("p", "t2", "", &[c, d]).unwrap();
        db.set_card_deps(c, &[y]).unwrap();
        let e = db.set_card_deps(y, &[d]).unwrap_err().to_string();
        assert!(e.contains("wait for itself"), "{e}");
        assert!(db.card_deps(y).unwrap().is_empty(), "the refused edge was not written");
        assert_eq!(db.card_deps(pack).unwrap(), [y]);
    }

    #[test]
    fn members_join_and_leave_only_while_it_makes_sense() {
        let db = Db::memory().unwrap();
        let (a, b, c) = (card(&db, "a"), card(&db, "b"), card(&db, "c"));
        let pack = db.create_bundle("p", "t", "", &[a]).unwrap();
        db.bundle_add_members(pack, &[b]).unwrap();
        assert!(db.bundle_add_members(pack, &[b]).is_err(), "already a member");
        assert!(db.bundle_add_members(c, &[b]).is_err(), "c is not a bundle");
        assert!(db.bundle_remove_members(pack, &[c], None).is_err(), "c is not a member");
        db.move_card(pack, "building", None, None).unwrap();
        assert!(db.bundle_add_members(pack, &[c]).unwrap_err().to_string().contains("only while it is in the inbox"));
        db.bundle_remove_members(pack, &[b], Some("not done")).unwrap();
        assert_eq!(db.bundle_members(pack).unwrap().len(), 1);
    }
}
