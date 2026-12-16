use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use moe_core::Img;

use moe_host::orchestra::{base_branch, effective_pick, project_pick, wip_limit};

use super::*;

/// A session's digest as the inspector holds it.
#[derive(Default)]
pub struct DigestEntry {
    /// The digest and the items revision (`Moe::items_rev`) it answers.
    have: Option<((bool, u64), std::rc::Rc<moe_proto::SessionDigest>)>,
    /// The folder the paths of `have` are relative to (the host path gets paths already cut by the host).
    cwd: PathBuf,
    /// The request in flight and the revision it was sent for.
    asked: Option<(moe_proto::RequestId, (bool, u64))>,
}

/// What the task manager needs of a card to offer cleaning up its worktree.
pub struct CardBrief {
    pub project: PathBuf,
    pub branch: String,
    pub done: bool,
}

impl Moe {
    /// A card's project, branch and whether it is done, from the cards cache (a borrow of the cache, no copy of the card).
    pub fn card_brief(&self, id: i64) -> Option<CardBrief> {
        self.door_card_brief(id)
    }

    /// A card's lane and the flags its badge shows: (lane, sent back, in review, being integrated).
    pub fn card_badge_state(&self, id: i64) -> Option<(String, bool, bool, bool)> {
        self.door_card_badge_state(id)
    }

    /// The persona name of the worker on `card_id`, if it has one.
    pub fn persona_name(&self, card_id: i64) -> Option<String> {
        self.door_persona_name(card_id)
    }

    /// The projects the sidebar lists, from the mirror (a borrow, replaced only when the list changes).
    pub fn projects(&self) -> &[PathBuf] {
        &self.mirror.projects
    }

    /// The git worktrees of `project`.
    pub fn worktrees_of(&self, project: &std::path::Path) -> Vec<moe_host::projects::Worktree> {
        self.door_worktrees_of(project)
    }

    /// The keep-awake guard: `Some(sessions holding it)` while one is held.
    pub fn keep_awake_hold(&self) -> Option<usize> {
        self.door_keep_awake_hold()
    }

    /// Sets the project list the way a test needs it, mirror included.
    #[cfg(test)]
    pub fn set_projects_for_test(&mut self, projects: Vec<PathBuf>) {
        self.door_set_projects(projects);
        self.sync_mirror();
    }

    /// Cached GPU texture source for a chat image (the `Ui` keeps it, card #657).
    pub fn texture(&mut self, img: &Img) -> Arc<gpui::Image> {
        self.ui.texture(img)
    }

    /// Drops the caches of sessions that are gone or were cleared; textures keep only images some session still shows.
    pub fn forget_session_caches(&mut self, ids: &HashSet<u64>) {
        self.ui.forget_session_caches(ids);
        self.digest_cache.get_mut().retain(|sid, _| !ids.contains(sid));
        self.rows_cache.get_mut().retain(|sid, _| !ids.contains(sid));
    }

    /// Keeps the `Ui`'s card titles (what `#123` links against) in step with the board's cards, copying only when the cards changed.
    pub fn sync_card_titles(&mut self) {
        let cards = self.door_cards_by_id();
        if self.card_titles_src.as_ref().is_some_and(|c| Arc::ptr_eq(c, &cards)) {
            return;
        }
        self.ui.card_titles = cards.iter().map(|(id, c)| (*id, c.title.clone())).collect();
        self.card_titles_src = Some(cards);
    }

    /// Coalesces rapid streaming updates to at most one UI repaint per 16 ms frame (60 fps).
    pub fn schedule_notify(&mut self) {
        if self.notify_scheduled {
            return;
        }
        self.notify_scheduled = true;
        self.door_frame_after(Duration::from_millis(16));
    }
}

impl Moe {
    /// Settings live in SQLite, so they're read once per board change (or every 3 s, for the global picks the
    /// settings window sets) instead of on every frame.
    pub fn board_prefs(&self, project: &std::path::Path) -> moe_host::host::BoardPrefs {
        if let Some((v, at, p)) = self.board_prefs_cache.borrow().get(project)
            && *v == self.board_version
            && at.elapsed() < std::time::Duration::from_secs(3)
        {
            return p.clone();
        }
        // A project that picked its own agent doesn't inherit the global model.
        let model = |agent: &str, model: &str| if project_pick(project, agent).is_some() { project_pick(project, model) } else { effective_pick(project, model) };
        let p = moe_host::host::BoardPrefs {
            wip_max: wip_limit(project),
            orch_agent: effective_pick(project, "orch_agent"),
            orch_model: model("orch_agent", "orch_model"),
            worker_agent: effective_pick(project, "worker_agent"),
            worker_model: model("worker_agent", "worker_model"),
            reviewer_agent: project_pick(project, "reviewer_agent"),
            reviewer_model: project_pick(project, "reviewer_model"),
            base: base_branch(project),
        };
        self.board_prefs_cache.borrow_mut().insert(project.to_path_buf(), (self.board_version, Instant::now(), p.clone()));
        p
    }

    /// Refreshes the settings cache from the database on the moe-io-read thread (never blocks the UI). Runs on
    /// every board change and every `SETTING_TTL`; one at a time.
    pub(crate) fn refresh_settings(&mut self) {
        self.door_refresh_settings();
    }

    /// The project's cards from the in-memory cache (refreshed on every card change), in the board's order.
    /// Every cached card, urgent first, then oldest first (the order `Db::cards` returns).
    pub fn cards_in_order(&self) -> Arc<Vec<moe_db::Card>> {
        self.door_cards_sorted()
    }

    #[cfg(test)]
    pub fn project_cards(&self, project: &std::path::Path) -> Vec<moe_db::Card> {
        self.door_project_cards(project)
    }

