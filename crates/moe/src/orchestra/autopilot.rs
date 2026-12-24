use gpui::Context;
#[cfg(test)]
use moe_db::Card;
use moe_core::notice::{Button, Color, Notification, Progress};
use crate::app::Moe;
use moe_host::agent_event::UiEffect;
use moe_host::orchestra::short;
use moe_host::orchestra::autopilot::RESTART_TOAST;

impl Moe {
    /// Runs soon, not now: callers are mid-change (`board_changed` fires inside spawn and move). The tick is the Host's (card #533): it queues
    /// one, reads, probes, integrates, spawns, builds and restarts on the actor; the window only says what the user is doing and shows what comes back.
    pub fn autopilot_soon(&mut self, cx: &mut Context<Self>) {
        self.post_window_quiet(cx);
        self.door_autopilot_soon();
    }

    /// Every minute and after each board change.
    pub fn autopilot_tick(&mut self, cx: &mut Context<Self>) {
        self.post_window_quiet(cx);
        self.door_autopilot_tick();
    }

    /// What only the window knows about being quiet, posted to the Host (it decides the restart alone).
    /// Posted only when the value changes, so a keystroke that changes nothing is not a message in the mailbox.
    pub(crate) fn post_window_quiet(&mut self, cx: &Context<Self>) {
        let typed = !self.composer.read(cx).value().trim().is_empty();
        let now = (typed, self.ui.slash_open || self.ui.chat_find_open || self.ui.board.design_pick.is_some());
        if changed(&mut self.window_quiet_sent, now) {
            self.door_window_quiet(now.0, now.1);
        }
    }

    /// The window's half of the build and the restart: toasts, notifications and the relaunch itself.
    pub(crate) fn autopilot_effect(&mut self, effect: UiEffect, cx: &mut Context<Self>) {
        match effect {
            UiEffect::AutopilotLanded { cards } => self.landed_toast(&cards),
            UiEffect::AutopilotBuildFailed { error } => {
                let title = self.i18n.t("autopilot-build-failed");
                self.notify_user(&title, &error, 0);
                self.notify("autopilot-build-failed", Notification { title, body: Some(error), color: Color::Red, progress: Progress::None, sticky: true, buttons: vec![] });
            }
            UiEffect::RestartAnnounce { n } => {
                let title = self.i18n.ta("autopilot-restart-toast", &[("n", (n as i64).into())]);
                let button = Button { label: self.i18n.t("autopilot-postpone"), action: "autopilot-postpone".into() };
                self.notify(RESTART_TOAST, Notification { title, body: None, color: Color::Accent, progress: Progress::Indeterminate, sticky: true, buttons: vec![button] });
            }
            UiEffect::AutopilotDiskLow { free, min, freed } => {
                let (gb, freed_gb) = ((free >> 30) as i64, format!("{:.1}", freed as f64 / (1u64 << 30) as f64));
                let key = if freed > 0 { "autopilot-disk-low-body-freed" } else { "autopilot-disk-low-body" };
                let body = self.i18n.ta(key, &[("gb", gb.into()), ("need", ((min >> 30) as i64).into()), ("freed", freed_gb.into())]);
                let title = self.i18n.t("autopilot-disk-low");
                self.notify_user(&title, &body, 0);
                self.notify("autopilot-disk-low", Notification { title, body: Some(body), color: Color::Amber, progress: Progress::None, sticky: true, buttons: vec![] });
            }
            UiEffect::AutopilotDiskBack => self.toasts.dismiss(crate::toast::APP, "autopilot-disk-low"),
            UiEffect::RestartCancelled => self.toasts.dismiss(crate::toast::APP, RESTART_TOAST),
            // `restart` saves once (card #335).
            UiEffect::Restart => cx.defer(crate::restart),
            _ => {}
        }
        cx.notify();
    }

