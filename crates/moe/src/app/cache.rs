use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::Context;
use moe_core::Img;

use moe_host::orchestra::{base_branch, effective_pick, project_pick, wip_limit};

use super::*;

/// What the task manager needs of a card to offer cleaning up its worktree.
pub struct CardBrief {
    pub project: PathBuf,
    pub branch: String,
    pub done: bool,
}

impl Moe {
    /// A card's project, branch and whether it is done, from the cards cache (a borrow of the cache, no copy of the card).
    pub fn card_brief(&self, id: i64) -> Option<CardBrief> {
        let c = self.host.cards_by_id.get(&id)?;
        Some(CardBrief { project: PathBuf::from(&c.project), branch: c.branch.clone().unwrap_or_default(), done: c.lane == "done" })
    }

    /// The title of a card, from the cards cache.
    pub fn card_title(&self, id: i64) -> Option<&str> {
        self.host.cards_by_id.get(&id).map(|c| c.title.as_str())
    }

    /// A card's lane and the flags its badge shows: (lane, sent back, in review, being integrated).
    pub fn card_badge_state(&self, id: i64) -> Option<(&str, bool, bool, bool)> {
        let c = self.host.cards_by_id.get(&id)?;
        let (back, reviewing) = self.host.card_flags.get(&id).copied().unwrap_or_default();
        Some((c.lane.as_str(), back, reviewing, self.host.integrating == Some(id)))
    }

    /// The persona name of the worker on `card_id`, if it has one.
    pub fn persona_name(&self, card_id: i64) -> Option<&str> {
        self.host.personas_by_card.get(&card_id).map(|p| p.name.as_str())
    }

    /// The projects the sidebar lists, from the mirror (a borrow, replaced only when the list changes).
    pub fn projects(&self) -> &[PathBuf] {
        &self.mirror.projects
    }

    /// The git worktrees of `project`.
    pub fn worktrees_of(&self, project: &std::path::Path) -> &[moe_host::projects::Worktree] {
        self.host.worktrees.get(project).map_or(&[], Vec::as_slice)
    }

    /// The keep-awake guard: `Some(sessions holding it)` while one is held.
    pub fn keep_awake_hold(&self) -> Option<usize> {
        self.host.keep_awake.is_some().then_some(self.host.keep_awake_count)
    }

    /// Sets the project list the way a test needs it, mirror included.
    #[cfg(test)]
    pub fn set_projects_for_test(&mut self, projects: Vec<PathBuf>) {
        self.host.projects = projects;
        self.sync_mirror();
    }

    pub fn texture_cached(&self, img: &Img) -> Option<Arc<gpui::Image>> {
        self.textures.get(&(Arc::as_ptr(&img.bytes).cast::<u8>() as usize)).map(|(_, t)| t.clone())
    }

    /// Cached GPU texture source for a chat image.
    pub fn texture(&mut self, img: &Img) -> Arc<gpui::Image> {
        let key = Arc::as_ptr(&img.bytes).cast::<u8>() as usize;
        self.textures
            .entry(key)
            .or_insert_with(|| {
                let fmt = gpui::ImageFormat::from_mime_type(&img.mime).unwrap_or(gpui::ImageFormat::Png);
                (img.bytes.clone(), Arc::new(gpui::Image::from_bytes(fmt, img.bytes.to_vec())))
            })
            .1
            .clone()
    }

    /// Drops the caches of sessions that are gone or were cleared; textures keep only images some session still shows.
    pub fn forget_session_caches(&mut self, ids: &HashSet<u64>) {
        self.segments_cache.retain(|(sid, _), _| !ids.contains(sid));
        self.review_cache.get_mut().retain(|sid, _| !ids.contains(sid));
        self.agent_tools_cache.get_mut().retain(|sid, _| !ids.contains(sid));
        self.rows_cache.get_mut().retain(|sid, _| !ids.contains(sid));
        evict_dead(&mut self.textures);
    }

