//! The made-up board: a card in each lane, and each sign a card can have.

use std::collections::BTreeMap;

use moe_core::consequences::{Affected, Axis, Report};
use moe_core::machines::{ProjectLoad, Usage};
use moe_proto::{
    Blocker, BoardSettings, CardComment, CardLog, CardLogEntry, CardStart, CardTalk, CardView,
    CodeMap, Command, CouncilDecisionView, CouncilDecisions, DesignFrame, DesignFrames, Diary,
    DiaryEntry, Engine, Engines, ErrorCode, FileMark, FrameRef, Lane, MachineTask, MachineWorkers,
    MachineWorkersList, MapState, ModelOpt, Next, PersonaRef, ProjectFiles, ProjectRules,
    ProtoError, Reason, Reply, SavedStep, SavedSteps, SavedView, SavedViews, SourceFile,
    StartState, SymbolAt, Symbols, TeamPick, WatcherView, Watchers, Worktree, Worktrees,
};

use super::{PROJECTS, Scenario, ago, cards, code_map, today};

/// The bundle that is made here.
pub const BUNDLE: i64 = 60;

/// This many cards are done where a board is long.
const LONG: i64 = 400;

/// What was saved in the first project: a test Moe ran that failed, and what an agent said that passed.
pub(crate) fn saved_views() -> Vec<SavedView> {
    let view = |id: i64, title: &str, ran: bool| {
        let steps = saved_steps(id);
        let failed = steps.iter().filter(|s| s.ok == Some(false)).count();
        SavedView {
            id,
            session_id: "s0".into(),
            title: title.into(),
            by: if ran { "Moe" } else { "Claude Code" }.into(),
            at: 1_780_000_000 - id.unsigned_abs(),
            ran,
            commit: if ran { "3f2a1b9".into() } else { String::new() },
            steps: steps.len() as u32,
            failed: failed as u32,
            picture: steps.last().and_then(|s| s.picture.clone()),
        }
    };
    vec![
        view(1, "loja.spec.ts › Compra com cupom", true),
        view(2, "Entrar com a senha errada", false),
    ]
}

fn saved_steps(id: i64) -> Vec<SavedStep> {
    let step = |label: &str, seen: bool, ok, ms| SavedStep {
        label: label.into(),
        picture: seen.then(|| super::kinds::picture().sha256().to_string()),
        ok,
        ms: Some(ms),
        ..SavedStep::default()
    };
    if id != 1 {
        return vec![
            step("Abrir a tela de entrada", true, None, 40),
            step("Senha errada: a mensagem aparece", true, Some(true), 300),
        ];
    }
    let mut all = vec![
        step("Navigate to \"/\" localhost:4000/", true, None, 640),
        step(
            "Click getByRole('button', { name: 'Comprar' })",
            true,
            None,
            90,
        ),
        step(
            "Expect \"toBeVisible\" getByText('Carrinho')",
            true,
            Some(true),
            120,
        ),
    ];
    // As in a real one: most of them wait or look.
    for _ in 0..12 {
        all.push(step("Wait for timeout", true, None, 500));
        all.push(step("Evaluate", false, None, 10));
    }
    all.push(step("Fill \"…\" getByLabel('Cupom')", true, None, 60));
    all.push(SavedStep {
        why: "expect(locator).toHaveText(expected) failed\nLocator: getByTestId('total')\nExpected: \"R$ 90,00\"\nReceived: \"R$ 100,00\"\nTimeout: 5000ms".into(),
        at: "testes/loja.spec.ts:41".into(),
        ..step("Expect \"toHaveText\" getByTestId('total')", true, Some(false), 5040)
    });
    all
}

pub(super) fn report() -> Report {
    let axis = |score, reason: &str| Axis {
        score,
        reason: reason.into(),
    };
    Report {
        affected: vec![Affected {
            who: "Quem usa a loja".into(),
            how: "o carrinho muda de lugar".into(),
        }],
        axes: [
            axis(1, "nada deixa de funcionar"),
            axis(4, "as pessoas procuram o botão onde ele estava"),
            axis(2, "duas telas mudam juntas"),
            axis(1, "a mudança é pequena"),
            axis(3, "voltar pede outra publicação"),
        ],
        mitigations: vec!["Avisar na página inicial por uma semana.".into()],
        irreversible: false,
        sensitive: None,
        line: Some("Quem compra vai procurar o botão onde ele estava.".into()),
    }
}

/// What the person is asked before it runs.
pub fn drafts() -> Vec<CardView> {
    let base = cards().remove(0);
    let card = |id: i64, title: &str, part_of| CardView {
        id,
        code: format!("EXA-{id}"),
        title: title.into(),
        lane: Lane::Inbox,
        worker: None,
        draft: true,
        part_of,
        created_at: 1_000 + id,
        ..base.clone()
    };
    let later = moe_core::artifact::PlanAnswer {
        go: false,
        at: 1_767_200_000,
        said: None,
        picks: vec![],
    };
    let approved = moe_core::artifact::PlanAnswer {
        go: true,
        picks: vec!["No topo da página".into()],
        ..later.clone()
    };
    vec![
        CardView {
            draft: false,
            answer: Some(approved),
            spec: VITRINE.into(),
            ..card(79, "Busca na primeira página", None)
        },
        CardView {
            answer: Some(later.clone()),
            spec: VITRINE.into(),
            ..card(80, "Trocar quem cobra os cartões", None)
        },
        CardView {
            spec: VITRINE.into(),
            ..card(81, "Vitrine nova, com o estoque à vista", None)
        },
        card(82, "Mostrar o estoque de cada produto", Some(81)),
        CardView {
            answer: Some(later),
            orchestrator: true,
            ..card(83, "Avisar quando um produto volta", Some(81))
        },
        CardView {
            draft: false,
            lane: Lane::Done,
            persona: Some(PersonaRef {
                name: "Lia".into(),
                character: "cuidadosa".into(),
                lessons: 2,
            }),
            ..card(84, "Medir quanto a vitrine demora a abrir", Some(81))
        },
    ]
}

