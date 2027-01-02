//! The settings (card MOE-1106, ADR 0168): their pages, what each one reads, and what the window knows of them. What the person types and picks
//! is in [`form`]; the pages are drawn by `view/settings`.
//!
//! No secret stays here. A token or an address that was typed goes out in its command and is forgotten, and a pairing code is kept only while it
//! is worth something and its page is open.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use moe_core::grade::{GRADES, spare_of};
use moe_kit::motion;
use moe_proto::{
    AccountEdit, Accounts, Command, ConnectionEdit, Connections, DeviceHistory, DeviceInfo,
    DevicesReply, MachineEdit, MachineSetup, MachineTest, MachineWorkersList, Machines,
    PairingCode, Plugins, Preference, Preferences, RemoteAccess, Reply, RuleFileText, RuleFiles,
    SecretText, TeamPick,
};
use rune::machine::Attempt;

use crate::load::LoadError;
use crate::model::{DEVICES_AFTER, Fetch, Model, Patience, TASKS_AFTER, decode};
use crate::tree::unix_now;
use crate::writes::Pending;

pub mod form;

/// How much of the history of the devices is shown.
const HISTORY: u32 = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    General,
    Work,
    Engines,
    Bots,
    Rules,
    Plugins,
    /// Every computer and phone, with who opens whom.
    Devices,
    Connections,
    Permissions,
    Advanced,
    /// The person's account. Only in the page of the central server, so it is in none of the parts.
    Account,
}

impl Page {
    /// The parts of the menu, each with the message of its name, as in the current app.
    pub const PARTS: [(&str, &[Page]); 4] = [
        ("set-sec-app", &[Page::General, Page::Work]),
        (
            "set-sec-agents",
            &[Page::Engines, Page::Bots, Page::Rules, Page::Plugins],
        ),
        (
            "set-sec-access",
            &[Page::Devices, Page::Connections, Page::Permissions],
        ),
        ("set-sec-advanced", &[Page::Advanced]),
    ];

    pub fn all() -> impl Iterator<Item = Page> {
        Self::PARTS.iter().flat_map(|(_, pages)| *pages).copied()
    }

    /// The message of its name.
    pub fn name(self) -> &'static str {
        match self {
            Page::General => "set-general",
            Page::Work => "set-work",
            Page::Engines => "set-engines",
            Page::Bots => "set-bots-page",
            Page::Rules => "set-rules",
            Page::Plugins => "set-plugins",
            Page::Devices => "set-devices-page",
            Page::Connections => "set-connections",
            Page::Permissions => "set-permissions-page",
            Page::Advanced => "set-advanced",
            Page::Account => "set-own",
        }
    }

    /// The key of its line in the menu.
    pub fn key(self) -> &'static str {
        match self {
            Page::General => "set-page-general",
            Page::Work => "set-page-work",
            Page::Engines => "set-page-engines",
            Page::Bots => "set-page-bots",
            Page::Rules => "set-page-rules",
            Page::Plugins => "set-page-plugins",
            Page::Devices => "set-page-devices",
            Page::Connections => "set-page-connections",
            Page::Permissions => "set-page-permissions",
            Page::Advanced => "set-page-advanced",
            Page::Account => "set-page-account",
        }
    }

    /// The messages the search of the settings looks in, besides its name.
    pub fn words(self) -> &'static [&'static str] {
        match self {
            Page::General => &[
                "set-appearance",
                "set-chat-style",
                "set-language",
                "set-keep-awake",
                "set-notifications",
                "set-progress-in-header",
            ],
            Page::Work => &[
                "set-thinking-display",
                "set-thinking",
                "set-tasks-full",
                "set-orchestrator",
                "set-auto-archive",
                "set-notice-minutes",
            ],
            Page::Engines => &[
                "set-default-engine",
                "ui-team-roles",
                "set-grades",
                "set-auto",
                "set-limit-title",
                "set-sign-title",
                "set-cli-status",
                "set-account-add",
            ],
            Page::Bots => &["set-bots-title", "set-bot-instructions"],
            Page::Rules => &["set-rules-hint"],
            Page::Plugins => &["set-plugins-hint", "set-open-plugins", "set-plugin-new"],
            Page::Devices => &[
                "set-machines-page",
                "set-remote-page",
                "mesh-add-phone",
                "mesh-add-computer",
                "set-connect",
                "set-workers",
                "set-heavy-slots",
                "set-gate-slots",
                "set-build-cores",
                "set-remote-pair",
                "set-remote-accept",
                "mesh-title",
                "set-remote-origins",
                "set-history",
            ],
            Page::Connections => &["set-push", "gh-set-title"],
            Page::Permissions => &["set-permissions-hint"],
            Page::Advanced => &[
                "set-blast-radius",
                "set-run-task",
                "set-auto-continue",
                "set-io-warning",
                "set-move-conversations",
                "set-notices",
            ],
            Page::Account => &[
                "own-name",
                "own-photo",
                "own-ways",
                "own-computers",
                "own-devices",
                "own-people",
                "own-invites",
            ],
        }
    }

    /// What it is made of.
    pub fn asks(self) -> &'static [Ask] {
        match self {
            Page::General | Page::Work | Page::Permissions | Page::Advanced => &[Ask::Preferences],
            Page::Engines | Page::Bots => &[Ask::Preferences, Ask::Accounts],
            Page::Rules => &[Ask::Rules],
            Page::Plugins => &[Ask::Plugins],
            Page::Devices if OTHER_MOES => &[
                Ask::Remote,
                Ask::Devices,
                Ask::Machines,
                Ask::Workers,
                Ask::History,
                Ask::Connections,
            ],
            Page::Devices => &[
                Ask::Remote,
                Ask::Devices,
                Ask::Machines,
                Ask::Workers,
                Ask::History,
            ],
            Page::Connections => &[Ask::Preferences],
            Page::Account => &[],
        }
    }
}

