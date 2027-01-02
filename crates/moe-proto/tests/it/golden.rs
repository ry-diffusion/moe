//! Golden JSON for protocol v1: one fixture per frame kind under `tests/golden/v1/`.
//!
//! The fixture is the contract. If a change to a type alters its JSON, this test fails and the
//! diff of the fixture is what a reviewer reads: an additive change is a new optional field or
//! a new kind; anything else is breaking and needs a new major (`golden/v2`).
//! After an intended change, regenerate with `MOE_PROTO_BLESS=1 cargo test -p moe-proto --test it golden::`.
//! Fixtures are public: no hostnames, company names or real paths.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use moe_proto::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/v1")
}

/// Compares `value`'s JSON with the fixture `name`, and checks the fixture parses back to `value`.
fn golden<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(name: &str, value: &T) {
    let path = dir().join(format!("{name}.json"));
    let got = serde_json::to_value(value).unwrap();
    // One that says the same in other spaces or another order stays as it is.
    let same = || fs::read_to_string(&path).is_ok_and(|old| serde_json::from_str::<Value>(&old).is_ok_and(|old| old == got));
    if std::env::var_os("MOE_PROTO_BLESS").is_some() && !same() {
        fs::write(&path, serde_json::to_string_pretty(&got).unwrap() + "\n").unwrap();
    }
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("missing fixture {}: {e} (run with MOE_PROTO_BLESS=1)", path.display()));
    let want: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(got, want, "wire shape of {name} changed: review the fixture diff, bump the protocol if it is breaking");
    let back: T = serde_json::from_value(want).unwrap();
    assert_eq!(&back, value, "{name} does not parse back to its value");
}

fn s(x: &str) -> String {
    x.to_string()
}

fn cmd(c: Command) -> CommandFrame {
    CommandFrame { v: PROTOCOL, id: RequestId(1), command: c }
}

fn ev(e: Event) -> Envelope {
    Envelope { v: PROTOCOL, seq: 42, ts: 1_780_000_000_000, event: e }
}

fn session() -> SessionInfo {
    SessionInfo {
        session_id: s("a1b2c3"),
        title: s("Fix the parser"),
        agent: s("claude"),
        cwd: s("/work/demo"),
        status: SessionStatus::Running,
        parent: Some(s("d4e5f6")),
        plan: vec![PlanStep { content: s("Read the tests"), status: PlanStatus::Done }, PlanStep { content: s("Fix it"), status: PlanStatus::Running }],
        last_message: Some(s("Working on it.")),
        turns: 3,
        tokens: 12_345,
        place: None,
    }
}

fn card() -> CardView {
    CardView {
        id: 7,
        code: String::new(),
        title: s("Add the thing"),
        lane: Lane::NeedsYou,
        urgent: true,
        spec: s("Done when the thing works."),
        note: s("Waiting on a decision."),
        worker: Some(s("a1b2c3")),
        orchestrator: false,
        branch: Some(s("moe/card-7")),
        attempts: 2,
        tokens: 900,
        depends_on: vec![3, 5],
        consequences: Some(Consequences {
            affected: vec![moe_core::consequences::Affected { who: s("users"), how: s("see a new button") }],
            axes: std::array::from_fn(|i| moe_core::consequences::Axis { score: u8::try_from(i).unwrap(), reason: format!("axis {i}") }),
            mitigations: vec![s("ship behind a flag")],
            irreversible: false,
            sensitive: None,
            line: None,
        }),
        project: String::new(),
        created_at: 0,
        external_id: None,
        blockers: vec![],
        frames: vec![],
        design_checked: false,
        sent_back: false,
        persona: None,
        pack_id: None,
        bundle: false,
        model: None,
        agent: None,
        queue_place: None,
        issue: None,
        person: None,
        public_spec: false,
        accepted: false,
        draft: false,
        answer: None,
        part_of: None,
        part_pos: None,
    }
}

fn permission() -> Permission {
    Permission {
        rpc_id: moe_core::RpcId::Num(9),
        title: s("Run a command"),
        command: Some(s("cargo test")),
        tool: Some(s("Bash")),
        target: Some(s("cargo test")),
        session_always: false,
        options: vec![
            moe_core::PermOption { id: s("allow"), name: s("Allow"), kind: s("allow_once") },
            moe_core::PermOption { id: s("reject"), name: s("Reject"), kind: s("reject_once") },
        ],
        answer: None,
        questions: vec![],
        picked: vec![],
        page: 0,
        other: vec![],
        skipped: vec![],
        cursor: 0,
        council: None,
    }
}