    /// "N changes landed": a macOS notification and a toast listing what is now there to try.
    fn landed_toast(&mut self, landed: &[(i64, String, bool)]) {
        if landed.is_empty() {
            return;
        }
        let title = self.i18n.ta("autopilot-landed", &[("n", (landed.len() as i64).into())]);
        let list = landed.iter().map(|(id, t, _)| format!("{} {t}", self.door_card_code(*id))).collect::<Vec<_>>().join("\n");
        tracing::info!(n = landed.len(), "autopilot: a batch landed");
        self.notify_user(&title, &short(&list, 300), landed[0].0);
        self.notify("autopilot-landed", Notification { title, body: Some(list), color: Color::Green, progress: Progress::None, sticky: false, buttons: vec![] });
    }

    pub(crate) fn autopilot_postpone(&mut self, cx: &mut Context<Self>) {
        self.door_autopilot_postpone();
        self.toasts.dismiss(crate::toast::APP, RESTART_TOAST);
        cx.notify();
    }

    /// A macOS notification (and a log line) for something that needs the person.
    fn notify_user(&self, title: &str, body: &str, card: i64) {
        if self.notifications {
            crate::notify::post(&crate::notify::Note { title: title.into(), body: body.into(), target: crate::notify::Target::Card(card) });
        }
    }
}
/// Records `now` as sent and says whether it differs from what was sent before (the first one always does).
fn changed(sent: &mut Option<(bool, bool)>, now: (bool, bool)) -> bool {
    sent.replace(now) != Some(now)
}

#[cfg(test)]
mod quiet_tests {
    use super::changed;

    #[test]
    fn the_windows_quiet_is_posted_only_when_it_changes() {
        let mut sent = None;
        assert!(changed(&mut sent, (false, false)), "the first value is always posted");
        assert!(!changed(&mut sent, (false, false)), "a keystroke that changes nothing posts nothing");
        assert!(changed(&mut sent, (true, false)), "typing posts");
        assert!(!changed(&mut sent, (true, false)));
        assert!(changed(&mut sent, (true, true)), "a popup opening posts");
        assert!(changed(&mut sent, (false, false)), "going back posts");
    }
}

#[cfg(test)]
mod tests {
    #[allow(clippy::wildcard_imports)]
    use moe_host::orchestra::autopilot::*;
    use super::*;
    use std::path::PathBuf;
    use std::time::Instant;
    use moe_host::orchestra::state::ProjectProbe;
    use std::collections::{HashMap, HashSet};
    use std::time::Duration;
    use moe_host::orchestra::state::{Autopilot, PROBE_MAX_AGE};
    use std::cell::Cell;

    /// A store that only counts the queries a tick makes.
    struct Fake {
        cards: Vec<Card>,
        reads: Cell<usize>,
    }

    impl TickSource for Fake {
        fn cards(&self) -> moe_db::Result<Vec<Card>> {
            self.reads.set(self.reads.get() + 1);
            Ok(self.cards.clone())
        }
        fn revs(&self, _: &[i64]) -> moe_db::Result<HashMap<(i64, String), String>> {
            self.reads.set(self.reads.get() + 1);
            Ok(HashMap::new())
        }
        fn open_blockers(&self, ids: &[i64]) -> moe_db::Result<HashMap<i64, Vec<(i64, String)>>> {
            self.reads.set(self.reads.get() + 1);
            Ok(ids.iter().map(|id| (*id, vec![(0, "building".to_string())])).collect())
        }
        fn events_of_kind(&self, ids: &[i64], kind: &str, _: Option<&str>) -> moe_db::Result<HashMap<i64, Vec<moe_db::CardEvent>>> {
            self.reads.set(self.reads.get() + 1);
            Ok(ids.iter().map(|id| (*id, vec![moe_db::CardEvent { id: *id, card_id: *id, at: 0, kind: kind.into(), text: format!("t{id}") }])).collect())
        }
        fn stopped(&self, ids: &[i64]) -> moe_db::Result<HashSet<i64>> {
            self.reads.set(self.reads.get() + 1);
            Ok(ids.iter().copied().collect())
        }
    }

    fn board(n: i64) -> Vec<Card> {
        (1..=n).map(|id| Card { id, project: "/p".into(), lane: ["inbox", "ready", "building", "done"][(id % 4) as usize].into(), ..Default::default() }).collect()
    }

