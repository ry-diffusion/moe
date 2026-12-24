//! Card bundles on the Host (card #696, ADR 0095): the worker's brief with the members, the reviewer's checklist, what the board shows,
//! and the landing that sends the completed members to done together with the bundle and the others back to the inbox.
//!
//! The data rules (membership, the six-member limit, derived dependencies, the refused member move) live in `moe_db::bundle`.

use std::collections::BTreeSet;

use moe_db::{Card, CardEvent};
use serde_json::{Value, json};

use super::autopilot::{BRIEF_CAP, brief_with_decisions};
use crate::host::Host;
use crate::store;

/// What each member's own spec and decisions may take in the brief (characters); the bundle's own part is capped by [`BRIEF_CAP`].
pub const MEMBER_CAP: usize = 6_000;

/// The marker the worker writes in the note of its move to validating: `complete: MOE-12, #14`.
const COMPLETE_MARKS: [&str; 2] = ["complete:", "completos:"];

/// The ids named after a `complete:` (or `completos:`) marker in the newest event that has one, keeping only `members`.
/// `None` when no event has the marker: the worker did not say, and the reviewer's per-member checklist decides.
pub fn completed_members(events: &[CardEvent], members: &[i64]) -> Option<Vec<i64>> {
    for e in events.iter().rev().filter(|e| matches!(e.kind.as_str(), "move" | "note" | "decision")) {
        for line in e.text.lines() {
            let lower = line.to_ascii_lowercase();
            let Some(at) = COMPLETE_MARKS.iter().filter_map(|m| lower.find(m).map(|i| i + m.len())).min() else { continue };
            // In capitals, so a code the worker wrote as `moe-12` counts too.
            let ids: BTreeSet<i64> = moe_core::code::refs(&line[at..].to_ascii_uppercase()).into_iter().map(|(_, r)| r.id).filter(|id| members.contains(id)).collect();
            return Some(ids.into_iter().collect());
        }
    }
    None
}

/// The bundle's own text without the members' list `compose_spec` appended.
pub fn own_spec(spec: &str) -> &str {
    spec.split(moe_db::SPEC_MARK).next().unwrap_or_default().trim()
}

/// The brief of a bundle's worker: the bundle's own brief and decisions, then every member in order with its spec and decisions, then how to
/// commit and how to say which members are complete.
pub fn bundle_brief(own_brief: &str, pack_log: &[CardEvent], members: &[(Card, Vec<CardEvent>)]) -> String {
    let head = brief_with_decisions(own_spec(own_brief), pack_log, BRIEF_CAP);
    let ids = members.iter().map(|(m, _)| m.code()).collect::<Vec<_>>().join(", ");
    let mut out = format!("{head}\n\nThis card is a BUNDLE of {} cards: {ids}. Do them all, in this order, in this one branch. Each member keeps its own spec and decisions below.", members.len());
    for (m, log) in members {
        out += &format!("\n\n### Member {} {}\n{}", m.code(), m.title, brief_with_decisions(&m.spec, log, MEMBER_CAP));
    }
    out += &format!("\n\nHow to work a bundle:\n- One commit per member, and the commit message names it by its code: \"card <code>: ...\".\n- When you finish, the note of your board_move to validating must have a line `complete: {ids}` listing the members you completed. A member you did not complete goes back to the inbox with your note on what is left; never list one you did not finish.\n- The gates run once for the whole branch, and the reviewer checks each member's checklist.");
    out
}

/// What the reviewer reads in addition to the card: every member and its own checklist.
pub fn reviewer_block(members: &[Card]) -> String {
    if members.is_empty() {
        return String::new();
    }
    let mut list = String::new();
    for m in members {
        list += &format!("\n- {} {}", m.code(), m.title);
    }
    format!("\n\nThis card is a bundle. Check the diff against EACH member's spec and its \"Done when\" / \"Must also do\" lines (the commits say \"card <code>\"):{list}\nIn your note, say which members are complete; a member that is not complete goes back to the inbox when the bundle lands.")
}

/// The member as `board_list` shows it inside its bundle.
fn member_json(m: &Card) -> Value {
    json!({"card": m.id, "code": m.code(), "title": m.title, "lane": m.lane})
}