fn commands() -> Vec<Command> {
    let image = ImageRef { mime: s("image/png"), sha256: s("0f0e0d0c0b0a09080706050403020100ffeeddccbbaa99887766554433221100") };
    vec![
        Command::ListProjects,
        Command::ListSessions { all: Some(true), status: Some(SessionStatus::Idle), project: Some(s("demo")), session_id: Some(s("a1b2c3")) },
        Command::GetSession { session_id: s("a1b2c3"), since_item: Some(10) },
        Command::GetTranscriptPage { session_id: s("a1b2c3"), before: Some(50), limit: 25 },
        Command::GetSessionDigest { session_id: s("a1b2c3") },
        Command::SearchSessions { query: s("oauth"), archived_only: true, limit: 40 },
        Command::BoardSnapshot { project: Some(s("/work/demo")), card: Some(7), lanes: vec![Lane::Building, Lane::Ready], all: Some(false) },
        Command::GetCard { card: 7, project: Some(s("/work/demo")) },
        Command::GetBlob { sha256: image.sha256.clone(), session_id: None, path: None },
        Command::ListDir { path: s("/work/demo/src") },
        Command::ExportSession { session_id: s("a1b2c3") },
        Command::ListBranches { project: s("/work/demo") },
        Command::ListNotices,
        Command::NewSession {
            title: Some(s("Try it")),
            prompt: Some(s("Look at the parser.")),
            agent: Some(s("codex")),
            cwd: s("/work/demo"),
            model: Some(s("some-model")),
            effort: Some(s("high")),
            perm_mode: Some(s("default")),
        },
        Command::Send { session_id: s("a1b2c3"), message: s("Also run the lints."), priority: Some(Delivery::Later), images: vec![image], files: vec![], uploads: vec![] },
        Command::Steer { session_id: s("a1b2c3"), message: s("Use the other approach.") },
        Command::Cancel { session_id: s("a1b2c3") },
        Command::AnswerPermission { session_id: s("a1b2c3"), index: 12, option_id: Some(s("allow")), answers: None, remember: None },
        Command::Stop { session_id: s("a1b2c3"), end: Some(true), reason: Some(s("No longer needed")), lane: None },
        Command::Archive { session_id: s("a1b2c3"), session_ids: vec![] },
        Command::RenameSession { session_id: s("a1b2c3"), title: s("Parser fix") },
        Command::ForkSession { session_id: s("a1b2c3") },
        Command::DeleteSessions { session_ids: vec![s("a1b2c3"), s("d4e5f6")] },
        Command::MoveSession { session_id: s("a1b2c3"), before: s("d4e5f6") },
        Command::PromoteOrchestrator { session_id: s("a1b2c3"), replace: true },
        Command::OpenFolder { session_id: s("a1b2c3"), app: Some(s("Terminal")) },
        Command::AddProject { path: s("/work/demo") },
        Command::NewProject { path: s("/work/demo") },
        Command::StartOrchestrator { project: s("/work/demo") },
        Command::EditProject { project: s("/work/demo"), name: Some(s("Demo")), icon: Some(s("/work/demo/icon.png")), code: None },
        Command::RemoveProject { project: s("/work/demo") },
        Command::SwitchBranch { project: s("/work/demo"), branch: s("fix/parser") },
        Command::EditSidebar { edit: LayoutOp::MoveProject { project: s("/work/demo"), to: Slot::Group(0), before: Some(s("/work/proj-a")) } },
        Command::DismissNotice { owner: s("Moe"), id: s("autopilot-restart") },
        Command::ActNotice { owner: s("Moe"), id: s("autopilot-restart"), action: s("autopilot-postpone") },
        Command::UploadBlob { mime: s("image/png"), data: s("iVBORw0KGgo=") },
        Command::UploadFile { name: s("notes.txt"), mime: s("text/plain"), data: s("aGk=") },
        Command::UploadChunk { upload_id: s("u-1"), index: 0, data: s("aGk=") },
        Command::UploadFinish { upload_id: s("u-1"), name: s("shot.png"), mime: s("image/png"), chunks: 2, size: 1_048_576, sha256: s("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"), image: true },
        Command::MoveCard { card: 7, lane: Lane::Ready, note: Some(s("Verified.")), depends_on: Some(vec![3]), project: Some(s("/work/demo")) },
        Command::DecideCard { card: 7, text: s("Use a flag."), project: Some(s("/work/demo")) },
        Command::AcknowledgeConsequences { card: 7, project: Some(s("/work/demo")) },
        Command::SetAutopilot { project: s("/work/demo"), on: true },
        Command::SetGate { on: false },
        Command::SetFsd { project: s("/work/demo"), on: true },
        Command::SetCouncilPick { project: s("/work/demo"), role: s("risk"), agent: Some(s("codex")), model: Some(s("some-model")), grade: None },
        Command::CouncilOverturn { decision: 12 },
        Command::TermOpen { session_id: None, cwd: Some(s("/work/demo")), title: Some(s("dev server")) },
        Command::TermInput { tab: s("t-1"), data: s("bHMK") },
        Command::TermResize { tab: s("t-1"), cols: 120, rows: 40 },
        Command::TermClose { tab: s("t-1") },
        Command::OpenStream { port: 3000, kind: None },
        Command::CloseStream { stream: 1 },
        Command::StreamCredit { stream: 1, bytes: 65_536 },
        Command::ForwardPort { port: 3000 },
        Command::UnforwardPort { port: 3000 },
        Command::ListViews,
        Command::OpenView { url: s("http://localhost:3000/"), session_id: Some(s("k1")), shape: ViewShape::Computer },
        Command::CloseView { view: 1 },
        Command::ActOnView { view: 1, act: ViewAct::Give },
        Command::ShareView { view: 1, on: true, mode: ViewMode::Turns, direct: Some(true) },
        Command::PassTurn { view: 1, to: Some(2) },
        Command::ListDevices,
        Command::RevokeDevice { device_id: s("dev-1") },
        Command::GrantScope { device_id: s("dev-1"), scope: s("control") },
        Command::Ping,
        Command::GetCardLog { card: 7 },
        Command::EditCard { card: 7, title: Some(s("Add the thing")), spec: Some(s("Done when it works.")), urgent: Some(true), depends_on: Some(vec![3]), model: Some(s("some-model")), agent: Some(s("claude")) },
        Command::CreateBundle { project: s("/work/demo"), title: s("Small fixes"), spec: s("Do them together."), cards: vec![7, 8] },
        Command::EditBundle { bundle: 9, add: vec![10], remove: vec![7], note: Some(s("On its own.")) },
        Command::ListDesignFrames { project: s("/work/demo") },
        Command::ListDesignFiles { project: s("/work/demo") },
        Command::InstallDesignEditor,
        Command::OpenDesignFile { project: s("/work/demo"), path: s("design/app.figcraft"), edit: true, view: false },
        Command::SaveDesignFile { project: s("/work/demo"), path: s("design/app.figcraft"), copy: false },
        Command::LinkDesign { card: 7, design: vec![DesignRef { doc: s("doc-1"), frame: 12 }] },
        Command::MarkDesignSeen { card: 7 },
        Command::ListWatchers { project: s("/work/demo") },
        Command::WatchPr { project: s("/work/demo"), url: s("owner/repo#7"), triggers: vec![s("checks_finished")] },
        Command::PauseWatcher { id: s("w-1"), paused: true },
        Command::RemoveWatcher { id: s("w-1") },
        Command::GetBoardSettings { project: s("/work/demo") },
        Command::StartCard { card: 7 },
        Command::QueueCard { card: 7, position: Some(1) },
        Command::StopCard { card: 7, reason: Some(s("Not now.")) },
        Command::SetStartQueue { project: s("/work/demo"), on: true },
        Command::SetWorkerLimit { project: s("/work/demo"), limit: 3 },
        Command::SetGlobalWorkerLimit { limit: 0 },
        Command::SetTeamPick { project: s("/work/demo"), role: s("worker"), agent: Some(s("claude")), model: Some(s("some-model")), grade: None },
        Command::IntegrateCard { card: 7 },
        Command::ListCouncilDecisions { project: s("/work/demo") },
        Command::GetProjectRules { project: s("/work/demo") },
        Command::SetProjectRules { project: s("/work/demo"), text: s("gates = \"make check\"\n") },
        Command::ListAdrs { project: s("/work/demo") },
        Command::GetAdr { project: s("/work/demo"), number: 7 },
        Command::GetDiary { project: s("/work/demo") },
        Command::ListProjectFiles { project: s("/work/demo"), copy: None },
        Command::GetProjectFile { project: s("/work/demo"), path: s("docs/plan.md") },
        Command::GetSourceFile { project: s("/work/demo"), copy: Some(s("card-7")), path: s("src/a.rs") },
        Command::SaveSourceFile { project: s("/work/demo"), copy: Some(s("card-7")), path: s("src/a.rs"), opened: s("fn a() {}\n"), text: s("fn b() {}\n") },
        Command::FindSymbols { project: s("/work/demo"), query: s("price") },
        Command::GetCodeMap { project: s("/work/demo"), query: s("price"), kind: Some(SymbolKind::Function) },
        Command::GetSymbol { project: s("/work/demo"), id: s("function:1a2b") },
        Command::SetCodeMap { project: s("/work/demo"), on: true },
        Command::ListWorktrees { project: s("/work/demo") },
        Command::ListSavedViews { project: s("/work/demo") },
        Command::GetSavedView { project: s("/work/demo"), id: 12 },
        Command::RemoveSavedView { project: s("/work/demo"), id: 12 },
        Command::SetBaseBranch { project: s("/work/demo"), branch: s("main") },
        Command::MigrateSessions { project: s("/work/demo"), scope: MigrateScope::Workers, agent: s("claude"), model: Some(s("some-model")) },
        Command::ListMachineWorkers,
        Command::SetMachineWorkerLimit { machine: s("devbox"), limit: 6 },
        Command::ListEngines,
        Command::GetComposer { session_id: s("a1b2c3") },
        Command::FindInSession { session_id: s("a1b2c3"), query: s("oauth") },
        Command::FindMentions { session_id: s("a1b2c3"), query: s("src") },
        Command::ListTasks { session_id: s("a1b2c3") },
        Command::ReadTaskOutput { session_id: s("a1b2c3"), task: s("t-9") },
        Command::ListPlaces { project: s("/work/demo") },
        Command::SymbolMap { session_id: s("a1b2c3") },
        Command::ForkSessionAt { session_id: s("a1b2c3"), index: 12 },
        Command::RewindSession { session_id: s("a1b2c3"), index: 12, files: true },
        Command::RetryMessage { session_id: s("a1b2c3"), index: 12 },
        Command::EditMessage { session_id: s("a1b2c3"), index: 12 },
        Command::OpenArtifact { session_id: s("a1b2c3"), artifact: s("report"), version: Some(2) },
        Command::CancelTask { session_id: s("a1b2c3"), task: s("t-9") },
        Command::CancelWatch { session_id: s("a1b2c3"), watch: s("w-1") },
        Command::ActOnQueued { session_id: s("a1b2c3"), message: 1_780_000_000_000_001, action: QueuedAction::SendNow },
        Command::SetSessionModel { session_id: s("a1b2c3"), agent: Some(s("codex")), model: Some(s("some-model")), effort: Some(s("high")), script: Some(true), stop: true },
        Command::SetPermMode { session_id: s("a1b2c3"), mode: s("plan") },
        Command::SetContract { session_id: s("a1b2c3"), files: vec![s("docs/specs"), s("src/a.rs")] },
        Command::ClearSession { session_id: s("a1b2c3") },
        Command::RememberRule { session_id: s("a1b2c3"), rule: s("Use tabs.") },
        Command::SetTaskPlace { project: s("/work/demo"), machine: Some(s("builder")) },
        Command::RunProjectHere { project: s("/work/demo"), at: 1_798_761_600 },
        Command::SendSuggestion { session_id: s("a1b2c3"), index: 12 },
        Command::AnswerPlan { session_id: s("a1b2c3"), index: 14, go: true, message: s("Pode começar."), picks: vec![] },
        Command::AnswerDraft { card: 7, project: Some(s("/work/demo")), read: s("What changes for you: a blue button."), go: Some(true), message: s("You may start."), picks: vec![s("Blue")] },
        Command::EditParts { card: 7, parts: vec![9, 8] },
        Command::WakeSession { session_id: s("a1b2c3") },
        Command::MigrateSession { session_id: s("a1b2c3"), agent: s("codex"), account: Some(s("codex-2")), model: Some(s("some-model")) },
        Command::GetGithubBoard { project: s("/work/demo") },
        Command::SetGithubBoard { project: s("/work/demo"), board: github_board() },
        Command::PreviewGithubBoard { project: s("/work/demo") },
        Command::SetCardPublic { card: 7, public: true },
        Command::ListTermTabs { session_id: s("a1b2c3") },
        Command::ReadTerm { tab: s("3"), since: Some(41), wait_ms: Some(2000) },
        Command::OpenTaskTerminal { session_id: s("a1b2c3"), task: s("t-9") },
        Command::ListProjectTasks { project: s("/work/demo") },
        Command::RunTask { session_id: s("a1b2c3"), name: s("test"), args: s("-p demo"), on: Some(s("builder")), approved: true },
        Command::SetProjectTasks { project: s("/work/demo"), text: s("[[task]]\nname = \"test\"\ncmd = \"make test\"\n") },
        Command::GetChanges { session_id: s("a1b2c3") },
        Command::GetFileDiff { session_id: s("a1b2c3"), path: s("src/a.rs") },
        Command::StageChanges { session_id: s("a1b2c3"), paths: vec![s("src/a.rs")], staged: true },
        Command::CommitChanges { session_id: s("a1b2c3"), message: s("Fix the parser"), confirm: Some(s("main")) },
        Command::PushChanges { session_id: s("a1b2c3") },
        Command::GetPullRequestPage { session_id: s("a1b2c3") },
        Command::ReviewChanges { session_id: s("a1b2c3"), comments: vec![LineComment { path: s("src/a.rs"), line: 4, removed: true, text: s("let x = 1;"), comment: s("Why remove it?") }] },
        Command::GetBlastRadius { session_id: s("a1b2c3") },
        Command::SetBlastRadius { on: true },
        Command::GetMachineUse,
        Command::MeasureDisk,
        Command::EndProcess { pid: 4242, name: s("node") },
        Command::RemoveWorktree { card: 7 },
        Command::GetDesign { project: s("/work/demo"), doc: Some(s("3")) },
        Command::RenderDesign { project: s("/work/demo"), doc: s("3"), frame: 12, scale: 0.5 },
        Command::GetDesignLayers { project: s("/work/demo"), doc: s("3"), frame: 12 },
        Command::PickDesignLayer { project: s("/work/demo"), doc: s("3"), layer: 14 },
        Command::AddDesignComment { project: s("/work/demo"), doc: s("3"), page: 1, frame: 12, x: 40.5, y: 8.0, text: s("Bigger") },
        Command::ReplyDesignComment { project: s("/work/demo"), doc: s("3"), comment: 5, text: s("Done") },
        Command::ResolveDesignComment { project: s("/work/demo"), doc: s("3"), comment: 5, resolved: true },
        Command::PreviewDesign { project: s("/work/demo"), doc: s("3") },
        Command::GetPluginUi { session_id: Some(s("a1b2c3")) },
        Command::GetPluginView { plugin: s("deploys"), id: s("main") },
        Command::RunPluginAction { session_id: Some(s("a1b2c3")), plugin: s("deploys"), action: s("refresh") },
        Command::PressAgentBand { session_id: s("a1b2c3"), plugin: s("stats"), handle: 7 },
        Command::GetSideChat { session_id: s("a1b2c3") },
        Command::SendSideChat { session_id: s("a1b2c3"), message: s("What is this?") },
        Command::GetPreferences,
        Command::SetPreference { preference: Preference::KeepAwake(s("always")) },
        Command::ListAccounts,
        Command::EditAccounts { edit: AccountEdit::Add { agent: s("claude"), label: Some(s("Work")) } },
        Command::EditBots { edit: BotEdit::Save { bot: bot() } },
        Command::EditPermissions { remove: Some(perm_rule(Verdict::Deny)), add: Some(perm_rule(Verdict::Allow)) },
        Command::ListRuleFiles,
        Command::GetRuleFile { path: s("/work/demo/CLAUDE.md") },
        Command::SetRuleFile { path: s("/work/demo/CLAUDE.md"), text: s("Use tabs.\n"), opened: Some(s("Use spaces.\n")), force: true },
        Command::GetRemoteAccess,
        Command::SetRemoteAccess { on: true },
        Command::PairDevice { scope: s("read"), machine: None },
        Command::StopPairing,
        Command::RevokeAllDevices,
        Command::ListDeviceHistory { limit: Some(50) },
        Command::SetWebAccess { access: web_access() },
        Command::ListConnections,
        Command::EditConnections { edit: ConnectionEdit::Save { address: s("moe.example.com:443"), token: SecretText(s("a-made-up-token")) } },
        Command::TestConnection { address: s("moe.example.com:443") },
        Command::ListPeers,
        Command::OfferThrough { machine: Some(s("box")) },
        Command::ListMachines,
        Command::EditMachines { edit: MachineEdit::Add { machine: machine("box") } },
        Command::SetMachineSlots { project: s("/work/demo"), machine: s("box"), slots: 2 },
        Command::TestMachine { machine: s("box") },
        Command::GetMachineSetup { machine: s("box") },
        Command::ListPlugins,
        Command::SetPluginEnabled { name: s("hello"), on: true },
        Command::OpenPluginsFolder,
        Command::CreatePlugin { name: s("hello") },
        Command::GetGroup { session_id: s("a1b2c3") },
        Command::ReplyInGroup { session_id: s("a1b2c3"), index: 4, message: s("The first one") },
        Command::StartChat { project: Some(s("/work/demo")), message: s("@Moe what is on the board?") },
        Command::PlanProject { idea: s("a site for my bakery"), parent: Some(s("/work")) },
        Command::CreateProject { idea: s("a site for my bakery"), parent: s("/work"), name: s("my-bakery") },
        Command::GetProjectSetup { project: s("/work/my-bakery") },
        Command::GetCardTalk { card: 7 },
        Command::GetCardReviews { card: 7 },
        Command::CommentCard { card: 7, text: s("@Conselho/UX does it fit?"), reply_to: Some(1), file: Some(s("src/a.rs")), line: Some(3), quote: Some(s("let a = 1;")) },
        Command::GetCardChanges { card: 7 },
        Command::GetCardDiff { card: 7, path: s("src/a.rs") },
        Command::GetTestLog { card: 7, round: 2, test: s("test") },
        Command::RefuseCard { card: 7, why: s("Another way: no new screen.") },
        Command::RetryComment { card: 7, comment: Some(2) },
        Command::MarkCardMember { card: 7, member: s("ux"), on: true },
        Command::SetMemberSkill { project: s("/work/demo"), member: s("ux"), skill: s("gud-ux") },
        Command::SetMemberAsk { project: s("/work/demo"), on: false },
        Command::ListMoves,
        Command::AskMove { session_id: s("a1b2c3") },
        Command::LookMove { repository: s("example.com/people/house"), agent: s("claude"), profile: Some(s("claude-2")) },
        Command::LeadMove { id: move_id(), window: s("w-1"), on: true },
        Command::LeaveMove { session_id: s("a1b2c3"), window: s("w-1"), to: move_look(), project: s("/work/demo"), profile: Some(s("claude-2")), whole: Some(false) },
        Command::PackMove { id: move_id() },
        Command::ReadMove { id: move_id(), offset: 524_288 },
        Command::PutMove { id: move_id(), offset: 524_288, size: 1_048_576, data: secret("aGk=") },
        Command::ReceiveMove { id: move_id(), size: 1_048_576, sha256: "2c".repeat(32), project: s("/work/demo"), profile: Some(s("claude-2")), words: true },
        Command::CloseMove { receipt: move_receipt() },
        Command::OpenMove { id: move_id(), proof: secret("a made-up proof") },
        Command::SettleMove { id: move_id() },
        Command::GiveUpMove { id: move_id() },
        Command::DropMove { id: move_id(), proof: secret("a made-up proof") },
    ]
}