/// The text of an issue that leaves something to be chosen.
const VITRINE: &str = "**O que eu entendi:** a primeira página mostra o que há no estoque.\n\n\
    **O que muda para você:** cada produto diz quantos restam, antes do pagamento.\n\n\
    - **Onde fica o aviso de estoque?** No topo se vê antes; no produto ocupa menos.\n  \
    - (x) No topo da página\n  \
    - ( ) Em cada produto\n\n\
    **De fora:** o pagamento continua como está.";

/// The board of the first project; the other cards are of the second.
pub fn all(long: bool) -> Vec<CardView> {
    let base = cards().remove(0);
    let card = |id: i64, lane, title: &str| CardView {
        id,
        code: format!("EXA-{id}"),
        title: title.into(),
        lane,
        worker: None,
        spec: format!("{title}. Os textos continuam os mesmos.\n\n- medir antes\n- medir depois"),
        created_at: 1_000 + id,
        ..base.clone()
    };
    let mut all = vec![
        CardView {
            urgent: true,
            queue_place: Some(1),
            model: Some("claude-sonnet-5".into()),
            ..card(40, Lane::Inbox, "Mostrar o frete antes do pagamento")
        },
        CardView {
            queue_place: Some(2),
            issue: Some(18),
            ..card(41, Lane::Inbox, "Guardar o carrinho de quem sai da loja")
        },
        CardView {
            blockers: vec![Blocker {
                id: 40,
                title: "Mostrar o frete antes do pagamento".into(),
            }],
            depends_on: vec![40],
            ..card(42, Lane::Inbox, "Calcular o prazo de entrega por região")
        },
        CardView {
            worker: base.worker.clone(),
            branch: Some("cards/exa-12".into()),
            persona: Some(PersonaRef {
                name: "Lia".into(),
                character: "cuidadosa".into(),
                lessons: 2,
            }),
            frames: vec![FrameRef {
                doc: "loja".into(),
                frame: 11,
                name: "Carrinho".into(),
                page: "Telas".into(),
                revision: 1,
            }],
            note: "Falta medir na janela menor.\n\nFeito: a rolagem.\nNão visto: o iPad.".into(),
            ..card(12, Lane::Building, "Medir a rolagem da lista")
        },
        CardView {
            bundle: true,
            ..card(50, Lane::Building, "Ajustes do carrinho")
        },
        CardView {
            pack_id: Some(50),
            ..card(51, Lane::Building, "Alinhar o preço")
        },
        CardView {
            pack_id: Some(50),
            ..card(52, Lane::Ready, "Trocar o ícone de remover")
        },
        CardView {
            attempts: 2,
            branch: Some("cards/exa-13".into()),
            ..card(13, Lane::Validating, "Traduzir os avisos do pagamento")
        },
        CardView {
            consequences: Some(report()),
            note: "O botão do carrinho pode ir para o alto da página?".into(),
            ..card(14, Lane::NeedsYou, "Mudar o botão do carrinho de lugar")
        },
        CardView {
            person: Some("ana".into()),
            ..card(15, Lane::Paused, "Escolher as fotos da vitrine")
        },
        CardView {
            branch: Some("cards/exa-16".into()),
            design_checked: true,
            ..card(16, Lane::Ready, "Arredondar os cantos dos botões")
        },
        card(17, Lane::Done, "Corrigir o total com desconto"),
        cards().remove(1),
    ];
    if long {
        let title = "Uma mudança que já foi feita";
        all.extend((0..LONG).map(|n| card(1_000 + n, Lane::Done, title)));
    }
    all
}