/// The extra fields of a card in `board_list`: `bundle` (the members) on a bundle, `bundle_of` (its id) on a member, nothing on any other card,
/// so a consumer that does not know bundles sees what it always saw.
pub fn board_fields(card: &Card, all: &[Card]) -> Vec<(&'static str, Value)> {
    if card.bundle {
        let members: Vec<Value> = moe_core::bundle::members_of(all, card.id).into_iter().map(member_json).collect();
        return vec![("bundle", json!({"members": members}))];
    }
    card.pack_id.map_or_default(|p| vec![("bundle_of", json!(p))])
}

/// A change of bundles asked by the MCP's `board_bundle` or by the board (a drop, the "Bundle" menu): one description, one function that
/// writes it ([`apply_edit`]), so the two doors cannot differ in what they allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleEdit {
    Create { title: String, spec: String, cards: Vec<i64> },
    Change { pack: i64, add: Vec<i64>, remove: Vec<i64>, note: Option<String> },
}

/// Of `ids`, the cards the consequences gate alone holds in `needs_you` with no worker: they may join a bundle (card #865, ADR 0095 item 2).
fn gate_parked(db: &moe_db::Db, ids: &[i64]) -> std::collections::HashSet<i64> {
    ids.iter().copied().filter(|id| db.card(*id).is_ok_and(|c| super::consequences::parked_by_gate_only(db, &c))).collect()
}

/// Writes `edit` in the database (all the rules are `moe_db::bundle`'s, which call `moe_core::bundle`) and says what happened.
pub fn apply_edit(db: &moe_db::Db, project: &str, edit: &BundleEdit) -> Result<String, String> {
    match edit {
        BundleEdit::Create { title, spec, cards } => {
            let id = db.create_bundle_with(project, title, spec, cards, &gate_parked(db, cards)).map_err(|e| e.to_string())?;
            Ok(format!("bundle {id_code} created in the inbox with {} member(s); Autopilot and spawn_worker start the bundle, never a member", cards.len(), id_code = db.card_code(id)))
        }
        BundleEdit::Change { pack, add, remove, note } => {
            if add.is_empty() && remove.is_empty() {
                return Err("add and/or remove is required with bundle=<id>".into());
            }
            if !add.is_empty() {
                db.bundle_add_members_with(*pack, add, &gate_parked(db, add)).map_err(|e| e.to_string())?;
            }
            if !remove.is_empty() {
                db.bundle_remove_members(*pack, remove, note.as_deref()).map_err(|e| e.to_string())?;
            }
            Ok(format!("bundle {pack_code} updated", pack_code = db.card_code(*pack)))
        }
    }
}

impl Host {
    /// The bundle landed (the Host moved it to done): the members it completed follow it to done, the others leave it and wait in the inbox
    /// with a note. Which are complete is what the worker wrote (`complete: MOE-12, #14`); without that line every member is taken as complete,
    /// because the gates and the reviewer already checked each one.
    pub fn bundle_landed(&mut self, pack: i64) {
        let Some(card) = self.cached_card(pack).filter(|c| c.bundle) else { return };
        let members = store::read("bundle members", |db| db.bundle_members(pack)).unwrap_or_default();
        if members.is_empty() {
            return;
        }
        let events = store::read("bundle events", |db| db.events(pack)).unwrap_or_default();
        let ids: Vec<i64> = members.iter().map(|m| m.id).collect();
        let (said, done) = match completed_members(&events, &ids) {
            Some(d) => (true, d),
            None => (false, ids.clone()),
        };
        if !said {
            store::log_card("bundle landing", pack, "note", "the worker did not list the complete members: all of them are taken as complete");
        }
        for m in members.into_iter().filter(|m| m.lane != "done") {
            if done.contains(&m.id) {
                match self.move_card_planned(m.id, "done", Some(&format!("landed with bundle {pack_code}", pack_code = store::code_of(pack)))) {
                    Ok(moved) => self.park_card_moved(moved),
                    Err(e) => tracing::warn!(card = m.id, pack, error = %e, "bundle member was not moved to done"),
                }
            } else {
                let note = format!("bundle {pack_code} \"{}\" landed without this card: its worker did not complete it. What is left is in the bundle's log and in this card's own spec.", card.title, pack_code = store::code_of(pack));
                let mut out = m.clone();
                out.pack_id = None;
                out.note = Some(note.clone());
                self.put_card_in_cache(&out);
                let id = m.id;
                store::send("bundle member leaves", move |db| db.bundle_remove_members(pack, &[id], Some(&note)));
            }
        }
        self.board_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: &str, text: &str) -> CardEvent {
        CardEvent { kind: kind.into(), text: text.into(), ..Default::default() }
    }