    /// The chat's rows (`view::chat::transcript_rows`) of a session, walked again only when its items change.
    pub fn chat_rows(&self, s: &dyn moe_proto::SessionRead) -> std::rc::Rc<Vec<(usize, usize)>> {
        let rev = self.items_rev(s);
        if let Some((r, rows)) = self.rows_cache.borrow().get(&s.id())
            && *r == rev
        {
            return rows.clone();
        }
        let win = self.items_of(s);
        let mut rows = crate::view::rows_in(win);
        // A window that starts mid-transcript can open with the tail of a run (tools, an answer) whose head is older: drawn alone it would
        // be a wrong row that changes when the older page lands. It stays out until the head is here.
        if win.has_older() && rows.first().is_some_and(|&(a, _)| matches!(win.get(a), Some(moe_core::Item::Tool(_) | moe_core::Item::Agent { .. }))) {
            rows.remove(0);
        }
        let rows = std::rc::Rc::new(rows);
        self.rows_cache.borrow_mut().insert(s.id(), (rev, rows.clone()));
        rows
    }

    /// The analysis of the current band, rebuilt only when its payload is a different one.
    #[cfg(test)]
    pub fn band_info(&self, tree: &Arc<serde_json::Value>) -> std::rc::Rc<moe_ui::bands::BandInfo> {
        self.ui.band_info(tree)
    }

    /// What the inspector derives from the whole transcript: its subagent calls and the files its diffs touched.
    ///
    /// With the host path on, the host computes it over every item (`GetSessionDigest`), so a long session shows the same as before even
    /// though the mirror holds one page; the request goes out when the session's revision changed and none is in flight, and until the
    /// answer lands the previous digest stays (empty the first time). Without it, it is derived here from the session's own transcript.
    pub fn digest(&self, s: &dyn moe_proto::SessionRead) -> std::rc::Rc<moe_proto::SessionDigest> {
        use moe_proto::client::Client;
        let rev = self.items_rev(s);
        let sid = s.id();
        if !rev.0 && self.session_client.is_none() {
            if let Some(e) = self.digest_cache.borrow().get(&sid)
                && let Some((r, d)) = &e.have
                && *r == rev
                && e.cwd == s.cwd()
            {
                return d.clone();
            }
            let d = std::rc::Rc::new(moe_host::search::digest_of_transcript(s.transcript(), s.cwd()));
            let mut cache = self.digest_cache.borrow_mut();
            let e = cache.entry(sid).or_default();
            e.have = Some((rev, d.clone()));
            e.cwd = s.cwd().to_path_buf();
            return d;
        }
        let mut client = self.digest_client.borrow_mut();
        let t = client.get_or_insert_with(|| self.hub.connect());
        let mut cache = self.digest_cache.borrow_mut();
        for env in t.poll() {
            if let moe_proto::Event::Reply { id, reply } = env.event {
                for e in cache.values_mut() {
                    if let Some((asked, r)) = e.asked
                        && asked == id
                    {
                        e.asked = None;
                        match reply.clone().into_response::<moe_proto::SessionDigest>() {
                            Ok(d) => e.have = Some((r, std::rc::Rc::new(d))),
                            Err(err) => tracing::error!(error = %err, "session digest did not decode"),
                        }
                    }
                }
            }
        }
        let e = cache.entry(sid).or_default();
        if e.asked.is_none() && e.have.as_ref().is_none_or(|(r, _)| *r != rev) {
            let id = t.send(moe_proto::Command::GetSessionDigest { session_id: s.key().to_string() });
            e.asked = Some((id, rev));
        }
        e.have.as_ref().map_or_else(|| std::rc::Rc::new(moe_proto::SessionDigest { total: 0, agent_tools: vec![], review_files: vec![] }), |(_, d)| d.clone())
    }
}

#[cfg(test)]
mod tests {
    use moe_host::search::review_files;

    #[test]
    fn review_totals_follow_the_transcript() {
        let mut t = moe_core::Transcript::default();
        assert_eq!(review_files(&t, std::path::Path::new("/w")), vec![]);
        let k0 = t.items.rev();
        t.apply(&serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": "1", "title": "x", "kind": "edit", "status": "completed", "content": [{"type": "diff", "path": "/w/a.rs", "oldText": "1", "newText": "2"}]}}));
        assert_ne!(t.items.rev(), k0);
        assert_eq!(review_files(&t, std::path::Path::new("/w")), vec![("a.rs".to_string(), 1, 1)]);
    }
}

/// The card state a worker or reviewer session row shows in the sidebar: the kinds live in `moe_ui::card_badge`; this ties them to the Host's `sent_back`.
#[cfg(test)]
mod card_badge_tests {
    use moe_host::host::sent_back;

    fn ev(kind: &str, text: &str) -> moe_db::CardEvent {
        moe_db::CardEvent { id: 0, card_id: 1, at: 0, kind: kind.into(), text: text.into() }
    }

    #[test]
    fn sent_back_reads_the_last_move() {
        let back = [ev("move", "building → validating"), ev("gate", "FAIL x"), ev("move", "validating → building: gates failed")];
        assert!(sent_back(&back, None));
        assert!(sent_back(&[ev("move", "ready → building: integration failed")], None));
        // A reviewer's free-text rejection counts too: the log has the move, not the words.
        assert!(sent_back(&[ev("move", "validating → building: tests miss a case")], None));
        let again = [ev("move", "validating → building: x"), ev("move", "needs_you → building")];
        assert!(!sent_back(&again, Some("gates failed: old")));
        assert!(!sent_back(&[ev("lease", "leased")], None));
        // No move logged: fall back to the note text.
        assert!(sent_back(&[], Some("gates failed:\nx")));
        assert!(!sent_back(&[], Some("started")));
    }
}