fn secret(x: &str) -> SecretText {
    SecretText(s(x))
}

fn move_id() -> String {
    "0f".repeat(16)
}

fn move_look() -> MoveLook {
    MoveLook { host: "1a".repeat(16), repository: s("example.com/people/house"), projects: vec![s("/work/demo")], commits: vec!["4b".repeat(20)], engine: true, account: Some(secret("person@example.com")), free: Some(1_073_741_824) }
}

fn move_receipt() -> MoveReceipt {
    MoveReceipt { id: move_id(), key: s("d4e5f6"), sha256: "2c".repeat(32), proof: secret("a made-up receipt") }
}

fn bot() -> BotView {
    BotView { id: s("ana"), name: s("Ana"), avatar: s("A"), agent: Some(s("claude")), account: Some(s("claude-2")), instructions: s("Be brief."), board: true, builtin: false }
}

fn machine(name: &str) -> MachineAddress {
    MachineAddress { name: s(name), address: s("ana@example.com") }
}

fn web_access() -> WebAccess {
    WebAccess { enabled: true, origins: vec![s("https://moe.example.com")], hosts: vec![s("moe.example.com:443")] }
}

fn perm_rule(verdict: Verdict) -> PermRule {
    PermRule { verdict, tool: s("Bash"), pattern: Some(s("cargo test*")), project: Some(s("/work/demo")) }
}

fn plan_window() -> PlanWindow {
    PlanWindow { window: s("5h"), share: 0.5, resets_at: Some(1_780_000_000) }
}

fn preferences() -> Preferences {
    Preferences {
        language: s("en"),
        appearance: s("system"),
        chat_style: s("claude"),
        group_column: false,
        keep_awake: s("while_agents_run"),
        thinking: false,
        thinking_display: s("summarized"),
        tasks_full: false,
        progress_in_header: true,
        orchestrator_level: s("off"),
        auto_archive: true,
        notifications: true,
        default_agent: s("claude"),
        roles: [(s("worker"), TeamPick { agent: Some(s("codex")), model: Some(s("some-model")) })].into(),
        next: [(s("orchestrator"), Next { agent: s("claude"), model: Some(s("opus")), grade: Some(s("hard")), ..Next::default() })].into(),
        profiles: [(s("normal"), [(s("claude"), s("sonnet")), (s("codex"), s(""))].into())].into(),
        dropped_model: Some(s("some-model")),
        limit_mode: s("sleep"),
        signature: s("custom"),
        signature_commit: s("Signed-off"),
        signature_pr: s("Made with care"),
        project_signatures: [(s("/work/demo"), s("none"))].into(),
        run_task: true,
        script_only: false,
        auto_continue: false,
        io_warning: false,
        start_design_tool: false,
        blast_radius: true,
        unbatched_projects: vec![s("/work/demo")],
        notice_minutes: 30,
        push: true,
        permissions: vec![perm_rule(Verdict::Allow)],
        bots: vec![bot()],
        // As it is on a Moe in use: a client from before never sees it.
        welcome: false,
    }
}

/// Card MOE-1224: the short forms of the settings commands, and every setting's own shape on the wire.
#[test]
fn the_short_forms_of_the_settings_commands_match_their_fixtures() {
    let set = |name: &str, preference| golden(name, &cmd(Command::SetPreference { preference }));
    set("command_set_preference_flag", Preference::RunTask(false));
    set("command_set_preference_role_cleared", Preference::RoleAgent { role: s("worker"), agent: None });
    set("command_set_preference_signature_follow", Preference::Signature { project: Some(s("/work/demo")), mode: None });
    set("command_set_preference_batch", Preference::BatchNotices { project: s("/work/demo"), on: false });
    set("command_set_preference_push_off", Preference::PushAddress(None));
    golden("command_edit_connections_remove", &cmd(Command::EditConnections { edit: ConnectionEdit::Remove { address: s("moe.example.com:443") } }));
    set("command_set_preference_heavy_slots", Preference::HeavySlots(4));
    set("command_set_preference_gate_slots", Preference::GateSlots(2));
    set("command_set_preference_build_cores", Preference::BuildCores(0));
    set("command_set_preference_welcomed", Preference::Welcomed(true));
    set("command_set_preference_move_conversations", Preference::MoveConversations(true));
    set("command_set_preference_grade", Preference::Grade { grade: s("normal"), spare: true, agent: Some(s("claude")), model: Some(s("sonnet")) });
    golden("command_start_chat_group", &cmd(Command::StartChat { project: None, message: s("Good morning") }));
    golden("command_plan_project_default", &cmd(Command::PlanProject { idea: s("a site for my bakery"), parent: None }));
    golden("command_edit_machines_edit", &cmd(Command::EditMachines { edit: MachineEdit::Edit { from: machine("box"), to: machine("bigger-box") } }));
    golden("command_edit_machines_remove", &cmd(Command::EditMachines { edit: MachineEdit::Remove { machine: machine("box") } }));
    golden("command_edit_bots_delete", &cmd(Command::EditBots { edit: BotEdit::Delete { id: s("ana") } }));
    golden("command_edit_accounts_sign_in", &cmd(Command::EditAccounts { edit: AccountEdit::SignIn { id: s("claude-2") } }));
}

fn code_symbol(name: &str, users: u32) -> CodeSymbol {
    CodeSymbol { id: s("function:1a2b"), name: s(name), kind: SymbolKind::Function, path: s("src/lib.rs"), line: 12, users }
}

fn design_comment() -> DesignComment {
    DesignComment { id: 5, author: s("Ana"), text: s("Bigger"), created: 1_700_000_000, resolved: false, frame: Some(12), at: Some((40.5, 8.0)), replies: vec![DesignReply { author: s("Moe"), text: s("Done"), created: 1_700_000_100 }] }
}

fn plugin_button() -> PluginButton {
    PluginButton { label: s("Refresh"), action: s("refresh"), style: PluginButtonStyle::Primary, icon: Some(s("arrow-clockwise")), disabled: false }
}

fn plugin_view_info() -> PluginViewInfo {
    PluginViewInfo { plugin: s("deploys"), id: s("main"), title: s("Deploys"), icon: Some(s("lightning")), badge: Some(PluginBadge { text: s("live"), color: PluginColor::Green }) }
}

fn github_board() -> GithubBoard {
    GithubBoard { on: true, repo: s("owner/repo"), number: Some(3), people: vec![s("ana"), s("bia")] }
}

fn view_sample() -> ViewInfo {
    ViewInfo { view: 1, url: s("http://localhost:3000/"), title: s("Home"), session_id: Some(s("k1")), from: None, driver: ViewDriver::Agent, kind: ViewKind::Page, shape: ViewShape::Computer, size: Some((1920, 1080)), project: None, design: None, drawn: None, served: false, blocked: false, trouble: None, shared: None }
}