    fn member(id: i64, title: &str, spec: &str) -> Card {
        Card { id, title: title.into(), spec: spec.into(), pack_id: Some(1), ..Default::default() }
    }

    #[test]
    fn the_newest_complete_line_names_the_members_and_foreign_ids_are_ignored() {
        let members = [11, 12, 13];
        let events = [ev("move", "building → validating: complete: #11"), ev("note", "gates ran"), ev("move", "building → validating: did it all.\nComplete: #11, #13 and #99")];
        assert_eq!(completed_members(&events, &members), Some(vec![11, 13]));
        assert_eq!(completed_members(&[ev("move", "x → y: completos: #12")], &members), Some(vec![12]));
        assert_eq!(completed_members(&[ev("move", "x → y: complete: none")], &members), Some(vec![]), "an explicit empty list is still an answer");
        assert_eq!(completed_members(&[ev("move", "x → y: done"), ev("gate", "complete: #11")], &members), None, "gate lines do not count; no answer");
    }

    #[test]
    fn the_brief_carries_the_bundle_then_each_member_in_order_with_its_decisions() {
        let own = format!("goal of the bundle{}\n\n### #5 a\nSPEC-A-DUP", moe_db::SPEC_MARK);
        let a = member(5, "first", "spec of first");
        let b = member(6, "second", "spec of second");
        let dec = CardEvent { kind: "decision".into(), text: "use the flag".into(), at: 0, ..Default::default() };
        let brief = bundle_brief(&own, &[], &[(a, vec![]), (b, vec![dec])]);
        assert!(brief.starts_with("goal of the bundle") && !brief.contains("SPEC-A-DUP"), "the composed members list is not repeated");
        let (i1, i2) = (brief.find("### Member #5 first").unwrap(), brief.find("### Member #6 second").unwrap());
        assert!(i1 < i2 && brief.contains("spec of second") && brief.contains("use the flag"));
        assert!(brief.contains("One commit per member") && brief.contains("card <code>") && brief.contains("complete: #5, #6"));
    }

    #[test]
    fn board_fields_show_the_members_on_the_bundle_and_the_bundle_on_a_member_only() {
        let pack = Card { id: 1, bundle: true, ..Default::default() };
        let (a, plain) = (member(5, "a", ""), Card { id: 9, ..Default::default() });
        let all = [pack.clone(), a.clone(), plain.clone()];
        assert_eq!(board_fields(&pack, &all), vec![("bundle", json!({"members": [{"card": 5, "title": "a", "lane": ""}]}))]);
        assert_eq!(board_fields(&a, &all), vec![("bundle_of", json!(1))]);
        assert!(board_fields(&plain, &all).is_empty(), "a card outside bundles keeps the shape it always had");
        assert!(reviewer_block(&[]).is_empty() && reviewer_block(&[a]).contains("#5 a"));
    }

