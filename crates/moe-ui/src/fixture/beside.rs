//! What the made-up Host has for the panels beside the conversation: processes, worktrees, a design, plugins and a side chat.

use moe_proto::{
    BuildSize, Command, Design, DesignComment, DesignComments, DesignDoc, DesignFile, DesignFiles,
    DesignImage, DesignLayer, DesignLayers, DesignOpened, DesignPage, DesignPageFrame, DesignReply,
    DiskSizes, ErrorCode, Item, MachineUse, MessageReply, OwnerKind, OwnerUse, PluginActed,
    PluginBadge, PluginBand, PluginBlock, PluginButton, PluginButtonStyle, PluginChip, PluginColor,
    PluginEffect, PluginFact, PluginNotice, PluginRow, PluginSection, PluginStat, PluginUi,
    PluginView, PluginViewInfo, ProcessEnded, ProcessUse, ProtoError, Reason, Reply, SideChat,
    ViewDriver, ViewGuest, ViewInfo, ViewKind, ViewMode, ViewShare, ViewsReply, WorktreeInfo,
    WorktreeSize,
};

use super::{PROJECTS, ago};
use moe_engine::wire::Who;

use crate::app::State;
use crate::browser::{Engine, EngineHas};
use crate::inside::Doubt;
use crate::talk::drawing;

/// The session beside every other one, once somebody wrote to it.
pub const SIDE: &str = "side0";
pub const DOC: &str = "loja";
const GB: u64 = 1 << 30;
const MB: u64 = 1 << 20;

pub(super) struct Held {
    empty: bool,
    plugins: bool,
    used: MachineUse,
    disk: DiskSizes,
    comments: Vec<DesignComment>,
    pub side: bool,
    on: bool,
    /// Views that only one scene has.
    more: Vec<ViewInfo>,
}

impl Held {
    /// `plugins`: one of them draws something. The other screens are without any, as most windows are.
    pub fn new(empty: bool, plugins: bool) -> Self {
        Self {
            empty,
            plugins,
            used: if empty { nothing() } else { used() },
            disk: disk(),
            comments: comments(),
            side: false,
            on: true,
            more: Vec::new(),
        }
    }
}

fn nothing() -> MachineUse {
    MachineUse {
        owners: Vec::new(),
        worktrees: Vec::new(),
    }
}

fn process(pid: u32, depth: u32, name: &str, cpu: u16, mem: u64, can_end: bool) -> ProcessUse {
    ProcessUse {
        pid,
        depth,
        name: name.into(),
        label: format!("{name} --exemplo"),
        cpu: cpu.into(),
        mem,
        can_end,
    }
}

fn owner(kind: OwnerKind, name: &str, session: Option<&str>, all: Vec<ProcessUse>) -> OwnerUse {
    OwnerUse {
        kind,
        name: name.into(),
        session_id: session.map(Into::into),
        tab: (kind == OwnerKind::Terminal).then(|| "7".into()),
        project: session.map(|_| PROJECTS[0].into()),
        cpu: all.iter().map(|p| p.cpu).sum(),
        mem: all.iter().map(|p| p.mem).sum(),
        processes: all,
    }
}

fn used() -> MachineUse {
    let tree = |card, code: &str, done| WorktreeInfo {
        card,
        code: code.into(),
        project: PROJECTS[0].into(),
        branch: format!("moe/{code}"),
        done,
    };
    MachineUse {
        owners: vec![
            owner(
                OwnerKind::Moe,
                "",
                None,
                vec![process(100, 0, "Moe", 4, 420 * MB, false)],
            ),
            owner(
                OwnerKind::Session,
                "Revisar a navegação 1",
                Some("s0"),
                vec![
                    process(200, 0, "claude", 12, 380 * MB, false),
                    process(201, 1, "cargo", 96, 900 * MB, true),
                    process(202, 2, "rustc", 88, GB, true),
                ],
            ),
            owner(
                OwnerKind::Terminal,
                "servidor",
                Some("s0"),
                vec![
                    process(300, 0, "zsh", 0, 6 * MB, false),
                    process(301, 1, "node", 2, 140 * MB, true),
                ],
            ),
            owner(
                OwnerKind::Stray,
                "",
                None,
                vec![process(400, 0, "codex", 1, 90 * MB, true)],
            ),
        ],
        worktrees: vec![tree(12, "EXA-12", false), tree(13, "EXA-13", true)],
    }
}

