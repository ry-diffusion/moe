//! What the panes beside a conversation read from the made-up Host, and what they do to it.

use base64::Engine;
use moe_core::blast_radius::{BlastReport, ImpactNode, RiskFlag, RiskLevel};
use moe_core::tasks::Kind;
use moe_core::{McpServer, SubagentStep, Tool, ToolStatus};
use moe_proto::{
    ArtifactAt, ChangedFile, Changes, Command, ErrorCode, FileDiff, IndexedTool, ProjectTask,
    ProjectTasksReply, ProtoError, PullRequestPage, Reason, Reply, SessionDigest, TaskStarted,
    TermOpened, TermRun, TermScreen, TermTabView, TermTabs,
};

use super::Scenario;

const ROWS: usize = 40;

struct Tab {
    view: TermTabView,
    lines: Vec<String>,
    revision: u64,
}

/// The same for every session.
pub(super) struct Side {
    tabs: Vec<Tab>,
    next: usize,
    files: Vec<ChangedFile>,
    branch: String,
    blast: bool,
    /// There is a map of the symbols, so the impact says who uses what.
    mapped: bool,
    tasks: String,
    /// What the added lines of each file call.
    calls: String,
    /// A shell that is opened ends at once.
    empty: bool,
}

fn no(reason: Reason) -> ProtoError {
    ProtoError::because(ErrorCode::NotFound, reason, "refused by the made-up Host")
}

impl Side {
    pub(super) fn new(scenario: Scenario) -> Self {
        let file =
            |(path, added, removed, staged, untracked): (&str, u64, u64, bool, bool)| ChangedFile {
                path: path.into(),
                added,
                removed,
                staged,
                untracked,
            };
        let files = [
            ("src/loja/vitrine.rs", 12, 3, true, false),
            ("src/loja/pedido.rs", 4, 0, false, false),
            (
                "docs/uma-pasta-comprida/com-um-nome-de-arquivo-que-nao-cabe.md",
                40,
                0,
                false,
                true,
            ),
        ];
        let empty = scenario == Scenario::PanelsEmpty;
        let mut side = Self {
            tabs: Vec::new(),
            next: 1,
            files: if empty {
                Vec::new()
            } else {
                files.map(file).into()
            },
            branch: "vitrine".into(),
            blast: scenario != Scenario::PanelsEmpty,
            mapped: scenario == Scenario::PanelsLong,
            empty,
            calls: "vitrine.item".into(),
            tasks: "[[task]]\nname = \"loja\"\ncmd = \"cargo run -p loja ${args}\"\n".into(),
        };
        if scenario == Scenario::InSightTyped {
            let said = [
                "~/proj-a> npm run dev",
                "",
                "  servidor pronto em 212 ms",
                "  http://localhost:5173/",
            ];
            side.open("npm run dev", None, said.map(Into::into).into());
        }
        side
    }

    pub(super) fn calls(&mut self, name: &str) {
        self.calls = name.into();
    }

    pub(super) fn on_base(&mut self) {
        self.branch = "main".into();
    }

    fn open(&mut self, title: &str, task: Option<String>, lines: Vec<String>) -> String {
        let tab = format!("t{}", self.next);
        self.next += 1;
        self.tabs.push(Tab {
            view: TermTabView {
                tab: tab.clone(),
                title: title.into(),
                cwd: "/exemplo/proj-a".into(),
                running: true,
                by_agent: false,
                task,
            },
            lines,
            revision: 1,
        });
        tab
    }

    /// This question about a screen has no answer until something changes there.
    pub(super) fn waits(&self, cmd: &Command) -> bool {
        let Command::ReadTerm { tab, since, .. } = cmd else {
            return false;
        };
        let known = self.tabs.iter().find(|t| t.view.tab == *tab);
        known.is_some_and(|t| t.view.running && *since == Some(t.revision))
    }

    /// The shell of this tab says one more line.
    pub(super) fn says(&mut self, tab: &str, line: String) {
        if let Some(t) = self.tabs.iter_mut().find(|t| t.view.tab == tab) {
            t.lines.push(line);
            t.revision += 1;
        }
    }

    pub(super) fn ends(&mut self, tab: &str) {
        if let Some(t) = self.tabs.iter_mut().find(|t| t.view.tab == tab) {
            t.view.running = false;
            t.revision += 1;
        }
    }