/// What the made-up Host knows of its cards.
pub(super) fn answer(cmd: &Command, all: &[CardView]) -> Result<Reply, ProtoError> {
    let gone = || ProtoError::because(ErrorCode::NotFound, Reason::CardNotFound, "no such card");
    let known = |id: &i64| all.iter().find(|c| c.id == *id).ok_or_else(gone);
    match cmd {
        Command::GetCard { card, .. } => known(card).map(|c| c.clone().into()),
        Command::GetCardLog { card } => {
            let c = known(card)?;
            let mut entries = vec![
                ("note", 180, "O pedido veio de quem atende a loja."),
                ("move", 120, "inbox → building"),
                ("decision", 100, "A loja usa a mesma cor no botão."),
                ("decision", 90, "Fica com a cor que já existe."),
            ];
            if c.draft {
                entries = vec![("draft", 120, "waits for the user's yes")];
            }
            if c.attempts > 1 {
                entries.push((
                    "gate",
                    30,
                    "gate failed: 1 teste não passou (avisos_do_pagamento)",
                ));
            }
            let entry = |(kind, minutes, text): (&str, i64, &str)| CardLogEntry {
                at: ago(minutes),
                kind: kind.into(),
                text: text.into(),
                // The first of them is from before Moe kept who said it.
                who: (kind == "decision" && minutes < 100)
                    .then_some("orchestrator")
                    .unwrap_or_default()
                    .into(),
                ..CardLogEntry::default()
            };
            Ok(CardLog {
                card: *card,
                entries: entries.into_iter().map(entry).collect(),
            }
            .into())
        }
        Command::ListDesignFrames { .. } => {
            let frame = |(page, frame, name): (&str, i64, &str)| DesignFrame {
                doc: "loja".into(),
                page: page.into(),
                frame,
                name: name.into(),
            };
            let all = [
                ("Início", 7, "Vitrine"),
                ("Início", 8, "Busca"),
                ("Compra", 9, "Carrinho"),
            ];
            Ok(DesignFrames {
                frames: all.map(frame).into(),
            }
            .into())
        }
        _ => Err(gone()),
    }
}

/// What is said on each issue that has something said, or marked.
#[derive(Default)]
pub(super) struct Talks(BTreeMap<i64, CardTalk>);

impl Talks {
    pub(super) fn of(&self, card: i64) -> CardTalk {
        let none = || CardTalk {
            card,
            ..CardTalk::default()
        };
        self.0.get(&card).cloned().unwrap_or_else(none)
    }

    pub(super) fn set(&mut self, talk: CardTalk) {
        self.0.insert(talk.card, talk);
    }

    /// What the person says is kept, and each member they called is thinking about it. The issue it changed, if the command is of a talk.
    pub(super) fn write(&mut self, cmd: &Command) -> Option<i64> {
        let card = match cmd {
            Command::CommentCard { card, .. }
            | Command::RetryComment { card, .. }
            | Command::MarkCardMember { card, .. } => *card,
            _ => return None,
        };
        let mut talk = self.of(card);
        match cmd {
            Command::CommentCard {
                text,
                reply_to,
                file,
                line,
                ..
            } => {
                let asked = say(&mut talk, "person", "", text, *reply_to, "said");
                if let Some(c) = talk.comments.iter_mut().find(|c| c.id == asked) {
                    (c.file, c.line) = (file.clone().unwrap_or_default(), *line);
                }
                for member in moe_core::member::called(text) {
                    say(&mut talk, "member", member, "", Some(asked), "thinking");
                }
            }
            Command::RetryComment {
                comment: Some(id), ..
            } => {
                if let Some(c) = talk.comments.iter_mut().find(|c| c.id == *id) {
                    (c.state, c.text) = ("thinking".into(), String::new());
                }
            }
            Command::RetryComment { comment: None, .. } => talk.impact = Some("thinking".into()),
            Command::MarkCardMember { member, on, .. } => {
                talk.members.retain(|m| m != member);
                talk.members.extend(on.then(|| member.clone()));
            }
            _ => {}
        }
        self.set(talk);
        Some(card)
    }
}

fn say(
    talk: &mut CardTalk,
    who: &str,
    name: &str,
    text: &str,
    reply_to: Option<i64>,
    state: &str,
) -> i64 {
    let id = talk.comments.last().map_or(1, |c| c.id + 1);
    talk.comments.push(CardComment {
        id,
        at: ago(0),
        who: who.into(),
        name: name.into(),
        text: text.into(),
        reply_to,
        state: state.into(),
        ..CardComment::default()
    });
    id
}

/// The talks the images are of: `thinking`, `answered`, `failed` or `many`.
pub(super) fn talk_of(card: i64, state: &str) -> CardTalk {
    let mut talk = CardTalk {
        card,
        members: vec!["ux".into()],
        ..CardTalk::default()
    };
    let t = &mut talk;
    if state == "many" {
        for n in 1..=30 {
            let words = format!("Comentário número {n} sobre a cor do botão.");
            say(t, "person", "", &words, None, "said");
        }
    }
    let words = "@Conselho/UX o botão pode ficar no alto da página?";
    let asked = say(t, "person", "", words, None, "said");
    match state {
        "thinking" => {
            say(t, "member", "ux", "", Some(asked), "thinking");
            t.impact = Some("thinking".into());
        }
        "failed" => {
            let why = "O motor não respondeu a tempo.";
            say(t, "member", "ux", why, Some(asked), "failed");
            t.impact = Some("failed".into());
        }
        _ => {
            let said = "Pode, mas no alto ele fica longe do polegar no telefone. Eu deixaria embaixo, fixo, e repetiria o total ao lado.\n\n- **Vê-se sem rolar**\n- O dedo alcança";
            let answer = say(t, "member", "ux", said, Some(asked), "said");
            let words = "Fica embaixo, então.";
            say(
                t,
                "agent",
                "Exemplo · pagamento",
                words,
                Some(answer),
                "said",
            );
        }
    }
    talk
}

