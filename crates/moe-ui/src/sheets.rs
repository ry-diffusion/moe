//! The sheets of the board: the queue and its limits, the team, the Autopilot, the rules, the base branch and the pull requests that are watched;
//! the tab of the decisions; and the move of all the sessions of a project to another engine. What was read for them, what is typed, and the
//! commands. What they look like is in `view/sheets.rs`.

use std::collections::{BTreeMap, HashMap};

use moe_proto::{
    BoardSettings, CodeMap, Command, CouncilDecisionView, CouncilDecisions, CouncilPick, Diary,
    Engine, Engines, MachineWorkers, MachineWorkersList, MapState, MigrateScope, Preference,
    ProjectFiles, ProjectRules, Reply, SettingsValues, SourceFile, SymbolKind, SymbolUses,
    TeamPick, WatcherView, Watchers, Worktrees,
};
use rune::TextEdit;
use rune::machine::Attempt;

use crate::app::{State, Surface};
use crate::board::{Section, refused, write};
use crate::load::LoadError;
use crate::model::{Event, Fetch, MAP_AFTER, MAP_AGAIN_AFTER, Model, Patience, Read, decode};
use crate::project;
use crate::settings::Ask;
use crate::writes::Pending;

/// The roles of a project's team, and the ones of its council, as the protocol names them.
pub const TEAM: [&str; 3] = ["orchestrator", "worker", "reviewer"];
pub const COUNCIL: [&str; 4] = {
    let all = moe_core::member::MEMBERS;
    [all[0].0, all[1].0, all[2].0, all[3].0]
};
/// What ends the wait for a pull request.
pub const TRIGGERS: [&str; 4] = ["checks_finished", "checks_failed", "review", "closed"];
/// The most workers of a project (`moe_host`).
pub const PROJECT_MAX: u32 = 10;

/// A file, by the copy of the project it is in and its path there.
pub type Place = (Option<String>, String);

