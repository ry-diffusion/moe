//! The board snapshot and the plan limits cache: read from the database, applied to the host's caches.
//! Moved from the shell's `app/mod.rs` and `app/plugins.rs` (card #453, ADR 0053); the hub publishing stays in the shell.

use std::collections::HashMap;
use std::sync::Arc;

use moe_acp::AgentKind;

use crate::host::{CardMeta, Host};

/// Everything one board change reads from the database, in one read-only pass:
/// the cards (urgent first, oldest first) and the batched per-card data.
#[derive(Default)]
pub struct BoardSnapshot {
    pub cards: Vec<moe_db::Card>,
    pub meta: HashMap<i64, CardMeta>,
    /// Council decisions per project key (newest first), for the board's FSD menu.
    pub council: HashMap<String, Vec<moe_db::CouncilDecision>>,
    /// Stored report revisions of the inbox and ready cards, for the consequences check of this change.
    pub revs: crate::orchestra::Revs,
    /// The persona working each card (ADR 0046), for worker rows and footers.
    pub personas: HashMap<i64, crate::orchestra::personas::PersonaView>,
}

/// One `cards` read plus three `IN` queries (events, frames, blockers) and one query per project with council decisions.
pub fn load_board_snapshot() -> BoardSnapshot {
    crate::store::read("board snapshot", build_board_snapshot).unwrap_or_default()
}

/// The limits recorded for `(agent, profile_id)`; `None` profile = the default CLI account.
pub fn pick_limits<'a>(
    map: &'a HashMap<(AgentKind, Option<String>), crate::limits::PlanLimits>,
    agent: AgentKind,
    profile_id: Option<&str>,
) -> Option<&'a crate::limits::PlanLimits> {
    map.get(&(agent, profile_id.map(str::to_string)))
}

pub fn build_board_snapshot(db: &moe_db::Db) -> Result<BoardSnapshot, moe_db::DbError> {
    {
        let cards = db.cards(None)?;
        let ids: Vec<i64> = cards.iter().map(|c| c.id).collect();
        // Read only what the board draws (the briefs and notes in the log are kilobytes each):
        // design matches (tiny rows, matched by prefix in SQL) for the lanes that show them, and the
        // move log only for building cards, where `sent_back` reads it. Done cards load no events.
        let shown: Vec<i64> = cards.iter().filter(|c| c.lane != "inbox").map(|c| c.id).collect();
        let building: Vec<i64> = cards.iter().filter(|c| c.lane == "building").map(|c| c.id).collect();
        let mut matches = db.events_of_kind(&shown, "decision", Some(crate::design_link::MATCH))?;
        let mut moves = db.events_of_kind(&building, "move", None)?;
        let (mut frames, mut blockers) = (db.card_frames_for(&ids)?, db.open_blockers_for(&ids)?);
        let meta = cards
            .iter()
            .map(|c| {
                let matched = matches.remove(&c.id).unwrap_or_default();
                let moved = moves.remove(&c.id).unwrap_or_default();
                let m = CardMeta {
                    blockers: blockers.remove(&c.id).unwrap_or_default(),
                    frames: frames.remove(&c.id).unwrap_or_default(),
                    design_checked: c.lane != "inbox" && crate::design_link::design_checked(&matched),
                    sent_back: c.lane == "building" && crate::host::sent_back(&moved, c.note.as_deref()),
                };
                (c.id, m)
            })
            .collect();
        // Cards or not: a project with decisions and no cards still lists them.
        let mut council = HashMap::new();
        for project in db.council_projects()? {
            let list = db.council_decisions(&project)?;
            council.insert(project, list);
        }
        let revs = crate::orchestra::load_revs(db, &cards)?;
        let personas = crate::orchestra::personas::views_by_card(db)?;
        Ok(BoardSnapshot { cards, meta, council, revs, personas })
    }
}


/// Cards in the board's order: urgent first, then oldest first (the order `Db::cards` returns).
pub fn sorted_cards(cards: impl IntoIterator<Item = moe_db::Card>) -> Vec<moe_db::Card> {
    let mut v: Vec<_> = cards.into_iter().collect();
    v.sort_by_key(|c| (std::cmp::Reverse(c.urgent), c.created_at, c.id));
    v
}

/// What applying a snapshot asks of the shell: the cards that differ from the cache (for the board's
/// followers) and whether a card vanished (they resync). The card list and the revisions come back for the steps that follow.
pub struct Applied {
    pub cards: Vec<moe_db::Card>,
    pub revs: crate::orchestra::Revs,
    pub changed: Vec<moe_db::Card>,
    pub resync: bool,
}