/// What the sheets of the board show, and what they change.
pub(super) struct Sheets {
    settings: BoardSettings,
    machines: Vec<MachineWorkers>,
    watchers: Vec<WatcherView>,
    council: Vec<CouncilDecisionView>,
    rules: String,
    views: Vec<SavedView>,
    maps: Vec<(String, MapState)>,
    /// Nothing ever happened in the project.
    pub(super) is_new: bool,
    /// How many times the files were read again for the map.
    map_rev: u64,
    /// What an agent wrote at the end of every file since.
    pub(super) wrote: String,
    /// The files the person saved, by the copy and the path.
    saved: BTreeMap<(Option<String>, String), String>,
}

/// A command that reads something of a sheet.
pub(super) fn is_of_sheets(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::GetBoardSettings { .. }
            | Command::ListMachineWorkers
            | Command::ListWatchers { .. }
            | Command::ListCouncilDecisions { .. }
            | Command::ListProjectFiles { .. }
            | Command::GetProjectFile { .. }
            | Command::GetSourceFile { .. }
            | Command::FindSymbols { .. }
            | Command::GetCodeMap { .. }
            | Command::GetSymbol { .. }
            | Command::ListWorktrees { .. }
            | Command::ListSavedViews { .. }
            | Command::GetSavedView { .. }
            | Command::GetProjectRules { .. }
            | Command::GetDiary { .. }
            | Command::ListEngines
    )
}

/// A command that changes something of a sheet.
pub(super) fn is_setting(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::SetStartQueue { .. }
            | Command::SetWorkerLimit { .. }
            | Command::SetMachineWorkerLimit { .. }
            | Command::SetTeamPick { .. }
            | Command::SetCouncilPick { .. }
            | Command::SetMemberSkill { .. }
            | Command::SetMemberAsk { .. }
            | Command::SetAutopilot { .. }
            | Command::SetGate { .. }
            | Command::SetFsd { .. }
            | Command::SetBaseBranch { .. }
            | Command::SetProjectRules { .. }
            | Command::WatchPr { .. }
            | Command::PauseWatcher { .. }
            | Command::RemoveWatcher { .. }
            | Command::RemoveSavedView { .. }
            | Command::CouncilOverturn { .. }
            | Command::SetCodeMap { .. }
            | Command::SaveSourceFile { .. }
    )
}

/// What the next one of each role runs on, made up.
fn next() -> BTreeMap<String, Next> {
    let one = |agent: &str, model: Option<&str>, grade: &str| Next {
        agent: agent.into(),
        model: model.map(Into::into),
        grade: Some(grade.into()),
        ..Next::default()
    };
    let reviewer = Next {
        reserve: Some("claude".into()),
        ..one("codex", None, "normal")
    };
    let risk = Next {
        spent: Some("codex".into()),
        percent: 83,
        ..one("claude", Some("opus"), "hard")
    };
    let missing = Next {
        missing: true,
        ..one("codex", None, "normal")
    };
    [
        ("orchestrator", one("claude", Some("opus"), "hard")),
        ("reviewer", reviewer),
        ("product", one("claude", Some("sonnet"), "normal")),
        ("engineering", missing),
        ("risk", risk),
    ]
    .map(|(role, next)| (role.to_string(), next))
    .into()
}

impl Sheets {
    pub(super) fn new(scenario: Scenario) -> Self {
        let empty = scenario == Scenario::SheetsEmpty;
        let watcher = |id: &str, n: u32, state: &str, owner: &str| WatcherView {
            id: id.into(),
            target: format!("exemplo/proj-a#{n}"),
            triggers: vec!["checks_finished".into(), "closed".into()],
            state: state.into(),
            owner: owner.into(),
            last_event: ago(12),
        };
        let decision = |id, card, minutes, question: &str, choice: &str| CouncilDecisionView {
            id,
            card,
            at: ago(minutes),
            question: question.into(),
            choice: choice.into(),
            record: "O arquiteto e o cético concordaram; o operador pediu um aviso antes.".into(),
            overturned: id == 1,
        };
        let sheets = Self {
            settings: BoardSettings {
                base: Some("main".into()),
                queue: true,
                worker_limit: 4,
                global_worker_limit: 0,
                autopilot: false,
                gate: true,
                fsd: false,
                team: [("orchestrator", "claude"), ("worker", "claude")]
                    .map(|(role, agent)| {
                        let pick = TeamPick {
                            agent: Some(agent.into()),
                            model: None,
                        };
                        (role.to_string(), pick)
                    })
                    .into(),
                council: Default::default(),
                member_skills: Default::default(),
                member_ask_off: false,
                next: next(),
                dropped_model: Some("claude-sonnet-5".into()),
            },
            machines: machines(scenario),
            is_new: false,
            watchers: vec![
                watcher("w1", 7, "watching", "board"),
                watcher("w2", 9, "paused", "session"),
            ],
            council: vec![
                decision(
                    2,
                    Some(14),
                    20,
                    "O botão do carrinho pode ir para o alto da página?",
                    "Sim, com um aviso por uma semana",
                ),
                decision(1, None, 300, "Usar uma biblioteca de datas?", "Não"),
            ],
            rules: "gates = \"cargo test\"\nmin_free_gb = 5\n".into(),
            views: saved_views(),
            maps: code_map::maps(),
            map_rev: 0,
            wrote: String::new(),
            saved: BTreeMap::new(),
        };
        if !empty {
            return sheets;
        }
        Self {
            is_new: false,
            settings: BoardSettings {
                base: None,
                ..sheets.settings
            },
            machines: sheets.machines,
            watchers: vec![],
            council: vec![],
            rules: String::new(),
            views: sheets.views,
            maps: sheets.maps,
            map_rev: sheets.map_rev,
            wrote: sheets.wrote,
            saved: sheets.saved,
        }
    }