/// What was read for the sheets, of one project. No event tells of most of it, so it is read again each time its sheet opens.
#[derive(Debug, Default)]
pub struct Sheets {
    of: Option<String>,
    pub watchers: Fetch<Vec<WatcherView>>,
    pub council: Fetch<Vec<CouncilDecisionView>>,
    pub rules: Fetch<String>,
    /// What happened in each project that was asked about. What is read of another project does not take it away: the overview of one may stay
    /// beside it.
    diaries: HashMap<String, Fetch<Diary>>,
    pub files: Fetch<ProjectFiles>,
    /// The copy they are of.
    copy: Option<String>,
    pub trees: Fetch<Worktrees>,
    /// The map of the symbols, with what was looked for in it.
    pub map: Fetch<CodeMap>,
    looked: (String, Option<SymbolKind>),
    /// When it is asked for again: other words were typed, or it is still being made.
    pub(crate) map_at: Option<f64>,
    /// The symbols that were opened, by their ids: going back shows what was there.
    pub symbols: HashMap<String, Fetch<SymbolUses>>,
    pub file: Option<(Place, Fetch<SourceFile>)>,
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
                diaries: std::mem::take(&mut self.diaries),
                ..Self::default()
            };
        }
    }

    /// What happened in this project. `None`: nobody asked.
    pub fn diary(&self, project: &str) -> Option<&Fetch<Diary>> {
        self.diaries.get(project)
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
            Read::Diary(p) => {
                let one = self.diaries.entry(p.clone()).or_default();
                one.begin(attempt, now, quiet);
            }
            Read::Trees(p) => {
                self.about(p);
                self.trees.begin(attempt, now, quiet);
            }
            Read::Files(p, copy) => {
                self.about(p);
                if self.copy != *copy {
                    (self.files, self.copy) = (Fetch::default(), copy.clone());
                }
                self.files.begin(attempt, now, quiet);
            }
            Read::CodeMap(p, words, kind) => {
                self.about(p);
                (self.looked, self.map_at) = ((words.clone(), *kind), None);
                self.map.begin(attempt, now, quiet);
            }
            Read::Symbol(p, id) => {
                self.about(p);
                let one = self.symbols.entry(id.clone()).or_default();
                one.begin(attempt, now, quiet);
            }
            Read::Source(p, copy, path) => {
                self.about(p);
                let place = (copy.clone(), path.clone());
                let same = self.file.take().filter(|f| f.0 == place);
                let new = || (place, Fetch::default());
                let (_, text) = self.file.insert(same.unwrap_or_else(new));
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
            Read::Diary(p) => {
                let all = answer.and_then(decode::<Diary>);
                let to = self.diaries.get_mut(p);
                to.is_some_and(|f| f.load.finish(attempt, all))
            }
            Read::Trees(_) => {
                let all = answer.and_then(decode::<Worktrees>);
                self.trees.load.finish(attempt, all)
            }
            Read::CodeMap(..) => {
                let map = answer.and_then(decode::<CodeMap>);
                self.map.load.finish(attempt, map)
            }
            Read::Symbol(_, id) => {
                let one = answer.and_then(decode::<SymbolUses>);
                let to = self.symbols.get_mut(id);
                to.is_some_and(|f| f.load.finish(attempt, one))
            }
            Read::Files(..) => {
                let all = answer.and_then(decode::<ProjectFiles>);
                self.files.load.finish(attempt, all)
            }
            Read::Source(..) => {
                let text = answer.and_then(decode::<SourceFile>);
                let file = self.file.as_mut();
                file.is_some_and(|f| f.1.load.finish(attempt, text))
            }
            _ => false,
        }
    }

    /// The file has what was sent, before it is read again: with the old text here, the page would go back to it for a moment.
    pub(crate) fn saved(&mut self, save: &Command) {
        let open = self.open_file(save).is_some();
        let file = self.file.as_mut().filter(|_| open);
        if let Command::SaveSourceFile { text, .. } = save
            && let Some(file) = file.and_then(|f| f.1.load.shown_mut())
        {
            file.text.clone_from(text);
        }
    }

    /// The file this save is of, to read it again while it is the open one: any other would take its place.
    pub(crate) fn open_file(&self, save: &Command) -> Option<Read> {
        let Command::SaveSourceFile {
            project,
            copy,
            path,
            ..
        } = save
        else {
            return None;
        };
        let open = &self.file.as_ref()?.0;
        let is = self.of.as_ref() == Some(project) && (&open.0, &open.1) == (copy, path);
        is.then(|| Read::Source(project.clone(), copy.clone(), path.clone()))
    }

    pub(crate) fn tick(&mut self, now: f64) -> bool {
        let project = self.watchers.tick(now) | self.council.tick(now) | self.rules.tick(now);
        let files = self.files.tick(now)
            | self.trees.tick(now)
            | self.map.tick(now)
            | self
                .symbols
                .values_mut()
                .fold(false, |is, f| is | f.tick(now))
            | self.file.as_mut().is_some_and(|f| f.1.tick(now));
        project | files | self.machines.tick(now) | self.engines.tick(now)
    }

    pub(crate) fn due(&self) -> Option<f64> {
        let all = [
            self.watchers.due(),
            self.council.due(),
            self.rules.due(),
            self.files.due(),
            self.trees.due(),
            self.map.due(),
            self.symbols
                .values()
                .filter_map(Fetch::due)
                .min_by(f64::total_cmp),
            self.file.as_ref().and_then(|f| f.1.due()),
            self.machines.due(),
            self.engines.due(),
        ];
        all.into_iter().flatten().min_by(f64::total_cmp)
    }

    /// What did not come because there was no connection.
    pub(crate) fn lost(&self) -> Vec<Read> {
        let of = self.of.clone().unwrap_or_default();
        let file = self.file.as_ref().filter(|f| f.1.load.is_offline());
        let file =
            file.map(|((copy, path), _)| Read::Source(of.clone(), copy.clone(), path.clone()));
        let symbols = self.symbols.iter().filter(|(_, f)| f.load.is_offline());
        let symbols: Vec<_> = symbols
            .map(|(id, _)| Read::Symbol(of.clone(), id.clone()))
            .collect();
        let diaries = self.diaries.iter().filter(|(_, f)| f.load.is_offline());
        let diaries: Vec<_> = diaries.map(|(p, _)| Read::Diary(p.clone())).collect();
        let map = self.map.load.is_offline().then(|| self.map_of(of.clone()));
        let all = [
            (
                self.files.load.is_offline(),
                Read::Files(of.clone(), self.copy.clone()),
            ),
            (self.trees.load.is_offline(), Read::Trees(of.clone())),
            (self.machines.load.is_offline(), Read::Machines),
            (self.engines.load.is_offline(), Read::Engines),
            (self.watchers.load.is_offline(), Read::Watchers(of.clone())),
            (self.council.load.is_offline(), Read::Council(of.clone())),
            (self.rules.load.is_offline(), Read::Rules(of)),
        ];
        let lost = all.into_iter().filter(|(lost, _)| *lost);
        lost.map(|(_, read)| read)
            .chain(file)
            .chain(symbols)
            .chain(diaries)
            .chain(map)
            .collect()
    }

    fn map_of(&self, project: String) -> Read {
        Read::CodeMap(project, self.looked.0.clone(), self.looked.1)
    }

    /// Other words are looked for in the map, a moment after the last letter.
    pub(crate) fn look(&mut self, words: String, kind: Option<SymbolKind>, at: f64) {
        if self.looked != (words.clone(), kind) {
            (self.looked, self.map_at) = ((words, kind), Some(at));
        }
    }

    /// While the map is being made nothing tells how far it is, and once it is made nothing tells that the files changed: it is asked for
    /// again.
    pub(crate) fn map_came(&mut self, now: f64) {
        let after = match self.map.shown().map(|m| &m.state) {
            Some(MapState::Getting { .. } | MapState::Reading) => MAP_AFTER,
            Some(MapState::Ready { .. }) => MAP_AGAIN_AFTER,
            _ => return,
        };
        self.map_at.get_or_insert(now + after);
    }

    /// Nobody looks at the map.
    pub(crate) fn leave_map(&mut self) {
        let made = |m: &CodeMap| matches!(m.state, MapState::Ready { .. });
        if self.map.shown().is_some_and(made) {
            self.map_at = None;
        }
    }

    pub(crate) fn map_again(&self, now: f64) -> Option<Read> {
        self.map_at.filter(|at| now >= *at)?;
        self.of.clone().map(|of| self.map_of(of))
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
            Command::SaveSourceFile { project, copy, .. } => {
                let listed = self.of.as_ref() == Some(project) && self.copy == *copy;
                let all = listed.then(|| Read::Files(project.clone(), copy.clone()));
                all.into_iter().chain(self.open_file(cmd)).collect()
            }
            Command::SetCodeMap { project, on } if self.of.as_ref() == Some(project) => {
                // Of a map that is gone nothing is true any more.
                if !on {
                    self.symbols.clear();
                }
                vec![self.map_of(project.clone())]
            }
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
    // A given grade leaves the saved model as it is; with none given, the command says the model.
    let pick = |to: &mut BoardSettings,
                council: bool,
                role: &str,
                agent: &Option<String>,
                model: &Option<String>,
                grade: &Option<String>| {
        let all = if council {
            &mut to.council
        } else {
            &mut to.team
        };
        let one = all.entry(role.to_string()).or_default();
        one.agent.clone_from(agent);
        if grade.is_none() {
            one.model.clone_from(model);
        }
        if role != "worker" {
            let next = to.next.entry(role.to_string()).or_default();
            next.grade = grade.clone().filter(|g| !g.is_empty());
        }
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
            grade,
        } if project == of => pick(to, false, role, agent, model, grade),
        Command::SetCouncilPick {
            project,
            role,
            agent,
            model,
            grade,
        } if project == of => pick(to, true, role, agent, model, grade),
        Command::SetMemberSkill {
            project,
            member,
            skill,
        } if project == of => match skill.is_empty() {
            true => _ = to.member_skills.remove(member),
            false => _ = to.member_skills.insert(member.clone(), skill.clone()),
        },
        Command::SetMemberAsk { project, on } if project == of => to.member_ask_off = !on,
        Command::SetPreference {
            preference: Preference::ExecutorModelSeen { project: Some(p) },
        } if p == of => to.dropped_model = None,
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
            let grade = is.next.get(role).and_then(|n| n.grade.clone());
            (role.clone(), pick.agent, pick.model, grade)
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
                let (role, agent, model, grade) = picked(&is.team, role);
                Command::SetTeamPick {
                    project,
                    role,
                    agent,
                    model,
                    grade,
                }
            }
            Command::SetCouncilPick { role, .. } => {
                let (role, agent, model, grade) = picked(&is.council, role);
                Command::SetCouncilPick {
                    project,
                    role,
                    agent,
                    model,
                    grade,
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
    pub watch: Watch,
    pub rules: Rules,
    /// The field of the skill of each member of the council, in the order of [`COUNCIL`].
    pub skills: [TextEdit; 4],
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

/// Reads again what this part of the settings of the project shows.
pub(crate) fn read(s: &mut State, now: f64, of: Section) {
    let Some(project) = s.model.board.clone() else {
        return;
    };
    if of == Section::Rules && s.sheets.rules.of != s.model.board {
        s.sheets.rules = Rules {
            of: s.model.board.clone(),
            ..Rules::default()
        };
    }
    let settings = Read::Board(project.clone());
    let all = match of {
        Section::Work => vec![
            settings,
            Read::Machines,
            Read::Settings(Ask::Machines),
            Read::Settings(Ask::Workers),
        ],
        Section::Team => vec![settings, Read::Engines],
        Section::Base => vec![settings, Read::Branches(project)],
        Section::Rules => vec![Read::Rules(project)],
        Section::Watch => vec![Read::Watchers(project)],
        Section::Decisions => vec![Read::Council(project)],
        Section::About => vec![],
    };
    for read in all {
        s.send(now, Event::Again(read));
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

/// The skill a member of the council has loaded: what is written in its field, or, with `None`, the one it starts with.
pub fn pick_skill(s: &mut State, now: f64, member: usize, written: Option<()>) {
    let skill = match written {
        Some(()) => s.sheets.skills[member].text.trim().to_string(),
        None => String::new(),
    };
    if written.is_some() && skill.is_empty() {
        return;
    }
    s.sheets.skills[member] = TextEdit::default();
    set(s, now, |project, _| Command::SetMemberSkill {
        project,
        member: COUNCIL[member].into(),
        skill,
    });
}

/// Whether the agents of the project may ask its council.
pub(crate) fn turn_ask(s: &mut State, now: f64) {
    set(s, now, |project, is| Command::SetMemberAsk {
        project,
        on: is.member_ask_off,
    });
}

pub(crate) fn turn_council(s: &mut State, now: f64) {
    set(s, now, |project, is| Command::SetFsd {
        project,
        on: !is.fsd,
    });
}

pub(crate) fn base(s: &mut State, now: f64, branch: String) {
    set(s, now, |project, _| Command::SetBaseBranch {
        project,
        branch,
    });
}

/// Another engine for a role, of the team or of the council. Its profile goes with it; a model by its name was of the other one.
pub(crate) fn pick_engine(s: &mut State, now: f64, role: &str, agent: Option<&str>) {
    let (agent, role) = (agent.map(String::from), role.to_string());
    set(s, now, |project, is| {
        let grade = is.next.get(&role).and_then(|n| n.grade.clone());
        pick_of(project, role, agent, grade)
    });
}

/// The profile of a role, on the engine it has.
pub(crate) fn pick_profile(s: &mut State, now: f64, role: &str, grade: String) {
    let role = role.to_string();
    set(s, now, |project, is| {
        let all = if COUNCIL.contains(&role.as_str()) {
            &is.council
        } else {
            &is.team
        };
        let agent = all.get(&role).and_then(|p| p.agent.clone());
        pick_of(project, role, agent, Some(grade))
    });
}

fn pick_of(project: String, role: String, agent: Option<String>, grade: Option<String>) -> Command {
    let model = None;
    if COUNCIL.contains(&role.as_str()) {
        Command::SetCouncilPick {
            project,
            role,
            agent,
            model,
            grade,
        }
    } else {
        Command::SetTeamPick {
            project,
            role,
            agent,
            model,
            grade,
        }
    }
}

/// The person read that the model saved for the executors is not used any more.
pub(crate) fn seen_dropped(s: &mut State, now: f64) {
    set(s, now, |project, _| Command::SetPreference {
        preference: Preference::ExecutorModelSeen {
            project: Some(project),
        },
    });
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
