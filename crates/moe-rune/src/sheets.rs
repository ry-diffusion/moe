//! The sheets of the board: the queue and its limits, the team, the Autopilot, the rules, the base branch and the pull requests that are watched;
//! the tab of the decisions; and the move of all the sessions of a project to another engine. What was read for them, what is typed, and the
//! commands. What they look like is in `view/sheets.rs`.

use std::collections::BTreeMap;

use moe_proto::{
    AdrInfo, Adrs, BoardSettings, Command, CouncilDecisionView, CouncilDecisions, CouncilPick,
    Engine, Engines, MachineWorkers, MachineWorkersList, Markdown, MigrateScope, ProjectRules,
    Reply, SettingsValues, TeamPick, WatcherView, Watchers,
};
use rune::TextEdit;
use rune::machine::Attempt;

use crate::app::{State, Surface};
use crate::board::{refused, write};
use crate::load::LoadError;
use crate::model::{Event, Fetch, Model, Patience, Read, decode};
use crate::project;
use crate::writes::Pending;

/// The roles of a project's team, and the ones of its council, as the protocol names them.
pub const TEAM: [&str; 3] = ["orchestrator", "worker", "reviewer"];
pub const COUNCIL: [&str; 3] = moe_core::council::ROLES;
/// What ends the wait for a pull request.
pub const TRIGGERS: [&str; 4] = ["checks_finished", "checks_failed", "review", "closed"];
/// The most workers of a project, and of a machine (`moe_host`).
pub const PROJECT_MAX: u32 = 10;
pub const MACHINE_MAX: u32 = 64;

/// What was read for the sheets, of one project. No event tells of most of it, so it is read again each time its sheet opens.
#[derive(Debug, Default)]
pub struct Sheets {
    of: Option<String>,
    pub watchers: Fetch<Vec<WatcherView>>,
    pub council: Fetch<Vec<CouncilDecisionView>>,
    pub rules: Fetch<String>,
    pub adrs: Fetch<Vec<AdrInfo>>,
    pub adr: Option<(u32, Fetch<String>)>,
    /// These two are of the Host, whatever the project.
    pub machines: Fetch<Vec<MachineWorkers>>,
    pub engines: Fetch<Vec<Engine>>,
}

impl Sheets {
    /// The project what is here is of. Of another one, nothing stays.
    fn about(&mut self, project: &str) {
        if self.of.as_deref() != Some(project) {
            *self = Self {
                of: Some(project.into()),
                machines: std::mem::take(&mut self.machines),
                engines: std::mem::take(&mut self.engines),
                ..Self::default()
            };
        }
    }

    pub(crate) fn begin(&mut self, read: &Read, attempt: Attempt, now: f64) {
        let quiet = Patience::Quiet;
        match read {
            Read::Machines => self.machines.begin(attempt, now, quiet),
            Read::Engines => self.engines.begin(attempt, now, quiet),
            Read::Watchers(p) => {
                self.about(p);
                self.watchers.begin(attempt, now, quiet);
            }
            Read::Council(p) => {
                self.about(p);
                self.council.begin(attempt, now, quiet);
            }
            Read::Rules(p) => {
                self.about(p);
                self.rules.begin(attempt, now, quiet);
            }
            Read::Adrs(p) => {
                self.about(p);
                self.adrs.begin(attempt, now, quiet);
            }
            Read::Adr(p, number) => {
                self.about(p);
                let same = self.adr.take().filter(|a| a.0 == *number);
                let (_, text) = self.adr.insert(same.unwrap_or((*number, Fetch::default())));
                text.begin(attempt, now, quiet);
            }
            _ => {}
        }
    }