/// Connecting to another Moe is only in development builds until the review of the remote path passes (ADR 0049, ADR 0168).
pub const OTHER_MOES: bool = cfg!(debug_assertions);

/// Something the settings read. All of them are asked again by themselves when the connection is back.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    Preferences,
    Accounts,
    Rules,
    /// The text of this file.
    Rule(String),
    Plugins,
    Remote,
    Devices,
    History,
    Connections,
    Machines,
    Workers,
}

impl Ask {
    pub fn command(&self) -> Command {
        match self {
            Ask::Preferences => Command::GetPreferences,
            Ask::Accounts => Command::ListAccounts,
            Ask::Rules => Command::ListRuleFiles,
            Ask::Rule(path) => Command::GetRuleFile { path: path.clone() },
            Ask::Plugins => Command::ListPlugins,
            Ask::Remote => Command::GetRemoteAccess,
            Ask::Devices => Command::ListDevices,
            Ask::History => Command::ListDeviceHistory {
                limit: Some(HISTORY),
            },
            Ask::Connections => Command::ListConnections,
            Ask::Machines => Command::ListMachines,
            Ask::Workers => Command::ListMachineWorkers,
        }
    }
}

impl Ask {
    /// The key of the button that asks again.
    pub(crate) fn retry(&self) -> &'static str {
        match self {
            Ask::Preferences => "set-retry-preferences",
            Ask::Accounts => "set-retry-accounts",
            Ask::Rules => "set-retry-rules",
            Ask::Rule(_) => "set-retry-rule",
            Ask::Plugins => "set-retry-plugins",
            Ask::Remote => "set-retry-remote",
            Ask::Devices => "set-retry-devices",
            Ask::History => "set-retry-history",
            Ask::Connections => "set-retry-connections",
            Ask::Machines => "set-retry-machines",
            Ask::Workers => "set-retry-workers",
        }
    }
}

/// A code that waits for its device.
pub struct Code {
    pub it: PairingCode,
    until: f64,
    /// The seconds it has left, as they were said last.
    pub left: u32,
    /// The devices from before it, once they are known.
    before: Option<HashSet<String>>,
}

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Code")
            .field("it", &self.it)
            .finish_non_exhaustive()
    }
}

/// How the last pairing ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paired {
    Done(DeviceInfo),
    /// One with this name, in another machine.
    There(String),
    Expired,
}