    /// The reads of a tick do not grow with the board: 6 queries for 4 cards and for 4000.
    #[test]
    fn a_tick_reads_a_constant_number_of_times_whatever_the_card_count() {
        let counts: Vec<usize> = [4, 40, 4000]
            .into_iter()
            .map(|n| {
                let fake = Fake { cards: board(n), reads: Cell::new(0) };
                let reads = load_tick(&fake).unwrap();
                assert_eq!(reads.cards.len(), n as usize);
                assert!(!reads.briefs.is_empty() && !reads.proposed.is_empty() && !reads.blockers.is_empty() && !reads.stopped.is_empty());
                fake.reads.get()
            })
            .collect();
        assert_eq!(counts, [6, 6, 6], "one read per kind of data, not per card");
    }

    #[test]
    fn wip_counts_workers_in_building_and_needs_you_only() {
        let c = |lane: &str, key: Option<&str>| Card { lane: lane.into(), session_key: key.map(Into::into), lease_until: key.map(|_| 1), ..Default::default() };
        assert_eq!(wip_of(&[c("building", Some("k")), c("needs_you", Some("k")), c("validating", Some("k")), c("building", None), c("inbox", None)]), 2);
        assert_eq!(wip_of(&[Card { lease_until: None, ..c("building", Some("k")) }]), 0, "a card the orchestrator does itself has no lease and no worker");
    }

    /// MCP tools reuse a tick's readings only while they are recent, and only when the tick really read them.
    #[test]
    fn recent_readings_are_reused_only_when_fresh_and_read() {
        let mut a = Autopilot::default();
        let p = PathBuf::from("/p");
        a.probes.insert(p.clone(), ProjectProbe { checked: true, head: "develop".into(), ..ProjectProbe::default() });
        assert_eq!(a.recent_head(&p), None, "no tick has finished");
        a.probed_at = Some(Instant::now());
        assert_eq!(a.recent_head(&p).as_deref(), Some("develop"));
        a.probes.insert(p.clone(), ProjectProbe::default());
        assert_eq!(a.recent_head(&p), None, "git was not read at that tick");
        assert_eq!(a.recent_data_free(), None);
        a.data_free = Some((Some(5 << 30), Instant::now()));
        assert_eq!(a.recent_data_free(), Some(5 << 30));
        a.data_free = Some((Some(5 << 30), Instant::now().checked_sub(PROBE_MAX_AGE * 2).unwrap()));
        assert_eq!(a.recent_data_free(), None, "stale: read again");
    }

    fn cand(id: i64, urgent: bool, at: i64) -> Candidate {
        Candidate { id, urgent, created_at: at, blocked: false, held: false, pos: None }
    }

    #[test]
    fn the_picker_takes_urgent_first_then_the_oldest() {
        assert_eq!(next_card(&[cand(1, false, 20), cand(2, false, 10), cand(3, true, 30)]), Some(3));
        assert_eq!(next_card(&[cand(1, false, 20), cand(2, false, 10)]), Some(2));
        assert_eq!(next_card(&[cand(5, false, 10), cand(4, false, 10)]), Some(4), "ties by id");
        assert_eq!(next_card(&[]), None);
    }

    #[test]
    fn the_picker_skips_blocked_and_held_cards() {
        let blocked = Candidate { blocked: true, ..cand(1, true, 1) };
        let held = Candidate { held: true, ..cand(2, true, 2) };
        assert_eq!(next_card(&[blocked.clone(), held.clone(), cand(3, false, 3)]), Some(3));
        assert_eq!(next_card(&[blocked, held]), None);
    }