/// One sample per [`Reply`] kind, in `Reply::KINDS` order.
fn replies() -> Vec<Reply> {
    let item = || IndexedItem { index: 4, item: Item::Agent { text: s("Done."), images: vec![] } };
    vec![
        Reply::Projects(ProjectsReply { projects: vec![s("/work/demo")], layout: None, names: Default::default(), codes: Default::default(), person: None, icons: Default::default(), account: None, repositories: Default::default(), chosen: Default::default() }),
        Reply::Sessions(SessionsReply { note: Some(s("1 of 3 sessions shown")), sessions: vec![session()] }),
        Reply::Session(SessionReply { session: session(), items: vec![item()], loaded: true }),
        Reply::TranscriptPage(TranscriptPage { items: vec![item()], total: 5, has_more: true, loaded: true, ..Default::default() }),
        Reply::SessionDigest(SessionDigest {
            total: 120,
            agent_tools: vec![IndexedTool { index: 3, tool: moe_core::Tool { id: s("t1"), title: s("Agent: explore"), kind: s("other"), status: moe_core::ToolStatus::Done, command: None, output: s(""), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![], cut: false } }],
            review_files: vec![ReviewFile { path: s("src/a.rs"), added: 4, removed: 1 }],
            connectors: vec![moe_core::McpServer { name: s("linear"), status: s("needs-auth"), error: None }],
            artifacts: vec![ArtifactAt { index: 7, title: s("Plan"), kind: s("markdown") }],
        }),
        Reply::SearchHits(SearchHits { hits: vec![SearchHit { session_id: s("a1b2c3"), title: s("Fix auth"), snippet: Some(s("…OAuth token…")), archived: false, match_count: 2 }] }),
        Reply::BoardSnapshot(BoardSnapshotReply { version: 88, cards: vec![card()] }),
        Reply::Card(Box::new(card())),
        Reply::DirListing(DirListing { entries: vec![DirEntry { name: s("src"), dir: true }, DirEntry { name: s("README.md"), dir: false }] }),
        Reply::Blob(BlobData { mime: s("image/png"), data: s("aGkK") }),
        Reply::SessionStarted(SessionStarted { session_id: s("a1b2c3"), status: s("started") }),
        Reply::Delivered(Delivered { delivery: s("queued"), message: s("queued: session 1 reads it when its turn ends") }),
        Reply::Message(MessageReply { message: s("stopped") }),
        Reply::Answered(Answered { answered: true }),
        Reply::Archived(Archived { archived: true }),
        Reply::BlobStored(BlobStored { sha256: s("0f0e0d0c0b0a09080706050403020100ffeeddccbbaa99887766554433221100") }),
        Reply::Moved(Moved { card: 7, lane: Lane::Building, message: s("card #7 is now in building") }),
        Reply::CardNote(CardNote { card: 7, message: s("noted") }),
        Reply::Settings(SettingsValues::council_pick("product", Some("claude"), None)),
        Reply::Overturned(Overturned { decision: 12, overturned: true }),
        Reply::TermOpened(TermOpened { tab: s("t-1") }),
        Reply::StreamOpened(StreamOpened { stream: 1, window: Some(65_536) }),
        Reply::Views(ViewsReply { views: vec![view_sample()] }),
        Reply::Devices(DevicesReply { devices: vec![DeviceInfo { device_id: s("d-1"), scope: s("read-only"), name: None, paired_at: None, last_seen: None, last_address: None }] }),
        Reply::Markdown(Markdown { markdown: s("# Fix the parser\n\n**You:** Go on.\n\n") }),
        Reply::Branches(BranchesReply { current: Some(s("main")), branches: vec![s("main"), s("fix/parser")] }),
        Reply::Notices(NoticesReply { notices: vec![notice()] }),
        Reply::CardLog(CardLog { card: 7, entries: vec![CardLogEntry { at: 1_780_000_000, kind: s("decision"), text: s("Use a flag."), ..Default::default() }, CardLogEntry { at: 1_780_000_060, kind: s("decision"), text: s("Go left."), who: s("agent"), name: s("Ana") }] }),
        Reply::CardReviews(CardReviews {
            card: 7,
            rounds: vec![ReviewRound {
                round: 2,
                commit: s("3f2a1b9"),
                said: s("The button fits now."),
                started_at: 1_780_000_000,
                ended_at: Some(1_780_000_900),
                outcome: s("changes"),
                reviews: vec![
                    ReviewVerdict { who: s("reviewer"), verdict: s("approved"), line: s("It does what was asked."), at: Some(1_780_000_600), ..ReviewVerdict::default() },
                    ReviewVerdict { who: s("adversary"), verdict: s("changes"), line: s("An empty file breaks it."), proof: s("test empty_file: panicked"), at: Some(1_780_000_900), ..ReviewVerdict::default() },
                    ReviewVerdict { who: s("member"), name: s("ux"), ..ReviewVerdict::default() },
                ],
                tests: vec![ReviewTest { name: s("test"), state: s("passed"), secs: Some(40), commit: s("3f2a1b9"), log: s("/tmp/gate.log"), why: vec![] }],
            }],
            missing: vec![CardMissing { what: s("comments"), reason: moe_proto::Reason::CommentsOpen, text: s("card DEMO-7 has comments of its review that are not closed: #3") }],
            council: true,
            adversary: true,
        }),
        Reply::CardChanges(CardChanges {
            card: 7,
            base: s("main"),
            commit: s("3f2a1b9"),
            files: vec![CardFile { path: s("src/a.rs"), added: 7, removed: 2 }],
            truncated: false,
            landed: Some(CardLanded { commit: s("9c1d2e3"), at: 1_780_000_000, version: s("1.2.0") }),
        }),
        Reply::TestLog(TestLog { text: s("test a ... FAILED"), truncated: true }),
        Reply::CardTalk(CardTalk {
            card: 7,
            comments: vec![CardComment { id: 2, at: 1_780_000_000, who: s("member"), name: s("ux"), text: s("It fits."), reply_to: Some(1), state: s("said"), lacks: s("gud-ux"), ..CardComment::default() }],
            members: vec![s("ux")],
            impact: Some(s("thinking")),
        }),
        Reply::DesignFrames(DesignFrames { frames: vec![DesignFrame { doc: s("doc-1"), page: s("Page 1"), frame: 12, name: s("Home") }] }),
        Reply::DesignFiles(DesignFiles { files: vec![DesignFile { path: s("design/app.figcraft"), bytes: 58_167 }], download: 0, unsupported: false }),
        Reply::DesignOpened(DesignOpened { page: s("/view/design/"), socket: s("/view/s/t1/?file=f1&token=k1"), local: None, edit: true, view: None }),
        Reply::Watchers(Watchers { watchers: vec![WatcherView { id: s("w-1"), target: s("owner/repo#7"), triggers: vec![s("checks_finished")], state: s("watching"), owner: s("board"), last_event: 1_780_000_000 }] }),
        Reply::BoardSettings(BoardSettings { base: Some(s("main")), queue: true, worker_limit: 3, global_worker_limit: 4, autopilot: true, gate: true, fsd: false, team: [(s("worker"), TeamPick { agent: Some(s("claude")), model: None })].into(), council: [(s("risk"), TeamPick::default())].into(), member_skills: [(s("ux"), s("gud-ux"))].into(), member_ask_off: true, next: [(s("reviewer"), Next { agent: s("codex"), model: None, grade: Some(s("normal")), reserve: Some(s("claude")), spent: Some(s("claude")), percent: 83, missing: true })].into(), dropped_model: Some(s("some-model")) }),
        Reply::CardStart(CardStart { card: 7, state: StartState::Queued, session_id: None, position: Some(2), message: s("queued") }),
        Reply::CouncilDecisions(CouncilDecisions { decisions: vec![CouncilDecisionView { id: 12, card: Some(7), at: 1_780_000_000, question: s("Which?"), choice: s("A flag"), record: s("risk: A flag"), overturned: false }] }),
        Reply::ProjectRules(ProjectRules { text: s("gates = \"make check\"\n") }),
        Reply::ProjectFiles(ProjectFiles { files: vec![s("docs/plan.md"), s("src/lib.rs")], more: true, changed: vec![(s("src/lib.rs"), FileMark::Changed)] }),
        Reply::SourceFile(SourceFile { text: s("fn a() {}\n"), changed: vec![(1, 1, FileMark::New)], was: Some(s("fn b() {}\n")) }),
        Reply::Worktrees(Worktrees { worktrees: vec![Worktree { name: s("card-7"), branch: Some(s("cards/7")), said: s("Add a flag"), at: 1_780_000_000, main: false }] }),
        Reply::SavedViews(SavedViews { views: vec![SavedView { id: 12, session_id: s("abc"), title: s("Buy with a coupon"), by: s("Claude Code"), at: 1_780_000_000, ran: true, commit: s("3f2a1b9"), steps: 2, failed: 1, picture: Some("a".repeat(64)) }] }),
        Reply::SavedSteps(SavedSteps { steps: vec![SavedStep { label: s("Open the shop"), picture: Some("a".repeat(64)), ok: Some(true), ..SavedStep::default() }, SavedStep { label: s("Pay"), ok: Some(false), why: s("Expected: 90\nReceived: 100"), at: s("shop.spec.ts:14"), ms: Some(1200), ..SavedStep::default() }] }),
        Reply::Symbols(Symbols { symbols: vec![SymbolAt { path: s("src/lib.rs"), line: 12, text: s("pub fn price() -> u64 {") }], more: true }),
        Reply::CodeMap(CodeMap { state: MapState::Ready { old: true }, symbols: vec![code_symbol("price", 7)], more: true, kinds: vec![(SymbolKind::Function, 12)], rev: 0 }),
        Reply::SymbolUses(SymbolUses { symbol: code_symbol("price", 1), signature: Some(s("(cart: &Cart) -> u64")), about: Some(s("What the cart costs.")), used_by: vec![SymbolUse { symbol: code_symbol("pay", 0), line: 31, maybe: false, test: true }], uses: vec![SymbolUse { symbol: code_symbol("Cart::sum", 2), line: 13, maybe: true, test: false }], more: true }),
        Reply::Adrs(Adrs { adrs: vec![AdrInfo { number: 7, title: s("Use a flag"), status: s("accepted") }] }),
        Reply::Diary(Diary {
            entries: vec![
                DiaryEntry { at: 1_798_700_000, day_only: false, kind: s("done"), text: s("it is live"), card: Some(7), path: None },
                DiaryEntry { at: 1_798_632_000, day_only: true, kind: s("record"), text: s("The night it fell"), card: None, path: Some(s("docs/logbook/2026-12-30-night.md")) },
            ],
            more: true,
        }),
        Reply::Migrating(Migrating { sessions: vec![s("abc")] }),
        Reply::GithubStatus(GithubStatus { board: github_board(), synced_at: Some(1_780_000_000), problem: Some(s("no network")) }),
        Reply::GithubPreview(GithubPreview { out: vec![s("create the issue DEMO-7 Add the thing")], back: vec![s("DEMO-8: lane → done, by @ana")], held: vec![s("DEMO-9: it has a word of the private list")] }),
        Reply::Engines(Engines { engines: vec![Engine { agent: s("claude"), name: s("Claude Code"), models: vec![ModelOpt { id: s("some-model"), name: s("Some model"), efforts: vec![] }], accounts: vec![] }] }),
        Reply::MachineWorkers(MachineWorkersList { machines: vec![
            MachineWorkers {
                machine: s("local"),
                limit: 0,
                running: 1,
                tasks: vec![],
                projects: Some(vec![]),
                usage: Some(moe_core::machines::Usage { cpu: 100, cpu_full: true, memory_free: 8 << 30, memory_total: 32 << 30, disk_free: Some(120 << 30) }),
                system: Some(s("macos")),
            },
            MachineWorkers {
                machine: s("devbox"),
                limit: 6,
                running: 4,
                tasks: vec![
                    MachineTask { name: s("build DEMO-6"), waits: false, wait: None, project: Some(s("/work/demo")), secs: Some(72), percent: Some(40) },
                    MachineTask { name: s("test DEMO-7"), waits: true, wait: Some(s("tasks")), project: Some(s("/work/demo")), secs: None, percent: None },
                ],
                projects: Some(vec![moe_core::machines::ProjectLoad { project: s("/work/demo"), running: 4, taken: 5, limit: 5, waiting: 2 }]),
                usage: None,
                system: None,
            },
        ] }),
        Reply::Ack,
        Reply::Pong,
        Reply::Composer(composer()),
        Reply::FoundItems(FoundItems { indexes: vec![3, 12] }),
        Reply::Mentions(Mentions { items: vec![moe_core::Cmd { name: s("src/"), description: s(""), hint: s("") }] }),
        Reply::SessionTasks(session_tasks()),
        Reply::TaskOutput(TaskOutput { text: s("12 passed\n"), truncated: false }),
        Reply::Places(Places { system: s("linux"), machines: vec![s("builder")], task_machine: Some(s("builder")) }),
        Reply::Draft(Draft { text: s("Fix the parser"), images: vec![ImageRef { mime: s("image/png"), sha256: s("0f0e0d0c0b0a09080706050403020100ffeeddccbbaa99887766554433221100") }], files: vec![] }),
        Reply::TermTabs(TermTabs { tabs: vec![TermTabView { tab: s("3"), title: s("test · t-9"), cwd: s("/work/demo"), running: true, by_agent: true, task: Some(s("t-9")) }] }),
        Reply::TermScreen(TermScreen { tab: s("3"), title: s("zsh"), running: true, revision: 41, rows: Some(vec![vec![TermRun { text: s("ok"), fg: Some(0x00b5_bd68), bold: true, ..TermRun::default() }, TermRun { text: s(" $"), ..TermRun::default() }]]), cursor: (0, 4), cursor_visible: true, app_cursor: false }),
        Reply::ProjectTasks(ProjectTasksReply { tasks: vec![ProjectTask { name: s("test"), cmd: s("make test"), kind: moe_core::tasks::Kind::Test, on: None, confirm: false }], text: s("[[task]]\nname = \"test\"\ncmd = \"make test\"\n"), error: None }),
        Reply::TaskStarted(TaskStarted { task: s("t-9") }),
        Reply::Changes(Changes { branch: s("fix/parser"), on_base: false, has_upstream: true, ahead: 1, behind: 0, site: Some(s("github")), files: vec![ChangedFile { path: s("src/a.rs"), added: 4, removed: 1, staged: true, untracked: false }], truncated: false, blast_radius: true }),
        Reply::FileDiff(FileDiff { path: s("src/a.rs"), text: s("@@ -1 +1 @@\n-a\n+b\n"), truncated: false }),
        Reply::PullRequestPage(PullRequestPage { url: s("https://github.com/owner/repo/compare/main...fix/parser?expand=1") }),
        Reply::BlastRadius(BlastRadius { nodes: vec![moe_core::blast_radius::ImpactNode { path: s("src/a.rs"), added: 4, removed: 1, symbols: vec![s("parse")], callers: vec![s("src/b.rs")], risks: vec![moe_core::blast_radius::RiskFlag::TestsWeakened], touched: vec![moe_core::blast_radius::Touched { id: s("function:1a2b"), name: s("parse"), users: vec![moe_core::blast_radius::User { name: s("load"), path: s("src/b.rs"), line: 8, maybe: true, test: true }], more: 3 }] }], mapped: true, total_callers: 1, risk_level: moe_core::blast_radius::RiskLevel::Medium, summary_flags: vec![moe_core::blast_radius::RiskFlag::TestsWeakened] }),
        Reply::MachineUse(MachineUse { owners: vec![OwnerUse { kind: OwnerKind::Session, name: s("Fix auth"), session_id: Some(s("a1b2c3")), tab: None, project: Some(s("/work/demo")), cpu: 12.5, mem: 1_048_576, processes: vec![ProcessUse { pid: 4242, depth: 1, name: s("node"), label: s("node …/server.js"), cpu: 12.5, mem: 1_048_576, can_end: true }] }], worktrees: vec![WorktreeInfo { card: 7, code: s("DEMO-7"), project: s("/work/demo"), branch: s("moe/DEMO-7"), done: true }] }),
        Reply::DiskSizes(DiskSizes { worktrees: vec![WorktreeSize { card: 7, bytes: 1_048_576 }], builds: vec![BuildSize { dir: s("/work/demo/target"), project: s("/work/demo"), card: None, kind: s("project"), occupied: 2_097_152, freed: 1_048_576 }], builds_total: 2_097_152 }),
        Reply::ProcessEnded(ProcessEnded { ended: 2, of: 2 }),
        Reply::Design(Design { docs: vec![DesignDoc { id: s("3"), name: s("App"), active: true }], doc: s("3"), revision: 99, current_page: Some(1), pages: vec![DesignPage { id: 1, name: s("Screens"), frames: vec![DesignPageFrame { id: 12, name: s("Home"), width: 390.0, height: 844.0 }] }], comments: vec![design_comment()], live: true }),
        Reply::DesignImage(DesignImage { data: s("iVBORw0KGgo="), scale: 0.5 }),
        Reply::DesignLayers(DesignLayers { layers: vec![DesignLayer { id: 12, name: s("Home"), kind: s("FRAME"), x: 0.0, y: 0.0, w: 390.0, h: 844.0 }], truncated: false }),
        Reply::DesignComments(DesignComments { comments: vec![design_comment()] }),
        Reply::PluginUi(PluginUi { icons: Default::default(),
            revision: 4,
            bands: vec![PluginBand { plugin: s("stats"), id: s("b"), chips: vec![PluginChip { label: s("Lite"), on: true, action: s("lite") }], buttons: vec![plugin_button()], metrics: vec![PluginStat { label: s("cost"), value: s("0.50"), sub: Some(s("2 turns")), color: None }], notice: Some(PluginNotice { text: s("New"), buttons: vec![] }) }],
            panels: vec![PluginPanel { plugin: s("stats"), id: s("p"), title: s("Stats"), items: vec![PluginItem { text: s("ok"), color: PluginColor::Green, action: None }], action: Some(s("open")) }],
            views: vec![plugin_view_info()],
            busy: vec![s("deploys")],
            agent_band: Some(s(r#"{"type":"Text","props":{"text":"hi"}}"#)),
        }),
        Reply::PluginView(PluginView {
            info: plugin_view_info(),
            subtitle: Some(s("demo")),
            header_actions: vec![plugin_button()],
            sections: vec![PluginSection {
                title: Some(s("Now")),
                meta: None,
                blocks: vec![
                    PluginBlock::Chips(vec![PluginChip { label: s("prod"), on: false, action: s("env") }]),
                    PluginBlock::Banner { title: s("Protected"), detail: None, color: PluginColor::Amber, buttons: vec![] },
                    PluginBlock::Stats(vec![PluginStat { label: s("pods"), value: s("3"), sub: None, color: Some(PluginColor::Red) }]),
                    PluginBlock::Actions(vec![plugin_button()]),
                    PluginBlock::Rows(vec![PluginRow { title: s("api"), subtitle: None, meta: Some(s("1 min")), badge: Some(PluginBadge { text: s("up"), color: PluginColor::Green }), dot: Some(PluginColor::Accent), selected: true, action: Some(s("pick")), actions: vec![] }]),
                    PluginBlock::Facts(vec![PluginFact { key: s("sha"), value: s("abc"), mono: true }]),
                    PluginBlock::Code { title: Some(s("log")), text: s("started") },
                    PluginBlock::Text(s("text")),
                    PluginBlock::Empty { icon: None, title: s("Nothing"), body: None, status: None, actions: vec![] },
                ],
            }],
            truncated: false,
        }),
        Reply::PluginActed(PluginActed { effects: vec![PluginEffect::Copy { text: s("abc") }, PluginEffect::Open { target: s("https://example.com") }, PluginEffect::ShowView { plugin: s("deploys"), id: s("main") }] }),
        Reply::SideChat(SideChat { session_id: Some(s("d4e5f6")) }),
        Reply::Preferences(preferences()),
        Reply::Accounts(Accounts { engines: vec![EngineAccounts { agent: s("claude"), name: s("Claude Code"), path: Some(s("/usr/local/bin/claude")), signed_in: Some(s("ana@example.com")), limits: vec![plan_window()], install: None, sign_in: None, many: true, signs: true, accounts: vec![AccountInfo { id: s("claude-2"), label: s("Work"), signed_in: None, limits: vec![] }] }] }),
        Reply::RuleFiles(RuleFiles { files: vec![RuleFileInfo { path: s("/work/demo/CLAUDE.md"), project: Some(s("/work/demo")), exists: true }] }),
        Reply::RuleFile(RuleFileText { path: s("/work/demo/CLAUDE.md"), text: Some(s("Use tabs.\n")) }),
        Reply::RemoteAccess(RemoteAccess {
            available: true,
            address: Some(s("127.0.0.1:47421")),
            idle_days: 30,
            pairing: Some(PairingState { address: s("127.0.0.1:50000"), scope: s("read"), expires_at: 1_780_000_120 }),
            web: web_access(),
            fixed_origins: vec![s("https://other.example.com")],
            fixed_hosts: vec![s("other.example.com")],
            through: Some(Through { machine: s("box"), linked: true, problem: None, stopped: false, open: None }),
            paired_there: None,
        }),
        Reply::PairingCode(PairingCode { code: s("AAAAA-BBBBB"), uri: s("moe-pair://127.0.0.1:50000/#AAAAA-BBBBB"), address: s("127.0.0.1:50000"), scope: s("read"), expires_at: 1_780_000_120 }),
        Reply::DeviceHistory(DeviceHistory { actions: vec![DeviceAction { at: 1_780_000_000, action: s("send"), result: s("ok"), device_id: Some(s("d-1")), device: Some(s("Phone")), target: Some(s("session:a1b2c3")) }] }),
        Reply::Connections(Connections { connections: vec![ConnectionInfo { address: s("moe.example.com:443"), token: true }] }),
        Reply::Peers(Peers { peers: vec![Peer { id: s("d-1"), name: s("Laptop"), since: 1_780_000_000, away: false, kind: None }], here: None, names: [(s("devbox"), s("Devbox SP"))].into() }),
        Reply::Machines(Machines {
            machines: vec![MachineInfo { name: s("box"), address: s("ana@example.com"), slots: [(s("/work/demo"), 2)].into() }],
            problem: Some(s("line 3 cannot be read")),
            max_slots: 8,
            this_computer: ThisComputer { cores: 10, heavy_slots: 4, max_heavy_slots: 64, gate_slots: 1, max_gate_slots: 4, build_cores: 8 },
            of_account: vec![s("laptop")],
        }),
        Reply::MachineTest(MachineTest { git: true, cargo: false, free: Some(2_147_483_648) }),
        Reply::MachineSetup(MachineSetup { system: s("Linux x86_64"), steps: vec![SetupStep { step: s("install"), done: true, command: s("moe-daemon devbox add ana@example.com") }] }),
        Reply::Plugins(Plugins {
            plugins: vec![PluginInfo { name: s("hello"), version: s("0.1.0"), description: s("Says hello"), builtin: true, enabled: false, error: Some(s("no plugin.wasm")), permissions: vec![s("read:/work")], icon: Some(s("hand-waving")) }],
            folder: s("/data/plugins"),
        }),
        Reply::PluginCreated(PluginCreated { path: s("/data/plugins/hello") }),
        Reply::Group(Group { members: vec![GroupMember { id: s("you"), name: s("Ana"), working: false, session_id: None }, GroupMember { id: s("project:/work/demo"), name: s("demo"), working: true, session_id: Some(s("a1b2c3")) }] }),
        Reply::ProjectPlan(ProjectPlan { kind: s("site"), name: s("my-bakery"), parent: s("/work"), steps: vec![s("Make the folder")], cards: vec![PlannedCard { title: s("Choose the look"), spec: s("Three ideas") }] }),
        Reply::ProjectCreated(ProjectCreated { project: s("/work/my-bakery"), cards: vec![s("Choose the look")], session_id: s("a1b2c3") }),
        Reply::ProjectSetup(ProjectSetup {
            steps: vec![ProjectStep { step: s("rojo"), title: s("Install Rojo"), body: s("It joins the two"), state: s("todo"), page: Some(s("https://example.com/rojo")), command: Some(s("rojo serve")) }],
        }),
        Reply::Moves(Moves {
            host: "1a".repeat(16),
            on: true,
            client: 3,
            moves: vec![MoveSide { id: move_id(), out: true, state: MoveState::Packed, session_id: s("a1b2c3"), other: s("d4e5f6"), to: "2b".repeat(16), project: s("/work/demo"), profile: Some(s("claude-2")), size: 1_048_576, sha256: "2c".repeat(32), mine: true, led: true, at: 1_798_761_600 }],
        }),
        Reply::MoveAsked(MoveAsked { waits: vec![MoveWait::Turn], repository: s("example.com/people/house"), agent: s("claude"), account: Some(secret("person@example.com")), remembers: true, stays: vec![s(".env")], bytes: 1_048_576 }),
        Reply::MoveLook(move_look()),
        Reply::MovePackage(MovePackage { id: move_id(), size: 1_048_576, sha256: "2c".repeat(32), whole: true, stays: vec![s(".env")] }),
        Reply::MovePiece(MovePiece { data: secret("the package") }),
        Reply::MoveHeld(MoveHeld { bytes: 524_288 }),
        Reply::MoveReceipt(move_receipt()),
        Reply::MoveProof(MoveProof { proof: secret("a made-up proof") }),
        Reply::MoveDropped(MoveDropped { folder: Some(s("/work/demo-move")) }),
        Reply::Unknown,
    ]
}

fn composer() -> Composer {
    Composer {
        agent: s("claude"),
        account: Some(s("claude-2")),
        model: Some(s("some-model")),
        effort: Some(s("high")),
        perm_mode: s("default"),
        perm_modes: vec![s("auto"), s("default")],
        unstarted: false,
        engines: vec![Engine { agent: s("claude"), name: s("Claude Code"), models: vec![ModelOpt { id: s("some-model"), name: s("Some model"), efforts: vec![s("low"), s("high")] }], accounts: vec![Account { id: s("claude-2"), label: s("Work") }] }],
        commands: vec![moe_core::Cmd { name: s("clear"), description: s("Start over"), hint: s("") }],
        suggestion: Some(s("Run the tests")),
        asleep_until: Some(1_780_000_000),
        queued: vec![QueuedMessage { id: 1_780_000_000_000_001, text: s("Then the lints"), images: 1, files: 0, system: None, steering: false, changing: false, pictures: Vec::new() }],
        watches: vec![Watch { id: s("w-1"), target: s("demo/app#12"), state: s("watching") }],
        branch: Some(s("main")),
        context: Some(ContextUse {
            used: 50_000,
            size: 200_000,
            parts: vec![ContextPart { name: s("Messages"), tokens: 40_000, kind: s("used") }],
            idle: Some(IdleCompactState::BelowThreshold { min_tokens: 100_000 }),
            limits: vec![PlanWindow { window: s("5h"), share: 0.5, resets_at: Some(1_780_000_000) }],
            cost: Some((1.25, s("USD"))),
            tokens: 320_000,
            turns: 12,
            secs: 754,
        }),
        script: Some(true),
    }
}

fn session_tasks() -> TasksReply {
    use moe_core::tasks::{Kind, record::State, view::{QueueSum, TaskItem}};
    TasksReply {
        mine: vec![TaskItem { id: s("t-9"), label: s("test"), args: s("-p demo"), kind: Kind::Test, state: State::Running, why: None, progress: None, secs: 12, ended_ago: None, session: Some(s("a1b2c3")), card: Some(7), host: None, slot: None, moe: false, log: None, result: None, errors: vec![] }],
        others: 1,
        queues: vec![QueueSum { kind: Kind::Test, running: 1, cap: 2, waiting: 0, last: Some((State::Done, 60)) }],
        heavy: (1, 2, 0),
        remotes: vec![],
    }
}

/// Card MOE-1105: `term_open` in a session, a run with nothing but its name, a screen that did not change and a refusal of the new reasons.
#[test]
fn the_short_forms_of_the_panel_commands_match_their_fixtures() {
    golden("command_term_open_session", &cmd(Command::TermOpen { session_id: Some(s("a1b2c3")), cwd: None, title: None }));
    golden("command_run_task_plain", &cmd(Command::RunTask { session_id: s("a1b2c3"), name: s("test"), args: String::new(), on: None, approved: false }));
    golden("reply_term_screen_same", &ev(Event::Reply { id: RequestId(1), reply: Reply::TermScreen(TermScreen { tab: s("3"), title: s("zsh"), running: true, revision: 41, rows: None, cursor: (0, 4), cursor_visible: true, app_cursor: false }) }));
    golden("event_error_task_needs_approval", &ev(Event::Error { id: Some(RequestId(1)), error: ProtoError::because(ErrorCode::Conflict, Reason::TaskNeedsApproval, "`ship` is a deploy") }));
}

/// Card #1150: the short forms, where what is not given is not on the wire, and a refusal of the new reasons.
#[test]
fn the_short_forms_of_the_conversation_commands_match_their_fixtures() {
    golden("command_open_artifact_newest", &cmd(Command::OpenArtifact { session_id: s("a1b2c3"), artifact: s("report"), version: None }));
    golden("command_set_session_model_effort", &cmd(Command::SetSessionModel { session_id: s("a1b2c3"), agent: None, model: None, effort: Some(s("high")), script: None, stop: false }));
    golden("command_set_task_place_here", &cmd(Command::SetTaskPlace { project: s("/work/demo"), machine: None }));
    golden("command_migrate_session_agent", &cmd(Command::MigrateSession { session_id: s("a1b2c3"), agent: s("codex"), account: None, model: None }));
    golden("event_error_files_not_restored", &ev(Event::Error { id: Some(RequestId(1)), error: ProtoError::because(ErrorCode::Conflict, Reason::FilesNotRestored, "src/a.rs: permission denied") }));
}

fn notice() -> Notice {
    use moe_core::notice::{Button, Color, Notification, Progress};
    let button = Button { label: s("Postpone"), action: s("autopilot-postpone") };
    Notice { owner: s("Moe"), id: s("autopilot-restart"), notice: Notification { title: s("Restarting with 2 changes"), body: Some(s("In a minute.")), color: Color::Accent, progress: Progress::Fraction(0.5), sticky: true, buttons: vec![button] }, at: 1_780_000_000, open: true }
}

fn events() -> Vec<Event> {
    vec![
        Event::SessionUpserted { session: session() },
        Event::ItemAppended { session_id: s("a1b2c3"), index: 4, item: Item::Agent { text: s("Done."), images: vec![] } },
        Event::ItemUpdated { session_id: s("a1b2c3"), index: 4, item: Item::Thought { text: s("Hmm."), at: 0, ms: 0 } },
        Event::StatusChanged { session_id: s("a1b2c3"), status: SessionStatus::Idle },
        Event::TranscriptReset { session_id: s("a1b2c3"), total: 1 },
        Event::PermissionRequested { session_id: s("a1b2c3"), index: 5, permission: permission() },
        Event::CardChanged { card: card() },
        Event::BoardVersion { version: 88 },
        Event::SettingsChanged { project: Some(s("/work/demo")), values: SettingsValues { autopilot: Some(true), fsd: Some(true), ..SettingsValues::default() } },
        Event::Notice { level: NoticeLevel::Warn, title: s("Disk is low"), body: Some(s("2 GB left.")), session_id: Some(s("a1b2c3")) },
        Event::ResourceSample { cpu_percent: 12.5, mem_bytes: 1_073_741_824, processes: 214 },
        Event::TermOutput { tab: s("t-1"), data: s("aGkK") },
        Event::PortDetected { port: 3000, process: Some(s("node")), session: None },
        Event::ViewsChanged { views: vec![view_sample()] },
        Event::AccountChanged,
        Event::MovesChanged,
        Event::StreamData { stream: 1, data: s("aGkK") },
        Event::StreamClosed { stream: 1, reason: Some(s("peer closed")) },
        Event::StreamCredit { stream: 1, bytes: 32_768 },
        Event::Resync { head_seq: 4000 },
        Event::Reply { id: RequestId(1), reply: Reply::Pong },
        Event::Error { id: Some(RequestId(1)), error: ProtoError::new(ErrorCode::Forbidden, "scope read-only") },
    ]
}

#[test]
fn handshake() {
    golden("hello", &HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Desktop, resume_from: Some(41) } });
    golden("hello_fresh", &HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Web, resume_from: None } });
    golden("welcome", &WelcomeFrame { welcome: Welcome { protocol_min: ProtoVersion(1), protocol_max: PROTOCOL, head_seq: 4000, scope: None } });
}