/// What the Host and the daemon said.
#[derive(Debug, Default)]
pub struct Known {
    pub prefs: Fetch<Preferences>,
    pub accounts: Fetch<Accounts>,
    pub rules: Fetch<RuleFiles>,
    /// The file that is open, and its text.
    pub rule_of: Option<String>,
    pub rule: Fetch<RuleFileText>,
    pub plugins: Fetch<Plugins>,
    pub remote: Fetch<RemoteAccess>,
    pub devices: Fetch<Vec<DeviceInfo>>,
    pub history: Fetch<DeviceHistory>,
    pub connections: Fetch<Connections>,
    pub machines: Fetch<Machines>,
    pub workers: Fetch<MachineWorkersList>,
    /// What the last test of each machine found, and what is missing in it. Asked only by the person, so never again by itself.
    pub tests: HashMap<String, MachineTest>,
    pub setups: HashMap<String, MachineSetup>,
    pub code: Option<Code>,
    /// The machine the last code was asked of, when it is not of this Moe.
    pub at_machine: Option<String>,
    pub paired: Option<Paired>,
    devices_at: Option<f64>,
    /// How the switch of moves was put, until the list of moves of this machine says it.
    pub(crate) moves: Option<bool>,
    /// The page of the machines is open: what runs on them changes with no event that tells.
    pub(crate) watches: bool,
    workers_at: Option<f64>,
    /// The page of the remote access is open: the line to the other Moe comes up and falls with no event that tells.
    pub(crate) watches_line: bool,
    line_at: Option<f64>,
    /// What a write whose answer was lost may have changed.
    unsure: Vec<Ask>,
}

/// Does the same with each of the reads and its question.
macro_rules! each {
    ($known:expr, |$ask:ident, $fetch:ident| $does:expr) => {{
        let known = $known;
        macro_rules! one {
            ($is:expr, $of:ident) => {{
                let ($ask, $fetch) = ($is, &mut known.$of);
                $does
            }};
        }
        one!(Ask::Preferences, prefs);
        one!(Ask::Accounts, accounts);
        one!(Ask::Rules, rules);
        one!(Ask::Rule(known.rule_of.clone().unwrap_or_default()), rule);
        one!(Ask::Plugins, plugins);
        one!(Ask::Remote, remote);
        one!(Ask::Devices, devices);
        one!(Ask::History, history);
        one!(Ask::Connections, connections);
        one!(Ask::Machines, machines);
        one!(Ask::Workers, workers);
    }};
}

impl Known {
    pub(crate) fn begin(&mut self, ask: &Ask, attempt: Attempt, now: f64) {
        if let Ask::Rule(path) = ask
            && self.rule_of.as_ref() != Some(path)
        {
            self.rule_of = Some(path.clone());
            self.rule = Fetch::default();
        }
        match ask {
            Ask::Devices => self.devices_at = None,
            Ask::Workers => self.workers_at = None,
            _ => {}
        }
        each!(self, |is, of| if is == *ask {
            of.begin(attempt, now, Patience::Quiet);
        });
    }

    /// Takes the answer; false when nobody waits for it any more.
    pub(crate) fn finish(
        &mut self,
        now: f64,
        ask: &Ask,
        attempt: Attempt,
        answer: Result<Reply, LoadError>,
    ) -> bool {
        match ask {
            Ask::Preferences => self.prefs.load.finish(attempt, answer.and_then(decode)),
            Ask::Accounts => self.accounts.load.finish(attempt, answer.and_then(decode)),
            Ask::Rules => self.rules.load.finish(attempt, answer.and_then(decode)),
            Ask::Rule(_) => self.rule.load.finish(attempt, answer.and_then(decode)),
            Ask::Plugins => self.plugins.load.finish(attempt, answer.and_then(decode)),
            Ask::Remote => {
                let taken = self.remote.load.finish(attempt, answer.and_then(decode));
                let line = self.remote.shown().and_then(|r| r.through.as_ref());
                self.line_at = line.filter(|l| !l.stopped).map(|_| now + DEVICES_AFTER);
                if taken {
                    self.look_there();
                }
                taken
            }
            Ask::History => self.history.load.finish(attempt, answer.and_then(decode)),
            Ask::Connections => {
                let all = answer.and_then(decode);
                self.connections.load.finish(attempt, all)
            }
            Ask::Machines => self.machines.load.finish(attempt, answer.and_then(decode)),
            Ask::Workers => {
                self.workers_at = Some(now + TASKS_AFTER);
                self.workers.load.finish(attempt, answer.and_then(decode))
            }
            Ask::Devices => {
                let all = answer.and_then(decode::<DevicesReply>).map(|r| r.devices);
                let taken = self.devices.load.finish(attempt, all);
                if taken {
                    self.look_for_new(now);
                }
                taken
            }
        }
    }

