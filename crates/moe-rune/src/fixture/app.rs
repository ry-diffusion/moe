//! A made-up group chat, its bots, and a new app.

use moe_proto::{
    BotView, Group, GroupMember, PlannedCard, Preferences, ProjectCreated, ProjectPlan,
    ProjectSetup, ProjectStep,
};

use super::{PROJECTS, session_key};

/// The person, the Fujoshi and a project that is at work.
pub(super) fn group() -> Group {
    let member = |id: String, name: &str, working, session_id| GroupMember {
        id,
        name: name.into(),
        working,
        session_id,
    };
    Group {
        members: vec![
            member("you".into(), "Eu", false, None),
            member("fujoshi".into(), "Fujoshi", false, None),
            member(
                format!("project:{}", PROJECTS[0]),
                "proj-a",
                true,
                Some(session_key(1)),
            ),
        ],
    }
}

pub(super) fn preferences() -> Preferences {
    let bot = |name: &str| BotView {
        id: name.to_lowercase(),
        name: name.into(),
        ..BotView::default()
    };
    Preferences {
        bots: vec![bot("Moe"), bot("Fujoshi"), bot("Revisora")],
        ..Preferences::default()
    }
}

pub(super) fn plan(idea: &str, parent: Option<&str>) -> ProjectPlan {
    let card = |title: &str| PlannedCard {
        title: title.into(),
        spec: "Um passo de exemplo.".into(),
    };
    ProjectPlan {
        kind: "roblox".into(),
        name: if idea.contains("site") {
            "meu-site".into()
        } else {
            "jogo-de-ia".into()
        },
        parent: parent.unwrap_or("/exemplo").into(),
        steps: vec![
            "Criar a pasta do projeto, com o que o jogo precisa para começar.".into(),
            "Abrir os primeiros cards no quadro.".into(),
            "Chamar o orquestrador com a sua ideia.".into(),
        ],
        cards: vec![card("Criar o mapa"), card("Ligar os botões")],
    }
}

pub(super) fn created(project: String) -> ProjectCreated {
    ProjectCreated {
        project,
        cards: vec!["Criar o mapa".into()],
        session_id: session_key(0),
    }
}

/// One step of each sign: done, with a page, with a command, and one only the person can see.
pub(super) fn setup() -> ProjectSetup {
    let step = |step: &str, title: &str, state: &str| ProjectStep {
        step: step.into(),
        title: title.into(),
        body: "Siga a página e volte: o Moe confere sozinho.".into(),
        state: state.into(),
        ..ProjectStep::default()
    };
    ProjectSetup {
        steps: vec![
            step("studio", "Instalar o Roblox Studio", "done"),
            ProjectStep {
                page: Some("https://example.com/rojo".into()),
                ..step("rojo", "Instalar o Rojo", "todo")
            },
            ProjectStep {
                command: Some("rojo serve".into()),
                ..step("serve", "Ligar a conexão", "todo")
            },
            ProjectStep {
                page: Some("https://example.com/guia".into()),
                ..step("connect", "Conectar no Roblox Studio", "ask")
            },
        ],
    }
}
