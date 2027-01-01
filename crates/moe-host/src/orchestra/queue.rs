//! The start queue of a project (card #737, ADR 0107): the ready inbox cards in a saved order, `spawn_worker`'s three ways in (`end`, `next`,
//! `now`) and the safe pause a `now` may cause. Everything here is behind the per-project flag `queue:<project>` (off by default): with it off
//! the host behaves exactly as before, including the WIP refusal.

use std::path::Path;

use moe_db::{Card, QueuePlace};

use super::{project_key, store};
use crate::host::Host;

/// Where `spawn_worker` puts a card when the slots are full.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QueueMode {
    /// The end of the queue (the default).
    #[default]
    End,
    /// The top: the next free slot is its.
    Next,
    /// Starts at once; a full house pauses the lowest-priority worker, whose card goes back to the top.
    Now,
}

impl QueueMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "end" => Some(Self::End),
            "next" => Some(Self::Next),
            "now" => Some(Self::Now),
            _ => None,
        }
    }

    pub fn place(self) -> QueuePlace {
        if self == Self::End { QueuePlace::End } else { QueuePlace::Next }
    }
}

/// Whether the project uses the queue (setting `queue:<project>` = `1`).
pub fn queue_enabled(project: &Path) -> bool {
    store::setting(&format!("queue:{}", project_key(project))).is_some_and(|v| v == "1")
}

pub fn set_queue_enabled(project: &Path, on: bool) {
    tracing::info!(project = %project.display(), on, "start queue switched");
    store::set_setting("start queue", &format!("queue:{}", project_key(project)), if on { "1" } else { "0" });
}

/// The worker a `now` may pause: a card in `building` with a session, not urgent. Gates (validating), ready, integrating and `needs_you` are never
/// touched. Lowest priority = the youngest card, the last one the queue would have started.
pub fn preempt_victim(cards: &[Card]) -> Option<i64> {
    cards.iter().filter(|c| c.lane == "building" && c.session_key.is_some() && !c.urgent && c.in_wip()).max_by_key(|c| (c.created_at, c.id)).map(|c| c.id)
}

/// What a start from the board tells the worker: the card's stored brief, or its title and spec.
pub(crate) fn start_brief(card: &Card) -> String {
    super::autopilot::last_brief(card.id).unwrap_or_else(|| format!("{}\n\n{}", card.title, card.spec))
}

/// Autopilot starts only cards with a brief: one that joins the queue gets one.
pub(crate) fn keep_brief(card: &Card) {
    if super::autopilot::last_brief(card.id).is_none() {
        store::log_card("brief", card.id, "brief", &start_brief(card));
    }
}

/// The text a resumed worker reads: the same session, the new lease epoch, no brief again.
pub fn resume_text(epoch: i64, base: &str) -> String {
    format!("Moe paused you so a more urgent card could use your slot; now it is your turn again. Continue from where you stopped: your worktree, branch and this conversation are intact. Your lease epoch is now {epoch} (the old one no longer works; use {epoch} in board_move). The base branch is {base}.")
}

impl Host {
    /// The ready queue of `project` from the cards cache: inbox cards with no open blocker, in start order.
    pub fn queue_ready(&self, project: &Path) -> Vec<i64> {
        let key = project_key(project);
        let mine: Vec<Card> = self.cards_sorted.iter().filter(|c| c.project == key && c.person.is_none()).cloned().collect();
        moe_db::queue_order(&mine).into_iter().filter(|id| self.card_meta.get(id).is_none_or(|m| m.blockers.is_empty())).collect()
    }

    /// The 1-based place of `id` in its project's ready queue.
    pub fn queue_place_of(&self, project: &Path, id: i64) -> Option<usize> {
        self.queue_ready(project).iter().position(|c| *c == id).map(|i| i + 1)
    }

    /// Writes `order` into the cache and queues the same renumbering on moe-io.
    fn queue_apply(&mut self, order: &[i64], write: impl FnOnce(&moe_db::Db) -> moe_db::Result<Vec<i64>> + Send + 'static) {
        for (i, id) in order.iter().enumerate() {
            if let Some(mut c) = self.cached_card(*id) {
                c.queue_pos = Some(i as i64);
                self.put_card_in_cache(&c);
            }
        }
        store::send("queue order", move |db| write(db).map(|_| ()));
        self.board_dirty();
    }

    /// Puts card `id` at `place` of its project's queue. Returns its place among the ready cards.
    pub fn queue_card(&mut self, project: &Path, id: i64, place: QueuePlace) -> Result<usize, String> {
        let card = self.cached_card(id).ok_or("no such card")?;
        if card.lane != "inbox" {
            return Err(format!("card {id_code} is in {}: only inbox cards queue", card.lane, id_code = crate::store::code_of(id)));
        }
        if let Some(e) = moe_db::draft_refusal(&card, "building") {
            return Err(e);
        }
        let key = project_key(project);
        let mine: Vec<Card> = self.cards_sorted.iter().filter(|c| c.project == key).cloned().collect();
        let order = moe_db::queue_placed(moe_db::queue_order(&mine), id, place);
        self.queue_apply(&order, move |db| db.queue_place(id, place));
        Ok(self.queue_place_of(project, id).unwrap_or(1))
    }