fn disk() -> DiskSizes {
    let build = |dir: &str, card, kind: &str, occupied, freed| BuildSize {
        dir: dir.into(),
        project: PROJECTS[0].into(),
        card,
        kind: kind.into(),
        occupied,
        freed,
    };
    DiskSizes {
        worktrees: vec![
            WorktreeSize {
                card: 12,
                bytes: 5 * GB,
            },
            WorktreeSize {
                card: 13,
                bytes: 900 * MB,
            },
        ],
        builds: vec![
            build("/exemplo/proj-a/target", None, "project", 9 * GB, 4 * GB),
            build(
                "/exemplo/cards/13/target",
                Some(13),
                "worktree",
                2 * GB,
                300 * MB,
            ),
        ],
        builds_total: 10 * GB,
    }
}

fn comments() -> Vec<DesignComment> {
    let one = |id, text: &str, frame, at: Option<(u16, u16)>, resolved| DesignComment {
        id,
        author: "Pessoa A".into(),
        text: text.into(),
        created: ago(120),
        resolved,
        frame,
        at: at.map(|(x, y)| (x.into(), y.into())),
        replies: Vec::new(),
    };
    let mut answered = one(
        1,
        "O botão pode ficar mais perto do preço?",
        Some(11),
        Some((180, 420)),
        false,
    );
    answered.replies.push(DesignReply {
        author: "Pessoa B".into(),
        text: "Vou tentar.".into(),
        created: ago(60),
    });
    vec![
        answered,
        one(2, "Título aprovado.", Some(11), Some((60, 60)), true),
        one(3, "Falta a tela de erro.", None, None, false),
    ]
}

/// Two pages; the first has a phone and a wide screen.
fn design(held: &Held, doc: Option<&str>) -> Design {
    let frame = |id, name: &str, width: u16, height: u16| DesignPageFrame {
        id,
        name: name.into(),
        width: width.into(),
        height: height.into(),
    };
    let frames = vec![
        frame(11, "Carrinho", 360, 640),
        frame(12, "Pagamento em uma tela larga", 1280, 720),
    ];
    Design {
        docs: [(DOC, "Loja"), ("site", "Site")]
            .map(|(id, name)| DesignDoc {
                id: id.into(),
                name: name.into(),
                active: id == DOC,
            })
            .into(),
        doc: doc.unwrap_or(DOC).into(),
        revision: 3,
        current_page: Some(1),
        pages: vec![
            DesignPage {
                id: 1,
                name: "Telas".into(),
                frames: if held.empty { Vec::new() } else { frames },
            },
            DesignPage {
                id: 2,
                name: "Rascunhos".into(),
                frames: Vec::new(),
            },
        ],
        comments: held.comments.clone(),
        live: true,
    }
}

/// Pages of the engine: an agent's, one the person took, and one that did not say its name yet.
fn views() -> Vec<ViewInfo> {
    let view = |no, title: &str, url: &str, driver| ViewInfo {
        view: no,
        url: url.into(),
        title: title.into(),
        session_id: (no < 3).then(|| format!("s{no}")),
        driver,
        ..ViewInfo::default()
    };
    vec![
        view(
            1,
            "Loja: vitrine",
            "http://localhost:5173/",
            ViewDriver::Agent,
        ),
        view(
            2,
            "Pedidos do dia",
            "http://localhost:4000/pedidos?dia=hoje",
            ViewDriver::Person,
        ),
        view(3, "", "http://localhost:3000/", ViewDriver::Nobody),
        ViewInfo {
            kind: ViewKind::App,
            session_id: Some("s1".into()),
            ..view(5, "Meu app", "", ViewDriver::Nobody)
        },
    ]
}

/// A computer without the engine of the browser, as each one starts.
struct NoEngine;