#[test]
fn commands_match_their_fixtures() {
    for c in commands() {
        let name = format!("command_{}", c.kind());
        golden(&name, &cmd(c));
    }
}

/// The optional fields added to `answer_permission` and `archive` in v1 (card #347): the originals above still
/// match their old fixtures, these are the extended shapes.
#[test]
fn extended_commands_match_their_fixtures() {
    let answers: Answers = [(s("Which database?"), s("Postgres"))].into_iter().collect();
    golden("command_answer_permission_answers", &cmd(Command::AnswerPermission { session_id: s("a1b2c3"), index: 12, option_id: None, answers: Some(answers), remember: None }));
    golden("command_answer_permission_remember", &cmd(Command::AnswerPermission { session_id: s("a1b2c3"), index: 12, option_id: None, answers: None, remember: Some(Remember::Always) }));
    golden("command_answer_permission_remember_never", &cmd(Command::AnswerPermission { session_id: s("a1b2c3"), index: 12, option_id: None, answers: None, remember: Some(Remember::Never) }));
    golden("command_get_blob_file", &cmd(Command::GetBlob { sha256: String::new(), session_id: Some(s("a1b2c3")), path: Some(s("/work/demo/out/model.3mf")) }));
    golden("command_archive_bulk", &cmd(Command::Archive { session_id: s("a1b2c3"), session_ids: vec![s("d4e5f6"), s("0a1b2c")] }));
}

