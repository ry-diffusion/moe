//! What the menu bar item says: Moe's state at a glance and "quit everything". [`Snapshot`] → [`Model`] (title, dot, menu) and
//! [`orphan_holders`] are pure; each interface draws the [`Model`] its own way (ADR 0177).

use std::path::Path;

use moe_core::Item;
use moe_i18n::{I18n, Lang};
use moe_proto::{Lane, SessionRead, SessionsRead};
use moe_ui::glance::{self, Asks, Glances, Issue, Talk, Wait};

#[derive(Clone, Debug, PartialEq)]
pub struct SessionRow {
    pub id: u64,
    pub title: String,
    pub project: String,
    pub worker: bool,
    /// It is at work, as the lists of the window count it: one that waits for the person is not.
    pub active: bool,
    /// An unanswered question or permission, which no card says too.
    pub waiting: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardRow {
    pub id: i64,
    pub code: String,
    pub title: String,
    /// The loaded session of the worker holding it.
    pub session: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub lang: Lang,
    pub sessions: Vec<SessionRow>,
    pub needs_you: Vec<CardRow>,
    /// Sum of the worker limits of the projects that have workers running.
    pub wip_limit: i64,
    /// Cards in WIP (a worker holds them: building, `needs_you`), as the board counts them.
    pub wip: usize,
    /// Gate runs holding a gate slot; the spawn check counts them next to `wip`.
    pub gates: usize,
    /// With the window closed (no sessions loaded): live holders, i.e. agents still working.
    pub holders: usize,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self { lang: Lang::En, sessions: vec![], needs_you: vec![], wip_limit: 0, wip: 0, gates: 0, holders: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Focus(u64),
    Open,
    /// Quit Moe, agents keep running under their holders.
    QuitApp,
    QuitAll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Header(String),
    Item(String, Act),
    Separator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// Text beside the icon: "● 2/3", "●" or "2/3"; empty when idle.
    pub title: String,
    pub entries: Vec<Entry>,
}

impl Snapshot {
    pub fn running(&self) -> usize {
        self.sessions.iter().filter(|s| s.active).count() + self.holders
    }

    pub fn needs_user(&self) -> bool {
        !self.needs_you.is_empty() || self.sessions.iter().any(|s| s.waiting)
    }

    pub fn model(&self) -> Model {
        let i = I18n::new(self.lang);
        let (n, w, g) = (self.running(), self.wip, self.gates);
        let counts = (w > 0).then(|| format!("{w}/{}", self.wip_limit));
        let title = [self.needs_user().then(|| "●".to_string()), counts].into_iter().flatten().collect::<Vec<_>>().join(" ");
        let header = if self.holders > 0 && self.sessions.is_empty() {
            i.ta("tray-detached", &[("n", self.holders.into())])
        } else if n == 0 && w == 0 && g == 0 {
            i.t("tray-idle")
        } else { i.ta("tray-header", &[("n", n.into()), ("w", w.into()), ("l", self.wip_limit.into()), ("g", g.into()), ("gl", moe_host::orchestra::gate_slots().into())]) };
        let mut entries = vec![Entry::Header(header)];
        for s in self.sessions.iter().filter(|s| s.active || s.waiting) {
            let label = if s.waiting { i.ta("tray-session-needs", &[("title", s.title.as_str().into())]) } else { s.title.clone() };
            entries.push(Entry::Item(format!("{label} · {}", s.project), Act::Focus(s.id)));
        }
        for c in &self.needs_you {
            entries.push(Entry::Item(i.ta("tray-needs", &[("id", c.code.as_str().into()), ("title", c.title.as_str().into())]), c.session.map_or(Act::Open, Act::Focus)));
        }
        entries.extend([
            Entry::Separator,
            Entry::Item(i.t("tray-open"), Act::Open),
            Entry::Item(i.t("tray-quit-app"), Act::QuitApp),
            Entry::Item(i.t("tray-quit-all"), Act::QuitAll),
        ]);
        Model { title, entries }
    }
}

/// What the item with this tag does in a menu: tags count the clickable items in order.
pub fn act_at(entries: &[Entry], tag: isize) -> Option<Act> {
    entries.iter().filter_map(|e| if let Entry::Item(_, a) = e { Some(*a) } else { None }).nth(usize::try_from(tag).ok()?)
}

/// Keys of the `*.sock` files in a holders folder.
pub fn sock_keys(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut keys: Vec<String> = rd.filter_map(Result::ok).filter_map(|e| e.file_name().to_str()?.strip_suffix(".sock").map(str::to_string)).collect();
    keys.sort();
    keys
}

/// Holders whose session Moe has not loaded (stopping the loaded ones goes through `stop_agent`).
pub fn orphan_holders(loaded: &[String], socks: Vec<String>) -> Vec<String> {
    socks.into_iter().filter(|k| !loaded.contains(k)).collect()
}

/// The state of these sessions and cards now.
pub fn snapshot(all: &dyn SessionsRead, cards: &[moe_db::Card], lang: Lang) -> Snapshot {
    let name = |p: &str| Path::new(p).file_name().map_or_else(|| p.to_string(), |n| n.to_string_lossy().into_owned());
    let now = going_on(all, cards);
    let (mut sessions, mut needs_you) = (vec![], vec![]);
    let mut row = |key: &str, waiting: bool| {
        if let Some(s) = all.by_key(key) {
            let project = project_of(s, cards);
            sessions.push(SessionRow { id: s.id(), title: s.title().to_string(), project: name(&project), worker: s.role() == "worker", active: !waiting, waiting });
        }
    };
    for g in now.values() {
        for id in &g.works {
            row(id, false);
        }
        for w in &g.waits {
            match w {
                Wait::Talk(id) => row(id, true),
                Wait::Issue(id, by) => needs_you.extend(cards.iter().find(|c| c.id == *id).map(|c| {
                    let by = by.as_deref().or(c.session_key.as_deref());
                    card_row(c, by.and_then(|k| all.by_key(k)).map(moe_proto::SessionRead::id))
                })),
            }
        }
    }
    sessions.sort_unstable_by_key(|s| s.id);
    needs_you.sort_unstable_by_key(|c| c.id);
    // As the board: cards in WIP over each such project's limit.
    let mut by_project: Vec<(&str, usize)> = vec![];
    for c in cards.iter().filter(|c| c.in_wip()) {
        match by_project.iter_mut().find(|(p, _)| *p == c.project) {
            Some((_, n)) => *n += 1,
            None => by_project.push((&c.project, 1)),
        }
    }
    let wip_limit = by_project.iter().map(|(p, _)| moe_host::orchestra::wip_limit(Path::new(p))).sum();
    let wip = by_project.iter().map(|(_, n)| n).sum();
    Snapshot { lang, sessions, needs_you, wip_limit, wip, gates: moe_host::orchestra::gates_running(), holders: 0 }
}

/// How many agents end when everything is quit: the hidden ones and the ones that wait for the person too.
pub(crate) fn busy(all: &dyn SessionsRead) -> usize {
    all.all().filter(|s| !s.archived() && s.working()).count()
}

fn card_row(c: &moe_db::Card, session: Option<u64>) -> CardRow {
    CardRow { id: c.id, code: c.code(), title: c.title.clone(), session }
}

fn project_of(s: &dyn SessionRead, cards: &[moe_db::Card]) -> String {
    let card = s.card_id().and_then(|id| cards.iter().find(|c| c.id == id));
    card.map_or_else(|| s.cwd().to_string_lossy().into_owned(), |c| c.project.clone())
}

/// What goes on in each project, counted as the window counts it.
fn going_on(all: &dyn SessionsRead, cards: &[moe_db::Card]) -> Glances {
    let listed = all.all().filter(|s| !s.archived() && !moe_core::is_side(s.role()));
    let talks = listed.map(|s| {
        let last = |n: usize| s.transcript().items.iter().rev().take(n);
        let works = s.working();
        let asked = last(moe_host::hub_chat::ASK_TAIL).any(|i| matches!(i, Item::Permission(p) if p.answer.is_none()));
        let plan = || last(PLANS).find_map(|i| if let Item::Artifact { plan: Some(p), .. } = i { Some(p.answer.is_none()) } else { None });
        let waiting = asked || !works && plan() == Some(true);
        Talk { id: s.key().to_string(), project: Some(project_of(s, cards)), card: s.card_id(), works, asleep: s.sleep_cut(), asks: Asks::of(waiting, works) }
    });
    let issues = cards.iter().filter_map(|c| {
        Some(Issue {
            id: c.id,
            project: c.project.clone(),
            lane: Lane::from_code(&c.lane)?,
            urgent: c.urgent,
            open_draft: c.draft && c.answer.is_none(),
            draft: c.draft,
            part_of: c.part_of,
            part_pos: c.part_pos,
            worker: c.session_key.clone(),
        })
    });
    glance::by_project(&talks.collect::<Vec<_>>(), &issues.collect::<Vec<_>>())
}

/// How far back in a conversation the plan it shows is looked for.
const PLANS: usize = 400;

/// What the system tells the person of: the cards that wait for them, each with the loaded session of its worker, and the drafts that a
/// conversation shows and nobody answered, each with that conversation. A draft no conversation shows may still be being written, so it is
/// counted where the person looks, and nothing calls them to it.
pub(crate) fn needs_you(all: &dyn SessionsRead, cards: &[moe_db::Card]) -> Vec<CardRow> {
    let row = card_row;
    let held = |c: &moe_db::Card| c.session_key.as_deref().and_then(|k| all.by_key(k)).map(moe_proto::SessionRead::id);
    let shows = |id: i64| {
        let asks = |i: &Item| matches!(i, Item::Artifact { plan: Some(p), .. } if p.issue == Some(id) && p.answer.is_none());
        all.all().find(|s| !s.archived() && s.transcript().items.iter().rev().take(PLANS).any(asks)).map(moe_proto::SessionRead::id)
    };
    let waits = cards.iter().filter(|c| c.lane == "needs_you").map(|c| row(c, held(c)));
    let drafts = cards.iter().filter(|c| c.draft && c.answer.is_none() && c.part_of.is_none());
    waits.chain(drafts.filter_map(|c| Some(row(c, Some(shows(c.id)?))))).collect()
}

/// Ends the agents Moe has not loaded, by their sockets, and gives all of them a moment to leave. Blocking.
pub fn end_agents(loaded: Vec<String>) {
    let orphans = orphan_holders(&loaded, sock_keys(&moe_acp::hold::run_dir()));
    for key in orphans.clone() {
        if let Err(error) = std::thread::Builder::new().name("moe-holder-kill".into()).spawn(move || moe_acp::hold::kill(&key)) {
            tracing::error!(%error, "no thread to end an agent on");
        }
    }
    let keys: Vec<String> = loaded.into_iter().chain(orphans).collect();
    let t = std::time::Instant::now();
    // The holders exit by themselves once their agent is gone.
    while t.elapsed() < std::time::Duration::from_secs(3) && keys.iter().any(|k| moe_acp::hold::alive(k)) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u64, active: bool, worker: bool, waiting: bool) -> SessionRow {
        SessionRow { id, title: format!("t{id}"), project: "moe".into(), worker, active, waiting }
    }

    #[test]
    fn idle_has_no_title_and_no_dot() {
        let m = Snapshot::default().model();
        assert_eq!(m.title, "");
        assert_eq!(m.entries[0], Entry::Header("No sessions running".into()));
    }

    #[test]
    fn workers_show_count_over_limit() {
        let s = Snapshot { sessions: vec![row(1, true, true, false), row(2, true, true, false), row(3, true, false, false)], wip_limit: 3, wip: 2, ..Default::default() };
        let m = s.model();
        assert_eq!(m.title, "2/3");
        assert_eq!(m.entries[0], Entry::Header("3 sessions running · 2/3 workers".into()));
        assert_eq!(m.entries[1], Entry::Item("t1 · moe".into(), Act::Focus(1)));
    }

    #[test]
    fn needs_you_adds_dot_and_items() {
        let s = Snapshot {
            sessions: vec![row(1, true, true, false)],
            needs_you: vec![CardRow { id: 7, code: "ZED-7".into(), title: "Pick".into(), session: Some(1) }, CardRow { id: 8, code: "ZED-8".into(), title: "Other".into(), session: None }],
            wip_limit: 3,
            wip: 1,
            ..Default::default()
        };
        let m = s.model();
        assert_eq!(m.title, "● 1/3");
        assert!(m.entries.contains(&Entry::Item("Needs you: ZED-7 Pick".into(), Act::Focus(1))));
        assert!(m.entries.contains(&Entry::Item("Needs you: ZED-8 Other".into(), Act::Open)));
        let waiting = Snapshot { sessions: vec![row(2, false, false, true)], ..Default::default() };
        assert_eq!(waiting.model().title, "●");
        assert!(waiting.model().entries.contains(&Entry::Item("Waiting for you: t2 · moe".into(), Act::Focus(2))));
    }

    #[test]
    fn menu_ends_with_the_three_actions() {
        let tail: Vec<_> = Snapshot::default().model().entries.into_iter().rev().take(4).collect();
        assert_eq!(tail[3], Entry::Separator);
        assert_eq!(tail[0], Entry::Item("Quit Moe and all agents…".into(), Act::QuitAll));
        assert_eq!(tail[1], Entry::Item("Quit Moe only (agents keep running)".into(), Act::QuitApp));
    }

    #[test]
    fn clicks_resolve_against_the_menu_they_were_made_in() {
        let before = Snapshot { sessions: vec![row(1, true, false, false)], ..Default::default() }.model().entries;
        let after = Snapshot::default().model().entries;
        // Item 0 was session 1 on screen; in the rebuilt menu it would have been "Open Moe".
        assert_eq!(act_at(&before, 0), Some(Act::Focus(1)));
        assert_eq!(act_at(&after, 0), Some(Act::Open));
        assert_eq!(act_at(&before, 3), Some(Act::QuitAll));
        assert_eq!(act_at(&before, 4), None);
        assert_eq!(act_at(&before, -1), None);
    }

    #[test]
    fn idle_workers_in_wip_still_count() {
        // Three cards held by workers sitting in review/needs_you: the board says 3/3, so does the tray.
        let s = Snapshot { wip: 3, wip_limit: 3, ..Default::default() };
        assert_eq!(s.model().title, "3/3");
    }

    #[test]
    fn closed_window_still_reports_running_holders() {
        let s = Snapshot { holders: 2, ..Default::default() };
        assert_eq!(s.running(), 2);
        assert_eq!(s.model().entries[0], Entry::Header("2 agents running in the background".into()));
    }

    #[test]
    fn only_unloaded_holders_are_orphans() {
        let dir = moe_tmp::TempPath::new("moe-tray-socks", "");
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["a.sock", "b.sock", "c.txt"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let socks = sock_keys(&dir);
        assert_eq!(socks, ["a", "b"]);
        assert_eq!(orphan_holders(&["a".into()], socks), ["b"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