impl Engine for NoEngine {
    fn has(&self) -> EngineHas {
        EngineHas::Absent {
            download: 141_000_000,
            disk: 359_000_000,
        }
    }
    fn on(&self) -> bool {
        true
    }
    fn set_on(&self, _: bool) {}
    fn install(&self, _: rune::Waker) {}
    fn cancel(&self) {}
    fn remove(&self) {}
}

/// A page a program made where there is no engine to draw it.
fn served() -> ViewInfo {
    ViewInfo {
        view: 6,
        url: "http://localhost:51204/__vitest__/".into(),
        title: "vitest".into(),
        session_id: Some("s0".into()),
        served: true,
        blocked: true,
        ..ViewInfo::default()
    }
}

/// A design of the project, in the editor's page.
fn designed() -> ViewInfo {
    ViewInfo {
        view: 7,
        title: "loja".into(),
        kind: ViewKind::App,
        driver: ViewDriver::Person,
        project: Some(PROJECTS[0].into()),
        design: Some("design/loja.figcraft".into()),
        ..ViewInfo::default()
    }
}

/// The page of a design.
pub fn designs(s: &mut State) {
    let host = super::TestHost::new(super::Scenario::Beside);
    host.with(|h| h.beside.more.push(designed()));
    super::scene_on(s, &host, true);
    s.once_listed = Some(|s, now| {
        s.send(now, crate::model::Event::Focus(Some(PROJECTS[0].into())));
        (s.views.page, s.views.open) = (true, Some(7));
        editor(s);
    });
}

/// What the editor of a design shows, as it comes from the engine.
fn editor(s: &mut State) {
    let page = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="800"><rect width="1280" height="800" fill="#1e1e1e"/><rect width="280" height="800" fill="#2c2c2c"/><rect x="1040" width="240" height="800" fill="#2c2c2c"/><rect x="460" y="120" width="360" height="560" rx="8" fill="#f4f1ea"/></svg>"##;
    if let Some(images) = &s.decoder {
        let page = drawing(page).bytes.to_vec();
        s.views.came(images, 7, page, (1280, 800));
    }
}

/// The same design while the agent of the session `by` draws in it.
pub fn drawn(by: &str) -> ViewInfo {
    ViewInfo {
        driver: ViewDriver::Nobody,
        drawn: Some(by.into()),
        ..designed()
    }
}

/// A helper draws in a design of the project, which comes beside the conversation it works for.
pub fn draws(s: &mut State) {
    let host = super::TestHost::new(super::Scenario::Helpers);
    host.with(|h| h.beside.more.push(drawn("h1")));
    super::scene_on(s, &host, true);
    s.once_listed = Some(|s, _| editor(s));
}

/// A program makes a page on a computer without the engine of the browser.
pub fn serves(s: &mut State, then: fn(&mut State, f64)) {
    let host = super::TestHost::new(super::Scenario::Beside);
    host.with(|h| h.beside.more.push(served()));
    super::scene_on(s, &host, true);
    s.browser.engine = Some(std::rc::Rc::new(NoEngine));
    s.once_listed = Some(then);
}

/// The page "Views" with pictures of the first two, and one of them open.
pub fn looks(s: &mut State, open: Option<u16>) {
    (s.views.page, s.views.open) = (true, open);
    let Some(images) = &s.decoder else { return };
    for (no, top) in [(1_u16, "#2a753e"), (2, "#b83a0b"), (7, "#b83a0b")] {
        let cards = (0..9).map(|n| {
            let (x, y) = (40 + n % 3 * 420, 180 + n / 3 * 210);
            format!(r##"<rect x="{x}" y="{y}" width="380" height="170" rx="12" fill="#ffffff"/>"##)
        });
        let cards: String = cards.collect();
        let page = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="800"><rect width="1280" height="800" fill="#e9e6df"/><rect width="1280" height="112" fill="{top}"/>{cards}</svg>"##
        );
        let bytes = drawing(&page).bytes.to_vec();
        if open == Some(no) {
            // The way a picture of the stream comes.
            s.views.came(images, no, bytes, (1280, 800));
        } else {
            s.views.thumbs.insert(no, images.load(bytes));
        }
    }
}