    /// Takes the answer to `attempt`; false when it is late.
    pub(crate) fn finish(
        &mut self,
        read: &Read,
        attempt: Attempt,
        answer: Result<Reply, LoadError>,
    ) -> bool {
        match read {
            Read::Machines => {
                let all = answer.and_then(decode::<MachineWorkersList>);
                self.machines.load.finish(attempt, all.map(|m| m.machines))
            }
            Read::Engines => {
                let all = answer.and_then(decode::<Engines>);
                self.engines.load.finish(attempt, all.map(|e| e.engines))
            }
            Read::Watchers(_) => {
                let all = answer.and_then(decode::<Watchers>);
                self.watchers.load.finish(attempt, all.map(|w| w.watchers))
            }
            Read::Council(_) => {
                let all = answer.and_then(decode::<CouncilDecisions>);
                let all = all.map(|c| {
                    let mut all = c.decisions;
                    all.sort_by_key(|d| std::cmp::Reverse((d.at, d.id)));
                    all
                });
                self.council.load.finish(attempt, all)
            }
            Read::Rules(_) => {
                let text = answer.and_then(decode::<ProjectRules>).map(|r| r.text);
                self.rules.load.finish(attempt, text)
            }
            Read::Adrs(_) => {
                let all = answer.and_then(decode::<Adrs>).map(|a| {
                    let mut all = a.adrs;
                    all.sort_by_key(|a| std::cmp::Reverse(a.number));
                    all
                });
                self.adrs.load.finish(attempt, all)
            }
            Read::Adr(..) => {
                let text = answer.and_then(decode::<Markdown>).map(|m| m.markdown);
                let adr = self.adr.as_mut();
                adr.is_some_and(|a| a.1.load.finish(attempt, text))
            }
            _ => false,
        }
    }

    pub(crate) fn tick(&mut self, now: f64) -> bool {
        let project = self.watchers.tick(now) | self.council.tick(now) | self.rules.tick(now);
        let adrs = self.adrs.tick(now) | self.adr.as_mut().is_some_and(|a| a.1.tick(now));
        project | adrs | self.machines.tick(now) | self.engines.tick(now)
    }

    pub(crate) fn due(&self) -> Option<f64> {
        let all = [
            self.watchers.due(),
            self.council.due(),
            self.rules.due(),
            self.adrs.due(),
            self.adr.as_ref().and_then(|a| a.1.due()),
            self.machines.due(),
            self.engines.due(),
        ];
        all.into_iter().flatten().min_by(f64::total_cmp)
    }

    /// What did not come because there was no connection.
    pub(crate) fn lost(&self) -> Vec<Read> {
        let of = self.of.clone().unwrap_or_default();
        let adr = self.adr.as_ref();
        let all = [
            (self.machines.load.is_offline(), Read::Machines),
            (self.engines.load.is_offline(), Read::Engines),
            (self.watchers.load.is_offline(), Read::Watchers(of.clone())),
            (self.council.load.is_offline(), Read::Council(of.clone())),
            (self.rules.load.is_offline(), Read::Rules(of.clone())),
            (self.adrs.load.is_offline(), Read::Adrs(of.clone())),
            (
                adr.is_some_and(|a| a.1.load.is_offline()),
                Read::Adr(of, adr.map_or(0, |a| a.0)),
            ),
        ];
        let lost = all.into_iter().filter(|(lost, _)| *lost);
        lost.map(|(_, read)| read).collect()
    }

    /// What the Host did, from its answer to the command.
    pub(crate) fn done(&mut self, cmd: &Command) -> Vec<Read> {
        let of = self.of.clone();
        let again = |read: fn(String) -> Read| of.clone().map(read).into_iter().collect();
        match cmd {
            Command::SetMachineWorkerLimit { .. } => {
                if let Some(all) = self.machines.load.shown_mut() {
                    limit_machine(cmd, all);
                }
                vec![Read::Machines]
            }
            // What holds the cards of the board is another thing now.
            Command::SetWorkerLimit { .. } | Command::SetTaskPlace { .. }
                if self.machines.shown().is_some() =>
            {
                vec![Read::Machines]
            }
            Command::WatchPr { project, .. } => vec![Read::Watchers(project.clone())],
            Command::PauseWatcher { .. } | Command::RemoveWatcher { .. } => again(Read::Watchers),
            Command::CouncilOverturn { decision } => {
                self.overturned(*decision);
                again(Read::Council)
            }
            Command::SetProjectRules { project, text } => {
                if self.of.as_ref() == Some(project)
                    && let Some(shown) = self.rules.load.shown_mut()
                {
                    shown.clone_from(text);
                }
                vec![Read::Rules(project.clone())]
            }
            _ => Vec::new(),
        }
    }

