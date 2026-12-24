//! The watchers of the registry, as `Host` methods (cards #464, #571, ADR 0061, ADR 0070): the shell registers, lists, pauses, removes and
//! delivers them through typed calls and never touches `watchers` or the sessions itself. `watch_pr` (ADR 0022) is the agent's face of the same
//! records; there is one polling path.

use serde::Serialize;

use crate::checks;
use crate::host::Host;
use crate::watchers::{self, Owner, Snapshot, State, Target, Trigger, Watcher};

/// What `watch_pr action=start` did.
#[derive(Debug, PartialEq, Eq)]
pub enum WatchStart {
    /// This owner already watches that target under this id.
    Existing(String),
    Registered(String),
}

/// What delivering a watcher's events needs to know about its session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchSession {
    pub id: u64,
    pub archived: bool,
    /// A turn is in flight or messages are queued: delivery waits.
    pub busy: bool,
}

/// One note to put in a session's transcript (the shell sends it: it needs the window).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckNote {
    pub sid: u64,
    pub id: String,
    pub label: String,
    pub message: String,
}

/// What the Host decided after a round of probe results: the notes to deliver (the watchers are already saved and pruned).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CheckDelivery {
    pub notes: Vec<CheckNote>,
}

/// One watcher as the board and the MCP show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WatcherRow {
    pub id: String,
    pub target: String,
    pub triggers: Vec<&'static str>,
    pub state: &'static str,
    /// `session` or `board`.
    pub owner: &'static str,
    pub last_event: i64,
}

impl WatcherRow {
    fn of(w: &Watcher) -> Self {
        Self {
            id: w.id.clone(),
            target: w.target.label(),
            triggers: w.triggers.iter().map(|t| t.code()).collect(),
            state: w.state.code(),
            owner: if matches!(w.owner, Owner::Session { .. }) { "session" } else { "board" },
            last_event: w.last_event,
        }
    }
}

/// A watcher whose session exists but has nothing to deliver changes nothing: the session is not unarchived (an auto-archived worker
/// would reappear on every 30 s poll) and the watcher stays.
pub fn keeps_waiting(session_exists: bool, has_result: bool) -> bool {
    session_exists && !has_result
}

/// Reads the watchers from the database; the first time, imports the ADR 0022 `github_check_watches` setting (left in place).
pub fn load() -> Vec<Watcher> {
    let mut rows: Vec<Watcher> = crate::store::read("load watchers", moe_db::Db::watchers_all)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, body)| serde_json::from_str(&body).ok())
        .collect();
    if crate::store::read("watchers imported", |db| db.setting("watchers_imported")).flatten().is_none() {
        let legacy = crate::store::read("load check monitors", |db| db.setting("github_check_watches")).flatten().unwrap_or_default();
        for w in import_legacy(&legacy) {
            if !rows.iter().any(|r| r.id == w.id) {
                persist(&w);
                rows.push(w);
            }
        }
        crate::store::send("mark watchers imported", |db| db.set_setting("watchers_imported", "1"));
    }
    rows
}

/// The ADR 0022 records as watchers: owner Session, `ChecksFinished` + `Closed`, notify once. A finished one keeps its result as the note.
pub fn import_legacy(json: &str) -> Vec<Watcher> {
    #[derive(serde::Deserialize)]
    struct Old {
        id: String,
        session: String,
        repo: String,
        pr: u64,
        on_finish: String,
        started: i64,
        result: Option<String>,
    }
    let old: Vec<Old> = serde_json::from_str(json).unwrap_or_default();
    old.into_iter()
        .filter_map(|o| {
            let target = Target::github_pr(&o.repo, o.pr).ok()?;
            let mut w = Watcher::new(Owner::Session { key: o.session }, "", target, vec![], &o.on_finish, true, o.started).ok()?;
            w.id = o.id;
            if let Some(result) = o.result {
                w.outbox.push(watchers::Event { trigger: None, message: format!("[moe] Watcher {}: {}\n{result}\n{}", w.id, w.target.label(), o.on_finish) });
                w.state = State::Ended;
            }
            Some(w)
        })
        .collect()
}