    #[test]
    fn the_restart_waits_for_a_quiet_moment() {
        let quiet = Quiet { idle: Duration::from_secs(121), typed_text: false, popup_open: false, youngest_agent: Some(Duration::from_secs(300)), integrating: false, validating: false };
        assert_eq!(restart_guard(&quiet), Ok(()));
        assert_eq!(restart_guard(&Quiet { youngest_agent: None, ..quiet }), Ok(()));
        assert_eq!(restart_guard(&Quiet { idle: Duration::from_secs(119), ..quiet }), Err(NotYet::Active));
        assert_eq!(restart_guard(&Quiet { typed_text: true, ..quiet }), Err(NotYet::TypedText));
        assert_eq!(restart_guard(&Quiet { popup_open: true, ..quiet }), Err(NotYet::Popup));
        assert_eq!(restart_guard(&Quiet { youngest_agent: Some(Duration::from_secs(60)), ..quiet }), Err(NotYet::FreshAgent));
        assert_eq!(restart_guard(&Quiet { integrating: true, ..quiet }), Err(NotYet::Integrating), "an integrate's gates must not be killed");
        assert_eq!(restart_guard(&Quiet { validating: true, ..quiet }), Err(NotYet::Validating), "a card's gates or reviewer are running");
    }

    #[test]
    fn the_setting_defaults_to_on_only_with_an_orchestrator() {
        assert!(setting_value(None, true));
        assert!(!setting_value(None, false));
        assert!(!setting_value(Some("0"), true), "an explicit off wins");
        assert!(setting_value(Some("1"), false), "an explicit on wins");
        assert!(!setting_value(Some(""), false));
    }

    #[test]
    fn a_session_key_tells_its_age() {
        let fresh = moe_host::store::new_key();
        assert!(age_from_key(&fresh).unwrap() < Duration::from_secs(5));
        assert_eq!(age_from_key("not hex"), None);
    }

    #[test]
    fn integrate_waits_for_a_clean_checkout_on_the_base_branch() {
        assert_eq!(checkout_blocker("develop", Some("develop"), false), None);
        assert_eq!(checkout_blocker("main", None, false), None, "no base set: the integrate tool decides");
        assert!(checkout_blocker("feature", Some("develop"), false).is_some());
        assert!(checkout_blocker("develop", Some("develop"), true).is_some());
    }

    #[test]
    fn a_failed_spawn_is_not_retried_until_the_card_leaves_the_inbox() {
        let mut failed: HashSet<i64> = [7, 8].into();
        forget_moved(&mut failed, [7, 9].into_iter());
        assert_eq!(failed, [7].into(), "8 left the inbox");
        let held = Candidate { held: failed.contains(&7), ..cand(7, true, 1) };
        assert_eq!(next_card(&[held, cand(9, false, 2)]), Some(9));
    }

    #[test]
    fn only_integratable_ready_cards_hold_things_back() {
        let card = |id, lane: &str, branch: Option<&str>| Card { id, lane: lane.into(), branch: branch.map(Into::into), ..Card::default() };
        let cards = [card(1, "ready", Some("b")), card(2, "ready", None), card(3, "building", Some("b"))];
        assert!(ready_waiting(&cards, |_| false));
        assert!(!ready_waiting(&cards, |id| id == 1), "blocked by an open dependency");
        assert!(!ready_waiting(&cards[1..], |_| false), "no branch, nothing to merge");
    }

    #[test]
    fn a_restart_applies_only_what_the_build_contained() {
        let mut landed = vec![1, 2, 3];
        drain_built(&mut landed, 2);
        assert_eq!(landed, vec![3], "the card that landed during the announce waits for the next build");
        drain_built(&mut landed, 9);
        assert_eq!(landed, Vec::<i32>::new());
    }

    #[test]
    fn a_build_is_stale_when_a_card_landed_during_it() {
        assert!(build_covers(2, 2));
        assert!(!build_covers(3, 2));
    }