    pub(super) fn answer(
        &self,
        cmd: &Command,
        scenario: Scenario,
    ) -> Option<Result<Reply, ProtoError>> {
        let empty = scenario == Scenario::PanelsEmpty;
        let reply: Reply = match cmd {
            _ if is_read(cmd) && scenario == Scenario::PanelsFail => {
                return Some(Err(ProtoError::new(
                    ErrorCode::Internal,
                    "falha de exemplo",
                )));
            }
            Command::ListTermTabs { .. } => TermTabs {
                tabs: self.tabs.iter().map(|t| t.view.clone()).collect(),
            }
            .into(),
            Command::ReadTerm { tab, .. } => {
                let Some(t) = self.tabs.iter().find(|t| t.view.tab == *tab) else {
                    return Some(Err(no(Reason::TabNotFound)));
                };
                screen(t).into()
            }
            Command::GetChanges { .. } => Changes {
                branch: self.branch.clone(),
                on_base: self.branch == "main",
                has_upstream: true,
                ahead: 2,
                behind: 1,
                site: Some("github".into()),
                files: self.files.clone(),
                truncated: false,
                blast_radius: self.blast,
            }
            .into(),
            Command::GetFileDiff { path, .. } => {
                let long = scenario == Scenario::PanelsLong;
                FileDiff {
                    path: path.clone(),
                    text: diff(path, if long { 5_000 } else { 4 }, &self.calls),
                    truncated: long,
                }
                .into()
            }
            Command::GetBlastRadius { .. } if !self.blast => {
                return Some(Err(no(Reason::BlastOff)));
            }
            Command::GetBlastRadius { .. } => BlastReport {
                nodes: vec![ImpactNode {
                    path: "src/loja/vitrine.rs".into(),
                    added: 12,
                    removed: 3,
                    symbols: vec!["vitrine".into()],
                    callers: vec!["src/main.rs".into(), "src/loja/pedido.rs".into()],
                    risks: vec![RiskFlag::EnvOrConfig],
                    touched: if self.mapped {
                        super::code_map::touched()
                    } else {
                        vec![]
                    },
                }],
                mapped: self.mapped,
                total_callers: if self.mapped { 4 } else { 2 },
                risk_level: RiskLevel::Medium,
                summary_flags: vec![RiskFlag::EnvOrConfig],
            }
            .into(),
            Command::ListProjectTasks { .. } => self.tasks(empty).into(),
            Command::GetSessionDigest { .. } if !empty => digest().into(),
            Command::ListTasks { .. } if empty => {
                moe_core::tasks::view::SessionTasks::default().into()
            }
            _ => return None,
        };
        Some(Ok(reply))
    }

    fn tasks(&self, empty: bool) -> ProjectTasksReply {
        let task = |name: &str, cmd: &str, kind, confirm| ProjectTask {
            name: name.into(),
            cmd: cmd.into(),
            kind,
            on: None,
            confirm,
        };
        ProjectTasksReply {
            tasks: if empty {
                Vec::new()
            } else {
                vec![
                    task("nextest", "cargo nextest run ${args}", Kind::Test, false),
                    task("clippy", "cargo clippy", Kind::Lint, false),
                    task("publicar", "sh publicar.sh ${args}", Kind::Deploy, true),
                ]
            },
            text: self.tasks.clone(),
            error: None,
        }
    }

    pub(super) fn write(&mut self, cmd: &Command) -> Option<Result<Reply, ProtoError>> {
        let reply: Reply = match cmd {
            Command::TermOpen { .. } if self.empty => TermOpened { tab: "t0".into() }.into(),
            Command::TermOpen { .. } => {
                let tab = self.open("zsh", None, vec!["proj-a $ ".into()]);
                TermOpened { tab }.into()
            }
            Command::OpenTaskTerminal { task, .. } => {
                let known = self
                    .tabs
                    .iter()
                    .find(|t| t.view.task.as_ref() == Some(task));
                let known = known.map(|t| t.view.tab.clone());
                let tab = known.unwrap_or_else(|| {
                    let lines = vec!["   Compiling loja v0.1.0".into()];
                    self.open("nextest", Some(task.clone()), lines)
                });
                TermOpened { tab }.into()
            }
            Command::TermInput { tab, data } => {
                let bytes = base64::engine::general_purpose::STANDARD.decode(data);
                let typed = String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
                let Some(t) = self.tabs.iter_mut().find(|t| t.view.tab == *tab) else {
                    return Some(Err(no(Reason::TabNotFound)));
                };
                for c in typed.chars() {
                    if c == '\r' {
                        t.lines.push("proj-a $ ".into());
                    } else if let Some(last) = t.lines.last_mut() {
                        last.push(c);
                    }
                }
                t.revision += 1;
                Reply::Ack
            }
            Command::TermClose { tab } => {
                self.tabs.retain(|t| t.view.tab != *tab);
                Reply::Ack
            }
            Command::StageChanges { paths, staged, .. } => {
                let of = |f: &&mut ChangedFile| paths.is_empty() || paths.contains(&f.path);
                let all = self.files.iter_mut().filter(of);
                all.for_each(|f| f.staged = *staged);
                Reply::Ack
            }
            Command::CommitChanges { .. } => {
                self.files.retain(|f| !f.staged);
                Reply::Ack
            }
            Command::GetPullRequestPage { .. } => PullRequestPage {
                url: "https://example.com/loja/pull/new/vitrine".into(),
            }
            .into(),
            Command::RunTask { .. } => TaskStarted { task: "r9".into() }.into(),
            Command::SetProjectTasks { text, .. } => {
                self.tasks.clone_from(text);
                Reply::Ack
            }
            Command::SetBlastRadius { on } => {
                self.blast = *on;
                Reply::Ack
            }
            _ => return None,
        };
        Some(Ok(reply))
    }
}