/// What a limits fetch found: the usage windows per account, as read off the UI thread.
pub struct LimitsFetch {
    pub claude: Option<crate::limits::PlanLimits>,
    pub codex: Option<crate::limits::PlanLimits>,
    pub agy: Option<crate::limits::PlanLimits>,
    pub extra: Vec<((AgentKind, Option<String>), crate::limits::PlanLimits)>,
}

/// What applying a limits fetch asks of the shell: accounts that hit the 5-hour cap, accounts that show free quota, and whether to repaint.
#[derive(Default)]
pub struct LimitsApplied {
    pub hit: Vec<(AgentKind, Option<String>)>,
    pub free: Vec<(AgentKind, Option<String>)>,
    pub changed: bool,
}

impl Host {
    /// The limits recorded for `(agent, profile_id)`; `None` profile = the default CLI account.
    pub fn limits_for(&self, agent: AgentKind, profile_id: Option<&str>) -> Option<&crate::limits::PlanLimits> {
        pick_limits(&self.profile_limits, agent, profile_id)
    }

    /// Reads off the UI thread: fetches the limits of every account. Blocking.
    pub fn fetch_limits(profiles: &[crate::accounts::AgentProfile]) -> LimitsFetch {
        let mut extra: Vec<((AgentKind, Option<String>), crate::limits::PlanLimits)> = vec![];
        for prof in profiles {
            let Some(kind) = prof.agent_kind() else { continue };
            let lim = match kind {
                AgentKind::Claude => crate::limits::fetch_claude_limits_in(Some(&prof.config_dir)),
                AgentKind::Codex => crate::limits::fetch_codex_limits_in(Some(&prof.config_dir)),
                AgentKind::Agy => None,
            };
            if let Some(lim) = lim {
                extra.push(((kind, Some(prof.id.clone())), lim));
            }
        }
        LimitsFetch { claude: crate::limits::fetch_claude_limits(), codex: crate::limits::fetch_codex_limits(), agy: crate::limits::fetch_agy_limits(), extra }
    }

    /// Marks a limits poll as started and returns the profiles to fetch; `None` while one runs.
    pub fn limits_begin(&mut self) -> Option<Vec<crate::accounts::AgentProfile>> {
        if self.limits_in_flight {
            return None;
        }
        self.limits_in_flight = true;
        self.limits_fetched = Some(std::time::Instant::now());
        Some(self.agent_profiles.clone())
    }

    /// Stores a fetch: which accounts hit the 5-hour cap and which show free quota (the shell tells the sleeps).
    pub fn apply_limits(&mut self, f: LimitsFetch, now: i64) -> LimitsApplied {
        self.limits_in_flight = false;
        let mut out = LimitsApplied::default();
        if let Some(lim) = f.codex
            && !self.limits_for(AgentKind::Codex, None).is_some_and(|l| l.live_codex)
        {
            if lim.confirms_free(true, now) {
                out.free.push((AgentKind::Codex, None));
            }
            self.profile_limits.insert((AgentKind::Codex, None), lim);
            out.changed = true;
        }
        if let Some(lim) = f.agy {
            let hit_5h = lim.five_hour_hit();
            self.profile_limits.insert((AgentKind::Agy, None), lim);
            if hit_5h {
                out.hit.push((AgentKind::Agy, None));
            }
            out.changed = true;
        }
        if let Some(lim) = f.claude {
            let hit_5h = lim.five_hour_hit();
            if lim.confirms_free(false, now) {
                out.free.push((AgentKind::Claude, None));
            }
            self.profile_limits.insert((AgentKind::Claude, None), lim);
            if hit_5h {
                out.hit.push((AgentKind::Claude, None));
            }
            out.changed = true;
        }
        for ((kind, pid), lim) in f.extra {
            if kind == AgentKind::Codex && self.limits_for(kind, pid.as_deref()).is_some_and(|l| l.live_codex) {
                continue;
            }
            let hit_5h = kind == AgentKind::Claude && lim.five_hour_hit();
            if kind != AgentKind::Agy && lim.confirms_free(kind == AgentKind::Codex, now) {
                out.free.push((kind, pid.clone()));
            }
            self.profile_limits.insert((kind, pid.clone()), lim);
            if hit_5h {
                out.hit.push((kind, pid));
            }
            out.changed = true;
        }
        out
    }

