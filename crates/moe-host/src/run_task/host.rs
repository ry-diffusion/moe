//! The Host's side of `run_task` (card #824): the `run_task` MCP tool, and the monitor's changes turned into short notes to the model
//! (amends ADR 0070: every run gets this watcher without being asked for one).
//!
//! What a session hears, and when:
//! - queued: in the reply of `run_task` itself (the id, the place, the paths);
//! - started: only while the session is in a turn (steered into it); an idle agent is not woken for it;
//! - done, failed (with the first error lines), cancelled: always, steered into a running turn or as a note that starts one;
//! - its project's tasks.toml changed: steered into a running turn, else added to the next `run_task` reply.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use moe_core::tasks::record::Record;
use serde_json::Value;

use super::{Ask, Event};
use crate::edit::{Place, SessionEdit};
use crate::host::Host;
use crate::saved_views;
use crate::session::PendingMessage;

/// A run that a script waits for: its end is told to the script, and only shown in the conversation (MOE-1516).
#[derive(Default)]
pub struct Waited(HashMap<String, Wait>);

struct Wait {
    /// The connection of the agent. With another one, the script is gone.
    generation: u64,
    /// It ended, and this is what the agent would have been told.
    ended: Option<(String, std::time::Instant)>,
}

/// Task lists waiting for a session that was idle when its tasks.toml changed (by session key).
static PENDING_LISTS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

impl Host {
    /// Starts the `run_task` monitor (once): its changes land on the actor as [`Host::run_task_events`].
    pub fn start_run_tasks(&self) {
        let Some(me) = self.mailbox.clone() else {
            tracing::warn!("no actor mailbox: run_task state messages cannot be delivered");
            return;
        };
        super::monitor(move |events| me.post_named("run_task_events", move |h| h.run_task_events(events)));
    }