    /// Card #697: the MCP's `board_bundle` and the board's gestures write through `apply_edit`: create, add, take out, and the same refusals.
    #[test]
    fn apply_edit_is_the_one_writer_of_bundles() {
        let db = moe_db::Db::memory().unwrap();
        let card = |t: &str| db.add_card(&moe_db::NewCard { project: "p".into(), title: t.into(), ..Default::default() }).unwrap();
        let (a, b, c) = (card("a"), card("b"), card("c"));
        let said = apply_edit(&db, "p", &BundleEdit::Create { title: "pacote".into(), spec: String::new(), cards: vec![a, b] }).unwrap();
        assert!(said.contains("created in the inbox with 2 member(s)"), "{said}");
        let pack = db.card(a).unwrap().pack_id.expect("a joined");
        assert_eq!(apply_edit(&db, "p", &BundleEdit::Change { pack, add: vec![c], remove: vec![], note: None }).unwrap(), format!("bundle {pack_code} updated", pack_code = crate::store::code_of(pack)));
        assert_eq!(db.card(c).unwrap().pack_id, Some(pack));
        apply_edit(&db, "p", &BundleEdit::Change { pack, add: vec![], remove: vec![b], note: None }).unwrap();
        assert_eq!(db.card(b).unwrap().pack_id, None);
        // The refusals are the rule's: a member twice, a change that names nothing, a card of another project.
        assert!(apply_edit(&db, "p", &BundleEdit::Change { pack, add: vec![c], remove: vec![], note: None }).unwrap_err().contains("already a member"));
        assert!(apply_edit(&db, "p", &BundleEdit::Change { pack, add: vec![], remove: vec![], note: None }).unwrap_err().contains("add and/or remove"));
        assert!(apply_edit(&db, "other", &BundleEdit::Create { title: "x".into(), spec: String::new(), cards: vec![b] }).unwrap_err().contains("another project"));
    }

    // ---- on the Host, over the shared in-memory store ----

    use crate::host::tests::ONE_AT_A_TIME;
    use crate::orchestra::autopilot::TickReads;
    use crate::orchestra::cards::{MoveArgs, move_write};
    use crate::orchestra::state::DiffRevision;
    use std::path::PathBuf;

    /// A bundle of `n` inbox members in the shared store, all cached on `h`: `(bundle, members)`.
    fn stored_bundle(h: &mut Host, project: &str, n: usize) -> (Card, Vec<Card>) {
        let (pack, ids) = store::with("test: bundle", |db| {
            let ids: Vec<i64> = (0..n).map(|i| db.add_card(&moe_db::NewCard { project: project.into(), title: format!("m{i}"), spec: format!("spec m{i}"), ..Default::default() }).unwrap()).collect();
            Ok((db.create_bundle(project, "pacote", "goal", &ids).unwrap(), ids))
        })
        .expect("stored");
        store::flush();
        let read = |id| store::read("card", move |db| db.card(id)).unwrap();
        let (pack, members) = (read(pack), ids.into_iter().map(read).collect::<Vec<_>>());
        for c in std::iter::once(&pack).chain(&members) {
            h.put_card_in_cache(c);
        }
        (pack, members)
    }