    #[test]
    fn low_disk_is_under_the_configured_minimum() {
        let min = FREE_MARGIN_BYTES + WORKER_COST_BYTES;
        assert!(!disk_ok(min - 1, min));
        assert!(disk_ok(min, min));
        let d = moe_tmp::TempPath::new("moe-minfree", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        assert_eq!(min_free_bytes(&d), min, "default: the worker cost plus 2 GB");
        std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 9\n").unwrap();
        assert_eq!(min_free_bytes(&d), 9 << 30);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_default_worker_cost_is_what_clones_really_wrote() {
        let d = moe_tmp::TempPath::new("moe-realcost", "");
        let _ = std::fs::remove_dir_all(&d);
        let (project, wts) = (d.join("proj"), d.join("wts"));
        std::fs::create_dir_all(project.join("target/debug")).unwrap();
        assert_eq!(measured_worker_cost(&project, &wts), None, "no worker target: the cold 4 GB stays");
        std::fs::create_dir_all(wts.join("card-1/target/debug")).unwrap();
        std::fs::write(wts.join("card-1/target/debug/x"), vec![0u8; 4096]).unwrap();
        assert_eq!(measured_worker_cost(&project, &wts), Some(1 << 30), "never below 1 GB");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn integrate_waits_for_room_and_for_growth_after_enospc() {
        let (min, gb) = (5 << 30, 1u64 << 30);
        assert!(integrate_waits(Some(4 * gb), min, None), "below the minimum");
        assert!(!integrate_waits(Some(6 * gb), min, None));
        assert!(integrate_waits(Some(6 * gb), min, Some(6 * gb)), "above the minimum but ENOSPC at the same free space: no loop");
        assert!(!integrate_waits(Some(7 * gb), min, Some(6 * gb)), "space grew: retry");
        assert!(!integrate_waits(None, min, Some(6 * gb)), "unreadable free space never blocks");
    }

    #[test]
    fn the_snapshot_decides_the_checkout_blocker_like_the_inputs_do() {
        let probe = |head: &str, base: Option<&str>, dirty| ProjectProbe { head: head.into(), base: base.map(Into::into), dirty, ..ProjectProbe::default() };
        assert_eq!(probe("develop", Some("develop"), false).blocker(), None);
        assert_eq!(probe("feature", Some("develop"), false).blocker(), checkout_blocker("feature", Some("develop"), false));
        assert!(probe("develop", Some("develop"), true).blocker().is_some());
        assert_eq!(probe("", None, false).blocker(), None, "no base set: the integrate tool decides");
    }

    #[test]
    fn a_missing_or_unchecked_probe_still_counts_as_pending() {
        assert!(ProjectProbe::clean_or_unknown(None), "no tick yet");
        let unchecked = ProjectProbe { base: Some("develop".into()), ..ProjectProbe::default() };
        assert!(unchecked.blocker().is_some() && ProjectProbe::clean_or_unknown(Some(&unchecked)), "taken with no ready card");
        let dirty = ProjectProbe { checked: true, head: "develop".into(), base: Some("develop".into()), dirty: true, ..ProjectProbe::default() };
        assert!(!ProjectProbe::clean_or_unknown(Some(&dirty)), "a checked dirty checkout is a real blocker");
        let clean = ProjectProbe { dirty: false, ..dirty };
        assert!(ProjectProbe::clean_or_unknown(Some(&clean)));
    }

    #[test]
    fn a_project_without_ready_cards_costs_no_git() {
        let dir = std::env::temp_dir().join("moe-no-such-project-243");
        let probe = ProjectProbe::gather(&ProbeRequest { project: dir, base: Some("develop".into()), has_ready: false });
        assert!(!probe.checked && probe.head.is_empty() && !probe.dirty);
    }

    #[test]
    fn an_unreadable_checkout_with_a_ready_card_blocks_the_integrate() {
        let dir = std::env::temp_dir().join("moe-no-such-project-243");
        let probe = ProjectProbe::gather(&ProbeRequest { project: dir, base: Some("develop".into()), has_ready: true });
        assert!(probe.blocker().is_some());
    }

    #[test]
    fn the_moe_project_is_the_one_with_crates_moe_and_bundle_sh() {
        let d = moe_tmp::TempPath::new("moe-selfupdate", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("crates/moe")).unwrap();
        assert!(!is_moe_project(&d));
        std::fs::write(d.join("bundle.sh"), "").unwrap();
        assert!(is_moe_project(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}