/// A view that has a link, and two who came by it.
fn shared() -> ViewInfo {
    let guest = |n, name: &str| ViewGuest {
        n,
        name: name.into(),
    };
    ViewInfo {
        view: 7,
        url: "http://localhost:4000/".into(),
        title: "Pedidos do dia".into(),
        session_id: Some("s2".into()),
        shared: Some(ViewShare {
            link: "https://moe.example.com/v/#m4c.ExemploDeChaveSemLugarParaQuebrar".into(),
            until: 1_800_000_000,
            guests: vec![guest(1, "Bia"), guest(2, "Caio")],
            direct: Some(true),
            ..ViewShare::default()
        }),
        ..ViewInfo::default()
    }
}

/// The Host has it, for a scene that [`points`].
pub fn shares(s: &mut State, then: fn(&mut State, f64)) {
    shares_so(s, shared(), then);
}

/// It is presented by one of them, and the other waits for a turn.
pub fn presents(s: &mut State, then: fn(&mut State, f64)) {
    let mut view = shared();
    if let Some(on) = view.shared.as_mut() {
        (on.mode, on.turn, on.line) = (ViewMode::Turns, 1, vec![2]);
    }
    shares_so(s, view, then);
}

fn shares_so(s: &mut State, view: ViewInfo, then: fn(&mut State, f64)) {
    let host = super::TestHost::new(super::Scenario::Beside);
    host.with(|h| h.beside.more.push(view));
    super::scene_on(s, &host, true);
    s.once_listed = Some(then);
}

/// It is on screen, and they point at something.
pub fn points(s: &mut State) {
    looks(s, Some(7));
    let who = |n, name: &str, (x, y): (u16, u16)| Who {
        n,
        name: name.into(),
        at: Some((x.into(), y.into())),
    };
    s.views.others = vec![who(1, "Bia", (520, 260)), who(2, "Caio", (900, 610))];
    s.views.others_in = (1280, 800);
}

fn shot(frame: i64) -> DesignImage {
    let (w, h) = if frame == 12 { (1280, 720) } else { (360, 640) };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect width="{w}" height="{h}" fill="#f4f1ea"/><rect x="24" y="24" width="{}" height="48" rx="8" fill="#d9d2c4"/><rect x="24" y="96" width="{}" height="{}" rx="8" fill="#ffffff"/><rect x="24" y="{}" width="{}" height="56" rx="12" fill="#2a753e"/></svg>"##,
        w - 48,
        w - 48,
        h - 220,
        h - 90,
        w - 48,
    );
    let block = drawing(&svg).to_block();
    DesignImage {
        data: block["data"].as_str().unwrap_or_default().into(),
        scale: 1_u8.into(),
    }
}

fn layers(frame: i64) -> DesignLayers {
    let (w, h) = if frame == 12 { (1280, 720) } else { (360, 640) };
    let one = |id, name: &str, x: u16, y: u16, w: u16, h: u16| DesignLayer {
        id,
        name: name.into(),
        kind: "RECT".into(),
        x: x.into(),
        y: y.into(),
        w: w.into(),
        h: h.into(),
    };
    DesignLayers {
        layers: vec![
            one(frame, "Tela", 0, 0, w, h),
            one(21, "Título", 24, 24, w - 48, 48),
            one(22, "Botão de pagar", 24, h - 90, w - 48, 56),
        ],
        truncated: false,
    }
}

pub const PLUGIN: &str = "exemplo";

fn button(label: &str, action: &str, style: PluginButtonStyle) -> PluginButton {
    PluginButton {
        label: label.into(),
        action: action.into(),
        style,
        icon: None,
        disabled: false,
    }
}

fn info() -> PluginViewInfo {
    PluginViewInfo {
        plugin: PLUGIN.into(),
        id: "painel".into(),
        title: "Vendas de exemplo".into(),
        icon: Some("chart".into()),
        badge: Some(PluginBadge {
            text: "2".into(),
            color: PluginColor::Amber,
        }),
    }
}