fn persist(w: &Watcher) {
    let Ok(body) = serde_json::to_string(w) else { return };
    let (id, project, updated) = (w.id.clone(), w.project.clone(), w.last_event);
    let owner = match &w.owner {
        Owner::Session { key } => key.clone(),
        Owner::Board { project } => project.clone(),
    };
    crate::store::send("save watcher", move |db| db.watcher_put(&id, &owner, &project, &body, updated));
}

fn unpersist(id: &str) {
    let id = id.to_string();
    crate::store::send("remove watcher", move |db| db.watcher_delete(&id));
}

fn bad(action: &str) -> String {
    format!("action must be start, list, stop, pause, resume or renew (got {action})")
}

impl Host {
    /// `watch_pr` whole, on the actor (card #535): the caller's key, then the action. A decision here reads the live registry, so it is one
    /// message and never a snapshot read.
    pub fn watch_pr(&mut self, sid: u64, args: &serde_json::Value) -> Result<String, String> {
        let (key, cwd, coordinator) = self
            .sessions
            .iter()
            .find(|s| s.id == sid && !s.archived)
            .map(|s| (s.key.clone(), s.cwd.to_string_lossy().into_owned(), s.role == "coordinator"))
            .ok_or_else(|| "calling session is gone".to_string())?;
        let board = args["board"].as_bool().unwrap_or(false);
        if board && !coordinator {
            return Err("only the project's orchestrator can watch for the board".into());
        }
        let owner = if board { Owner::Board { project: cwd.clone() } } else { Owner::Session { key } };
        let action = args["action"].as_str().unwrap_or("start");
        let id = || args["id"].as_str().ok_or_else(|| "id is required".to_string());
        let now = moe_db::now();
        match action {
            "list" => Ok(serde_json::json!(self.watchers.iter().filter(|w| w.owner == owner && w.live()).map(WatcherRow::of).collect::<Vec<_>>()).to_string()),
            "stop" => {
                self.watcher_remove_of(&owner, id()?)?;
                Ok(format!("Stopped watcher {}", id()?))
            }
            "pause" => self.watcher_edit(&owner, id()?, |w, _| w.pause()).map(|()| format!("Paused watcher {}", args["id"].as_str().unwrap_or_default())),
            "resume" => self.watcher_edit(&owner, id()?, Watcher::resume).map(|()| format!("Resumed watcher {}", args["id"].as_str().unwrap_or_default())),
            "renew" => self.watcher_edit(&owner, id()?, Watcher::renew).map(|()| format!("Renewed watcher {} for 7 more days without news", args["id"].as_str().unwrap_or_default())),
            "start" => {
                let target = match args["url"].as_str() {
                    Some(url) => Target::parse(url)?,
                    None => Target::github_pr(args["repo"].as_str().ok_or("repo is required (owner/repository)")?, args["pr"].as_u64().ok_or("pr is required (positive number)")?)?,
                };
                let triggers = triggers_of(&args["triggers"])?;
                let once = args["once"].as_bool().unwrap_or(true);
                let label = target.label();
                match self.watcher_start(owner, &cwd, target, triggers, args["on_finish"].as_str().unwrap_or_default(), once, now)? {
                    WatchStart::Existing(id) => Ok(format!("Watcher {id} already watches {label}. End your turn; Moe will notify once. Do not poll.")),
                    WatchStart::Registered(id) => {
                        tracing::info!(id, label, sid, "watcher registered");
                        Ok(format!("Watcher {id} watches {label} every 30 seconds in Moe, survives restart, and ends when the PR closes or after 7 days with no news. End your turn; Moe will notify this session when the chosen triggers fire (default: checks finished or the PR closes). Do not poll. Use watch_pr action=list, stop, pause, resume or renew with this id."))
                    }
                }
            }
            other => Err(bad(other)),
        }
    }