    pub(super) fn map_reads_again(&mut self) {
        self.map_rev += 1;
    }

    pub(super) fn map_is(&mut self, project: &str, state: MapState) {
        let its = self.maps.iter_mut().find(|m| m.0 == project);
        its.expect("a made-up project").1 = state;
    }

    pub(super) fn run(&mut self, all: &[(&str, bool)]) {
        if let Some(m) = self.machines.last_mut() {
            m.tasks = all.iter().map(|(n, waits)| task(n, *waits)).collect();
        }
    }

    pub(super) fn answer(&self, cmd: &Command) -> Result<Reply, ProtoError> {
        Ok(match cmd {
            Command::ListMachineWorkers => MachineWorkersList {
                machines: self.machines.clone(),
            }
            .into(),
            Command::ListWatchers { .. } => Watchers {
                watchers: self.watchers.clone(),
            }
            .into(),
            Command::ListCouncilDecisions { .. } => CouncilDecisions {
                decisions: self.council.clone(),
            }
            .into(),
            Command::ListProjectFiles { copy, .. } => ProjectFiles {
                files: FILES.map(String::from).into(),
                changed: match copy {
                    Some(_) => vec![
                        ("docs/specs/carrinho.md".into(), FileMark::New),
                        ("src/loja.rs".into(), FileMark::Changed),
                    ],
                    None => Vec::new(),
                },
                ..ProjectFiles::default()
            }
            .into(),
            Command::GetSavedView { id, .. } => SavedSteps {
                steps: saved_steps(*id),
            }
            .into(),
            Command::ListSavedViews { project } => SavedViews {
                views: if project == PROJECTS[0] {
                    self.views.clone()
                } else {
                    Vec::new()
                },
            }
            .into(),
            Command::ListWorktrees { .. } => {
                let tree = |name: &str, branch: &str, said: &str, main| Worktree {
                    name: name.into(),
                    branch: Some(branch.into()),
                    said: said.into(),
                    at: 1_780_000_000,
                    main,
                };
                let worktrees = vec![
                    tree("card-12", "cards/exa-12", "Mede a lista inteira", false),
                    tree("proj-a", "main", "Os preços vêm do servidor", true),
                    tree("teste", "teste-de-rolagem", "Um rascunho", false),
                ];
                Worktrees { worktrees }.into()
            }
            Command::FindSymbols { query, .. } => {
                let at = SymbolAt {
                    path: "src/loja.rs".into(),
                    line: 12,
                    text: format!("pub fn {query}_da_loja(itens: &[Item]) -> u64 {{"),
                };
                // As the real one, it knows only names.
                let is_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
                let named = query.bytes().all(is_name);
                let symbols: Vec<_> = named.then_some(at).into_iter().collect();
                Symbols {
                    symbols,
                    more: false,
                }
                .into()
            }
            Command::GetCodeMap {
                project,
                query,
                kind,
            } => {
                let its = self.maps.iter().find(|m| m.0 == *project);
                let state = its.map_or(&MapState::Off, |m| &m.1);
                let map = code_map::map(state, query, *kind);
                let rev = self.map_rev;
                CodeMap { rev, ..map }.into()
            }
            Command::GetSymbol { id, .. } => code_map::symbol(id, self.map_rev > 0)?,
            Command::GetSourceFile { path, copy, .. } => {
                let saved = self.saved.get(&(copy.clone(), path.clone()));
                let text = if let Some(saved) = saved {
                    saved
                } else if path.starts_with("docs/state-machines/") {
                    "# Um pedido\n\nUm pedido está em um estado por vez.\n\n| Estado | Evento | Vai para | O que mais acontece |\n|---|---|---|---|\n| aberto | o pagamento entra | pago | a loja é avisada |\n| aberto | passam 3 dias | cancelado | o estoque volta |\n| pago | a loja separa | enviado | o cliente recebe o código |\n| pago, enviado | o cliente desiste | devolvido | |\n| enviado | chega na casa | entregue | |\n| entregue | há defeito | devolvido | |\n| qualquer | alguém comenta | qualquer | |\n\n## O que não encaixa\n\n- Um pagamento repetido é devolvido.\n"
                } else if path.ends_with(".md") {
                    "# Os preços vêm do servidor\n\nDuas telas mostravam totais diferentes.\n\n## Decisão\n\nO servidor soma, e as telas só mostram.\n"
                } else if path == "src/loja/pedido.rs" {
                    // Longer than the window, to go to a line of it.
                    &"    pedido.confere();\n".repeat(120)
                } else {
                    "/// A loja.\npub fn total(itens: &[Item]) -> u64 {\n    itens.iter().map(|i| i.preco).sum()\n}\n"
                };
                // In a copy an agent wrote some of it.
                let changed = match (copy, text.lines().count()) {
                    (Some(_), n @ 4..) => vec![
                        (2, 3, FileMark::Changed),
                        (u32::try_from(n).unwrap(), 4, FileMark::New),
                    ],
                    _ => Vec::new(),
                };
                let was = "/// A loja.\npub fn total(itens: &[Item]) -> f64 {\n    itens.iter().map(|i| i.valor).sum()\n";
                let was = (!changed.is_empty()).then(|| was.to_string());
                let text = format!("{text}{}", self.wrote);
                SourceFile { text, changed, was }.into()
            }
            Command::GetDiary { .. } if self.is_new => Diary::default().into(),
            Command::GetDiary { project } if project != PROJECTS[0] => {
                let entry = DiaryEntry {
                    at: today(20),
                    day_only: false,
                    kind: "done".into(),
                    text: "Os avisos estão em duas línguas.".into(),
                    card: Some(31),
                    path: None,
                };
                let entries = vec![entry];
                Diary {
                    entries,
                    more: false,
                }
                .into()
            }
            Command::GetDiary { .. } => diary(),
            Command::GetProjectRules { .. } => ProjectRules {
                text: self.rules.clone(),
            }
            .into(),
            Command::ListEngines => {
                let engine = |agent: &str, name: &str, models: &[(&str, &str)]| Engine {
                    agent: agent.into(),
                    name: name.into(),
                    models: models
                        .iter()
                        .map(|(id, name)| ModelOpt {
                            id: (*id).into(),
                            name: (*name).into(),
                            efforts: vec![],
                        })
                        .collect(),
                    accounts: vec![],
                };
                let engines = vec![
                    engine(
                        "claude",
                        "Claude",
                        &[("claude-opus-5", "Opus 5"), ("claude-sonnet-5", "Sonnet 5")],
                    ),
                    engine("codex", "Codex", &[("codex-um", "Codex Um")]),
                    engine("agy", "Antigravity", &[]),
                ];
                Engines { engines }.into()
            }
            _ => self.settings.clone().into(),
        })
    }