/// The band of an agent, as its engine renders it.
const AGENT_BAND: &str = r##"{"type":"Box","props":{"flexDirection":"row"},"children":[{"type":"Text","children":["Modo de exemplo ligado"]},{"type":"Button","press":{"plugin":"exemplo","handle":5},"children":[{"type":"Text","children":["Desligar"]}]}]}"##;

fn plugins(held: &Held) -> PluginUi {
    if !held.plugins {
        return PluginUi {
            revision: 1,
            bands: Vec::new(),
            panels: Vec::new(),
            views: Vec::new(),
            busy: Vec::new(),
            icons: Default::default(),
            agent_band: None,
        };
    }
    let stat = |label: &str, value: &str| PluginStat {
        label: label.into(),
        value: value.into(),
        sub: None,
        color: None,
    };
    PluginUi {
        revision: 1 + u64::from(held.on),
        bands: vec![PluginBand {
            plugin: PLUGIN.into(),
            id: "faixa".into(),
            chips: vec![PluginChip {
                label: "Resumo".into(),
                on: held.on,
                action: "resumo".into(),
            }],
            buttons: vec![button("Recontar", "recontar", PluginButtonStyle::Secondary)],
            metrics: vec![stat("Vendas", "128")],
            notice: Some(PluginNotice {
                text: "Há duas vendas para conferir.".into(),
                buttons: vec![button("Conferir", "conferir", PluginButtonStyle::Primary)],
            }),
        }],
        panels: Vec::new(),
        views: vec![info()],
        busy: Vec::new(),
        icons: [(PLUGIN.to_string(), "columns".to_string())].into(),
        agent_band: Some(AGENT_BAND.into()),
    }
}

fn screen(held: &Held) -> PluginView {
    let row = |title: &str, dot, action: Option<&str>| PluginRow {
        title: title.into(),
        subtitle: Some("Loja de exemplo".into()),
        meta: Some("R$ 40".into()),
        badge: None,
        dot: Some(dot),
        selected: false,
        action: action.map(Into::into),
        actions: vec![button("Copiar", "copiar", PluginButtonStyle::Ghost)],
    };
    let section = |title: Option<&str>, blocks| PluginSection {
        title: title.map(Into::into),
        meta: None,
        blocks,
    };
    let off = PluginButton {
        disabled: true,
        ..button("Apagar", "apagar", PluginButtonStyle::Danger)
    };
    PluginView {
        info: info(),
        subtitle: Some("Hoje".into()),
        header_actions: vec![button("Abrir o site", "site", PluginButtonStyle::Primary)],
        sections: vec![
            section(
                None,
                vec![
                    PluginBlock::Chips(vec![PluginChip {
                        label: "Só pendentes".into(),
                        on: held.on,
                        action: "resumo".into(),
                    }]),
                    PluginBlock::Banner {
                        title: "Uma venda falhou".into(),
                        detail: Some("O pagamento não passou.".into()),
                        color: PluginColor::Red,
                        buttons: vec![button(
                            "Tentar de novo",
                            "recontar",
                            PluginButtonStyle::Secondary,
                        )],
                    },
                    PluginBlock::Stats(vec![
                        PluginStat {
                            label: "Vendas".into(),
                            value: "128".into(),
                            sub: Some("+4".into()),
                            color: Some(PluginColor::Green),
                        },
                        PluginStat {
                            label: "Falhas".into(),
                            value: "1".into(),
                            sub: None,
                            color: Some(PluginColor::Red),
                        },
                    ]),
                ],
            ),
            section(
                Some("Vendas"),
                vec![
                    PluginBlock::Rows(vec![
                        row("Caneca", PluginColor::Green, Some("abrir-caneca")),
                        row("Camiseta", PluginColor::Amber, None),
                    ]),
                    PluginBlock::Actions(vec![off]),
                ],
            ),
            section(
                Some("Detalhes"),
                vec![
                    PluginBlock::Facts(vec![PluginFact {
                        key: "Pedido".into(),
                        value: "499".into(),
                        mono: true,
                    }]),
                    PluginBlock::Code {
                        title: Some("Resposta".into()),
                        text: "{ \"ok\": true }".into(),
                    },
                    PluginBlock::Text("Conferido por uma pessoa.".into()),
                    PluginBlock::Unknown,
                ],
            ),
        ],
        truncated: true,
    }
}