    fn overturned(&mut self, id: i64) -> bool {
        let all = self.council.load.shown_mut();
        let one = all.and_then(|all| all.iter_mut().find(|d| d.id == id));
        one.is_some_and(|d| !std::mem::replace(&mut d.overturned, true))
    }
}

fn limit_machine(cmd: &Command, all: &mut [MachineWorkers]) {
    if let Command::SetMachineWorkerLimit { machine, limit } = cmd
        && let Some(m) = all.iter_mut().find(|m| m.machine == *machine)
    {
        m.limit = *limit;
    }
}

/// Does to the settings of this project's board what the Host will do. False when the command is about something else.
pub(crate) fn apply(cmd: &Command, of: &str, to: &mut BoardSettings) -> bool {
    let pick = |agent: &Option<String>, model: &Option<String>| TeamPick {
        agent: agent.clone(),
        model: model.clone(),
    };
    match cmd {
        Command::SetGate { on } => to.gate = *on,
        Command::SetStartQueue { project, on } if project == of => to.queue = *on,
        Command::SetWorkerLimit { project, limit } if project == of => to.worker_limit = *limit,
        // Without the Autopilot the Host says that the council is off, whatever was picked.
        Command::SetAutopilot { project, on } if project == of => {
            to.autopilot = *on;
            to.fsd &= *on;
        }
        Command::SetFsd { project, on } if project == of => to.fsd = *on && to.autopilot,
        Command::SetBaseBranch { project, branch } if project == of => {
            to.base = Some(branch.clone());
        }
        Command::SetTeamPick {
            project,
            role,
            agent,
            model,
        } if project == of => {
            to.team.insert(role.clone(), pick(agent, model));
        }
        Command::SetCouncilPick {
            project,
            role,
            agent,
            model,
        } if project == of => {
            to.council.insert(role.clone(), pick(agent, model));
        }
        _ => return false,
    }
    true
}

impl Model {
    /// The settings of the board on the screen, with the choices that were not answered yet.
    pub fn board_settings(&self) -> Option<BoardSettings> {
        let (of, mut now) = (self.board.as_ref()?, self.settings.shown()?.clone());
        for p in &self.pending {
            apply(&p.command, of, &mut now);
        }
        Some(now)
    }

    /// What takes a setting back: the same command with what is there before it.
    pub(crate) fn undo_setting(&self, cmd: &Command) -> Option<Command> {
        if let Command::SetMachineWorkerLimit { machine, .. } = cmd {
            let all = self.machines();
            let limit = all.iter().find(|m| m.machine == *machine)?.limit;
            let machine = machine.clone();
            return Some(Command::SetMachineWorkerLimit { machine, limit });
        }
        let (of, is) = (self.board.as_ref()?, self.board_settings()?);
        if !apply(cmd, of, &mut is.clone()) {
            return None;
        }
        let project = of.clone();
        let picked = |all: &BTreeMap<String, TeamPick>, role: &String| {
            let pick = all.get(role).cloned().unwrap_or_default();
            (role.clone(), pick.agent, pick.model)
        };
        Some(match cmd {
            Command::SetGate { .. } => Command::SetGate { on: is.gate },
            Command::SetStartQueue { .. } => Command::SetStartQueue {
                project,
                on: is.queue,
            },
            Command::SetWorkerLimit { .. } => Command::SetWorkerLimit {
                project,
                limit: is.worker_limit,
            },
            Command::SetAutopilot { .. } => Command::SetAutopilot {
                project,
                on: is.autopilot,
            },
            Command::SetFsd { .. } => Command::SetFsd {
                project,
                on: is.fsd,
            },
            Command::SetBaseBranch { .. } => Command::SetBaseBranch {
                project,
                branch: is.base?,
            },
            Command::SetTeamPick { role, .. } => {
                let (role, agent, model) = picked(&is.team, role);
                Command::SetTeamPick {
                    project,
                    role,
                    agent,
                    model,
                }
            }
            Command::SetCouncilPick { role, .. } => {
                let (role, agent, model) = picked(&is.council, role);
                Command::SetCouncilPick {
                    project,
                    role,
                    agent,
                    model,
                }
            }
            _ => return None,
        })
    }