    /// Installs `snap` in the caches. The cards that differ from the cache and a vanished card come back for the board's followers
    /// (`watched`: whether any follows), and the card list so callers need not read it again.
    pub fn apply_board_snapshot(&mut self, snap: BoardSnapshot, watched: bool) -> Applied {
        let BoardSnapshot { cards, meta, council, revs, personas } = snap;
        let (mut changed, mut resync) = (vec![], false);
        if watched {
            // A card also changed when what sits beside it did (a blocker closed, a frame linked, a persona set).
            changed = cards
                .iter()
                .filter(|c| {
                    self.cards_by_id.get(&c.id) != Some(c)
                        || self.card_meta.get(&c.id) != meta.get(&c.id)
                        || self.personas_by_card.get(&c.id) != personas.get(&c.id)
                })
                .cloned()
                .collect();
            let ids: std::collections::HashSet<i64> = cards.iter().map(|c| c.id).collect();
            resync = self.cards_by_id.keys().any(|id| !ids.contains(id));
        }
        self.personas_by_card = Arc::new(personas);
        self.cards_by_id = Arc::new(cards.iter().map(|c| (c.id, c.clone())).collect());
        self.cards_sorted = Arc::new(sorted_cards(cards.iter().cloned()));
        // Built here, not per row per frame.
        let flags = cards.iter().map(|c| {
            let back = meta.get(&c.id).is_some_and(|m| m.sent_back);
            let reviewing = self.sessions.iter().any(|r| r.role == "reviewer" && r.card_id == Some(c.id) && !r.archived);
            (c.id, (back, reviewing))
        });
        self.card_flags = Arc::new(flags.collect());
        self.card_meta = Arc::new(meta);
        self.council_cache = Arc::new(council);
        Applied { cards, revs, changed, resync }
    }
}

impl Host {
    /// Hands what a snapshot changed to the board's followers (the cards that differ, a resync for a vanished one), asks for the consequences
    /// of the new board and queues an Autopilot tick. The same for the app and the daemon (card #602).
    pub fn publish_applied(&mut self, hub: &crate::hub::Hub, applied: &Applied) {
        for c in &applied.changed {
            if hub.board_watched() {
                hub.card_changed(self.card_view(c, &crate::orchestra::Shown::Lean));
            }
        }
        if applied.resync {
            hub.board_resync();
        }
        self.consequences_ensure(&applied.cards, &applied.revs);
        self.members_ensure(&applied.cards);
        self.rounds_ensure();
        self.autopilot_soon();
    }
}