fn refuse(code: ErrorCode, reason: Reason) -> ProtoError {
    ProtoError::because(code, reason, "refused by the made-up Host")
}

pub(super) fn is_read(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::GetMachineUse
            | Command::MeasureDisk
            | Command::GetDesign { .. }
            | Command::ListDesignFiles { .. }
            | Command::ListViews
            | Command::OpenDesignFile { .. }
            | Command::OpenView { .. }
            | Command::RenderDesign { .. }
            | Command::GetDesignLayers { .. }
            | Command::PickDesignLayer { .. }
            | Command::GetPluginUi { .. }
            | Command::GetPluginView { .. }
            | Command::GetSideChat { .. }
    )
}

pub(super) fn is_write(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::EndProcess { .. }
            | Command::RemoveWorktree { .. }
            | Command::SaveDesignFile { .. }
            | Command::AddDesignComment { .. }
            | Command::ReplyDesignComment { .. }
            | Command::ResolveDesignComment { .. }
            | Command::PreviewDesign { .. }
            | Command::RunPluginAction { .. }
            | Command::PressAgentBand { .. }
            | Command::SendSideChat { .. }
            | Command::ShareView { .. }
            | Command::ActOnView { .. }
            | Command::PassTurn { .. }
    )
}

/// Why it is refused by a Host that takes nothing. A read is refused for the reason a person can meet.
pub(super) fn refusal(cmd: &Command) -> ProtoError {
    match cmd {
        Command::EndProcess { .. } => refuse(ErrorCode::NotFound, Reason::ProcessGone),
        Command::RemoveWorktree { .. } => refuse(ErrorCode::Conflict, Reason::WorktreeDirty),
        Command::RunPluginAction { .. } => refuse(ErrorCode::NotAvailable, Reason::PluginStopped),
        Command::PressAgentBand { .. } => refuse(ErrorCode::Conflict, Reason::AgentStopped),
        Command::SendSideChat { .. } => refuse(ErrorCode::Conflict, Reason::SideChatBusy),
        Command::GetPluginView { .. } => refuse(ErrorCode::NotFound, Reason::ViewNotFound),
        Command::GetMachineUse
        | Command::MeasureDisk
        | Command::GetPluginUi { .. }
        | Command::GetSideChat { .. } => ProtoError::new(ErrorCode::Internal, "falha de exemplo"),
        _ => refuse(ErrorCode::NotAvailable, Reason::DesignUnavailable),
    }
}