    pub(super) fn write(&mut self, cmd: &Command) -> Result<Reply, ProtoError> {
        let gone = || super::refusal(cmd);
        crate::sheets::apply(cmd, PROJECTS[0], &mut self.settings);
        match cmd {
            Command::SaveSourceFile {
                project,
                copy,
                path,
                opened,
                text,
            } => {
                let read = Command::GetSourceFile {
                    project: project.clone(),
                    copy: copy.clone(),
                    path: path.clone(),
                };
                let there = self.answer(&read)?.into_response::<SourceFile>();
                if there.is_ok_and(|f| f.text != *opened) {
                    let why = "the file changed";
                    return Err(ProtoError::because(
                        ErrorCode::Conflict,
                        Reason::FileChanged,
                        why,
                    ));
                }
                // What the agent wrote is in it already.
                self.wrote.clear();
                self.saved
                    .insert((copy.clone(), path.clone()), text.clone());
            }
            Command::SetMachineWorkerLimit { machine, limit } => {
                let mut all = self.machines.iter_mut();
                all.find(|m| m.machine == *machine).ok_or_else(gone)?.limit = *limit;
            }
            Command::SetWorkerLimit { project, limit } => {
                let all = self.machines.iter_mut().flat_map(|m| &mut m.projects);
                let its = all.flatten().find(|p| p.project == *project);
                its.ok_or_else(gone)?.limit = *limit;
            }
            Command::SetProjectRules { text, .. } => self.rules.clone_from(text),
            Command::WatchPr { url, triggers, .. } => {
                let target = url.trim_start_matches("https://github.com/");
                self.watchers.push(WatcherView {
                    id: format!("w{}", self.watchers.len() + 1),
                    target: target.replace("/pull/", "#"),
                    triggers: triggers.clone(),
                    state: "watching".into(),
                    owner: "board".into(),
                    last_event: ago(0),
                });
            }
            Command::PauseWatcher { id, paused } => {
                let mut all = self.watchers.iter_mut();
                let one = all.find(|w| w.id == *id).ok_or_else(gone)?;
                one.state = if *paused { "paused" } else { "watching" }.into();
            }
            Command::RemoveWatcher { id } => self.watchers.retain(|w| w.id != *id),
            Command::SetCodeMap { project, on } => {
                let failed = |m: &(String, MapState)| {
                    m.0 == *project && matches!(m.1, MapState::Failed { .. })
                };
                let state = if !*on {
                    MapState::Off
                } else if self.maps.iter().any(failed) {
                    // What it needs is already here the second time.
                    MapState::Reading
                } else {
                    MapState::Getting {
                        done: 23_000_000,
                        of: 61_000_000,
                    }
                };
                self.map_is(project, state);
            }
            Command::RemoveSavedView { id, .. } => self.views.retain(|v| v.id != *id),
            Command::CouncilOverturn { decision } => {
                let mut all = self.council.iter_mut();
                let one = all.find(|d| d.id == *decision && !d.overturned);
                one.ok_or_else(gone)?.overturned = true;
            }
            _ => {}
        }
        Ok(Reply::Ack)
    }
}

impl Sheets {
    /// The project goes to this machine, with its workers.
    pub(super) fn place(&mut self, project: &str, machine: Option<&str>) {
        let to = machine.unwrap_or("local");
        let mut its = None;
        for m in &mut self.machines {
            let all = m.projects.get_or_insert_default();
            if let Some(at) = all.iter().position(|p| p.project == project) {
                let p = all.remove(at);
                m.running -= p.running;
                its = Some(p);
            }
        }
        let there = self.machines.iter_mut().find(|m| m.machine == to);
        if let Some((p, m)) = its.zip(there) {
            m.running += p.running;
            m.projects.get_or_insert_default().push(p);
        }
    }
}