/// The cleared forms of the settings commands (card #351): the `auto` item of a council role, and a model-only pick.
#[test]
fn settings_commands_match_their_cleared_fixtures() {
    golden("command_set_council_pick_auto", &cmd(Command::SetCouncilPick { project: s("/work/demo"), role: s("risk"), agent: None, model: None, grade: None }));
    golden("command_set_council_pick_engine", &cmd(Command::SetCouncilPick { project: s("/work/demo"), role: s("risk"), agent: Some(s("claude")), model: None, grade: None }));
    golden("event_settings_changed_global", &ev(Event::SettingsChanged { project: None, values: SettingsValues::gate(false) }));
}

/// A card as a Host from before the codes sends it.
fn old_card() -> CardView {
    serde_json::from_str(r#"{"id":7,"title":"t","lane":"ready"}"#).unwrap()
}

/// Card #1123: the project codes are additive. A reply without them and an edit that names none keep their old bytes.
#[test]
fn the_project_codes_are_additive() {
    golden("command_edit_project_code", &cmd(Command::EditProject { project: s("/work/demo"), name: None, icon: None, code: Some(s("ZED")) }));
    golden("event_error_code_taken", &ev(Event::Error { id: Some(RequestId(1)), error: ProtoError::because(ErrorCode::Conflict, Reason::CodeTaken, "the code ZED already belongs to another project") }));
    let codes = [(s("/work/demo"), s("ZED"))].into_iter().collect();
    golden("reply_projects_codes", &ev(Event::Reply { id: RequestId(1), reply: Reply::Projects(ProjectsReply { projects: vec![s("/work/demo")], layout: None, names: Default::default(), codes, person: None, icons: Default::default(), account: None, repositories: Default::default(), chosen: Default::default() }) }));
    golden("reply_card_code", &ev(Event::Reply { id: RequestId(1), reply: Reply::Card(Box::new(CardView { code: s("ZED-7"), ..old_card() })) }));
    let old = old_card();
    assert_eq!(old.code(), "#7", "a card from an older Host");
}

/// Card MOE-1588: what an issue in draft has more than the others, which keep their bytes.
#[test]
fn the_draft_of_a_card_is_additive() {
    let answer = moe_core::artifact::PlanAnswer { go: true, at: 1_798_800_000, said: None, picks: vec![s("Azul")] };
    golden("reply_card_draft", &ev(Event::Reply { id: RequestId(1), reply: Reply::Card(Box::new(CardView { draft: true, answer: Some(answer), part_of: Some(6), part_pos: Some(2), ..old_card() })) }));
    golden("reply_card_accepted", &ev(Event::Reply { id: RequestId(1), reply: Reply::Card(Box::new(CardView { accepted: true, ..old_card() })) }));
    assert!(!old_card().draft && !old_card().accepted);
}

/// Card #1124: the short forms of the stage 2 commands, the refusal with its reason and the project names. All of it is additive: a refusal
/// without a reason keeps its old bytes (`event_error`), and one from before, or with a reason this build does not know, still reads.
/// Card MOE-1352: a view that is seen as a phone; one that is not says nothing of it, as before.
#[test]
fn the_shape_of_a_view_is_additive() {
    let phone = Command::OpenView { url: s("http://localhost:3000/"), session_id: None, shape: ViewShape::Phone };
    assert_eq!(serde_json::to_value(&phone).unwrap()["data"]["shape"], "phone");
    let act = Command::ActOnView { view: 1, act: ViewAct::Shape(ViewShape::Phone) };
    let size = Command::ActOnView { view: 1, act: ViewAct::Size(Some((1920, 1080))) };
    assert_eq!(serde_json::to_value(&size).unwrap()["data"]["act"], serde_json::json!({ "size": [1920, 1080] }));
    assert_eq!(serde_json::to_value(&act).unwrap()["data"]["act"], serde_json::json!({ "shape": "phone" }));
    let page = serde_json::to_value(view_sample()).unwrap();
    assert!(["shape", "kind", "project", "design", "served", "blocked", "trouble"].iter().all(|new| page.get(new).is_none()), "{page}");
    let app = ViewInfo { kind: ViewKind::App, ..view_sample() };
    assert_eq!(serde_json::to_value(&app).unwrap()["kind"], "app");
}

#[test]
fn stage_2_commands_and_reasons_are_additive() {
    golden("command_promote_orchestrator_plain", &cmd(Command::PromoteOrchestrator { session_id: s("a1b2c3"), replace: false }));
    golden("command_edit_project_clear", &cmd(Command::EditProject { project: s("/work/demo"), name: Some(s("")), icon: None, code: None }));
    golden("command_edit_sidebar_create_group", &cmd(Command::EditSidebar { edit: LayoutOp::CreateGroup(s("Team")) }));
    golden("command_edit_sidebar_toggle_fold", &cmd(Command::EditSidebar { edit: LayoutOp::ToggleFold(Slot::Pinned) }));
    golden("event_error_reason", &ev(Event::Error { id: Some(RequestId(1)), error: ProtoError::because(ErrorCode::Conflict, Reason::NameTaken, "there is a group with this name") }));
    let names = [(s("/work/demo"), s("Demo"))].into_iter().collect();
    golden("reply_projects_names", &ev(Event::Reply { id: RequestId(1), reply: Reply::Projects(ProjectsReply { projects: vec![s("/work/demo")], layout: None, names, codes: Default::default(), person: None, icons: Default::default(), account: None, repositories: Default::default(), chosen: Default::default() }) }));
    let old: ProtoError = serde_json::from_str(r#"{"code":"not_found","message":"gone"}"#).unwrap();
    assert_eq!(old, ProtoError::new(ErrorCode::NotFound, "gone"));
    let newer: ProtoError = serde_json::from_str(r#"{"code":"conflict","message":"m","reason":"from_the_future"}"#).unwrap();
    assert_eq!(newer.reason, Some(Reason::Unknown));
}

#[test]
fn events_match_their_fixtures() {
    for e in events() {
        let name = format!("event_{}", e.kind());
        golden(&name, &ev(e));
    }
}

/// Every answer shape, wrapped in the `result` event the way a daemon sends it.
#[test]
fn replies_match_their_fixtures() {
    for r in replies() {
        let name = format!("reply_{}", r.kind());
        golden(&name, &ev(Event::Reply { id: RequestId(1), reply: r }));
    }
}

/// Card MOE-1444: how a map is on its way, and what went wrong with one.
#[test]
fn a_map_of_symbols_says_how_it_is() {
    for (state, wire) in [
        (MapState::Getting { done: 1_048_576, of: 59_998_893 }, r#"{"is":"getting","done":1048576,"of":59998893}"#),
        (MapState::Failed { why: MapFailure::Download }, r#"{"is":"failed","why":"download"}"#),
        (MapState::Ready { old: false }, r#"{"is":"ready"}"#),
    ] {
        assert_eq!(serde_json::to_string(&state).unwrap(), wire);
        assert_eq!(serde_json::from_str::<MapState>(wire).unwrap(), state);
    }
}

/// The settings that exist today, as one `SettingsChanged`, and a multi-select answer sent as a list.
#[test]
fn typed_settings_and_answers_match_their_fixtures() {
    let mut v = SettingsValues { autopilot: Some(true), gate: Some(false), fsd: Some(true), council_overturned: Some(12), ..SettingsValues::default() };
    v.attribution = Some(s("custom"));
    v.attribution_commit = Some(s("Signed-off"));
    v.attribution_pr = Some(s("Made with care"));
    v.council = SettingsValues::council_pick("risk", None, None).council;
    v.council.extend(SettingsValues::council_pick("product", Some("claude"), Some("m1")).council);
    golden("event_settings_changed_all", &ev(Event::SettingsChanged { project: Some(s("/work/demo")), values: v }));
    let mut answers: Answers = [(s("Which database?"), s("Postgres"))].into_iter().collect();
    answers.0.insert(s("Which checks?"), Choice::Many(vec![s("lint"), s("tests")]));
    golden("command_answer_permission_multi", &cmd(Command::AnswerPermission { session_id: s("a1b2c3"), index: 12, option_id: None, answers: Some(answers), remember: None }));
}

/// A `result` from before replies were typed (v1 daemons sent `{"id", "data": <anything>}`) still decodes: as an answer this
/// client cannot read, not as an error. So does an answer shape a newer daemon adds.
#[test]
fn an_untyped_or_newer_result_decodes_as_unknown() {
    let read = |name: &str| fs::read_to_string(dir().join(format!("{name}.json"))).unwrap();
    let e: Envelope = serde_json::from_str(&read("event_result_untyped")).unwrap();
    assert_eq!(e.event, Event::Reply { id: RequestId(1), reply: Reply::Unknown });
    let e: Envelope = serde_json::from_str(r#"{"v":1,"seq":1,"ts":1,"type":"result","data":{"id":"c-2","kind":"from_the_future","data":{"x":1}}}"#).unwrap();
    assert_eq!(e.event, Event::Reply { id: RequestId(2), reply: Reply::Unknown });
}

/// A reply of another kind than the call expects is a typed error, not a panic and not text to parse.
#[test]
fn a_reply_of_the_wrong_kind_is_a_typed_error() {
    let e = Reply::Pong.into_response::<SessionsReply>().unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
    assert_eq!(Reply::from(Answered { answered: true }).into_response::<Answered>(), Ok(Answered { answered: true }));
    assert_eq!(Reply::Ack.into_response::<Done>(), Ok(Done));
}

/// Card MOE-1610: what a move carries is in no log, whoever prints a command or an answer; and a state or a wait of a newer Moe is read.
#[test]
fn a_move_prints_no_secret_and_reads_what_is_newer() {
    let printed = format!("{:?} {:?}", commands(), replies());
    for hidden in ["a made-up proof", "a made-up receipt", "person@example.com", "the package"] {
        assert!(!printed.contains(hidden), "{hidden}");
    }
    let newer: MoveState = serde_json::from_str("\"flying\"").unwrap();
    let waits: MoveWait = serde_json::from_str("\"the_rain\"").unwrap();
    assert_eq!((newer, waits), (MoveState::Unknown, MoveWait::Unknown));
    golden("event_error_move_waits", &ev(Event::Error { id: Some(RequestId(1)), error: ProtoError::because(ErrorCode::Conflict, Reason::MoveWaits, "it waits for a turn") }));
    golden("command_put_move_asks", &cmd(Command::PutMove { id: move_id(), offset: 0, size: 1_048_576, data: SecretText::default() }));
}

#[test]
fn error_codes() {
    let all = [
        ErrorCode::UnsupportedProtocol,
        ErrorCode::BadRequest,
        ErrorCode::UnknownCommand,
        ErrorCode::Unauthorized,
        ErrorCode::Forbidden,
        ErrorCode::NotFound,
        ErrorCode::Conflict,
        ErrorCode::RateLimited,
        ErrorCode::Busy,
        ErrorCode::Internal,
        ErrorCode::NotAvailable,
    ];
    golden("error_codes", &all.to_vec());
}

#[test]
fn every_kind_has_a_fixture_and_every_fixture_a_kind() {
    let kinds: Vec<_> = commands().iter().map(Command::kind).collect();
    assert_eq!(kinds, Command::KINDS, "Command::KINDS and the command samples disagree");
    let kinds: Vec<_> = events().iter().map(Event::kind).collect();
    assert_eq!(kinds, Event::KINDS, "Event::KINDS and the event samples disagree");

    let mut want: BTreeSet<String> = ["hello", "hello_fresh", "welcome", "error_codes", "event_unknown_kind", "event_unknown_error_code", "command_answer_permission_answers", "command_answer_permission_remember", "command_answer_permission_remember_never", "command_archive_bulk", "command_get_blob_file", "command_set_council_pick_auto", "command_set_council_pick_engine", "event_settings_changed_global", "event_settings_changed_all", "command_answer_permission_multi", "event_result_untyped", "event_item_appended_bot_reply", "event_item_appended_view", "reply_projects_layout",
        "command_promote_orchestrator_plain", "command_edit_project_clear", "command_edit_sidebar_create_group", "command_edit_sidebar_toggle_fold", "event_error_reason", "event_error_move_waits", "command_put_move_asks", "reply_projects_names", "command_edit_project_code", "event_error_code_taken", "reply_projects_codes", "reply_card_code", "reply_card_draft", "reply_card_accepted", "reply_card_talk_review",
        "command_open_artifact_newest", "command_set_session_model_effort", "command_set_task_place_here", "command_migrate_session_agent", "event_error_files_not_restored",
        "command_term_open_session", "command_run_task_plain", "reply_term_screen_same", "event_error_task_needs_approval",
        "command_set_preference_flag", "command_set_preference_role_cleared", "command_set_preference_signature_follow", "command_set_preference_batch", "command_set_preference_push_off", "command_set_preference_grade", "command_start_chat_group", "command_plan_project_default", "command_edit_connections_remove", "command_set_preference_heavy_slots", "command_set_preference_gate_slots", "command_set_preference_build_cores", "command_set_preference_welcomed", "command_set_preference_move_conversations", "command_edit_machines_edit", "command_edit_machines_remove", "reply_devices_full", "command_edit_bots_delete", "command_edit_accounts_sign_in",
        "reply_session_last_activity", "reply_session_asleep_until", "reply_session_model", "reply_session_failed", "reply_session_failure", "reply_session_turn_started", "reply_session_code", "reply_session_doing", "reply_session_now", "reply_session_grade", "reply_session_edited", "reply_session_agent_from", "reply_session_contract", "reply_projects_person", "reply_projects_icons", "reply_projects_account", "reply_projects_repositories", "reply_projects_chosen", "reply_transcript_page_artifacts", "reply_transcript_page_image_sizes", "reply_transcript_page_checkpoints"].map(s).into();
    want.extend(Reply::KINDS.iter().map(|k| format!("reply_{k}")));
    want.extend(Command::KINDS.iter().map(|k| format!("command_{k}")));
    want.extend(Event::KINDS.iter().map(|k| format!("event_{k}")));
    let have: BTreeSet<String> = fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(have, want, "fixtures and kinds differ (left: on disk, right: expected)");
}

/// Forward compatibility, locked with hand-written input a newer daemon could send.
#[test]
fn a_client_survives_a_newer_daemon() {
    let read = |name: &str| fs::read_to_string(dir().join(format!("{name}.json"))).unwrap();
    let e: Envelope = serde_json::from_str(&read("event_unknown_kind")).unwrap();
    assert_eq!(e.event, Event::Unknown);
    assert_eq!(e.seq, 43);
    let e: Envelope = serde_json::from_str(&read("event_unknown_error_code")).unwrap();
    assert!(matches!(e.event, Event::Error { error: ProtoError { code: ErrorCode::Unknown, .. }, .. }));
}

/// Unknown extra fields are ignored in both directions.
#[test]
fn unknown_fields_are_ignored() {
    let c: CommandFrame = serde_json::from_str(r#"{"v":1,"id":"c-9","type":"cancel","data":{"session_id":"a","future":1},"extra":true}"#).unwrap();
    assert_eq!(c.command, Command::Cancel { session_id: s("a") });
}

/// Images are stored and sent as `{mime, sha256}`; the bytes travel through blobs.
#[test]
fn an_item_with_an_image_goes_by_hash() {
    let item = Item::User { text: s("look"), images: vec![moe_core::Img::new("image/png", vec![1, 2, 3])], files: vec![], at: 5, system: None };
    let v = serde_json::to_value(ev(Event::ItemAppended { session_id: s("a"), index: 0, item })).unwrap();
    let img = &v["data"]["item"]["User"]["images"][0];
    assert_eq!(img["mime"], "image/png");
    assert_eq!(img["sha256"].as_str().unwrap().len(), 64);
    assert!(img.get("data").is_none(), "bytes must not ride in the item");
}

/// Card #616 (ADR 0083): a bot's answer is a new transcript variant, so only it gets a fixture; the existing items keep theirs. The avatar is
/// optional, so a reply saved without one reads and is written back without the field.
#[test]
fn a_bot_reply_is_a_new_item_variant() {
    let item = Item::BotReply { bot: s("fujoshi"), name: s("Fujoshi"), avatar: Some(s("F")), text: s("Oi!"), at: 0, tools: 0, post: None };
    golden("event_item_appended_bot_reply", &ev(Event::ItemAppended { session_id: s("a1b2c3"), index: 5, item }));
    let no_avatar: Item = serde_json::from_str(r#"{"BotReply":{"bot":"moe","name":"Moe","text":"ok"}}"#).unwrap();
    assert_eq!(no_avatar, Item::BotReply { bot: s("moe"), name: s("Moe"), avatar: None, text: s("ok"), at: 0, tools: 0, post: None });
    assert!(serde_json::to_value(&no_avatar).unwrap()["BotReply"].get("avatar").is_none(), "an absent avatar is not written");
    // Card #647: the hour and the folded tool count are additive too; zero is not written, and a reply from before reads as zero.
    assert!(serde_json::to_value(&no_avatar).unwrap()["BotReply"].get("at").is_none() && serde_json::to_value(&no_avatar).unwrap()["BotReply"].get("tools").is_none());
    let timed: Item = serde_json::from_str(r#"{"BotReply":{"bot":"project:/p","name":"Projeto A","text":"ok","at":1700000000,"tools":5}}"#).unwrap();
    assert_eq!(timed, Item::BotReply { bot: s("project:/p"), name: s("Projeto A"), avatar: None, text: s("ok"), at: 1_700_000_000, tools: 5, post: None });
}

/// Card MOE-1306: what an agent saved of a test. Its pictures go by hash, and what a step does not say is not written.
#[test]
fn a_view_is_a_new_item_variant() {
    let step = |label: &str, picture: Option<Vec<u8>>, ok| moe_core::ViewStep { label: s(label), picture: picture.map(|b| moe_core::Img::new("image/png", b)), ok, ..moe_core::ViewStep::default() };
    let steps = vec![step("Open the store", Some(vec![1, 2, 3]), None), step("Apply the coupon", None, Some(false))];
    let item = Item::View { title: s("Checkout with coupon"), by: s("Claude Code"), at: 1_700_000_000, steps };
    golden("event_item_appended_view", &ev(Event::ItemAppended { session_id: s("a1b2c3"), index: 6, item: item.clone() }));
    let v = &serde_json::to_value(&item).unwrap()["View"]["steps"];
    assert!(v[0]["picture"].get("data").is_none() && v[0].get("ok").is_none() && v[1].get("picture").is_none(), "{v}");
}

/// Card #478: the board extras are additive. A card from before them decodes with the defaults, a card without them
/// encodes to the same bytes as before (so the golden files hold), and the protocol version did not move.
#[test]
fn card_board_extras_are_additive_in_v1() {
    assert_eq!(PROTOCOL, ProtoVersion(1));
    let old = r#"{"id":7,"title":"t","lane":"building"}"#;
    let c: CardView = serde_json::from_str(old).expect("an old card decodes");
    assert!(c.blockers.is_empty() && c.frames.is_empty() && !c.design_checked && !c.sent_back && c.persona.is_none());
    let json = serde_json::to_value(&c).unwrap();
    for k in ["blockers", "frames", "design_checked", "sent_back", "persona", "pack_id", "bundle", "model", "agent"] {
        assert!(json.get(k).is_none(), "{k} is skipped when empty");
    }
    let mut full = card();
    full.blockers = vec![moe_proto::Blocker { id: 3, title: s("dep") }];
    full.frames = vec![moe_proto::FrameRef { doc: s("d"), frame: 9, name: s("Home"), page: s("P"), revision: 4 }];
    full.design_checked = true;
    full.sent_back = true;
    full.persona = Some(moe_proto::PersonaRef { name: s("Pip"), character: s("careful"), lessons: 2 });
    full.pack_id = Some(2);
    full.bundle = true;
    full.model = Some(s("opus"));
    full.agent = Some(s("claude"));
    let back: CardView = serde_json::from_value(serde_json::to_value(&full).unwrap()).unwrap();
    assert_eq!(back, full);
}

/// Card #721: `transcript_reset` is additive. A client built before it knew these kinds only; its decoder turns any other `type` into
/// `Event::Unknown` (the rule `a_client_survives_a_newer_daemon` locks) and the connection goes on. Locked here against the new fixture:
/// the kind is not one of the old ones, and the fixture's body is what an old client's lenient decode skips.
#[test]
fn a_client_from_before_transcript_reset_decodes_it_as_unknown() {
    const BEFORE_721: &[&str] = &[
        "session_upserted", "item_appended", "item_updated", "status_changed", "permission_requested", "card_changed", "board_version", "settings_changed", "notice",
        "resource_sample", "term_output", "port_detected", "stream_data", "stream_closed", "stream_credit", "resync", "result", "error",
    ];
    let text = fs::read_to_string(dir().join("event_transcript_reset.json")).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let kind = v["type"].as_str().unwrap();
    assert!(!BEFORE_721.contains(&kind), "an old client does not know {kind}");
    // What every client does with a kind it does not know (the old client's path for this body):
    let mut renamed = v.clone();
    renamed["type"] = Value::String("kind_from_the_future".into());
    let e: Envelope = serde_json::from_value(renamed).unwrap();
    assert_eq!(e.event, Event::Unknown);
    assert_eq!(e.seq, 42, "the envelope's seq survives, so resume stays right");
    // And the new client reads it for what it is.
    let e: Envelope = serde_json::from_value(v).unwrap();
    assert_eq!(e.event, Event::TranscriptReset { session_id: "a1b2c3".into(), total: 1 });
}

/// Card #735: the sidebar's project layout rides on the projects reply as an optional field. An untouched layout is not written, so the
/// existing `reply_projects` fixture holds; a reply from before the field reads with none; a layout round-trips with its own fixture.
#[test]
fn the_project_layout_is_additive_on_the_projects_reply() {
    use moe_core::sidebar_layout::{ProjectGroup, SidebarLayout};
    let old: ProjectsReply = serde_json::from_str(r#"{"projects":["/work/demo"]}"#).unwrap();
    assert_eq!(old.layout, None);
    assert!(serde_json::to_value(&old).unwrap().get("layout").is_none(), "no layout is not written");
    let layout = SidebarLayout {
        pinned: vec![s("/work/demo")],
        groups: vec![ProjectGroup { name: s("Empresa"), projects: vec![s("/work/proj-a")], folded: true }],
        ungrouped: vec![s("/work/proj-b")],
        ..SidebarLayout::default()
    };
    let reply = Reply::Projects(ProjectsReply { projects: vec![s("/work/demo"), s("/work/proj-a"), s("/work/proj-b")], layout: Some(layout), names: Default::default(), codes: Default::default(), person: None, icons: Default::default(), account: None, repositories: Default::default(), chosen: Default::default() });
    golden("reply_projects_layout", &ev(Event::Reply { id: RequestId(1), reply }));
}

/// MOE-1591: what a comment of a review has besides is optional. The fixture of a plain one holds, and one of a review has its own.
#[test]
fn a_comment_of_a_review_is_additive() {
    let plain = CardComment { id: 2, at: 1_780_000_000, who: s("person"), text: s("Yes."), state: s("said"), ..CardComment::default() };
    assert_eq!(serde_json::to_value(&plain).unwrap().as_object().unwrap().len(), 5, "what is not there is not written");
    let review = CardComment {
        who: s("reviewer"),
        text: s("The button is cut on a narrow screen."),
        round: Some(2),
        file: s("src/button.rs"),
        line: Some(12),
        quote: s("let wide = 400;"),
        mark: s("fixed"),
        answer: s("3f2a1b9"),
        ..plain.clone()
    };
    let asks = CardComment { id: 3, who: s("orchestrator"), text: s("I want UX in the review."), asks: s("ux"), ..plain };
    let reply = Reply::CardTalk(CardTalk { card: 7, comments: vec![review, asks], ..CardTalk::default() });
    golden("reply_card_talk_review", &ev(Event::Reply { id: RequestId(1), reply }));
}

/// Card #1101: where a list puts a session is an optional field of it. One from before the field reads with none, and none is not written, so
/// the fixtures above hold and an older client reads the same text.
#[test]
fn the_place_of_a_session_is_additive() {
    use moe_proto::SessionPlace;
    let plain = serde_json::to_value(session()).unwrap();
    assert!(plain.get("place").is_none(), "none is not written");
    assert_eq!(serde_json::from_value::<SessionInfo>(plain).unwrap(), session());
    let place = SessionPlace { role: s("worker"), card: Some(7), project: Some(s("/work/demo")), archived: true, waiting: true, in_chats: false, ..SessionPlace::default() };
    let placed = SessionInfo { place: Some(place), ..session() };
    assert_eq!(serde_json::from_value::<SessionInfo>(serde_json::to_value(&placed).unwrap()).unwrap(), placed);
    // A field this version does not know, and one it misses.
    let newer: SessionPlace = serde_json::from_str(r#"{"role":"chat","later":1}"#).unwrap();
    assert_eq!(newer, SessionPlace { role: s("chat"), ..SessionPlace::default() });
}

/// Card MOE-1179: what the sidebar and the conversation of the new app show besides what there already was. Each field has a fixture of its
/// own, with nothing else of the new ones in it, and is not written when there is nothing to say.
#[test]
fn every_field_of_the_new_look_has_a_fixture_and_is_left_out_when_empty() {
    let plain = SessionPlace { role: s("worker"), ..SessionPlace::default() };
    let placed = |place: SessionPlace| ev(Event::SessionUpserted { session: SessionInfo { place: Some(place), ..session() } });
    let written = serde_json::to_value(&plain).unwrap();
    let code = moe_proto::CodeAt { copy: Some(s("card-7")), path: s("src/main.rs"), from: 40, to: 60, wrote: true, writes: 3 };
    let edited = code.clone();
    let with: [(&str, &str, SessionPlace); 13] = [
        ("reply_session_last_activity", "last_activity", SessionPlace { last_activity: Some(1_780_000_000), ..plain.clone() }),
        ("reply_session_asleep_until", "asleep_until", SessionPlace { asleep_until: Some(1_780_003_600), ..plain.clone() }),
        ("reply_session_model", "model", SessionPlace { model: Some(s("claude-sonnet-5")), ..plain.clone() }),
        ("reply_session_failed", "failed", SessionPlace { failed: true, ..plain.clone() }),
        ("reply_session_failure", "failure", SessionPlace { failure: Some(s("The agent did not start.")), ..plain.clone() }),
        ("reply_session_turn_started", "turn_started", SessionPlace { turn_started: Some(1_780_000_100), ..plain.clone() }),
        ("reply_session_code", "code", SessionPlace { code: Some(code), ..plain.clone() }),
        ("reply_session_doing", "doing", SessionPlace { doing: Some(s("Runs the tests")), ..plain.clone() }),
        ("reply_session_now", "now", SessionPlace { now: Some(Now { said: s("I am testing the columns"), since: 1_780_000_150 }), ..plain.clone() }),
        ("reply_session_grade", "grade", SessionPlace { grade: Some(s("hard")), ..plain.clone() }),
        ("reply_session_edited", "edited", SessionPlace { edited: Some((edited, 1_780_000_200)), ..plain.clone() }),
        ("reply_session_contract", "contract", SessionPlace { contract: Some(moe_core::contract::Contract { files: vec![s("docs/specs")], never: vec![s("Bash(git push*)")] }), ..plain.clone() }),
        ("reply_session_agent_from", "agent_from", SessionPlace { agent_from: Some(s("2026.12.305.0")), ..plain.clone() }),
    ];
    for (name, field, place) in with {
        assert!(written.get(field).is_none(), "{field} is not written when empty");
        golden(name, &placed(place));
    }

    let projects = || ProjectsReply { projects: vec![s("/work/demo")], ..ProjectsReply::default() };
    let answer = |reply: Reply| ev(Event::Reply { id: RequestId(1), reply });
    let written = serde_json::to_value(projects()).unwrap();
    assert!(written.get("person").is_none() && written.get("icons").is_none());
    let account = moe_proto::AccountOf { name: s("Ada"), at: s("https://moe.example"), photo: Some("a".repeat(64)) };
    golden("reply_projects_account", &answer(Reply::Projects(ProjectsReply { account: Some(account), ..projects() })));
    // Card MOE-1609: the same project on two computers is told by this.
    let repositories = [(s("/work/demo"), s("github.com/ana/demo"))].into();
    golden("reply_projects_repositories", &answer(Reply::Projects(ProjectsReply { repositories, ..projects() })));
    let chosen = [(s("/work/demo"), 1_798_761_600)].into();
    golden("reply_projects_chosen", &answer(Reply::Projects(ProjectsReply { chosen, ..projects() })));
    golden("reply_projects_person", &answer(Reply::Projects(ProjectsReply { person: Some(s("Ada")), ..projects() })));
    let icons = [(s("/work/demo"), "0".repeat(64))].into_iter().collect();
    golden("reply_projects_icons", &answer(Reply::Projects(ProjectsReply { icons, ..projects() })));

    let page = || TranscriptPage { items: vec![IndexedItem { index: 0, item: Item::Agent { text: s("Done."), images: vec![] } }], total: 1, loaded: true, ..TranscriptPage::default() };
    let written = serde_json::to_value(page()).unwrap();
    assert!(["artifacts", "image_sizes", "checkpoints"].iter().all(|f| written.get(f).is_none()));
    let artifacts = vec![moe_core::Artifact { id: s("report"), kind: s("markdown"), title: s("Report"), content: s("# Done"), version: 2 }];
    golden("reply_transcript_page_artifacts", &answer(Reply::TranscriptPage(TranscriptPage { artifacts, ..page() })));
    let image_sizes = [("0".repeat(64), (640, 480))].into_iter().collect();
    golden("reply_transcript_page_image_sizes", &answer(Reply::TranscriptPage(TranscriptPage { image_sizes, ..page() })));
    golden("reply_transcript_page_checkpoints", &answer(Reply::TranscriptPage(TranscriptPage { checkpoints: vec![0], ..page() })));
}

/// Card MOE-1224: a client from before the settings, the devices and what came with them reads a new answer as `Unknown`, a new reason as
/// `Unknown` with its message, and a device with more fields as it did.
#[test]
fn a_client_from_before_the_settings_commands_goes_on() {
    for r in replies().into_iter().skip_while(|r| r.kind() != "preferences").filter(|r| *r != Reply::Unknown) {
        let mut v = serde_json::to_value(ev(Event::Reply { id: RequestId(1), reply: r.clone() })).unwrap();
        v["data"]["kind"] = "from_the_future".into();
        let e: Envelope = serde_json::from_value(v).unwrap();
        assert_eq!(e.event, Event::Reply { id: RequestId(1), reply: Reply::Unknown }, "{}", r.kind());
    }
    let error: ProtoError = serde_json::from_str(r#"{"code":"bad_request","message":"no","reason":"from_the_future"}"#).unwrap();
    assert_eq!((error.reason, error.message.as_str()), (Some(Reason::Unknown), "no"));

    let device = DeviceInfo { device_id: s("d-1"), scope: s("control"), name: Some(s("Phone")), paired_at: Some(1_780_000_000), last_seen: Some(1_780_000_100), last_address: Some(s("127.0.0.1")) };
    golden("reply_devices_full", &ev(Event::Reply { id: RequestId(1), reply: Reply::Devices(DevicesReply { devices: vec![device.clone()] }) }));
    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct Before {
        device_id: String,
        scope: String,
    }
    assert_eq!(serde_json::from_value::<Before>(serde_json::to_value(device).unwrap()).unwrap(), Before { device_id: s("d-1"), scope: s("control") });
    // An older Moe answers with fewer settings: they read as not set.
    let p: Preferences = serde_json::from_str(r#"{"language":"en","from_the_future":1}"#).unwrap();
    assert_eq!(p, Preferences { language: s("en"), ..Preferences::default() });
}