    /// The same for the machines.
    pub fn machines(&self) -> Vec<MachineWorkers> {
        let mut all = self.sheets.machines.shown().cloned().unwrap_or_default();
        for p in &self.pending {
            limit_machine(&p.command, &mut all);
        }
        all
    }

    /// Somebody changed the settings, here or elsewhere. True when the screen shows it.
    pub(crate) fn settings_changed(&mut self, of: Option<&str>, to: &SettingsValues) -> bool {
        let here = of.is_none() || of == self.board.as_deref();
        let overturned = to.council_overturned;
        let mut changed = overturned.is_some_and(|id| self.sheets.overturned(id));
        if let Some(b) = self.settings.load.shown_mut().filter(|_| here) {
            let was = b.clone();
            b.autopilot = to.autopilot.unwrap_or(b.autopilot);
            b.gate = to.gate.unwrap_or(b.gate);
            b.fsd = to.fsd.unwrap_or(b.fsd) && b.autopilot;
            for (role, CouncilPick { agent, model }) in &to.council {
                let (agent, model) = (agent.clone(), model.clone());
                b.council.insert(role.clone(), TeamPick { agent, model });
            }
            changed |= *b != was;
        }
        changed
    }
}

/// What is typed and chosen in the sheets.
#[derive(Default)]
pub struct Form {
    /// The decisions are on the page of the board, in the place of the cards.
    pub decisions: bool,
    pub watch: Watch,
    pub rules: Rules,
    pub(crate) migrate: Migrate,
}

pub struct Watch {
    pub url: TextEdit,
    /// Which of [`TRIGGERS`] are on.
    pub on: [bool; TRIGGERS.len()],
    /// The write, and what the field had then.
    sent: Option<(u64, String)>,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            url: TextEdit::default(),
            // As in the current interface.
            on: [true, false, false, true],
            sent: None,
        }
    }
}

#[derive(Default)]
pub struct Rules {
    /// The project they are of.
    of: Option<String>,
    pub text: TextEdit,
    /// The text of the project that what is typed started from.
    pub(crate) was: Option<String>,
    /// The write, and the text it took.
    sent: Option<(u64, String)>,
}

impl Rules {
    pub(crate) fn changed(&self) -> bool {
        self.was.as_ref().is_some_and(|was| *was != self.text.text)
    }
}

pub(crate) struct Migrate {
    pub scope: MigrateScope,
    pub agent: Option<String>,
    pub model: Option<String>,
}

impl Default for Migrate {
    fn default() -> Self {
        Self {
            scope: MigrateScope::All,
            agent: None,
            model: None,
        }
    }
}

/// Whether it is about the board of the connection in use.
pub(crate) fn is_about(open: Surface) -> bool {
    use Surface::{Adr, Autopilot, Base, Queue, Rules, Team, Watch};
    matches!(
        open,
        Queue | Team | Autopilot | Rules | Base | Watch | Adr(_)
    )
}

/// Reads again what this sheet shows.
fn read(s: &mut State, now: f64, open: Surface) {
    let Some(of) = s.model.board.clone() else {
        return;
    };
    let settings = Read::Board(of.clone());
    let all = match open {
        Surface::Queue => vec![settings, Read::Machines],
        Surface::Team => vec![settings, Read::Engines],
        Surface::Autopilot => vec![settings],
        Surface::Base => vec![settings, Read::Branches(of)],
        Surface::Rules => vec![Read::Rules(of)],
        Surface::Watch => vec![Read::Watchers(of)],
        Surface::Adr(number) => vec![Read::Adr(of, number)],
        _ => vec![],
    };
    for read in all {
        s.send(now, Event::Again(read));
    }
}

