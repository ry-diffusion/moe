//! The made-up Host's settings. They change as the real ones do, and no address, person or code in them exists.

use std::collections::BTreeMap;

use moe_core::permrules::{PermRule, Verdict};
use moe_proto::{
    AccountEdit, AccountInfo, Accounts, BotEdit, BotView, Command, ConnectionEdit, ConnectionInfo,
    Connections, DeviceAction, DeviceHistory, DeviceInfo, DevicesReply, EngineAccounts, ErrorCode,
    MachineEdit, MachineInfo, MachineSetup, MachineTest, Machines, Next, PairingCode,
    PluginCreated, PluginInfo, Plugins, Preference, Preferences, ProtoError, Reason, RemoteAccess,
    Reply, RuleFileInfo, RuleFileText, RuleFiles, SetupStep, TeamPick, ThisComputer, Through,
};

use crate::app::State;
use crate::settings::{Page, form};
use crate::tree::unix_now;

/// What a test looks for on the screen, where it must never be after it was sent.
pub const CODE: &str = "EXEMPK";

pub(super) struct Kept {
    pub(super) prefs: Preferences,
    accounts: Accounts,
    files: BTreeMap<String, (Option<String>, Option<String>)>,
    plugins: Vec<PluginInfo>,
    remote: RemoteAccess,
    devices: Vec<DeviceInfo>,
    connections: Vec<ConnectionInfo>,
    machines: Machines,
}

fn rule(verdict: Verdict, tool: &str, pattern: Option<&str>, project: Option<&str>) -> PermRule {
    PermRule {
        verdict,
        tool: tool.into(),
        pattern: pattern.map(Into::into),
        project: project.map(Into::into),
    }
}

fn device(id: &str, name: &str, scope: &str, ago: i64) -> DeviceInfo {
    DeviceInfo {
        device_id: id.into(),
        scope: scope.into(),
        name: Some(name.into()),
        paired_at: Some(unix_now() - 900_000),
        last_seen: Some(unix_now() - ago),
        last_address: Some("127.0.0.1".into()),
    }
}