    /// `board_move`'s `queue_position`: card `id` goes to place `n` (1 starts first) of its project's ready queue. The answer says where it is.
    pub fn queue_move_to(&mut self, id: i64, n: i64) -> Result<String, String> {
        let card = self.cached_card(id).ok_or("no such card")?;
        let project = std::path::PathBuf::from(&card.project);
        if !queue_enabled(&project) {
            return Err("the start queue is off for this project (setting queue:<project>)".into());
        }
        if card.lane != "inbox" {
            return Err(format!("card {id_code} is in {}: only inbox cards have a place in line", card.lane, id_code = crate::store::code_of(id)));
        }
        let mut order = self.queue_ready(&project);
        order.retain(|c| *c != id);
        let at = (n.max(1) as usize - 1).min(order.len());
        order.insert(at, id);
        self.queue_reorder(&project, order);
        Ok(format!("card {id_code} is number {} in line", self.queue_place_of(&project, id).unwrap_or(at + 1), id_code = crate::store::code_of(id)))
    }

    /// Reorders the queue: `ids` first, in that order.
    pub fn queue_reorder(&mut self, project: &Path, ids: Vec<i64>) -> Vec<i64> {
        let key = project_key(project);
        let mine: Vec<Card> = self.cards_sorted.iter().filter(|c| c.project == key).cloned().collect();
        let order = moe_db::queue_reordered(&moe_db::queue_order(&mine), &ids);
        self.queue_apply(&order, move |db| db.queue_reorder(&key, &ids));
        self.queue_ready(project)
    }

    /// The board's menu (card #737): "Start now" spawns through the queue with the card's stored brief (or its spec); "Next" and "End" only
    /// place the card, and Autopilot starts it when a slot opens. A refusal is written in the card's log, where the orchestrator and the user read it.
    pub fn queue_start(&mut self, project: std::path::PathBuf, id: i64, mode: QueueMode) {
        let Some(card) = self.cached_card(id) else { return };
        if mode != QueueMode::Now {
            keep_brief(&card);
            if let Err(e) = self.queue_card(&project, id, mode.place()) {
                store::log_card("queue refused", id, "note", &format!("queue refused: {e}"));
            }
            return;
        }
        let reply = self.spawn_worker(super::spawn::SpawnRequest { project, card: id, brief: start_brief(&card), agent: None, model: None, from: None, free: None, queue: Some(mode), contract: crate::contract::last_of(id) });
        self.runtime
            .spawn(async move {
                if let Ok(Err(e)) = reply.await {
                    store::log_card("queue refused", id, "note", &format!("start now refused: {e}"));
                }
            })
            .detach();
    }

    /// Pauses the worker of `victim` (a `building` card): the session stays, unarchived and idle, the card goes to the top of the queue and the
    /// pause is written in the card's log. The card's worktree and branch are not touched.
    pub fn pause_worker(&mut self, victim: i64, for_card: i64) -> Result<(), String> {
        let before = self.cached_card(victim).ok_or("no such card")?;
        let skey = before.session_key.clone().filter(|_| before.lane == "building" && !before.urgent).ok_or("only a building, non-urgent worker can be paused")?;
        let Some(sid) = self.sessions.iter().find(|s| s.key == skey).map(|s| s.id) else { return Err("the worker has no session".into()) };
        let note = format!("paused for {for_card_code}: a slot was needed; this card is first in line and resumes in the same session", for_card_code = crate::store::code_of(for_card));
        let key = project_key(Path::new(&before.project));
        let top = self.cards_sorted.iter().filter(|c| c.project == key && c.lane == "inbox").filter_map(|c| c.queue_pos).min().unwrap_or(0) - 1;
        let card = before.paused(&skey, Some(&note), moe_db::now(), top).map_err(|e| e.to_string())?;
        self.cancel_turn(sid);
        self.edit(sid, crate::edit::SessionEdit::Pause);
        self.save(sid);
        self.put_card_in_cache(&card);
        let (note_w, skey_w) = (note.clone(), skey);
        store::send("pause worker card", move |db| db.pause_worker_card(victim, &skey_w, &note_w).map(|_| ()));
        let plan = self.plan_card_move(&before, &card, Some(&note));
        self.apply_move_plan(&before, &card, plan, Some(&note));
        self.board_dirty();
        tracing::info!(card = victim, for_card, "worker paused by a preemption");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: i64, lane: &str, held: bool, urgent: bool) -> Card {
        Card { id, lane: lane.into(), session_key: held.then(|| format!("s{id}")), lease_until: held.then_some(1), urgent, created_at: id, project: "/p".into(), ..Default::default() }
    }

    #[test]
    fn only_a_building_non_urgent_worker_can_be_paused_and_the_youngest_goes_first() {
        let cards = [card(1, "building", true, false), card(2, "building", true, false), card(3, "building", true, true), card(4, "validating", true, false), card(5, "ready", true, false), card(6, "needs_you", true, false), card(7, "inbox", false, false)];
        assert_eq!(preempt_victim(&cards), Some(2), "the youngest building worker that is not urgent");
        assert_eq!(preempt_victim(&cards[2..]), None, "urgent, validating, ready, needs_you and inbox are never paused");
        assert_eq!(preempt_victim(&[]), None);
        assert_eq!(preempt_victim(&[Card { lease_until: None, ..card(8, "building", true, false) }]), None, "a card the orchestrator does itself is not a worker to pause");
    }

    #[test]
    fn modes_parse_and_map_to_places() {
        assert_eq!(QueueMode::parse("end"), Some(QueueMode::End));
        assert_eq!(QueueMode::parse("now").map(QueueMode::place), Some(QueuePlace::Next));
        assert_eq!(QueueMode::parse("later"), None);
        assert_eq!(QueueMode::default().place(), QueuePlace::End);
    }
}