    /// Registers a watcher for the board (the backlog's Vigiar Pull Request) or a session. `text` is a URL or `owner/repo#n`.
    pub fn watcher_add_for_board(&mut self, project: &str, text: &str, triggers: &[Trigger]) -> Result<WatchStart, String> {
        let target = Target::parse(text)?;
        self.watcher_start(Owner::Board { project: project.into() }, project, target, triggers.to_vec(), "", false, moe_db::now())
    }

    #[allow(clippy::too_many_arguments)]
    fn watcher_start(&mut self, owner: Owner, project: &str, target: Target, triggers: Vec<Trigger>, on_finish: &str, once: bool, now: i64) -> Result<WatchStart, String> {
        if let Some(w) = self.watchers.iter().find(|w| w.live() && w.owner == owner && w.target == target) {
            return Ok(WatchStart::Existing(w.id.clone()));
        }
        let live = |f: &dyn Fn(&Watcher) -> bool| self.watchers.iter().filter(|w| w.live() && f(w)).count();
        if live(&|w| w.owner == owner) >= watchers::PER_SESSION {
            return Err(format!("at most {} watchers per owner", watchers::PER_SESSION));
        }
        if live(&|w| w.project == project) >= watchers::PER_PROJECT {
            return Err(format!("at most {} watchers per project", watchers::PER_PROJECT));
        }
        let w = Watcher::new(owner, project, target, triggers, on_finish, once, now)?;
        let id = w.id.clone();
        persist(&w);
        self.watchers.push(w);
        Ok(WatchStart::Registered(id))
    }

    /// The board's list for a project (live and recently ended).
    pub fn watchers_view(&self, project: &str) -> Vec<WatcherRow> {
        self.watchers.iter().filter(|w| w.project == project).map(WatcherRow::of).collect()
    }

    /// What session `key` itself waits for.
    pub fn watchers_of_session(&self, key: &str) -> Vec<WatcherRow> {
        self.watchers.iter().filter(|w| matches!(&w.owner, Owner::Session { key: k } if k == key)).map(WatcherRow::of).collect()
    }

    /// Every watcher with its project, for the board's panel.
    pub fn watchers_view_all(&self) -> Vec<(String, WatcherRow)> {
        self.watchers.iter().map(|w| (w.project.clone(), WatcherRow::of(w))).collect()
    }

    pub fn watcher_set_paused(&mut self, id: &str, paused: bool) -> Result<(), String> {
        let owner = self.watchers.iter().find(|w| w.id == id).map(|w| w.owner.clone()).ok_or("no such watcher")?;
        self.watcher_edit(&owner, id, |w, now| if paused { w.pause() } else { w.resume(now) })
    }

    pub fn watcher_remove(&mut self, id: &str) -> Result<(), String> {
        let owner = self.watchers.iter().find(|w| w.id == id).map(|w| w.owner.clone()).ok_or("no such watcher")?;
        self.watcher_remove_of(&owner, id)
    }

    fn watcher_edit(&mut self, owner: &Owner, id: &str, f: impl FnOnce(&mut Watcher, i64)) -> Result<(), String> {
        let w = self.watchers.iter_mut().find(|w| w.id == id && &w.owner == owner).ok_or("no such watcher for this owner")?;
        f(w, moe_db::now());
        persist(w);
        Ok(())
    }

    pub(crate) fn watcher_remove_of(&mut self, owner: &Owner, id: &str) -> Result<(), String> {
        let before = self.watchers.len();
        self.watchers.retain(|w| !(w.id == id && &w.owner == owner));
        if self.watchers.len() == before {
            return Err("no such watcher for this owner".into());
        }
        unpersist(id);
        Ok(())
    }

    /// The watchers to poll now: live, not paused, their wait is over, and never one whose owner session is gone.
    pub fn watchers_due(&self, now: i64) -> Vec<(String, Target)> {
        self.watchers.iter().filter(|w| w.due(now)).map(|w| (w.id.clone(), w.target.clone())).collect()
    }