/// Re-reads the board on moe-io, in order after every queued write (a plain read connection could miss a `send` that has not landed and put
/// the old lane back), and installs it in the Host's caches. Bursts coalesce into one more read; a snapshot read before an in-place edit of
/// the cards cache is dropped and read again. The one reload both the app (window) and the daemon run on `Done::board_dirty` (card #602).
pub async fn reload_board(h: &crate::actor::HostHandle, hub: &crate::hub::Hub) {
    let started = h
        .call_async("board_refresh_request", |host| {
            if host.board_inflight {
                host.board_again = true;
                return false;
            }
            host.board_inflight = true;
            true
        })
        .await;
    if started != Some(true) {
        return;
    }
    loop {
        let Some(edits) = h.call_async("board_card_edits", |host| host.card_edits).await else { return };
        let snap = crate::store::call("board snapshot", |db| build_board_snapshot(db)).await;
        let watched = hub.board_watched();
        let hub2 = hub.clone();
        let landed = h
            .call_async("board_apply_snapshot", move |host| {
                let current = edits == host.card_edits;
                let mut again = std::mem::take(&mut host.board_again);
                match snap {
                    Some(snap) if current => {
                        let applied = host.apply_board_snapshot(snap, watched);
                        host.publish_applied(&hub2, &applied);
                    }
                    Some(_) => again = true,
                    None => {}
                }
                if !again {
                    host.board_inflight = false;
                }
                again
            })
            .await;
        match landed {
            Some(true) => {}
            _ => return,
        }
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    use moe_db::{CardFrame, Db, NewCard};

    fn new(db: &Db, title: &str) -> i64 {
        db.add_card(&NewCard { project: "/p".into(), title: title.into(), ..Default::default() }).unwrap()
    }

    /// Every rebuild shows the last change: no card state older than the DB (the cache is rebuilt from scratch).
    #[test]
    fn a_rebuilt_snapshot_never_shows_a_state_older_than_the_last_change() {
        let mut db = Db::memory().unwrap();
        let (a, b) = (new(&db, "a"), new(&db, "b"));
        let snap = build_board_snapshot(&db).unwrap();
        assert!(snap.meta[&b].blockers.is_empty() && snap.meta[&a].frames.is_empty() && !snap.meta[&a].design_checked);
        assert_eq!(snap.cards.iter().map(|c| c.id).collect::<Vec<_>>(), vec![a, b]);

        db.set_card_deps(b, &[a]).unwrap();
        db.link_frame(&CardFrame { card_id: a, doc: "d".into(), frame: 1, name: "f".into(), page: "p".into(), revision: 3, linked_at: 0 }).unwrap();
        db.move_card(a, "building", None, Some("n")).unwrap();
        db.log(a, "decision", crate::design_link::MATCH).unwrap();
        db.add_council_decision(0, "/p", "q", "A) x", "r").unwrap();
        let snap = build_board_snapshot(&db).unwrap();
        assert_eq!(snap.meta[&b].blockers, vec![(a, "building".to_string())]);
        assert_eq!(snap.meta[&a].frames.len(), 1);
        assert!(snap.meta[&a].design_checked, "a checked design in a building card");
        assert_eq!(snap.council["/p"].len(), 1, "a project with a decision and no card still lists it");
        assert_eq!(snap.cards.iter().find(|c| c.id == a).unwrap().lane, "building");

        db.move_card(a, "done", None, None).unwrap();
        db.overturn_council_decision(snap.council["/p"][0].id).unwrap();
        let snap = build_board_snapshot(&db).unwrap();
        assert!(snap.meta[&a].design_checked, "a done card keeps its design check");
        assert!(snap.meta[&b].blockers.is_empty(), "a done dependency unblocks");
        assert!(snap.council["/p"][0].overturned);
    }

    /// Card #478: the board mirror gets what the host kept beside a card, and a card whose blocker closed (its own row
    /// unchanged) is announced to the followers again.
    /// A Host that just started says who works on a card: nothing has to change on the board first.
    #[test]
    fn a_host_that_starts_knows_who_works_on_each_card() {
        let mut db = moe_db::Db::memory().unwrap();
        let id = db.add_card(&moe_db::NewCard { project: "/p".into(), title: "x".into(), ..Default::default() }).unwrap();
        db.seed_personas("/p", &[("Lauro", "Calm.")]).unwrap();
        let who = db.personas(Some("/p")).unwrap()[0].id;
        assert!(db.claim_persona(who, id).unwrap());
        let nowhere = std::path::Path::new("/nonexistent/moe-host-no-plugins");
        let plugins = moe_plugins::Host::start(nowhere, nowhere, &std::collections::BTreeMap::new(), &std::collections::BTreeMap::new(), "en");
        let h = crate::lifecycle::boot_host(&crate::settings::Settings::default(), moe_i18n::Lang::En, plugins, build_board_snapshot(&db).unwrap());
        let view = h.card_view(&h.cards_by_id[&id].clone(), &crate::orchestra::Shown::Lean);
        assert_eq!(view.persona.map(|p| p.name).as_deref(), Some("Lauro"));
    }

    #[test]
    fn a_card_view_carries_its_meta_and_a_meta_change_is_announced() {
        let mut db = Db::memory().unwrap();
        let (a, b) = (new(&db, "a"), new(&db, "b"));
        db.set_card_deps(b, &[a]).unwrap();
        db.link_frame(&CardFrame { card_id: b, doc: "d".into(), frame: 1, name: "Home".into(), page: "p".into(), revision: 3, linked_at: 0 }).unwrap();
        let mut h = Host::new();
        h.apply_board_snapshot(build_board_snapshot(&db).unwrap(), true);
        let card = h.cards_by_id[&b].clone();
        let v = h.card_view(&card, &crate::orchestra::Shown::Lean);
        assert_eq!(v.blockers, vec![moe_proto::Blocker { id: a, title: "inbox".into() }]);
        assert_eq!((v.frames.len(), v.frames[0].name.as_str(), v.frames[0].revision), (1, "Home", 3));
        assert!(!v.design_checked && !v.sent_back && v.persona.is_none());
        let stub = h.card_view(&card, &crate::orchestra::Shown::Stub);
        assert!(stub.blockers.is_empty(), "a stub keeps id, title and lane");

        db.move_card(a, "done", None, None).unwrap();
        let applied = h.apply_board_snapshot(build_board_snapshot(&db).unwrap(), true);
        assert!(applied.changed.iter().any(|c| c.id == b), "b's blocker closed: its card is announced though its row did not change");
        let after = h.card_view(&h.cards_by_id[&b].clone(), &crate::orchestra::Shown::Lean);
        assert_eq!(after.blockers.len(), 0);
    }

    /// The snapshot reads only the events the board draws: a done card's move log is not loaded,
    /// a building card's last move still decides `sent_back`, and long unrelated events are skipped.
    #[test]
    fn the_snapshot_reads_only_the_events_the_board_draws() {
        let db = Db::memory().unwrap();
        let (live, done, inbox) = (new(&db, "live"), new(&db, "done"), new(&db, "inbox"));
        for id in [live, done] {
            db.move_card(id, "building", None, Some("n")).unwrap();
            db.log(id, "decision", &format!("{} Home", crate::design_link::MATCH)).unwrap();
            db.log(id, "decision", &"long brief ".repeat(500)).unwrap();
        }
        db.move_card(live, "validating", None, None).unwrap();
        db.move_card(live, "building", None, Some("gates failed: x")).unwrap();
        db.move_card(done, "validating", None, None).unwrap();
        db.move_card(done, "building", None, Some("gates failed: x")).unwrap();
        db.move_card(done, "done", None, None).unwrap();
        db.log(inbox, "decision", &format!("{} Home", crate::design_link::MATCH)).unwrap();

        let snap = build_board_snapshot(&db).unwrap();
        assert!(snap.meta[&live].sent_back && snap.meta[&live].design_checked);
        assert!(!snap.meta[&done].sent_back, "done cards read no move log");
        assert!(snap.meta[&done].design_checked);
        assert!(!snap.meta[&inbox].design_checked);

        let ids = [live, done];
        let m = db.events_of_kind(&ids, "move", None).unwrap();
        assert!(m[&live].iter().all(|e| e.kind == "move"));
        let d = db.events_of_kind(&ids, "decision", Some(crate::design_link::MATCH)).unwrap();
        assert_eq!(d[&live].len(), 1, "only the match decision, not the long brief");
    }

    /// Manual timing on a copy of a real database: `MOE_SNAPSHOT_DB=/path/copy.db cargo test -p moe snapshot_timing -- --ignored --nocapture`.
    #[test]
    #[ignore = "manual timing on a real database copy"]
    fn snapshot_timing() {
        let path = std::env::var("MOE_SNAPSHOT_DB").expect("MOE_SNAPSHOT_DB");
        let db = Db::open_read_only(std::path::Path::new(&path)).unwrap();
        for round in 0..3 {
            let t = std::time::Instant::now();
            let cards = db.cards(None).unwrap();
            let ids: Vec<i64> = cards.iter().map(|c| c.id).collect();
            let all = db.events_for(&ids).unwrap();
            let old = t.elapsed();
            let t = std::time::Instant::now();
            let snap = build_board_snapshot(&db).unwrap();
            println!("round {round}: old events read {old:?} ({} cards, {} events); new snapshot {:?} ({} cards)", ids.len(), all.values().map(Vec::len).sum::<usize>(), t.elapsed(), snap.cards.len());
        }
    }
}

#[cfg(test)]
mod limits_pick_tests {
    use super::*;
    use crate::limits::{LimitWindow, PlanLimits};

    fn hot() -> PlanLimits {
        PlanLimits { five_hour: Some(LimitWindow { utilization: 0.95, resets_at: None, status: None }), ..Default::default() }
    }

    /// A profile-B session near its cap is judged by profile B's limits, not the default account's (card #295).
    #[test]
    fn idle_compaction_uses_the_sessions_own_profile_limits() {
        let mut map = HashMap::new();
        map.insert((AgentKind::Claude, None), PlanLimits::default());
        map.insert((AgentKind::Claude, Some("b".to_string())), hot());
        assert!(pick_limits(&map, AgentKind::Claude, None).is_some_and(|l| !l.near_limit()));
        assert!(pick_limits(&map, AgentKind::Claude, Some("b")).is_some_and(PlanLimits::near_limit));
        assert!(pick_limits(&map, AgentKind::Claude, Some("c")).is_none());
    }
}

#[cfg(test)]
mod sorted_tests {
    use super::sorted_cards;

    #[test]
    fn cards_sort_urgent_first_then_oldest() {
        let card = |id: i64, urgent: bool, created_at: i64| moe_db::Card { id, urgent, created_at, ..Default::default() };
        let ids: Vec<i64> = sorted_cards([card(1, false, 10), card(2, true, 30), card(3, false, 5), card(4, true, 20)]).iter().map(|c| c.id).collect();
        assert_eq!(ids, [4, 2, 3, 1]);
    }
}

/// Reads off the UI thread: fetches the limits of every account. Blocking. Free function so the shell names no `Host`.
pub fn fetch_limits(profiles: &[crate::accounts::AgentProfile]) -> LimitsFetch {
    Host::fetch_limits(profiles)
}