    /// The device used a code of another machine, so the list here does not have it: the Host says its name.
    fn look_there(&mut self) {
        let name = self.remote.shown().and_then(|r| r.paired_there.clone());
        if let (Some(_), Some(_), Some(name)) = (&self.at_machine, &self.code, name) {
            self.paired = Some(Paired::There(name));
            self.code = None;
        }
    }

    /// The list of devices came: one that was not there before the code is who used it.
    fn look_for_new(&mut self, now: f64) {
        let Some(code) = &mut self.code else { return };
        let all = self.devices.shown().map_or(&[][..], Vec::as_slice);
        let before = code.before.get_or_insert_with(|| ids(all));
        let new = all.iter().find(|d| !before.contains(&d.device_id));
        if let Some(new) = new {
            self.paired = Some(Paired::Done(new.clone()));
            self.code = None;
        } else {
            self.devices_at = Some(now + DEVICES_AFTER);
        }
    }

    pub fn due(&self) -> Option<f64> {
        let mut soonest = None;
        let mut sooner = |at: Option<f64>| {
            soonest = [soonest, at].into_iter().flatten().min_by(f64::total_cmp);
        };
        for at in [
            self.prefs.due(),
            self.accounts.due(),
            self.rules.due(),
            self.rule.due(),
            self.plugins.due(),
            self.remote.due(),
            self.devices.due(),
            self.history.due(),
            self.connections.due(),
            self.machines.due(),
            self.workers.due(),
        ] {
            sooner(at);
        }
        if let Some(code) = &self.code {
            // Whoever wakes for this may be told a little early, so it says the second that starts there.
            sooner(Some(
                code.until - motion::seconds(code.left.saturating_sub(1)),
            ));
            sooner(self.devices_at);
        }
        sooner(self.workers_at.filter(|_| self.watches));
        sooner(self.line_at.filter(|_| self.watches_line));
        soonest
    }

    /// Moves the clocks on: whether the screen changed, and what is to be read again.
    pub(crate) fn tick(&mut self, now: f64, up: bool) -> (bool, Vec<Ask>) {
        let mut changed = false;
        each!(&mut *self, |_is, of| changed |= of.tick(now));
        if let Some(code) = &mut self.code {
            let left = seconds(code.until - now);
            changed |= std::mem::replace(&mut code.left, left) != left;
            if left == 0 {
                self.code = None;
                self.paired = Some(Paired::Expired);
            }
        }
        let mut again = Vec::new();
        if self.devices_at.take_if(|at| now >= *at).is_some() && self.code.is_some() {
            again.push(Ask::Devices);
        }
        if self.watches && self.workers_at.take_if(|at| now >= *at).is_some() {
            again.push(Ask::Workers);
        }
        if self.watches_line && self.line_at.take_if(|at| now >= *at).is_some() {
            again.push(Ask::Remote);
        }
        // Without a connection both are read when it is back.
        if !up {
            self.unsure.append(&mut again);
        }
        (changed, again)
    }

    /// What to ask again now that the connection is back.
    pub(crate) fn lost(&mut self) -> Vec<Ask> {
        let mut all = std::mem::take(&mut self.unsure);
        each!(
            &mut *self,
            |is, of| if of.load.is_offline() && !all.contains(&is) {
                all.push(is);
            }
        );
        all
    }

    /// Nobody asked for it yet.
    pub(crate) fn is_unread(&mut self, ask: &Ask) -> bool {
        let mut idle = false;
        each!(&mut *self, |is, of| idle |= is == *ask && of.load.is_idle());
        idle
    }

    /// Whether this was ever read, so that a change of it matters here.
    pub(crate) fn has_prefs(&self) -> bool {
        !self.prefs.load.is_idle()
    }