pub(crate) fn show(s: &mut State, now: f64, open: Surface) {
    if open == Surface::Rules && s.sheets.rules.of != s.model.board {
        s.sheets.rules = Rules {
            of: s.model.board.clone(),
            ..Rules::default()
        };
    }
    s.surface = Some(open);
    read(s, now, open);
}

/// The cards or the decisions.
pub(crate) fn turn(s: &mut State, now: f64, decisions: bool) {
    s.sheets.decisions = decisions;
    if let Some(of) = s.model.board.clone().filter(|_| decisions) {
        s.send(now, Event::Again(Read::Council(of.clone())));
        s.send(now, Event::Again(Read::Adrs(of)));
    }
}

/// What the sheets do when an answer comes: the rules go in their box, and what was sent and taken leaves its own.
pub(crate) fn follow(s: &mut State) -> bool {
    let ended = |id: &u64, all: &[Pending]| !all.iter().any(|p| p.id == *id);
    let mut changed = false;
    let gone = |sent: &mut (u64, String)| ended(&sent.0, &s.model.pending);
    if let Some((id, url)) = s.sheets.watch.sent.take_if(gone) {
        // What was refused, or typed meanwhile, is still there.
        if !refused(s, id) && s.sheets.watch.url.text == url {
            s.sheets.watch.url = TextEdit::default();
        }
        changed = true;
    }
    let gone = |sent: &mut (u64, String)| ended(&sent.0, &s.model.pending);
    if let Some((id, text)) = s.sheets.rules.sent.take_if(gone) {
        if !refused(s, id) {
            // What was typed meanwhile is not saved: the sheet stays with it.
            if s.sheets.rules.text.text == text {
                s.surface.take_if(|open| *open == Surface::Rules);
            }
            s.sheets.rules.was = Some(text);
        }
        changed = true;
    }
    let known = s.model.sheets.rules.shown();
    let known = known.filter(|_| s.sheets.rules.of == s.model.sheets.of);
    let rules = &mut s.sheets.rules;
    if let Some(text) = known
        && rules.was.as_ref() != Some(text)
        && !rules.changed()
        && rules.sent.is_none()
    {
        rules.text = TextEdit::new(text);
        rules.was = Some(text.clone());
        changed = true;
    }
    changed
}

/// The rules of the project are others since the person began to write.
pub(crate) fn rules_differ(s: &State) -> bool {
    let (rules, known) = (&s.sheets.rules, s.model.sheets.rules.shown());
    rules.changed() && known.is_some_and(|k| rules.was.as_ref() != Some(k))
}

/// Leaves what was written for the rules the project has now.
pub(crate) fn take_theirs(s: &mut State) {
    if let Some(text) = s.model.sheets.rules.shown() {
        s.sheets.rules.text = TextEdit::new(text);
        s.sheets.rules.was = Some(text.clone());
    }
}

pub(crate) fn can_save_rules(s: &State) -> bool {
    s.model.local && s.sheets.rules.changed() && s.sheets.rules.sent.is_none()
}

/// The sheet stays until the Host took them: it may find something wrong in them.
pub(crate) fn save_rules(s: &mut State, now: f64) {
    let Some(project) = s.model.board.clone().filter(|_| can_save_rules(s)) else {
        return;
    };
    let text = s.sheets.rules.text.text.clone();
    let sent = text.clone();
    let id = write(s, now, Command::SetProjectRules { project, text });
    s.sheets.rules.sent = Some((id, sent));
}

/// Changes a setting of the board. Only on the computer where Moe runs.
fn set(s: &mut State, now: f64, command: impl FnOnce(String, BoardSettings) -> Command) {
    if let (true, Some(of), Some(is)) = (s.model.local, &s.model.board, s.model.board_settings()) {
        let command = command(of.clone(), is.clone());
        let mut to = is.clone();
        apply(&command, of, &mut to);
        if to != is {
            write(s, now, command);
        }
    }
}