impl Kept {
    pub(super) fn new() -> Self {
        let bot = |id: &str, name: &str, builtin| BotView {
            id: id.into(),
            name: name.into(),
            builtin,
            ..BotView::default()
        };
        let mine = BotView {
            avatar: "R".into(),
            agent: Some("claude".into()),
            instructions: "Revise o texto em português simples.".into(),
            ..bot("b1", "Revisora", false)
        };
        let engine = |agent: &str, name: &str, found: bool| EngineAccounts {
            agent: agent.into(),
            name: name.into(),
            path: found.then(|| format!("/usr/local/bin/{agent}")),
            signed_in: found.then(|| "ana@example.com".into()),
            limits: Vec::new(),
            install: (!found)
                .then(|| format!("curl -fsSL https://exemplo.invalid/{agent}.sh | bash")),
            sign_in: None,
            many: agent != "agy",
            signs: agent == "claude",
            accounts: Vec::new(),
        };
        let mut claude = engine("claude", "Claude Code", true);
        claude.accounts.push(AccountInfo {
            id: "a1".into(),
            label: "Pessoal".into(),
            signed_in: None,
            limits: Vec::new(),
        });
        let global = "/exemplo/casa/.claude/CLAUDE.md".to_string();
        let local = "/exemplo/proj-a/AGENTS.md".to_string();
        Self {
            prefs: Preferences {
                language: "pt-BR".into(),
                appearance: "system".into(),
                chat_style: "claude".into(),
                keep_awake: "while_agents_run".into(),
                thinking_display: "summarized".into(),
                progress_in_header: true,
                orchestrator_level: "full".into(),
                auto_archive: true,
                notifications: true,
                default_agent: "claude".into(),
                roles: [(
                    "normal".to_string(),
                    TeamPick {
                        agent: Some("codex".into()),
                        model: None,
                    },
                )]
                .into(),
                next: [
                    ("orchestrator", "claude", "opus", "hard"),
                    ("worker", "claude", "", ""),
                ]
                .map(|(role, agent, model, grade)| {
                    let next = Next {
                        agent: agent.into(),
                        model: (!model.is_empty()).then(|| model.into()),
                        grade: (!grade.is_empty()).then(|| grade.into()),
                        ..Next::default()
                    };
                    (role.to_string(), next)
                })
                .into(),
                profiles: [
                    ("lite", "haiku"),
                    ("normal", "sonnet"),
                    ("hard", "opus"),
                    ("extreme", "claude-fable-5-2"),
                ]
                .map(|(grade, claude)| {
                    let models = [("claude", claude), ("codex", ""), ("agy", "")]
                        .map(|(engine, model)| (engine.to_string(), model.to_string()));
                    (grade.to_string(), models.into())
                })
                .into(),
                dropped_model: Some("claude-sonnet-5".into()),
                limit_mode: "sleep".into(),
                signature: "none".into(),
                run_task: true,
                notice_minutes: 15,
                permissions: vec![
                    rule(Verdict::Allow, "Bash", Some("git status*"), None),
                    rule(Verdict::Deny, "WebFetch", None, Some("/exemplo/proj-a")),
                ],
                bots: vec![
                    bot("moe", "Moe", true),
                    bot("fujoshi", "Fujoshi", true),
                    mine,
                ],
                ..Preferences::default()
            },
            accounts: Accounts {
                engines: vec![
                    claude,
                    engine("codex", "Codex", true),
                    engine("agy", "Antigravity", false),
                ],
            },
            files: [
                (
                    global,
                    (None, Some("# Regras\n\nResponda em português.\n".into())),
                ),
                (local, (Some("/exemplo/proj-a".into()), None)),
            ]
            .into(),
            plugins: vec![
                PluginInfo {
                    name: "quadro".into(),
                    version: "1.2.0".into(),
                    description: "Mostra o quadro do projeto ao lado da conversa.".into(),
                    builtin: true,
                    enabled: true,
                    permissions: vec!["ui".into(), "board".into()],
                    ..PluginInfo::default()
                },
                PluginInfo {
                    name: "notas".into(),
                    version: "0.1.0".into(),
                    description: "Lê as notas de uma pasta.".into(),
                    permissions: vec!["read:/exemplo/notas".into(), "exec".into()],
                    ..PluginInfo::default()
                },
            ],
            remote: RemoteAccess {
                available: true,
                address: Some("127.0.0.1:7777".into()),
                idle_days: 30,
                ..RemoteAccess::default()
            },
            devices: vec![
                device("d1", "Celular", "control", 60),
                device("d2", "Tablet da sala", "read", 200_000),
            ],
            connections: vec![ConnectionInfo {
                address: "oficina.example.com:7777".into(),
                token: true,
            }],
            machines: Machines {
                machines: vec![MachineInfo {
                    name: "oficina".into(),
                    address: "ana@example.com".into(),
                    slots: [("/exemplo/proj-a".to_string(), 2)].into(),
                }],
                problem: None,
                max_slots: 8,
                of_account: vec!["estudio".into()],
                this_computer: ThisComputer {
                    cores: 10,
                    heavy_slots: 1,
                    max_heavy_slots: 8,
                    gate_slots: 1,
                    max_gate_slots: 4,
                    build_cores: 0,
                },
            },
        }
    }

    pub(super) fn pair_there(&mut self, name: &str) {
        self.remote.paired_there = Some(name.into());
    }

    /// One that nobody used yet.
    pub(super) fn fresh() -> Self {
        let mut it = Self::bare();
        it.prefs.welcome = true;
        it.engine("codex", true, false);
        it
    }

    /// This engine is there from now on, or not, and somebody is signed in, or not.
    pub(super) fn engine(&mut self, agent: &str, there: bool, signed: bool) {
        let all = &mut self.accounts.engines;
        let e = all.iter_mut().find(|e| e.agent == agent);
        let e = e.expect("a made-up engine");
        e.path = there.then(|| format!("/usr/local/bin/{agent}"));
        e.signed_in = signed.then(|| "ana@example.com".into());
        e.install =
            (!there).then(|| format!("curl -fsSL https://exemplo.invalid/{agent}.sh | bash"));
        e.sign_in = (there && !signed).then(|| format!("{agent} login"));
    }

    /// The same Host with nothing in its lists.
    pub(super) fn bare() -> Self {
        let mut it = Self::new();
        it.prefs.permissions.clear();
        it.prefs.bots.retain(|b| b.builtin);
        it.files.clear();
        it.plugins.clear();
        it.devices.clear();
        it.connections.clear();
        it.machines.machines.clear();
        it.remote.address = None;
        it
    }