    /// A write leaves. A code that is replaced or given up is not shown a moment longer.
    pub(crate) fn leaves(&mut self, command: &Command) {
        match command {
            Command::PairDevice { .. } | Command::StopPairing => {
                self.at_machine = None;
                self.code = None;
                self.paired = None;
            }
            Command::TestMachine { machine } => {
                self.tests.remove(machine);
            }
            _ => {}
        }
    }

    /// The Host did it: what the answer brings stays, and what the command changes is changed. Returns what to read again.
    pub(crate) fn done(&mut self, now: f64, command: &Command, reply: &Reply) -> Vec<Ask> {
        match (command, reply) {
            (Command::PairDevice { machine, .. }, Reply::PairingCode(it)) => {
                self.at_machine.clone_from(machine);
                let left = u32::try_from(it.expires_at - unix_now()).unwrap_or(0);
                self.code = (left > 0).then(|| Code {
                    it: it.clone(),
                    until: now + motion::seconds(left),
                    left,
                    before: self.devices.shown().map(|all| ids(all)),
                });
                self.devices_at = Some(now + DEVICES_AFTER);
            }
            (Command::TestMachine { machine }, Reply::MachineTest(found)) => {
                self.tests.insert(machine.clone(), found.clone());
            }
            (Command::GetMachineSetup { machine }, Reply::MachineSetup(found)) => {
                self.setups.insert(machine.clone(), found.clone());
            }
            (Command::SetRuleFile { path, text, .. }, _) => {
                let open = self.rule.load.shown_mut();
                if let Some(open) = open.filter(|open| open.path == *path) {
                    open.text = Some(text.clone());
                }
            }
            (Command::SetPreference { preference }, _) => {
                if let Some(prefs) = self.prefs.load.shown_mut() {
                    apply(preference, prefs);
                }
                if let Preference::MoveConversations(on) = preference {
                    self.moves = Some(*on);
                }
            }
            (Command::SetBlastRadius { on }, _) => {
                if let Some(prefs) = self.prefs.load.shown_mut() {
                    prefs.blast_radius = *on;
                }
            }
            (
                Command::EditMachines {
                    edit: MachineEdit::Edit { from: machine, .. } | MachineEdit::Remove { machine },
                },
                _,
            ) => {
                // It is another machine now, or none.
                self.tests.remove(&machine.name);
                self.setups.remove(&machine.name);
            }
            _ => {}
        }
        changes(command, self.rule_of.as_deref())
    }

    /// The connection fell with this on its way.
    pub(crate) fn doubt(&mut self, command: &Command) {
        self.unsure
            .extend(changes(command, self.rule_of.as_deref()));
    }
}

fn ids(all: &[DeviceInfo]) -> HashSet<String> {
    all.iter().map(|d| d.device_id.clone()).collect()
}

/// The whole seconds of a time that is left, the one that runs included.
fn seconds(left: f64) -> u32 {
    if left <= 0.0 { 0 } else { left.ceil() as u32 }
}

/// What a command of the settings changes, to be read again after it.
pub(crate) fn changes(command: &Command, rule: Option<&str>) -> Vec<Ask> {
    match command {
        Command::SetPreference {
            preference:
                Preference::HeavySlots(_) | Preference::GateSlots(_) | Preference::BuildCores(_),
        }
        | Command::EditMachines { .. }
        | Command::SetMachineSlots { .. } => vec![Ask::Machines, Ask::Workers],
        Command::SetPreference { .. }
        | Command::SetBlastRadius { .. }
        | Command::EditBots { .. }
        | Command::EditPermissions { .. } => vec![Ask::Preferences],
        Command::EditAccounts { .. } => vec![Ask::Accounts],
        Command::SetRuleFile { .. } => {
            let open = rule.map(|path| Ask::Rule(path.into()));
            [Ask::Rules].into_iter().chain(open).collect()
        }
        Command::SetPluginEnabled { .. } | Command::CreatePlugin { .. } => vec![Ask::Plugins],
        Command::SetRemoteAccess { .. }
        | Command::RevokeDevice { .. }
        | Command::RevokeAllDevices
        | Command::GrantScope { .. } => vec![Ask::Remote, Ask::Devices, Ask::History],
        Command::SetWebAccess { .. } => vec![Ask::Remote],
        Command::OfferThrough { .. } => vec![Ask::Remote, Ask::History],
        // A token the other one refuses is forgotten.
        Command::EditConnections { .. } | Command::TestConnection { .. } => vec![Ask::Connections],
        Command::SetMachineWorkerLimit { .. }
        | Command::SetWorkerLimit { .. }
        | Command::SetTaskPlace { .. } => vec![Ask::Workers],
        _ => Vec::new(),
    }
}