    /// Mitigation: a bundle starts as one. The spawn pass picks the bundle and never a member, and a spawn aimed at a member is refused.
    #[test]
    fn only_the_bundle_starts_never_a_member() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let project = "/tmp/bundle-696-spawn";
        let (pack, members) = stored_bundle(&mut h, project, 2);
        let mut all = vec![pack.clone()];
        all.extend(members.clone());
        // The members are older than the bundle, so a plain pick would take one of them first.
        for (i, m) in all.iter_mut().skip(1).enumerate() {
            m.created_at = 1 + i as i64;
        }
        all[0].created_at = 100;
        let reads = TickReads { cards: all.clone(), ..TickReads::default() };
        let pass = h.spawn_pass(&all, &reads, false);
        assert_eq!(pass.pick.as_ref().map(|p| p.0), Some(pack.id), "the bundle is the pick");
        let only_members = &all[1..];
        assert_eq!(h.spawn_pass(only_members, &TickReads { cards: only_members.to_vec(), ..TickReads::default() }, false).pick, None, "no member runs alone");
        let e = h.spawn_refusal(std::path::Path::new(project), &members[0], None).unwrap_err();
        assert!(e.contains("member of bundle") && e.contains(&format!("{}", crate::store::code_of(pack.id))), "{e}");
        assert!(!h.spawn_refusal(std::path::Path::new(project), &pack, None).is_err_and(|e| e.contains("member of bundle")), "the bundle itself is not refused for that");
        // The bundle is one worker in the WIP count: it holds the slot, its members hold none.
        let mut running = pack.clone();
        running.session_key = Some("k".into());
        running.lease_until = Some(1);
        running.lane = "building".into();
        assert_eq!(crate::orchestra::autopilot::wip_of(&[running, members[0].clone(), members[1].clone()]), 1);
    }

    #[test]
    fn a_member_move_is_refused_on_the_cache_and_on_the_database_path() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let (pack, members) = stored_bundle(&mut h, "/tmp/bundle-696-move", 2);
        let e = h.move_card_unfenced(members[0].id, "building", None).unwrap_err();
        assert!(e.contains(&format!("member of bundle {}", crate::store::code_of(pack.id))) && e.contains("board_bundle"), "{e}");
        assert_eq!(h.cached_card(members[0].id).unwrap().lane, "inbox", "the cache did not move");
        let said = store::with("test: move_write", |db| {
            let args = MoveArgs { id: members[1].id, lane: "building".into(), epoch: None, note: None, deps: None };
            move_write(db, "coordinator", &args)
        })
        .unwrap();
        assert!(said.unwrap_err().contains("member of bundle"), "the MCP path says it too, not the generic refusal");
        assert_eq!(store::read("card", |db| db.card(members[1].id)).unwrap().lane, "inbox");
        // The bundle itself moves as any card does.
        assert!(h.move_card_unfenced(pack.id, "building", None).is_ok());
    }

    /// Mitigation: the sensitive-diff reading is for the whole bundle: one `leu o diff #<bundle>` decision releases it, and a member's does not.
    #[test]
    fn the_sensitive_diff_decision_is_the_bundles_and_a_member_cannot_integrate_alone() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let (mut pack, members) = stored_bundle(&mut h, "/tmp/bundle-696-read", 2);
        pack.lane = "ready".into();
        pack.branch = Some(format!("moe/card-{}", pack.id));
        h.put_card_in_cache(&pack);
        let rev = DiffRevision { base: "b".into(), head: "h".into() };
        h.consequences.resolved.insert(pack.id, rev.clone());
        let (key, json) = (rev.key(), serde_json::to_string(&moe_core::consequences::Report { sensitive: Some(true), ..Default::default() }).unwrap());
        let id = pack.id;
        store::with("test: report", move |db| db.set_consequences(id, "diff", &key, &json)).expect("stored");
        store::flush();
        assert!(!h.read_hold(&pack).is_empty(), "the bundle is held while its diff is unread");
        let record = |c: i64| moe_core::consequences::read_record(&store::code_of(c), "read the whole diff");
        store::log_card("test: member read", members[0].id, "decision", &record(members[0].id));
        store::log_card("test: wrong card", pack.id, "decision", &record(members[0].id));
        store::flush();
        assert!(!h.read_hold(&pack).is_empty(), "a decision about a member does not release the bundle");
        store::log_card("test: bundle read", pack.id, "decision", &record(pack.id));
        store::flush();
        assert!(h.read_hold(&pack).is_empty(), "one decision about the bundle releases it");
        // A member is never integrated by itself while its bundle is open.
        let refused = h.request_integrate(members[0].id, &PathBuf::from("/tmp/bundle-696-read")).err().map_or_default(|e| format!("{e:?}"));
        assert!(refused.contains("member of bundle") && refused.contains("Integrate the bundle"), "{refused}");
    }

    /// Mitigation: integrate of a bundle with incomplete members. The bundle and the members its worker listed go to done together; the one it did
    /// not complete leaves the bundle and waits in the inbox with a note saying so.
    #[test]
    fn landing_moves_the_complete_members_to_done_and_returns_the_incomplete_one_to_the_inbox() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let (pack, members) = stored_bundle(&mut h, "/tmp/bundle-696-land", 3);
        let (a, b, c) = (members[0].id, members[1].id, members[2].id);
        store::log_card("test: worker note", pack.id, "move", &format!("building → validating: did two.\ncomplete: {a_code}, {b_code}", a_code = crate::store::code_of(a), b_code = crate::store::code_of(b)));
        let pid = pack.id;
        store::with("test: pack done", move |db| db.move_card(pid, "done", None, None).map(|_| ())).expect("stored");
        store::flush();
        let mut done = pack.clone();
        done.lane = "done".into();
        h.put_card_in_cache(&done);
        h.bundle_landed(pack.id);
        store::flush();
        let read = |id| store::read("card", move |db| db.card(id)).unwrap();
        assert_eq!((read(a).lane.as_str(), read(b).lane.as_str()), ("done", "done"));
        assert_eq!(read(a).pack_id, Some(pack.id), "a done member keeps the bundle as its history");
        let left = read(c);
        assert_eq!((left.lane.as_str(), left.pack_id), ("inbox", None), "the incomplete member is a plain inbox card again");
        assert!(left.note.is_some_and(|n| n.contains(&format!("bundle {}", crate::store::code_of(pack.id))) && n.contains("did not complete")));
        assert_eq!(h.cached_card(c).unwrap().pack_id, None, "and the cache agrees");
        // Landing twice changes nothing.
        h.bundle_landed(pack.id);
        store::flush();
        assert_eq!(read(a).lane, "done");
    }

    #[test]
    fn without_a_complete_line_every_member_lands_with_the_bundle() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let (pack, members) = stored_bundle(&mut h, "/tmp/bundle-696-all", 2);
        let pid = pack.id;
        store::with("test: pack done", move |db| db.move_card(pid, "done", None, None).map(|_| ())).expect("stored");
        store::flush();
        let mut done = pack.clone();
        done.lane = "done".into();
        h.put_card_in_cache(&done);
        h.bundle_landed(pack.id);
        store::flush();
        for m in members {
            assert_eq!(store::read("card", move |db| db.card(m.id)).unwrap().lane, "done");
        }
        let log = store::read("events", move |db| db.events(pid)).unwrap();
        assert!(log.iter().any(|e| e.text.contains("did not list the complete members")), "the log says the worker did not answer");
    }

    // ---- card #865: bundles of cards the consequences gate parked in needs_you ----

    use crate::orchestra::consequences::{GateStep, spec_key};
    use moe_core::consequences::{self as cq, Report};

    fn report(score: u8, irreversible: bool) -> Report {
        let mut r = Report { irreversible, ..Report::default() };
        r.axes[0].score = score;
        r
    }

    /// A card the gate parked: a report that gates, the card in `needs_you` with the gate's own question as its note, no worker.
    fn parked_by_gate(db: &moe_db::Db, title: &str, score: u8) -> i64 {
        let id = db.add_card(&moe_db::NewCard { project: "p".into(), title: title.into(), spec: format!("spec {title}"), ..Default::default() }).unwrap();
        let r = report(score, false);
        db.set_consequences(id, "spec", &spec_key(&db.card(id).unwrap()), &serde_json::to_string(&r).unwrap()).unwrap();
        let cq::Gate::Ask(q) = cq::gate(&r, true, false) else { panic!("the report gates") };
        db.log(id, "decision", "the user wants it careful").unwrap();
        db.move_card(id, "needs_you", None, Some(&q)).unwrap();
        id
    }

    fn create(db: &moe_db::Db, cards: Vec<i64>) -> Result<String, String> {
        apply_edit(db, "p", &BundleEdit::Create { title: "pacote".into(), spec: String::new(), cards })
    }

    #[test]
    fn a_bundle_of_two_high_cards_parked_by_the_gate_is_accepted_and_they_leave_needs_you() {
        let db = moe_db::Db::memory().unwrap();
        let (a, b) = (parked_by_gate(&db, "a", 4), parked_by_gate(&db, "b", 5));
        assert_eq!(db.card(a).unwrap().lane, "needs_you");
        create(&db, vec![a, b]).expect("accepted");
        for id in [a, b] {
            let c = db.card(id).unwrap();
            assert_eq!((c.lane.as_str(), c.pack_id.is_some()), ("inbox", true), "#{id} left needs_you as a member");
            let log = db.events(id).unwrap();
            assert!(log.iter().any(|e| e.kind == "decision" && e.text == "the user wants it careful"), "the decision log stays");
            assert!(log.iter().any(|e| e.kind == "move" && e.text.contains("→ needs_you")) && log.iter().any(|e| e.text.contains("needs_you → inbox")));
        }
        // Adding one later takes the same road.
        let c = parked_by_gate(&db, "c", 4);
        let pack = db.card(a).unwrap().pack_id.unwrap();
        apply_edit(&db, "p", &BundleEdit::Change { pack, add: vec![c], remove: vec![], note: None }).expect("added");
        assert_eq!(db.card(c).unwrap().lane, "inbox");
    }

    #[test]
    fn a_needs_you_card_with_a_worker_is_refused_even_when_the_gate_parked_it() {
        let db = moe_db::Db::memory().unwrap();
        let (a, b) = (parked_by_gate(&db, "a", 4), parked_by_gate(&db, "b", 4));
        db.lease(b, "sess-1", None, None, std::time::Duration::from_secs(600)).unwrap();
        let e = create(&db, vec![a, b]).unwrap_err();
        assert!(e.contains(&format!("card {b_code}", b_code = crate::store::code_of(b))) && e.contains("no worker"), "{e}");
        assert_eq!(db.card(a).unwrap().lane, "needs_you", "all or nothing: the other card did not move");
        assert!(db.card(a).unwrap().pack_id.is_none());
        assert_eq!(db.cards(Some("p")).unwrap().iter().filter(|c| c.bundle).count(), 0);
    }

    #[test]
    fn a_needs_you_card_parked_by_a_question_or_a_failed_gate_is_refused_with_the_reason() {
        let db = moe_db::Db::memory().unwrap();
        let gate_card = parked_by_gate(&db, "a", 4);
        let asked = db.add_card(&moe_db::NewCard { project: "p".into(), title: "q".into(), ..Default::default() }).unwrap();
        db.move_card(asked, "needs_you", None, Some("Which database do you want?")).unwrap();
        let failed = parked_by_gate(&db, "f", 4);
        db.move_card(failed, "needs_you", None, Some("gate failed: clippy")).unwrap();
        let bare = db.add_card(&moe_db::NewCard { project: "p".into(), title: "n".into(), ..Default::default() }).unwrap();
        db.move_card(bare, "needs_you", None, None).unwrap();
        for id in [asked, failed, bare] {
            let e = create(&db, vec![gate_card, id]).unwrap_err();
            assert!(e.contains(&format!("card {id_code}", id_code = crate::store::code_of(id))) && e.contains("other than the consequences gate"), "{e}");
            assert_eq!(db.card(id).unwrap().lane, "needs_you");
        }
    }

    #[test]
    fn the_bundle_takes_the_highest_consequence_of_its_members_and_needs_that_acknowledgement() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let (pack, members) = stored_bundle(&mut h, "/tmp/bundle-865-gate", 3);
        let put = |c: &Card, r: &Report| {
            let (id, rev, json) = (c.id, spec_key(c), serde_json::to_string(r).unwrap());
            store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("stored");
        };
        put(&pack, &report(1, false));
        put(&members[0], &report(2, false));
        put(&members[1], &report(5, false));
        put(&members[2], &report(3, true));
        store::flush();
        let merged = crate::orchestra::consequences::gate_report(&pack).expect("report");
        assert_eq!((merged.max_axis(), merged.irreversible), (5, true), "the max of the members, and irreversible when one is");
        let GateStep::Hold { reply, council, .. } = h.gate_step(&pack, false, true) else { panic!("a high member holds the bundle") };
        assert!(reply.contains("max friction 5/5") && reply.contains("acknowledged=true") && !council, "{reply}");
        assert_eq!(h.gate_step(&pack, true, true), GateStep::Start, "the same acknowledged the highest member would need");
        store::flush();
        assert_eq!(h.gate_step(&pack, false, true), GateStep::Start, "and it is remembered on the bundle");
    }

    #[test]
    fn a_low_bundle_starts_and_a_single_card_is_gated_by_its_own_report_only() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let (pack, members) = stored_bundle(&mut h, "/tmp/bundle-865-low", 2);
        let put = |c: &Card, r: &Report| {
            let (id, rev, json) = (c.id, spec_key(c), serde_json::to_string(r).unwrap());
            store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("stored");
        };
        for c in std::iter::once(&pack).chain(&members) {
            put(c, &report(1, false));
        }
        store::flush();
        assert_eq!(h.gate_step(&pack, false, true), GateStep::Start);
        // The single-card path: a card that is not a bundle reads its own report, whatever its neighbours say.
        let single = &members[0];
        assert_eq!(crate::orchestra::consequences::gate_report(single), crate::orchestra::consequences::spec_report(single));
        put(&members[1], &report(5, true));
        store::flush();
        assert_eq!(h.gate_step(single, false, true), GateStep::Start, "a high sibling does not gate a low card");
        assert!(matches!(h.gate_step(&pack, false, true), GateStep::Hold { .. }), "but it gates the bundle");
    }
}