    /// The monitor saw changes: each run's session gets its message, and sessions in a project whose tasks changed get the new list.
    pub fn run_task_events(&mut self, events: Vec<Event>) {
        self.close_ended_tabs();
        for e in events {
            match e {
                Event::State { record, message } => {
                    if record.state.ended() {
                        self.keep_test_views(&record);
                    }
                    let Some(text) = message else { continue };
                    let Some(sid) = record.session.as_deref().and_then(|k| self.sessions.iter().find(|s| s.key == k)).map(|s| s.id) else {
                        tracing::info!(id = %record.id, "run_task changed state; its session is gone");
                        continue;
                    };
                    if self.is_waited(sid, &record, &text) {
                        continue;
                    }
                    self.task_note(sid, text, record.state.ended());
                }
                Event::TasksChanged { root, listing } => {
                    let text = super::tasks_changed_message(&listing);
                    let targets: Vec<(u64, String, bool)> = self
                        .sessions
                        .iter()
                        .filter(|s| !s.archived && super::project_root(&s.cwd) == root)
                        .map(|s| (s.id, s.key.clone(), s.running))
                        .collect();
                    for (sid, key, running) in targets {
                        if running {
                            self.task_note(sid, text.clone(), false);
                        } else {
                            PENDING_LISTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashMap::new).insert(key, text.clone());
                        }
                    }
                }
            }
        }
    }

    /// The Views the tests of this run left are kept, on a thread of their own, and the lists of its project hear of them (card MOE-1318).
    fn keep_test_views(&self, r: &Record) {
        let folder = saved_views::folder(Path::new(&r.log), &r.id);
        let session = r.session.clone().and_then(|key| self.sessions.iter().find(|s| s.key == key));
        let Some((session, me)) = session.zip(self.mailbox.clone()).filter(|_| folder.is_dir()) else { return };
        let (sid, key, cwd) = (session.id, session.key.clone(), PathBuf::from(&r.cwd));
        let Some(project) = self.listed_project_of(sid) else { return };
        let spawned = std::thread::Builder::new().name("moe-test-views".into()).spawn(move || {
            let kept = saved_views::keep(&folder, &project, &key, &cwd);
            tracing::info!(sid, kept, "the Views of a run's tests are kept");
            me.post_named("test_views", move |h| {
                if let Some(s) = h.session_mut(sid) {
                    s.tests_kept += kept;
                }
            });
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "the Views of a run were not read");
        }
    }

    /// Whether a script of the agent waits for this run. Then its end is only shown.
    fn is_waited(&mut self, sid: u64, record: &moe_core::tasks::record::Record, text: &str) -> bool {
        let now = self.session(sid).map(|s| s.connection.generation());
        let Some(wait) = self.waited.0.get_mut(&record.id).filter(|w| Some(w.generation) == now) else { return false };
        if record.state.ended() {
            wait.ended = Some((text.to_string(), std::time::Instant::now()));
            let note = moe_core::Item::User { text: text.to_string(), images: vec![], files: vec![], at: moe_db::now() as u64, system: Some("note".into()) };
            self.push_item(sid, note);
        }
        true
    }

    /// A script waits for the run `id`, or (`false`) does not any more: then the agent is told of its end, also when it ended meanwhile.
    fn wait_for(&mut self, sid: u64, id: &str, on: bool) {
        self.waited.0.retain(|_, w| w.ended.as_ref().is_none_or(|(_, at)| at.elapsed().as_secs() < 60));
        if on {
            let Some(generation) = self.session(sid).map(|s| s.connection.generation()) else { return };
            self.waited.0.insert(id.to_string(), Wait { generation, ended: None });
        } else if let Some((text, _)) = self.waited.0.remove(id).and_then(|w| w.ended) {
            self.task_note(sid, text, true);
        }
    }

    /// A short note to session `sid`: steered into its running turn, or (only when `wake`) sent as a note that starts one.
    pub fn task_note(&mut self, sid: u64, text: String, wake: bool) {
        let Some(s) = self.session(sid) else { return };
        // An ended worker stays ended: a note to an archived session would reconnect its agent (card #853).
        if s.archived {
            tracing::info!(sid, "run_task note dropped: the session is archived");
            return;
        }
        let (running, steers) = (s.running, s.agent != moe_acp::AgentKind::Agy);
        if running {
            let message = PendingMessage::new(text, vec![], Some("note"));
            let mid = message.id;
            self.edit(sid, SessionEdit::Enqueue { message, place: Place::Back });
            self.persist_pending();
            if steers {
                self.steer(sid, mid, false);
            }
        } else if wake {
            self.send_system(sid, text, "note");
        }
        self.save(sid);
    }

    /// The `run_task` tool for session `sid`: `{name, args?, on?}` starts a run; `{action: "list"}` lists the project's tasks and runs;
    /// `{action: "find", id}` says where the log of one is, by its id or its task's name; `{action: "cancel", id}` cancels one. A script that
    /// waits for the run says `waited` with the first two, and `{action: "tell", id}` when it ends before it.
    pub fn run_task(&mut self, sid: u64, args: &Value) -> Result<String, String> {
        let s = self.session(sid).ok_or("no such session")?;
        let (cwd, key, card, perm_mode, contract) = (s.cwd.clone(), s.key.clone(), s.card_id, s.perm_mode.clone(), s.held());
        let pending = PENDING_LISTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut().and_then(|m| m.remove(&key));
        let with_pending = |text: String| match &pending {
            Some(p) => format!("{text}\n\n{p}"),
            None => text,
        };
        match args["action"].as_str().unwrap_or("run") {
            "list" => {
                let p = super::project_tasks(&cwd);
                let runs: Vec<String> = super::tracked()
                    .iter()
                    .filter(|r| r.session.as_deref() == Some(key.as_str()))
                    .map(|r| format!("- {} `{}` {} log: {}", r.id, r.name, r.why.as_ref().filter(|_| !r.state.ended()).map_or_else(|| r.state.word().to_string(), super::why_text), r.log))
                    .collect();
                let mut text = format!("Tasks of {} (.moe/tasks.toml, then Moe's defaults):\n{}", p.root.display(), moe_core::tasks::listing(&p.tasks));
                if let Some(e) = p.error {
                    text.push_str(&format!("\n(.moe/tasks.toml has an error: {e})"));
                }
                match super::remote::places() {
                    Ok(h) if h.is_empty() => {}
                    Ok(h) => text.push_str(&format!("\n\nMachines for `on` (listed by the user): {}", h.into_keys().collect::<Vec<_>>().join(", "))),
                    Err(e) => text.push_str(&format!("\n\n({e})")),
                }
                if !runs.is_empty() {
                    text.push_str(&format!("\n\nYour runs:\n{}", runs.join("\n")));
                }
                text.push_str(&format!("\n\nAll queues: {}", super::status::status_path().display()));
                Ok(text)
            }
            "find" => {
                let what = args["id"].as_str().ok_or("id is required: the run's id, or the name of its task")?;
                let found = super::of_session(&key, &cwd, what);
                if let Some(r) = found.as_ref().filter(|r| args["waited"] == true && !r.state.ended()) {
                    self.wait_for(sid, &r.id, true);
                }
                found.map(|r| moe_core::tasks::record::found_message(&r)).ok_or_else(|| format!("this conversation started no task {what:?} (action=list shows them)"))
            }
            "tell" => {
                self.wait_for(sid, args["id"].as_str().ok_or("id is required")?, false);
                Ok("you are told when it ends".into())
            }
            "cancel" => {
                let id = args["id"].as_str().ok_or("id is required to cancel")?;
                let mine = super::tracked().into_iter().any(|r| r.id == id && r.session.as_deref() == Some(key.as_str()));
                if !mine {
                    return Err(format!("no live run {id} of this session"));
                }
                if super::cancel(id) { Ok(format!("run {id} is being cancelled; Moe tells you when it stopped")) } else { Err(format!("run {id} already ended")) }
            }
            "run" => {
                let name = args["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("name is required: the task's name in .moe/tasks.toml (action=list shows them)")?;
                let ask = Ask { name: name.to_string(), args: args["args"].as_str().unwrap_or_default().to_string(), cwd, session: Some(key), card, perm_mode, on: args["on"].as_str().map(str::trim).filter(|o| !o.is_empty()).map(String::from) };
                super::watch_tasks_of(&ask.cwd);
                let mut rules = self.perm_rules.clone();
                if let Some(contract) = contract {
                    // What a task does is not held, so it is the only thing that runs: in bypass mode too.
                    moe_core::tasks::shell::plain_words(&ask.args).map_err(|bad| super::not_words(&bad).to_string())?;
                    // As rules of the project, where a refusal wins over whatever the person allowed.
                    let root = super::project_tasks(&ask.cwd).root.display().to_string();
                    rules.extend(contract.rules().into_iter().map(|r| moe_core::permrules::PermRule { project: Some(root.clone()), ..r }));
                }
                let r = super::start(&ask, &rules).map_err(|e| e.to_string())?;
                if args["waited"] == true {
                    self.wait_for(sid, &r.id, true);
                }
                Ok(with_pending(moe_core::tasks::record::queued_message(&r)))
            }
            other => Err(format!("unknown action {other:?}: run (default), list, find or cancel")),
        }
    }
}
