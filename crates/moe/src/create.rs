//! "What do you want to create?" (card #624, ADR 0086): the idea, the plan in plain words, the yes, and the few steps that only the
//! user can do outside Moe. The decisions are the Host's (`moe_host::starter`); this is the screen's state and its handlers.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{Context, Window};
use moe_host::starter::{self, Created, Plan, SetupAction, SetupId, SetupState};

use crate::app::Moe;

/// How often Moe looks again at the steps the user is doing (a localhost connection and a few file checks, off the UI thread).
const RECHECK: Duration = Duration::from_secs(2);

pub(crate) enum Stage {
    /// Writing the idea.
    Idea,
    /// The plan is shown; nothing exists yet.
    Plan(Plan),
    /// The folder is being made.
    Working,
    /// The folder exists; these are the steps left for the user.
    Setup(SetupView),
}

pub(crate) struct SetupView {
    pub created: Created,
    /// Each step and what Moe last saw (`None` before the first look).
    pub states: Vec<(SetupId, Option<SetupState>)>,
    /// Steps the user said they did (the ones Moe cannot see).
    pub confirmed: HashSet<SetupId>,
    pub copied: Option<SetupId>,
    /// The terminal tab Moe opened for `rojo serve`: the session it belongs to and the tab.
    pub serve_tab: Option<(u64, u32)>,
}

impl SetupView {
    pub fn is_done(&self, id: SetupId) -> bool {
        self.confirmed.contains(&id) || self.states.iter().any(|(s, st)| *s == id && *st == Some(SetupState::Done))
    }

    pub fn all_done(&self) -> bool {
        self.states.iter().all(|(s, _)| self.is_done(*s))
    }
}

pub(crate) struct CreateFlow {
    pub parent: PathBuf,
    pub stage: Stage,
    /// A sentence for the user (already translated) when the last step could not go on.
    pub error: Option<String>,
}

impl Moe {
    /// The sidebar's "Start from an idea", the empty Moe's button and ⇧⌘N all come here.
    pub fn open_create(&mut self, cx: &mut Context<Self>) {
        self.navigate(moe_ui::nav::Screen::Create, cx);
    }

    /// Shows the screen without touching the history.
    pub(crate) fn show_create(&mut self, cx: &mut Context<Self>) {
        if self.create.is_none() {
            self.create = Some(CreateFlow { parent: starter::default_parent(), stage: Stage::Idea, error: None });
        }
        self.board = None;
        self.door_set_current(None);
        cx.notify();
    }

    /// An example chip: it fills the field with the start of a sentence for the user to finish.
    pub fn create_example(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = format!("{} ", self.i18n.t(key));
        self.create_input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        if let Some(c) = &mut self.create {
            c.stage = Stage::Idea;
            c.error = None;
        }
        cx.notify();
    }

    /// "See the plan": the plan is made from the words in the field; nothing is written.
    pub fn create_see_plan(&mut self, cx: &mut Context<Self>) {
        let idea = self.create_input.read(cx).value().to_string();
        let empty = self.i18n.t("create-needs-idea");
        let Some(c) = &mut self.create else { return };
        if idea.trim().is_empty() {
            c.error = Some(empty);
        } else {
            c.error = None;
            c.stage = Stage::Plan(starter::plan(&idea, &c.parent));
        }
        cx.notify();
    }

    pub fn create_edit_idea(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = &mut self.create {
            c.stage = Stage::Idea;
            c.error = None;
        }
        cx.notify();
    }