/// Two days of a shop.
fn diary() -> Reply {
    const DAY: i64 = 24 * 60;
    let of_card = |minutes, card, kind: &str, text: &str| DiaryEntry {
        at: if minutes < 60 {
            today(minutes)
        } else {
            ago(minutes)
        },
        day_only: false,
        kind: kind.into(),
        text: text.into(),
        card: Some(card),
        path: None,
    };
    let file = |minutes, kind: &str, text: &str, path: &str| DiaryEntry {
        card: None,
        path: Some(path.into()),
        day_only: true,
        ..of_card(minutes, 0, kind, text)
    };
    let entries = vec![
        of_card(12, 12, "waits", "Falta escolher a cor do botão."),
        of_card(
            50,
            13,
            "done",
            "No ar desde as dez. Os testes passaram nos dois sistemas.",
        ),
        of_card(95, 12, "started", ""),
        of_card(DAY, 13, "started", ""),
        file(
            DAY + 5,
            "decision",
            "Os preços vêm do servidor",
            "docs/adr/0002-precos.md",
        ),
        of_card(DAY + 30, 14, "paused", "Fica para depois da entrega."),
        file(
            DAY + 60,
            "record",
            "A noite em que a loja caiu",
            "docs/logbook/2026-12-26-noite.md",
        ),
    ];
    Diary {
        entries,
        more: false,
    }
    .into()
}

fn task(name: &str, waits: bool) -> MachineTask {
    MachineTask {
        name: name.into(),
        waits,
        wait: waits.then(|| "tasks".into()),
        project: Some(PROJECTS[0].into()),
        secs: (!waits).then_some(276),
        percent: (!waits).then_some(64),
    }
}

/// The machines of a scene. The names are made up, and so is how busy they are.
fn machines(scenario: Scenario) -> Vec<MachineWorkers> {
    // Of each project: the workers now, the limit, and the cards that wait.
    let of = |n: usize, running, limit, waiting| ProjectLoad {
        project: PROJECTS[n].into(),
        running,
        taken: running,
        limit,
        waiting,
    };
    let machine = |name: &str, limit, projects: Vec<ProjectLoad>| MachineWorkers {
        machine: name.into(),
        limit,
        running: projects.iter().map(|p| p.running).sum(),
        tasks: Vec::new(),
        projects: Some(projects),
        usage: None,
        system: None,
    };
    let here = |limit, projects| MachineWorkers {
        usage: Some(Usage {
            cpu: 12,
            cpu_full: false,
            memory_free: 20 << 30,
            memory_total: 32 << 30,
            disk_free: Some(210 << 30),
        }),
        system: Some("macos".into()),
        ..machine("local", limit, projects)
    };
    let idle = |n| of(n, 0, 3, 0);
    match scenario {
        Scenario::MachinesFree => vec![
            here(4, vec![idle(0), idle(1)]),
            machine("oficina", 6, vec![idle(2), idle(3)]),
        ],
        // Everything is on the other machine, which is full: the day the limit of this one went up and nothing changed.
        Scenario::MachinesFull => {
            let runs = (12..16).map(|n| task(&format!("test EXA-{n}"), false));
            let waits = (16..29).map(|n| task(&format!("build EXA-{n}"), true));
            let all = vec![of(0, 4, 4, 2), of(1, 3, 5, 3), idle(2), idle(3)];
            vec![
                here(4, vec![]),
                MachineWorkers {
                    tasks: runs.chain(waits).collect(),
                    ..machine("oficina", 6, all)
                },
            ]
        }
        Scenario::MachinesProjectFull => vec![
            here(8, vec![of(0, 4, 4, 2), idle(1)]),
            machine("oficina", 6, vec![idle(2), idle(3)]),
        ],
        _ => vec![
            here(4, vec![of(1, 2, 3, 0)]),
            MachineWorkers {
                tasks: vec![task("test EXA-12", false), task("gate EXA-16", true)],
                ..machine("oficina", 0, vec![of(0, 1, 4, 0), idle(2), idle(3)])
            },
        ],
    }
}