/// Whether a refusal of it changes something too.
pub(crate) fn changes_refused(command: &Command) -> bool {
    matches!(command, Command::TestConnection { .. })
}

/// The settings with this one changed, as the Host does it.
pub(crate) fn apply(change: &Preference, p: &mut Preferences) {
    match change.clone() {
        Preference::Language(v) => p.language = v,
        Preference::Appearance(v) => p.appearance = v,
        Preference::ChatStyle(v) => p.chat_style = v,
        Preference::GroupColumn(v) => p.group_column = v,
        Preference::KeepAwake(v) => p.keep_awake = v,
        Preference::Thinking(v) => p.thinking = v,
        Preference::ThinkingDisplay(v) => p.thinking_display = v,
        Preference::TasksFull(v) => p.tasks_full = v,
        Preference::ProgressInHeader(v) => p.progress_in_header = v,
        Preference::OrchestratorLevel(v) => p.orchestrator_level = v,
        Preference::AutoArchive(v) => p.auto_archive = v,
        Preference::Notifications(v) => p.notifications = v,
        Preference::DefaultAgent(v) => p.default_agent = v,
        Preference::RoleAgent { role, agent } => {
            let of = p.roles.entry(role).or_default();
            // The models of one engine are not the ones of another.
            if of.agent != agent {
                of.model = None;
            }
            of.agent = agent;
        }
        Preference::RoleModel { role, model } => p.roles.entry(role).or_default().model = model,
        Preference::RoleGrade { role, grade } => p.next.entry(role).or_default().grade = grade,
        Preference::ProfileEngine {
            grade,
            spare,
            engine,
        } => {
            let role = if spare { spare_of(&grade) } else { grade };
            p.roles.entry(role).or_default().agent = engine;
        }
        Preference::ProfileModel {
            grade,
            engine,
            model,
        } => {
            // No model is the usual one: Claude's by name, and the engine's own on the others.
            let usual = GRADES.into_iter().find(|(g, _)| *g == grade);
            let usual = usual
                .filter(|_| engine == "claude")
                .map(|(_, m)| m.to_string());
            let model = model.or(usual).unwrap_or_default();
            p.profiles.entry(grade).or_default().insert(engine, model);
        }
        Preference::ExecutorModelSeen { project: None } => p.dropped_model = None,
        Preference::ExecutorModelSeen { .. } => {}
        Preference::Grade {
            grade,
            spare,
            agent,
            model,
        } => {
            let role = if spare { spare_of(&grade) } else { grade };
            p.roles.insert(role, TeamPick { agent, model });
        }
        Preference::LimitMode(v) => p.limit_mode = v,
        Preference::Signature { project, mode } => match (project, mode) {
            (None, mode) => p.signature = mode.unwrap_or_default(),
            (Some(project), Some(mode)) => {
                p.project_signatures.insert(project, mode);
            }
            (Some(project), None) => {
                p.project_signatures.remove(&project);
            }
        },
        Preference::SignatureCommit(v) => p.signature_commit = v,
        Preference::SignaturePr(v) => p.signature_pr = v,
        Preference::RunTask(v) => p.run_task = v,
        Preference::ScriptOnly(v) => p.script_only = v,
        Preference::AutoContinue(v) => p.auto_continue = v,
        Preference::IoWarning(v) => p.io_warning = v,
        Preference::StartDesignTool(_) => {}
        Preference::BatchNotices { project, on } => {
            p.unbatched_projects.retain(|q| *q != project);
            if !on {
                p.unbatched_projects.push(project);
            }
        }
        Preference::NoticeMinutes(v) => p.notice_minutes = v,
        Preference::PushAddress(v) => p.push = v.is_some(),
        // These are of the computer, and the list of machines has them.
        Preference::HeavySlots(_) | Preference::GateSlots(_) | Preference::BuildCores(_) => {}
        Preference::Welcomed(on) => p.welcome = !on,
        // `ListMoves` has it.
        Preference::MoveConversations(_) => {}
    }
}