pub(crate) fn turn_queue(s: &mut State, now: f64) {
    set(s, now, |project, is| Command::SetStartQueue {
        project,
        on: !is.queue,
    });
}

pub(crate) fn turn_autopilot(s: &mut State, now: f64) {
    set(s, now, |project, is| Command::SetAutopilot {
        project,
        on: !is.autopilot,
    });
}

pub(crate) fn turn_gate(s: &mut State, now: f64) {
    set(s, now, |_, is| Command::SetGate { on: !is.gate });
}

pub(crate) fn turn_council(s: &mut State, now: f64) {
    set(s, now, |project, is| Command::SetFsd {
        project,
        on: !is.fsd,
    });
}

pub(crate) fn limit(s: &mut State, now: f64, limit: u32) {
    set(s, now, |project, _| Command::SetWorkerLimit {
        project,
        limit,
    });
}

pub(crate) fn base(s: &mut State, now: f64, branch: String) {
    set(s, now, |project, _| Command::SetBaseBranch {
        project,
        branch,
    });
    s.surface = None;
}

/// The engine and the model of a role, of the team or of the council.
pub(crate) fn pick(s: &mut State, now: f64, role: &str, agent: Option<&str>, model: Option<&str>) {
    let (agent, model) = (agent.map(String::from), model.map(String::from));
    let (role, council) = (role.to_string(), COUNCIL.contains(&role));
    set(s, now, |project, _| {
        if council {
            Command::SetCouncilPick {
                project,
                role,
                agent,
                model,
            }
        } else {
            Command::SetTeamPick {
                project,
                role,
                agent,
                model,
            }
        }
    });
}

pub(crate) fn limit_of(s: &mut State, now: f64, machine: &str, limit: u32) {
    let all = s.model.machines();
    let other = all.iter().any(|m| m.machine == machine && m.limit != limit);
    if s.model.local && other && limit <= MACHINE_MAX {
        let machine = machine.to_string();
        write(s, now, Command::SetMachineWorkerLimit { machine, limit });
    }
}

/// Why the pull request cannot be watched yet, by its message.
pub(crate) fn cannot_watch(s: &State) -> Option<&'static str> {
    let w = &s.sheets.watch;
    if w.url.text.trim().is_empty() {
        Some("why-watch-empty")
    } else if !w.on.contains(&true) {
        Some("why-watch-trigger")
    } else {
        w.sent.as_ref().map(|_| "why-watch-sending")
    }
}

pub(crate) fn watch(s: &mut State, now: f64) {
    let Some(project) = s.model.board.clone() else {
        return;
    };
    if cannot_watch(s).is_some() {
        return;
    }
    let w = &s.sheets.watch;
    let on = TRIGGERS.iter().zip(w.on).filter(|(_, on)| *on);
    let command = Command::WatchPr {
        project,
        url: w.url.text.trim().to_string(),
        triggers: on.map(|(code, _)| (*code).into()).collect(),
    };
    let url = s.sheets.watch.url.text.clone();
    s.sheets.watch.sent = Some((write(s, now, command), url));
}

/// Starts the choice of where the sessions of the project go, from the beginning.
pub(crate) fn ask_migrate(s: &mut State, now: f64) {
    project::show(s, now, Surface::Migrate);
    s.sheets.migrate = Migrate::default();
    s.send(now, Event::Again(Read::Engines));
}

pub(crate) fn migrate(s: &mut State, now: f64) {
    let to = &s.sheets.migrate;
    let (Some(project), Some(agent)) = (project::project(s), to.agent.clone()) else {
        return;
    };
    let (scope, model) = (to.scope, to.model.clone());
    if s.model.local {
        s.surface = None;
        let command = Command::MigrateSessions {
            project,
            scope,
            agent,
            model,
        };
        write(s, now, command);
    }
}