    pub fn has_cached_segments(&self, sid: u64, idx: usize, len: usize) -> bool {
        self.segments_cache.get(&(sid, idx)).is_some_and(|(l, _)| *l == len)
    }

    pub fn get_cached_segments(&self, sid: u64, idx: usize) -> Option<Arc<Vec<moe_core::Segment>>> {
        self.segments_cache.get(&(sid, idx)).map(|(_, s)| s.clone())
    }

    /// Cached `moe_core::segments(text)` per `(session_id, item_idx)`, invalidated only when `text.len()` changes.
    pub fn cached_segments(&mut self, sid: u64, idx: usize, text: &str) -> Arc<Vec<moe_core::Segment>> {
        if let Some((len, segs)) = self.segments_cache.get(&(sid, idx))
            && *len == text.len()
        {
            return segs.clone();
        }
        let segs = Arc::new(moe_core::segments(text));
        self.segments_cache.insert((sid, idx), (text.len(), segs.clone()));
        segs
    }

    /// Coalesces rapid streaming updates to at most one UI repaint per 16 ms frame (60 fps).
    pub fn schedule_notify(&mut self) {
        if self.notify_scheduled {
            return;
        }
        self.notify_scheduled = true;
        self.host.frame_after(Duration::from_millis(16));
    }

    /// Refresh elapsed times and expire stale background activity.
    pub(super) fn ensure_ticking(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let more = this
                    .update(cx, |this, cx| {
                        let mut more = false;
                        for s in &mut this.host.sessions {
                            // A wake whose closing result never came: 10 min of silence ends it, so the
                            // tick and the idle-agent TTL don't wait on it forever.
                            if s.t.awake.is_some() && s.last_activity.elapsed().is_ok_and(|d| d > Duration::from_secs(600)) {
                                tracing::warn!(sid = s.id, "agent awake with no output for 10 min; treating its work as ended");
                                s.t.awake = None;
                            }
                            more |= s.working();
                        }
                        cx.notify();
                        if !more {
                            this.ticking = false;
                        }
                        more
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
        })
        .detach();
    }
}

/// What a cached review was derived from: the transcript's revision (card #481: every change to the items bumps it, tools
/// that grow in place included) and the folder the paths are relative to.
pub type ReviewKey = (u64, std::path::PathBuf);

/// Per-file (path, added, removed) over every diff of the session, paths relative to `cwd`.
pub fn review_files(t: &moe_core::Transcript, cwd: &std::path::Path) -> Vec<(String, usize, usize)> {
    let prefix = format!("{}/", cwd.display());
    let mut files: Vec<(String, usize, usize)> = vec![];
    for d in t.tools().flat_map(|t| &t.diffs) {
        let (r, a) = d.stats();
        let path = d.path.replace(&prefix, "");
        match files.iter_mut().find(|f| f.0 == path) {
            Some(f) => {
                f.1 += a;
                f.2 += r;
            }
            None => files.push((path, a, r)),
        }
    }
    files
}


impl Moe {
    /// Settings live in SQLite, so they're read once per board change (or every 3 s, for the global picks the
    /// settings window sets) instead of on every frame.
    pub fn board_prefs(&self, project: &std::path::Path) -> moe_host::host::BoardPrefs {
        if let Some((v, t, p)) = self.host.board_prefs.borrow().get(project)
            && *v == self.board_version
            && t.elapsed() < Duration::from_secs(3)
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
        self.host.board_prefs.borrow_mut().insert(project.to_path_buf(), (self.board_version, Instant::now(), p.clone()));
        p
    }

    /// Refreshes the settings cache from the database on the moe-io-read thread (never blocks the UI). Runs on
    /// every board change and every `SETTING_TTL`; one at a time.
    pub(crate) fn refresh_settings(&mut self) {
        if self.host.settings_inflight {
            return;
        }
        self.host.settings_inflight = true;
        self.host.settings_refreshed = Instant::now();
        let started = moe_host::store::settings_generation();
        self.host.load_settings_bg(started);
    }

