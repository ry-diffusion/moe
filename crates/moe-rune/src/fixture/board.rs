//! The made-up board: a card in each lane, and each sign a card can have.

use moe_core::consequences::{Affected, Axis, Report};
use moe_proto::{
    Blocker, BoardSettings, CardLog, CardLogEntry, CardStart, CardView, Command, DesignFrame,
    DesignFrames, ErrorCode, FrameRef, Lane, PersonaRef, ProtoError, Reason, Reply, StartState,
};

use super::{PROJECTS, ago, cards};

/// The bundle that is made here.
pub const BUNDLE: i64 = 60;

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
                c.lane = Lane::Inbox;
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

/// A question or the form of a card is open over it.
pub(crate) fn asks(s: &mut crate::app::State, now: f64, card: i64, open: crate::app::Surface) {
    opens(s, now);
    s.board.at = Some(card);
    // The cards may not be here yet, and the question waits for them.
    s.surface = Some(open);
}