/// Does it as the real one: a worker starts, or waits for the consequences to be accepted. What changed is told.
pub(super) fn write(
    cmd: &Command,
    all: &mut Vec<CardView>,
) -> Result<(Reply, Vec<CardView>), ProtoError> {
    let old = all.clone();
    if let Some(id) = crate::writes::card_of(cmd)
        && !old.iter().any(|c| c.id == id)
    {
        return Err(super::refusal(&Command::StopCard {
            card: id,
            reason: None,
        }));
    }
    let mut cards = all.drain(..).map(|c| (c.id, c)).collect();
    crate::writes::apply_card(cmd, &mut cards);
    let mut reply = Reply::Ack;
    match cmd {
        Command::StartCard { card } | Command::QueueCard { card, .. } => {
            let c = cards.get_mut(card).ok_or_else(|| super::refusal(cmd))?;
            let state = if matches!(cmd, Command::QueueCard { .. }) {
                StartState::Queued
            } else if crate::board::waits_accept(c) {
                c.lane = Lane::NeedsYou;
                StartState::Held
            } else {
                (c.lane, c.queue_place) = (Lane::Building, None);
                c.worker = Some(super::session_key(8));
                StartState::Started
            };
            reply = CardStart {
                card: *card,
                state,
                session_id: c.worker.clone(),
                position: c.queue_place,
                message: String::new(),
            }
            .into();
        }
        Command::LinkDesign { card, design } => {
            if let Some(c) = cards.get_mut(card) {
                c.frames.extend(design.iter().map(|d| FrameRef {
                    doc: d.doc.clone(),
                    frame: d.frame,
                    name: format!("Frame {}", d.frame),
                    page: "Início".into(),
                    revision: 1,
                }));
            }
        }
        Command::CreateBundle {
            title, cards: of, ..
        } => {
            let first = cards.get(&of[0]).cloned();
            let new = first.ok_or_else(|| super::refusal(cmd))?;
            for id in of {
                if let Some(c) = cards.get_mut(id) {
                    c.pack_id = Some(BUNDLE);
                }
            }
            let new = CardView {
                id: BUNDLE,
                code: format!("EXA-{BUNDLE}"),
                title: title.clone(),
                bundle: true,
                ..new
            };
            cards.insert(BUNDLE, new);
        }
        Command::EditBundle { add, .. }
            if old
                .iter()
                .any(|c| add.contains(&c.id) && c.pack_id.is_some()) =>
        {
            *all = old;
            let why = "it is already in a bundle";
            let error = ProtoError::because(ErrorCode::Conflict, Reason::BundleRefused, why);
            return Err(error);
        }
        Command::MoveCard { card, .. }
            if old.iter().any(|c| c.id == *card && c.pack_id.is_some()) =>
        {
            *all = old;
            let why = "it is a member of a bundle";
            let error = ProtoError::because(ErrorCode::BadRequest, Reason::CardInBundle, why);
            return Err(error);
        }
        Command::AcknowledgeConsequences { card, .. } => {
            if let Some(c) = cards.get_mut(card) {
                (c.lane, c.accepted) = (Lane::Inbox, true);
            }
        }
        Command::AnswerDraft {
            card,
            go: Some(go),
            picks,
            ..
        } => {
            let answer = moe_core::artifact::PlanAnswer {
                go: *go,
                at: 1_767_200_000,
                said: None,
                picks: picks.clone(),
            };
            let of = |c: &&mut CardView| c.id == *card || c.part_of == Some(*card);
            for c in cards.values_mut().filter(of) {
                if c.id == *card {
                    c.answer = Some(answer.clone());
                }
                c.draft &= !go;
            }
        }
        Command::RefuseCard { card, .. } => {
            if let Some(c) = cards.get_mut(card) {
                (c.lane, c.draft, c.worker) = (Lane::Inbox, true, None);
            }
        }
        Command::IntegrateCard { card } => {
            if let Some(c) = cards.get_mut(card) {
                c.lane = Lane::Validating;
            }
        }
        _ => {}
    }
    *all = cards.into_values().collect();
    all.sort_unstable_by_key(|c| c.id);
    let changed = all.iter().filter(|c| !old.contains(c)).cloned();
    Ok((reply, changed.collect()))
}

/// The board of the first project is on the screen.
pub(crate) fn opens(s: &mut crate::app::State, now: f64) {
    crate::board::open(s, now, PROJECTS[0].into());
}

/// The page of an issue of the board.
pub(crate) fn issue(s: &mut crate::app::State, now: f64, card: i64) {
    opens(s, now);
    crate::board::go_to(s, card);
}

/// A question or the form of a card is open over it.
pub(crate) fn asks(s: &mut crate::app::State, now: f64, card: i64, open: crate::app::Surface) {
    opens(s, now);
    s.board.at = Some(card);
    // The cards may not be here yet, and the question waits for them.
    s.surface = Some(open);
}

/// Rules with something wrong in them were sent.
pub(crate) fn rules_sent(s: &mut crate::app::State, now: f64) {
    section(s, now, crate::board::Section::Rules);
    let was = Sheets::new(Scenario::Board).rules;
    s.sheets.rules.text = rune::TextEdit::new(format!("{was}orders = \"meia frase\n"));
    s.sheets.rules.was = Some(was);
    crate::sheets::save_rules(s, now);
}

/// The decisions are over the board.
pub(crate) fn decisions(s: &mut crate::app::State, now: f64) {
    section(s, now, crate::board::Section::Decisions);
}

/// What the project is set to, in the place of its cards.
pub(crate) fn settings(s: &mut crate::app::State, now: f64) {
    section(s, now, crate::board::Section::Work);
}

/// This part of what the project is set to, as when its name was pressed.
pub(crate) fn section(s: &mut crate::app::State, now: f64, to: crate::board::Section) {
    opens(s, now);
    crate::board::turn_settings(s, now, Some(to));
}

/// The files of the project of the example.
const FILES: [&str; 9] = [
    ".moe/skills/estilo.md",
    "Cargo.toml",
    "docs/adr/0001-uma-loja.md",
    "docs/adr/0002-precos.md",
    "docs/logbook/2026-12-26-noite.md",
    "docs/specs/carrinho.md",
    "docs/state-machines/pedido.md",
    "src/loja.rs",
    "src/loja/vitrine.rs",
];