    /// The project's cards from the in-memory cache (refreshed on every card change), in the board's order.
    /// Every cached card, urgent first, then oldest first (the order `Db::cards` returns).
    pub fn cards_in_order(&self) -> Arc<Vec<moe_db::Card>> {
        self.host.cards_sorted.clone()
    }

    pub fn project_cards(&self, project: &std::path::Path) -> Vec<moe_db::Card> {
        self.host.project_cards(project)
    }

    pub fn review(&self, s: &dyn moe_proto::SessionRead) -> std::rc::Rc<Vec<(String, usize, usize)>> {
        let rev = s.transcript().items.rev();
        if let Some(((r, cwd), f)) = self.review_cache.borrow().get(&s.id())
            && *r == rev
            && cwd == s.cwd()
        {
            return f.clone();
        }
        let f = std::rc::Rc::new(review_files(s.transcript(), s.cwd()));
        self.review_cache.borrow_mut().insert(s.id(), ((rev, s.cwd().to_path_buf()), f.clone()));
        f
    }

    /// The chat's rows (`view::chat::transcript_rows`) of a session, walked again only when its items change.
    pub fn chat_rows(&self, s: &dyn moe_proto::SessionRead) -> std::rc::Rc<Vec<(usize, usize)>> {
        let rev = s.transcript().items.rev();
        if let Some((r, rows)) = self.rows_cache.borrow().get(&s.id())
            && *r == rev
        {
            return rows.clone();
        }
        let rows = std::rc::Rc::new(crate::view::transcript_rows(&s.transcript().items));
        self.rows_cache.borrow_mut().insert(s.id(), (rev, rows.clone()));
        rows
    }

    /// The analysis of the current band, rebuilt only when its payload is a different one.
    pub fn band_info(&self, tree: &Arc<serde_json::Value>) -> std::rc::Rc<crate::view::BandInfo> {
        if let Some(info) = self.band_cache.borrow().as_ref()
            && Arc::ptr_eq(info.payload(), tree)
        {
            return info.clone();
        }
        let info = std::rc::Rc::new(crate::view::BandInfo::new(tree.clone()));
        *self.band_cache.borrow_mut() = Some(info.clone());
        info
    }

    /// Positions of the session's subagent (`Agent: …`) tool calls in its items, derived again only when the items change.
    pub fn agent_tools(&self, s: &dyn moe_proto::SessionRead) -> std::rc::Rc<Vec<usize>> {
        let t = s.transcript();
        let rev = t.items.rev();
        if let Some((r, ix)) = self.agent_tools_cache.borrow().get(&s.id())
            && *r == rev
        {
            return ix.clone();
        }
        let ix = std::rc::Rc::new(t.items.iter().enumerate().filter(|(_, it)| matches!(it, moe_core::Item::Tool(t) if t.title.starts_with("Agent: "))).map(|(i, _)| i).collect::<Vec<_>>());
        self.agent_tools_cache.borrow_mut().insert(s.id(), (rev, ix.clone()));
        ix
    }
}

/// Keeps only the entries whose image bytes something else still holds. Each entry keeps one
/// `Arc` of its own, so a count of 1 means no transcript, queue or composer shows the image any
/// more: no need to walk every item of every session.
fn evict_dead<V>(m: &mut HashMap<usize, (Arc<[u8]>, V)>) {
    m.retain(|_, (bytes, _)| Arc::strong_count(bytes) > 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviction_keeps_only_live_images() {
        let (a, b): (Arc<[u8]>, Arc<[u8]>) = (vec![1].into(), vec![2].into());
        let (ka, kb) = (Arc::as_ptr(&a).cast::<u8>() as usize, Arc::as_ptr(&b).cast::<u8>() as usize);
        let held_elsewhere = b.clone();
        let mut m = HashMap::from([(ka, (a, ())), (kb, (b, ()))]);
        evict_dead(&mut m);
        drop(held_elsewhere);
        assert_eq!(m.keys().copied().collect::<Vec<_>>(), vec![kb]);
    }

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