    pub(super) fn answer(&self, cmd: &Command) -> Option<Result<Reply, ProtoError>> {
        Some(Ok(match cmd {
            Command::GetPreferences => self.prefs.clone().into(),
            Command::ListAccounts => self.accounts.clone().into(),
            Command::ListRuleFiles => RuleFiles {
                files: self
                    .files
                    .iter()
                    .map(|(path, (project, text))| RuleFileInfo {
                        path: path.clone(),
                        project: project.clone(),
                        exists: text.is_some(),
                    })
                    .collect(),
            }
            .into(),
            Command::GetRuleFile { path } => {
                let Some((_, text)) = self.files.get(path) else {
                    return Some(Err(no(ErrorCode::NotFound, Reason::FileNotListed)));
                };
                let (path, text) = (path.clone(), text.clone());
                RuleFileText { path, text }.into()
            }
            Command::ListPlugins => Plugins {
                plugins: self.plugins.clone(),
                folder: "/exemplo/casa/.moe/plugins".into(),
            }
            .into(),
            Command::GetRemoteAccess => self.remote.clone().into(),
            Command::ListDevices => DevicesReply {
                devices: self.devices.clone(),
            }
            .into(),
            Command::ListDeviceHistory { .. } => {
                let one = |action: &str, d: &DeviceInfo| DeviceAction {
                    at: unix_now() - 600,
                    action: action.into(),
                    result: "ok".into(),
                    device_id: Some(d.device_id.clone()),
                    device: d.name.clone(),
                    target: None,
                };
                let actions = self.devices.iter().map(|d| one("connect", d)).collect();
                DeviceHistory { actions }.into()
            }
            Command::ListConnections => Connections {
                connections: self.connections.clone(),
            }
            .into(),
            Command::ListMachines => self.machines.clone().into(),
            _ => return None,
        }))
    }