/// Answers as the real one, and what is asked for afterwards has the change.
pub(super) fn answer(cmd: &Command, held: &mut Held) -> Result<Reply, ProtoError> {
    let gone = || refuse(ErrorCode::NotFound, Reason::ProcessGone);
    Ok(match cmd {
        Command::GetMachineUse => held.used.clone().into(),
        Command::MeasureDisk => held.disk.clone().into(),
        Command::EndProcess { pid, name } => {
            let all = held.used.owners.iter_mut();
            let of = all.map(|o| &mut o.processes);
            let mut of = of.filter(|p| p.iter().any(|p| p.pid == *pid && p.name == *name));
            let processes = of.next().ok_or_else(gone)?;
            let at = processes.iter().position(|p| p.pid == *pid);
            let at = at.ok_or_else(gone)?;
            // It ends with everything under it.
            let under = processes[at + 1..].iter();
            let tree = 1 + under.take_while(|p| p.depth > processes[at].depth).count();
            processes.drain(at..at + tree);
            ProcessEnded {
                ended: tree,
                of: tree,
            }
            .into()
        }
        Command::RemoveWorktree { card } => {
            let all = &mut held.used.worktrees;
            let at = all.iter().position(|w| w.card == *card);
            let at = at.ok_or_else(|| refuse(ErrorCode::NotFound, Reason::WorktreeMissing))?;
            if !all[at].done {
                return Err(refuse(ErrorCode::Conflict, Reason::CardNotDone));
            }
            all.remove(at);
            Reply::Ack
        }
        Command::GetDesign { doc, .. } => design(held, doc.as_deref()).into(),
        Command::ListDesignFiles { .. } => DesignFiles {
            files: ["design/loja.figcraft", "design/painel da equipe.figcraft"]
                .map(|path| DesignFile {
                    path: path.into(),
                    bytes: 2_400_000,
                })
                .into(),
            download: 22_000_000,
            unsupported: false,
        }
        .into(),
        Command::ListViews => {
            let mut views = views();
            views.extend(held.more.iter().cloned());
            Reply::Views(ViewsReply { views })
        }
        Command::OpenView {
            url,
            session_id,
            shape,
        } => {
            let mut views = views();
            views.push(ViewInfo {
                view: 4,
                url: url.clone(),
                session_id: session_id.clone(),
                shape: *shape,
                ..ViewInfo::default()
            });
            Reply::Views(ViewsReply { views })
        }
        Command::OpenDesignFile { view: true, .. } => {
            held.more = vec![designed()];
            DesignOpened {
                page: String::new(),
                socket: String::new(),
                local: None,
                edit: true,
                view: Some(7),
            }
            .into()
        }
        Command::RenderDesign { frame, .. } => shot(*frame).into(),
        Command::GetDesignLayers { frame, .. } => layers(*frame).into(),
        Command::PickDesignLayer { .. } => MessageReply {
            message: "312×56, fundo #2a753e, raio 12".into(),
        }
        .into(),
        Command::SaveDesignFile { path, .. } => MessageReply {
            message: path.clone(),
        }
        .into(),
        Command::AddDesignComment {
            frame, x, y, text, ..
        } => {
            held.comments.push(DesignComment {
                id: 10 + held.comments.len() as i64,
                author: "Eu".into(),
                text: text.clone(),
                created: ago(0),
                resolved: false,
                frame: Some(*frame),
                at: Some((*x, *y)),
                replies: Vec::new(),
            });
            of_comments(held)
        }
        Command::ReplyDesignComment { comment, text, .. } => {
            let mut all = held.comments.iter_mut();
            if let Some(c) = all.find(|c| c.id == *comment) {
                c.replies.push(DesignReply {
                    author: "Eu".into(),
                    text: text.clone(),
                    created: ago(0),
                });
            }
            of_comments(held)
        }
        Command::ResolveDesignComment {
            comment, resolved, ..
        } => {
            let mut all = held.comments.iter_mut();
            if let Some(c) = all.find(|c| c.id == *comment) {
                c.resolved = *resolved;
            }
            of_comments(held)
        }
        Command::GetPluginUi { .. } => plugins(held).into(),
        Command::GetPluginView { .. } => screen(held).into(),
        Command::RunPluginAction { action, .. } => {
            let effects = match action.as_str() {
                "copiar" => vec![PluginEffect::Copy {
                    text: "Caneca, R$ 40".into(),
                }],
                "site" => vec![PluginEffect::Open {
                    target: "https://example.com/vendas".into(),
                }],
                "conferir" => vec![PluginEffect::ShowView {
                    plugin: PLUGIN.into(),
                    id: "painel".into(),
                }],
                _ => Vec::new(),
            };
            held.on ^= action == "resumo";
            PluginActed { effects }.into()
        }
        Command::GetSideChat { .. } => side(held),
        Command::SendSideChat { .. } => {
            held.side = true;
            side(held)
        }
        _ => Reply::Ack,
    })
}

fn of_comments(held: &Held) -> Reply {
    DesignComments {
        comments: held.comments.clone(),
    }
    .into()
}

fn side(held: &Held) -> Reply {
    SideChat {
        session_id: held.side.then(|| SIDE.into()),
    }
    .into()
}

/// What was said beside the conversation.
pub(super) fn talk() -> Vec<Item> {
    vec![
        super::kinds::asked("Por que a lista pula?"),
        super::kinds::said("Porque a altura muda depois de medida. Veja `lista.rs`."),
    ]
}

/// The question before a process ends.
pub(crate) fn doubts(s: &mut State) {
    let doubt = Doubt::End {
        pid: 201,
        name: "cargo".into(),
        shown: "cargo".into(),
        count: 2,
    };
    crate::inside::ask(s, doubt);
}