/// A command the person gives here that nothing on the screen shows by itself once it is done.
pub(crate) fn is_told(command: &Command) -> bool {
    matches!(
        command,
        Command::EditAccounts {
            edit: AccountEdit::Add { .. } | AccountEdit::SignIn { .. }
        } | Command::SetRuleFile { .. }
            | Command::TestConnection { .. }
            | Command::CreatePlugin { .. }
            | Command::RevokeDevice { .. }
            | Command::RevokeAllDevices
            | Command::SetPreference {
                preference: Preference::PushAddress(_)
            }
    )
}

/// It only looks: without its answer there is nothing to look for afterwards.
pub(crate) fn only_looks(command: &Command) -> bool {
    matches!(
        command,
        Command::TestMachine { .. }
            | Command::GetMachineSetup { .. }
            | Command::OpenPluginsFolder
            | Command::PairDevice { .. }
            | Command::StopPairing
    )
}

/// The name of its messages; `None` when it is not one of the settings.
pub(crate) fn what(command: &Command) -> Option<&'static str> {
    Some(match command {
        Command::SetPreference {
            preference: Preference::PushAddress(None),
        } => "write-push-off",
        Command::SetPreference {
            preference: Preference::PushAddress(_),
        } => "write-push",
        Command::SetPreference { .. } | Command::SetBlastRadius { .. } => "write-setting",
        Command::EditAccounts {
            edit: AccountEdit::Remove { .. },
        } => "write-account-remove",
        Command::EditAccounts { .. } => "write-account",
        Command::EditBots {
            edit: moe_proto::BotEdit::Delete { .. },
        } => "write-bot-delete",
        Command::EditBots { .. } => "write-bot",
        Command::EditPermissions { .. } => "write-permission",
        Command::SetRuleFile { .. } => "write-rule-file",
        Command::SetRemoteAccess { on: true } => "write-remote-on",
        Command::SetRemoteAccess { on: false } => "write-remote-off",
        Command::OfferThrough { machine: Some(_) } => "write-through-on",
        Command::OfferThrough { machine: None } => "write-through-off",
        Command::PairDevice { .. } => "write-pair",
        Command::StopPairing => "write-pair-stop",
        Command::RevokeDevice { .. } => "write-revoke",
        Command::RevokeAllDevices => "write-revoke-all",
        Command::GrantScope { .. } => "write-scope",
        Command::SetWebAccess { .. } => "write-web",
        Command::EditConnections {
            edit: ConnectionEdit::Remove { .. },
        } => "write-connection-remove",
        Command::EditConnections { .. } => "write-connection",
        Command::TestConnection { .. } => "write-connection-test",
        Command::EditMachines {
            edit: MachineEdit::Remove { .. },
        } => "write-machine-remove",
        Command::EditMachines { .. } => "write-machine",
        Command::SetMachineSlots { .. } => "write-machine-limit",
        Command::TestMachine { .. } => "write-machine-test",
        Command::GetMachineSetup { .. } => "write-machine-setup",
        Command::SetPluginEnabled { .. } => "write-plugin",
        Command::OpenPluginsFolder => "write-plugins-folder",
        Command::CreatePlugin { .. } => "write-plugin-new",
        _ => return None,
    })
}

/// Every name [`what`] gives.
pub const WHATS: &[&str] = &[
    "write-push-off",
    "write-push",
    "write-setting",
    "write-account-remove",
    "write-account",
    "write-bot-delete",
    "write-bot",
    "write-permission",
    "write-rule-file",
    "write-remote-on",
    "write-remote-off",
    "write-pair",
    "write-pair-stop",
    "write-revoke",
    "write-revoke-all",
    "write-scope",
    "write-web",
    "write-connection-remove",
    "write-connection",
    "write-connection-test",
    "write-machine-remove",
    "write-machine",
    "write-machine-limit",
    "write-machine-test",
    "write-machine-setup",
    "write-plugin",
    "write-plugins-folder",
    "write-plugin-new",
];

