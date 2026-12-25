//! The made-up board: a card in each lane, and each sign a card can have.

use moe_core::consequences::{Affected, Axis, Report};
use moe_proto::{
    Blocker, BoardSettings, CardLog, CardLogEntry, CardView, Command, ErrorCode, FrameRef, Lane,
    PersonaRef, ProtoError, Reason, Reply,
};

use super::{PROJECTS, ago, cards};

/// This many cards are done where a board is long.
const LONG: i64 = 400;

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
    }
}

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
                frame: 7,
                name: "Vitrine".into(),
                page: "Início".into(),
                revision: 1,
            }],
            note: "Falta medir na janela menor.".into(),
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
                ("decision", 90, "Fica com a cor que já existe."),
            ];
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
            };
            Ok(CardLog {
                card: *card,
                entries: entries.into_iter().map(entry).collect(),
            }
            .into())
        }
        _ => Ok(BoardSettings {
            base: Some("main".into()),
            queue: true,
            worker_limit: 4,
            global_worker_limit: 0,
            autopilot: false,
            gate: true,
            fsd: false,
            team: Default::default(),
            council: Default::default(),
        }
        .into()),
    }
}

/// The board of the first project is on the screen.
pub(crate) fn opens(s: &mut crate::app::State, now: f64) {
    crate::board::open(s, now, PROJECTS[0].into());
}