/// What the panes show, with the runs, which the conversation asks for too.
pub(super) fn is_read(cmd: &Command) -> bool {
    is_of_pane(cmd) || matches!(cmd, Command::ListTasks { .. })
}

/// What only the panes ask for.
pub(super) fn is_of_pane(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::ListTermTabs { .. }
            | Command::ReadTerm { .. }
            | Command::GetChanges { .. }
            | Command::GetFileDiff { .. }
            | Command::GetBlastRadius { .. }
            | Command::ListProjectTasks { .. }
            | Command::GetSessionDigest { .. }
    )
}

pub(super) fn is_write(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::TermOpen { .. }
            | Command::OpenTaskTerminal { .. }
            | Command::TermInput { .. }
            | Command::TermResize { .. }
            | Command::TermClose { .. }
            | Command::StageChanges { .. }
            | Command::CommitChanges { .. }
            | Command::PushChanges { .. }
            | Command::GetPullRequestPage { .. }
            | Command::ReviewChanges { .. }
            | Command::SetBlastRadius { .. }
            | Command::RunTask { .. }
            | Command::SetProjectTasks { .. }
    )
}

pub(super) fn refusal(cmd: &Command) -> Option<Reason> {
    Some(match cmd {
        Command::TermOpen { .. } => Reason::FolderMissing,
        Command::TermInput { .. } | Command::TermResize { .. } => Reason::TabEnded,
        Command::TermClose { .. } => Reason::TabNotFound,
        Command::OpenTaskTerminal { .. } => Reason::TaskNotFound,
        Command::StageChanges { .. } | Command::PushChanges { .. } => Reason::GitRefused,
        Command::CommitChanges { .. } => Reason::ConfirmBase,
        Command::GetPullRequestPage { .. } => Reason::NotPushed,
        Command::RunTask { .. } => Reason::TasksOff,
        Command::SetProjectTasks { .. } => Reason::TasksInvalid,
        _ => return None,
    })
}

fn screen(t: &Tab) -> TermScreen {
    let from = t.lines.len().saturating_sub(ROWS);
    let row = |line: &String| {
        let (first, rest) = line.split_at(line.find(' ').unwrap_or(0));
        let first = TermRun {
            text: first.into(),
            fg: Some(0x0044_aa66),
            bold: true,
            ..TermRun::default()
        };
        let rest = TermRun {
            text: rest.into(),
            ..TermRun::default()
        };
        vec![first, rest]
    };
    let rows: Vec<_> = t.lines[from..].iter().map(row).collect();
    let small = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    let last = t.lines.last().map_or(0, |l| l.chars().count());
    TermScreen {
        tab: t.view.tab.clone(),
        title: t.view.title.clone(),
        running: t.view.running,
        revision: t.revision,
        cursor: (small(rows.len().saturating_sub(1)), small(last)),
        rows: Some(rows),
        cursor_visible: true,
        app_cursor: false,
    }
}

fn diff(path: &str, lines: usize, calls: &str) -> String {
    use std::fmt::Write as _;
    let mut all = format!("--- a/{path}\n+++ b/{path}\n@@ -1,3 +1,{} @@\n", lines + 2);
    all.push_str(" use crate::pedido::Pedido;\n-let cor = \"cinza\";\n");
    for n in 0..lines {
        let _ = writeln!(all, "+let item_{n} = {calls}({n});");
    }
    all.push_str(" vitrine.abre();\n");
    all
}

fn digest() -> SessionDigest {
    let step = |name: &str, done| SubagentStep {
        name: name.into(),
        detail: Some("src/loja/vitrine.rs".into()),
        done,
        failed: false,
        ..SubagentStep::default()
    };
    let tool = |id: &str, title: &str, status| Tool {
        id: id.into(),
        title: format!("Agent: {title}"),
        kind: "other".into(),
        status,
        command: None,
        output: String::new(),
        diffs: vec![],
        images: vec![],
        server: None,
        name: None,
        input: None,
        activity: None,
        subagent_steps: vec![step("Read", true), step("Edit", status == ToolStatus::Done)],
        cut: false,
    };
    let server = |name: &str, status: &str| McpServer {
        name: name.into(),
        status: status.into(),
        error: None,
    };
    SessionDigest {
        total: super::ITEMS,
        agent_tools: vec![
            IndexedTool {
                index: 4,
                tool: tool("a1", "procurar os botões", ToolStatus::Done),
            },
            IndexedTool {
                index: 9,
                tool: tool("a2", "conferir a vitrine", ToolStatus::Running),
            },
        ],
        review_files: ["um.rs", "dois.rs", "tres.rs"].map(super::file).into(),
        connectors: vec![
            server("moe", "connected"),
            server("plugin:agenda:agenda", "needs-auth"),
        ],
        artifacts: vec![ArtifactAt {
            index: 7,
            title: "Plano da vitrine".into(),
            kind: "markdown".into(),
        }],
    }
}