    /// "Change folder": where new projects go. The choice is kept for the next ones.
    pub fn create_change_parent(&mut self, cx: &mut Context<Self>) {
        let rx = moe_ui::platform::platform(cx).pick_paths(cx, moe_ui::platform::PickPaths { files: false, directories: true, multiple: false, prompt: Some(self.i18n.t("pick-folder")) });
        cx.spawn(async move |this, cx| {
            if let Some(p) = rx.await.and_then(|v| v.into_iter().next()) {
                this.update(cx, |this, cx| {
                    let idea = this.create_input.read(cx).value().to_string();
                    if let Some(c) = &mut this.create {
                        c.parent = p;
                        if let Stage::Plan(_) = c.stage {
                            c.stage = Stage::Plan(starter::plan(&idea, &c.parent));
                        }
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// "Looks good, start": the user said yes. The Host writes the folder, then the orchestrator starts with the brief.
    pub fn create_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.create else { return };
        let Stage::Plan(plan) = std::mem::replace(&mut c.stage, Stage::Working) else {
            return;
        };
        let lang = self.i18n.lang;
        tracing::info!(idea = %plan.idea, folder = %plan.folder().display(), "create confirmed");
        let reply = {
            let plan = plan.clone();
            self.hcall_async("door_create_project", move |host| host.create_project(&plan, lang))
        };
        cx.spawn(async move |this, cx| {
            let made = reply.await;
            this.update(cx, |this, cx| this.create_done(plan, made, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn create_done(&mut self, plan: Plan, made: Option<Result<Created, starter::CreateError>>, cx: &mut Context<Self>) {
        let created = match made {
            Some(Ok(c)) => c,
            other => {
                let i = &self.i18n;
                let msg = match other {
                    Some(Err(starter::CreateError::Exists(_))) => i.ta("create-exists", &[("name", plan.name.as_str().into())]),
                    Some(Err(e)) => i.ta("create-failed", &[("reason", e.to_string().into())]),
                    _ => i.ta("create-failed", &[("reason", "the Host is gone".into())]),
                };
                tracing::warn!(%msg, "create failed");
                if let Some(c) = &mut self.create {
                    c.stage = Stage::Plan(plan);
                    c.error = Some(msg);
                }
                cx.notify();
                return;
            }
        };
        let folder = created.folder.clone();
        self.sync_mirror_later(cx);
        self.collapsed.remove(&folder);
        self.cwd.clone_from(&folder);
        self.save_settings();
        self.discover_worktrees(folder.clone(), cx);
        // The orchestrator starts with the idea, what Moe did and the cards: nothing else to type.
        let brief = starter::brief(&created.plan, &self.i18n, &created.cards);
        self.spawn_coordinator(folder, Some(brief), cx).detach();
        let ids = SetupId::for_kind(created.plan.kind);
        if let Some(c) = &mut self.create {
            c.error = None;
            c.stage = Stage::Setup(SetupView { created, states: ids.iter().map(|i| (*i, None)).collect(), confirmed: HashSet::new(), copied: None, serve_tab: None });
        }
        self.recheck_setup(cx);
        cx.notify();
    }

    /// Looks at the steps the user is doing, then again every couple of seconds until all are done or the screen is left.
    fn recheck_setup(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let ids: Vec<SetupId> = match this.update(cx, |this, _| match this.create.as_ref().map(|c| &c.stage) {
                    Some(Stage::Setup(s)) if !s.all_done() => Some(s.states.iter().map(|(i, _)| *i).collect()),
                    _ => None,
                }) {
                    Ok(Some(ids)) => ids,
                    _ => return,
                };
                let seen = cx.background_executor().spawn(async move { ids.into_iter().map(|i| (i, i.check())).collect::<Vec<_>>() }).await;
                let alive = this
                    .update(cx, |this, cx| {
                        let Some(Stage::Setup(s)) = this.create.as_mut().map(|c| &mut c.stage) else { return false };
                        for (id, st) in seen {
                            if let Some(slot) = s.states.iter_mut().find(|(i, _)| *i == id) {
                                slot.1 = Some(st);
                            }
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    return;
                }
                cx.background_executor().timer(RECHECK).await;
            }
        })
        .detach();
    }

    /// The step's button: opens the page, or copies the command.
    pub fn setup_act(&mut self, id: SetupId, cx: &mut Context<Self>) {
        let Some(action) = id.action() else { return };
        match action {
            SetupAction::Open(url) => {
                if let Err(e) = moe_ui::platform::platform(cx).open_path(std::ffi::OsStr::new(url)) {
                    tracing::warn!(url, error = %e, "could not open the page");
                }
            }
            SetupAction::Run(cmd) => self.setup_run(id, cmd),
        }
        cx.notify();
    }

    /// Moe types `cmd` in a terminal tab of the project's orchestrator (the mechanism of the agent's terminal tools), where the user
    /// sees it and can stop it. A second click while it runs does nothing.
    fn setup_run(&mut self, id: SetupId, cmd: &str) {
        let Some(Stage::Setup(s)) = self.create.as_ref().map(|c| &c.stage) else { return };
        if s.serve_tab.is_some() {
            return;
        }
        let folder = s.created.folder.clone();
        let Some(sid) = self.coordinator(&folder).and_then(|c| self.sessions().get(c)).map(moe_proto::SessionRead::id) else {
            let msg = self.i18n.t("setup-serve-no-chat");
            if let Some(c) = &mut self.create {
                c.error = Some(msg);
            }
            return;
        };
        let title = Some(cmd.to_string());
        match self.open_term_tab(sid, &folder, title, false, 30, 110) {
            Ok(tab) => {
                tracing::info!(sid, tab, cmd, step = ?id, "setup step started in a terminal tab");
                if let Some(t) = self.panels.terms.get(&sid).and_then(|v| v.iter().find(|t| t.id == tab)) {
                    t.term.write(format!("{cmd}\r").as_bytes());
                }
                if let Some(Stage::Setup(s)) = self.create.as_mut().map(|c| &mut c.stage) {
                    s.serve_tab = Some((sid, tab));
                }
                if let Some(c) = &mut self.create {
                    c.error = None;
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not open a terminal tab");
                if let Some(c) = &mut self.create {
                    c.error = Some(self.i18n.ta("create-failed", &[("reason", e.to_string().into())]));
                }
            }
        }
    }

    /// "Stop": Ctrl-C in the tab Moe opened.
    pub fn setup_stop(&mut self, cx: &mut Context<Self>) {
        let Some(Stage::Setup(s)) = self.create.as_mut().map(|c| &mut c.stage) else { return };
        if let Some((sid, tab)) = s.serve_tab.take()
            && let Some(t) = self.panels.terms.get(&sid).and_then(|v| v.iter().find(|t| t.id == tab))
        {
            t.term.write(b"\x03");
        }
        cx.notify();
    }

    /// The small "copy the command" link in the details.
    pub fn setup_copy(&mut self, id: SetupId, cx: &mut Context<Self>) {
        let Some(cmd) = id.copy_command() else { return };
        let Some(Stage::Setup(s)) = self.create.as_mut().map(|c| &mut c.stage) else { return };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(cmd.replace("{folder}", &s.created.folder.display().to_string())));
        s.copied = Some(id);
        cx.notify();
    }

    /// "I did it", for the steps Moe cannot see from here.
    pub fn setup_confirm(&mut self, id: SetupId, cx: &mut Context<Self>) {
        if let Some(Stage::Setup(s)) = self.create.as_mut().map(|c| &mut c.stage) {
            s.confirmed.insert(id);
        }
        cx.notify();
    }

    /// Leaves the setup list for the new project's board.
    pub fn create_open_board(&mut self, cx: &mut Context<Self>) {
        if let Some(Stage::Setup(s)) = self.create.take().map(|c| c.stage) {
            self.open_board(s.created.folder, cx);
        }
    }
}