    /// `None`: it is not one of the settings.
    pub(super) fn write(&mut self, cmd: &Command) -> Option<Result<Reply, ProtoError>> {
        let gone = |reason| Some(Err(no(ErrorCode::NotFound, reason)));
        match cmd.clone() {
            Command::SetPreference { preference } => match preference {
                Preference::HeavySlots(n) => self.machines.this_computer.heavy_slots = n,
                Preference::GateSlots(n) => self.machines.this_computer.gate_slots = n,
                Preference::BuildCores(n) => self.machines.this_computer.build_cores = n,
                other => crate::settings::apply(&other, &mut self.prefs),
            },
            Command::SetBlastRadius { on } => self.prefs.blast_radius = on,
            Command::EditAccounts { edit } => match edit {
                AccountEdit::Remove { id } => {
                    for e in &mut self.accounts.engines {
                        e.accounts.retain(|a| a.id != id);
                    }
                }
                AccountEdit::Add { .. } | AccountEdit::SignIn { .. } => {}
            },
            Command::EditBots { edit } => match edit {
                BotEdit::Delete { id } => self.prefs.bots.retain(|b| b.id != id),
                BotEdit::Save { mut bot } if bot.id.is_empty() => {
                    bot.id = format!("b{}", self.prefs.bots.len());
                    self.prefs.bots.push(bot);
                }
                BotEdit::Save { bot } => {
                    let old = self.prefs.bots.iter_mut().find(|b| b.id == bot.id);
                    match old {
                        Some(old) => *old = bot,
                        None => return gone(Reason::BotNotFound),
                    }
                }
            },
            Command::EditPermissions { remove, add } => {
                let all = &mut self.prefs.permissions;
                let at = remove.map(|r| all.iter().position(|x| *x == r));
                match at {
                    Some(None) => return gone(Reason::PermissionNotFound),
                    Some(Some(at)) => {
                        all.remove(at);
                        all.splice(at..at, add);
                    }
                    None => all.extend(add),
                }
            }
            Command::SetRuleFile {
                path,
                text,
                opened,
                force,
            } => match self.files.get_mut(&path) {
                None => return gone(Reason::FileNotListed),
                Some((_, now)) if *now != opened && !force => {
                    return Some(Err(no(ErrorCode::Conflict, Reason::FileChanged)));
                }
                Some((_, now)) => *now = Some(text),
            },
            Command::SetPluginEnabled { name, on } => {
                let mut all = self.plugins.iter_mut();
                match all.find(|p| p.name == name) {
                    Some(p) => p.enabled = on,
                    None => return gone(Reason::PluginNotFound),
                }
            }
            Command::CreatePlugin { name } => {
                let path = format!("/exemplo/casa/.moe/plugins/{name}");
                return Some(Ok(PluginCreated { path }.into()));
            }
            Command::SetRemoteAccess { on } => {
                if on && self.devices.is_empty() {
                    return Some(Err(no(ErrorCode::Conflict, Reason::NoDevicePaired)));
                }
                self.remote.address = on.then(|| "127.0.0.1:7777".into());
            }
            Command::OfferThrough { machine } => {
                self.remote.through = machine.map(|machine| {
                    // A server of an account waits for the person; a machine of theirs does not.
                    let open = machine.contains("://");
                    let open = open.then(|| format!("{machine}/#machine=ABCDEFGHJK"));
                    Through {
                        machine,
                        linked: open.is_none(),
                        problem: None,
                        stopped: false,
                        open,
                    }
                });
            }
            Command::PairDevice { scope, .. } => {
                self.remote.paired_there = None;
                return Some(Ok(PairingCode {
                    code: CODE.into(),
                    uri: format!("moe://pair?addr=127.0.0.1:7778&code={CODE}"),
                    address: "127.0.0.1:7778".into(),
                    scope,
                    expires_at: unix_now() + 120,
                }
                .into()));
            }
            Command::RevokeDevice { device_id } => {
                self.devices.retain(|d| d.device_id != device_id);
            }
            Command::RevokeAllDevices => self.devices.clear(),
            Command::GrantScope { device_id, scope } => {
                let mut all = self.devices.iter_mut();
                if let Some(d) = all.find(|d| d.device_id == device_id) {
                    d.scope = scope;
                }
            }
            Command::SetWebAccess { access } => self.remote.web = access,
            Command::EditConnections { edit } => match edit {
                ConnectionEdit::Save { address, .. } => {
                    self.connections.retain(|c| c.address != address);
                    let token = true;
                    self.connections.push(ConnectionInfo { address, token });
                }
                ConnectionEdit::Remove { address } => {
                    self.connections.retain(|c| c.address != address);
                }
            },
            Command::EditMachines { edit } => {
                let all = &mut self.machines.machines;
                match edit {
                    MachineEdit::Add { machine } if all.iter().any(|m| m.name == machine.name) => {
                        return Some(Err(no(ErrorCode::Conflict, Reason::NameTaken)));
                    }
                    MachineEdit::Add { machine } => all.push(MachineInfo {
                        name: machine.name,
                        address: machine.address,
                        slots: BTreeMap::new(),
                    }),
                    MachineEdit::Edit { from, to } => {
                        match all.iter_mut().find(|m| m.name == from.name) {
                            Some(m) => (m.name, m.address) = (to.name, to.address),
                            None => return gone(Reason::MachineNotFound),
                        }
                    }
                    MachineEdit::Remove { machine } => all.retain(|m| m.name != machine.name),
                }
            }
            Command::SetMachineSlots {
                project,
                machine,
                slots,
            } => {
                let mut all = self.machines.machines.iter_mut();
                if let Some(m) = all.find(|m| m.name == machine) {
                    m.slots.insert(project, slots);
                }
            }
            Command::TestMachine { .. } => {
                return Some(Ok(MachineTest {
                    git: true,
                    cargo: false,
                    free: Some(120 << 30),
                }
                .into()));
            }
            Command::GetMachineSetup { .. } => {
                let step = |step: &str, done, command: &str| SetupStep {
                    step: step.into(),
                    done,
                    command: command.into(),
                };
                return Some(Ok(MachineSetup {
                    system: "linux".into(),
                    steps: vec![
                        step("install", true, "true"),
                        step("service", false, "systemctl --user enable --now moe"),
                        step("linger", false, "loginctl enable-linger"),
                    ],
                }
                .into()));
            }
            Command::StopPairing | Command::OpenPluginsFolder | Command::TestConnection { .. } => {}
            _ => return None,
        }
        Some(Ok(Reply::Ack))
    }

    /// A device used the code.
    pub(super) fn pair(&mut self) {
        self.devices.push(device("d3", "Notebook", "control", 0));
    }

    /// Somebody else wrote in the first file of rules.
    pub(super) fn touch(&mut self) {
        if let Some((_, text)) = self.files.values_mut().next() {
            *text = Some("# Outra versão\n".into());
        }
    }
}

fn no(code: ErrorCode, reason: Reason) -> ProtoError {
    ProtoError::because(code, reason, "refused by the made-up Host")
}