impl Model {
    /// One like this is on its way.
    pub(crate) fn any_leaves(&self, like: impl Fn(&Command) -> bool) -> bool {
        self.pending.iter().any(|p| like(&p.command))
    }

    /// How the person put the switch of moves, while the list of moves does not say it.
    pub(crate) fn puts_moves(&self) -> Option<bool> {
        let ahead = self.pending.iter().rev().find_map(|p| match p.command {
            Command::SetPreference {
                preference: Preference::MoveConversations(on),
            } => Some(on),
            _ => None,
        });
        ahead.or(self.set.moves)
    }

    /// The settings as the person sees them: with what is on its way to the Host.
    pub fn preferences(&self) -> Option<Cow<'_, Preferences>> {
        let shown = self.set.prefs.shown()?;
        let ahead = |p: &Pending| match &p.command {
            Command::SetPreference { preference } => Some(preference.clone()),
            _ => None,
        };
        let mut ahead = self.pending.iter().filter_map(ahead).peekable();
        let blast = self.pending.iter().rev().find_map(|p| match p.command {
            Command::SetBlastRadius { on } => Some(on),
            _ => None,
        });
        if ahead.peek().is_none() && blast.is_none() {
            return Some(Cow::Borrowed(shown));
        }
        let mut all = shown.clone();
        ahead.for_each(|change| apply(&change, &mut all));
        all.blast_radius = blast.unwrap_or(all.blast_radius);
        Some(Cow::Owned(all))
    }
}

/// An address for the notices of a phone, or the message of what is wrong with it. The Host checks it again.
pub fn push_address(typed: &str) -> Result<SecretText, &'static str> {
    let typed = typed.trim();
    let good = typed
        .strip_prefix("https://")
        .or(typed.strip_prefix("http://"));
    let good = good.and_then(|rest| rest.split_once('/'));
    match good {
        Some((host, topic)) if !host.is_empty() && !topic.is_empty() => {
            Ok(SecretText(typed.to_string()))
        }
        _ => Err("set-push-bad-shape"),
    }
}

/// A plugin's permissions by kind, in the order they came, each with what it is for: `read:~/a` and `read:~/b` are one kind with two.
pub fn permission_kinds(all: &[String]) -> Vec<(&str, Vec<&str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for raw in all {
        let (kind, of) = raw
            .split_once(':')
            .map_or((raw.as_str(), None), |(k, v)| (k, Some(v)));
        let at = out.iter().position(|(k, _)| *k == kind);
        let at = at.unwrap_or_else(|| {
            out.push((kind, Vec::new()));
            out.len() - 1
        });
        let told = &mut out[at].1;
        if let Some(of) = of.filter(|v| !told.contains(v)) {
            told.push(of);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_push_address_has_a_server_and_a_topic() {
        for bad in ["", "ntfy.sh/a", "https://", "https://ntfy.sh", "https:///a"] {
            assert!(push_address(bad).is_err(), "{bad}");
        }
        assert!(push_address(" https://example.com/topico ").is_ok());
    }

    #[test]
    fn permissions_are_told_by_kind_and_each_once() {
        let all = ["ui", "read:~/a", "open:x", "read:~/b", "open:x"].map(String::from);
        let kinds = permission_kinds(&all);
        let want = [
            ("ui", vec![]),
            ("read", vec!["~/a", "~/b"]),
            ("open", vec!["x"]),
        ];
        assert_eq!(kinds, want);
    }

    #[test]
    fn another_engine_takes_the_model_away() {
        let mut p = Preferences::default();
        let role = || "worker".to_string();
        let agent = |a: &str| Preference::RoleAgent {
            role: role(),
            agent: Some(a.into()),
        };
        apply(&agent("claude"), &mut p);
        let model = Some("m".to_string());
        apply(
            &Preference::RoleModel {
                role: role(),
                model,
            },
            &mut p,
        );
        apply(&agent("claude"), &mut p);
        assert!(p.roles["worker"].model.is_some());
        apply(&agent("codex"), &mut p);
        assert_eq!(p.roles["worker"].model, None);
    }
}