    /// Applies what the probes found, saves what changed and decides the delivery: which owner sessions get a note (an auto-archived one
    /// comes back first). All on the live registry and sessions, in one message. The registry is saved before any note goes out, so a
    /// delivery is at most once even across a quit.
    pub fn check_results(&mut self, results: Vec<(String, Result<Snapshot, String>)>, now: i64) -> Result<CheckDelivery, String> {
        for (id, result) in results {
            if let Some(w) = self.watchers.iter_mut().find(|w| w.id == id) {
                let before = serde_json::to_string(w).ok();
                match result {
                    Ok(snap) => w.apply(&snap, now),
                    Err(error) => w.apply_error(&error, now),
                }
                if serde_json::to_string(w).ok() != before {
                    persist(w);
                }
            }
        }
        let mut plan = CheckDelivery::default();
        let mut drop_ids = vec![];
        for i in 0..self.watchers.len() {
            let before = serde_json::to_string(&self.watchers[i]).ok();
            self.watchers[i].expire(now);
            let w = self.watchers[i].clone();
            let session = self.owner_session(&w.owner);
            if matches!(w.owner, Owner::Session { .. }) && session.is_none() {
                drop_ids.push(w.id.clone());
                continue;
            }
            if w.state == State::Ended && w.outbox.is_empty() && now.saturating_sub(w.last_event) >= watchers::ENDED_KEEP {
                drop_ids.push(w.id.clone());
                continue;
            }
            if let Some(s) = session.filter(|_| !w.outbox.is_empty()) {
                self.auto_unarchive(s.id);
            }
            let session = self.owner_session(&w.owner).filter(|s| !s.archived);
            if let Some(s) = session.filter(|s| !s.busy && !w.outbox.is_empty()) {
                for e in &w.outbox {
                    tracing::info!(id = w.id, sid = s.id, target = w.target.label(), "watcher fired");
                    plan.notes.push(CheckNote { sid: s.id, id: w.id.clone(), label: w.target.label(), message: e.message.clone() });
                }
                self.watchers[i].outbox.clear();
            }
            if serde_json::to_string(&self.watchers[i]).ok() != before {
                persist(&self.watchers[i]);
            }
        }
        for id in &drop_ids {
            unpersist(id);
        }
        self.watchers.retain(|w| !drop_ids.contains(&w.id));
        Ok(plan)
    }

    /// The live session that receives an owner's notes: the session by key, or the project's coordinator.
    fn owner_session(&self, owner: &Owner) -> Option<WatchSession> {
        let s = match owner {
            Owner::Session { key } => self.sessions.iter().find(|s| &s.key == key)?,
            Owner::Board { project } => self.sessions.iter().find(|s| s.role == "coordinator" && s.cwd.to_string_lossy() == project.as_str() && !s.archived)?,
        };
        Some(WatchSession { id: s.id, archived: s.archived, busy: s.turn_active() || !s.queued.is_empty() })
    }

    /// The sessions that have a live watcher: not finished yet, their notes will resume them.
    pub fn watching_session_keys(&self) -> Vec<String> {
        self.watchers.iter().filter(|w| w.live()).filter_map(|w| if let Owner::Session { key } = &w.owner { Some(key.clone()) } else { None }).collect()
    }
}

fn triggers_of(v: &serde_json::Value) -> Result<Vec<Trigger>, String> {
    let Some(list) = v.as_array() else { return Ok(vec![]) };
    list.iter()
        .map(|t| t.as_str().and_then(Trigger::from_code).ok_or_else(|| format!("unknown trigger {t}; use checks_finished, checks_failed, review or closed")))
        .collect()
}

/// The probe of one watcher on the host runtime: the typed snapshot or the error.
pub fn probe_target(target: &Target) -> Result<Snapshot, String> {
    checks::probe(target)
}