/// What it says when it takes no write.
pub(super) fn refusal(cmd: &Command) -> Option<Reason> {
    Some(match cmd {
        Command::SetRuleFile { .. } => Reason::FileTooLarge,
        Command::SetRemoteAccess { .. } | Command::OfferThrough { .. } => Reason::NotConfirmed,
        Command::TestMachine { .. } => Reason::HostKeyNew,
        Command::TestConnection { .. } => Reason::TokenRefused,
        Command::EditMachines { .. } => Reason::NameTaken,
        Command::EditPermissions { .. } => Reason::PermissionNotFound,
        Command::EditBots { .. } => Reason::NameInvalid,
        _ if crate::settings::what(cmd).is_some() => Reason::SystemFailed,
        _ => return None,
    })
}

pub(crate) fn opens(s: &mut State, now: f64, page: Page) {
    form::open(s, now, Some(page));
}

/// What is closed on the page of the devices, open.
pub fn unfolds(s: &mut State) {
    let all = ["set-limits-local", "set-limits-oficina", "set-ways"];
    s.settings.machines.open.extend(all.map(String::from));
}

/// The page of the machines with everything in it open.
pub(crate) fn machines_open(s: &mut State, now: f64) {
    opens(s, now, Page::Devices);
    unfolds(s);
    let all = [
        "set-tasks-oficina",
        "set-others-oficina",
        "set-others-local",
    ];
    s.settings.machines.open.extend(all.map(String::from));
}

/// The project in this folder is about to go to this computer, with its workers at work.
pub(crate) fn moves_home(s: &mut State, now: f64, project: usize) {
    opens(s, now, Page::Devices);
    let project = super::PROJECTS[project].to_string();
    let machine = None;
    form::doubt(s, Command::SetTaskPlace { project, machine });
}

/// Opened while the connection is down.
pub(crate) fn offline(s: &mut State) {
    let host = super::TestHost::new(super::Scenario::Ready);
    host.link(super::reconnecting());
    super::scene_on(s, &host, false);
    s.settings.page = Some(Page::General);
}

/// What was asked of the account: the method, the path and what went there.
pub type Asked = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

/// The window is the page of the account's server, and the person runs that server. The answers have the shape of the real ones (`central/`).
pub fn account(s: &mut State) -> Asked {
    let asked = Asked::default();
    let (notes, now) = (asked.clone(), unix_now() * 1000);
    let days = |n: i64| now + n * 24 * 60 * 60 * 1000 + 60_000;
    let me = serde_json::json!({
        "account": { "id": "eu", "name": "Marina Alves", "photo": null, "owner": true },
        "offered": ["github", "google"],
        "ways": [{ "id": "github", "label": "marina", "at": days(-3) }],
        "passkeys": [],
        "devices": [
            { "id": "este", "label": "iPhone, Safari", "at": now, "here": true },
            { "id": "outro", "label": "Mac, Chrome", "at": days(-1) },
        ],
        "machines": [
            { "id": "mac", "label": "Mac da sala", "on": true, "at": now },
            { "id": "vps", "label": "oficina", "on": false, "at": days(-2) },
        ],
    });
    let everybody = serde_json::json!({
        "accounts": [
            { "id": "eu", "name": "Marina Alves", "photo": null, "owner": true, "made": 0, "seen": now, "ways": 1, "codes": [] },
            { "id": "bia", "name": "Bia", "photo": null, "owner": false, "made": 0, "seen": null, "ways": 0, "codes": [{ "id": "c1", "until": days(6) }] },
        ],
        "invites": [{ "id": "c2", "until": days(1) }],
    });
    let given = |of: Option<&str>| serde_json::json!({ "account": of, "code": "EXEMPLOABC", "until": days(7) });
    let (person, invite) = (given(Some("bia")).to_string(), given(None).to_string());
    let (me, everybody) = (me.to_string(), everybody.to_string());
    s.account.by(Box::new(move |what, path, body, told| {
        let line = [what, path, body.unwrap_or_default()].join(" ");
        notes.borrow_mut().push(line.trim_end().to_string());
        told(match (what, path) {
            ("GET", "/api/me") => Ok(me.clone()),
            ("GET", _) => Ok(everybody.clone()),
            ("POST", "/api/invites") => Ok(invite.clone()),
            ("POST", _) => Ok(person.clone()),
            ("photo", _) => Err("photo".into()),
            _ => Ok("{}".into()),
        });
    }));
    s.account.finger = true;
    asked
}
