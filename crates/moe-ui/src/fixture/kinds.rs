//! Made-up items of every kind a conversation has, for the tests and the images.

use std::sync::Arc;

use moe_core::artifact::{Plan, PlanAnswer};
use moe_core::slash::{own, with_builtin};
use moe_core::tasks::Kind;
use moe_core::tasks::record::{Progress, State, Why};
use moe_core::tasks::view::{QueueSum, SessionTasks, TaskItem};
use moe_core::{
    Artifact, Cmd, Decision, DesignMeta, Diff, FileKind, FileRef, Img, Next, Permission, Post,
    PostCard, RpcId, Step, StepStatus, SubagentStep, Tool, ToolInput, ToolStatus, ViewStep, Wait,
};
use moe_proto::{BlobData, Composer, Engine, Item, ModelOpt, QueuedMessage};
use serde_json::json;

use crate::talk::drawing;

const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="180" viewBox="0 0 320 180"><rect width="320" height="180" fill="#d97757"/><circle cx="160" cy="90" r="54" fill="#faf9f5"/><text x="160" y="96" text-anchor="middle" font-family="sans-serif" font-size="18" fill="#3d2117">Loja</text></svg>"##;

pub fn tool(id: &str, kind: &str, title: &str, status: ToolStatus) -> Tool {
    Tool {
        id: id.into(),
        title: title.into(),
        kind: kind.into(),
        status,
        command: None,
        output: String::new(),
        diffs: vec![],
        images: vec![],
        server: None,
        name: None,
        input: None,
        activity: None,
        subagent_steps: vec![],
        cut: false,
    }
}

fn command(id: &str, line: &str, output: &str, status: ToolStatus) -> Item {
    Item::Tool(Tool {
        command: Some(line.into()),
        output: output.into(),
        ..tool(id, "execute", line, status)
    })
}

/// A call to one of Moe's own tools.
fn moe(name: &str, input: serde_json::Value, output: &str, status: ToolStatus) -> Tool {
    Tool {
        server: Some("moe".into()),
        name: Some(name.into()),
        input: Some(ToolInput::new(input)),
        output: output.into(),
        ..tool(name, "other", name, status)
    }
}

/// The agent left a server running in a tab of the Terminal, the first one of the made-up Host.
pub fn typed() -> Vec<Item> {
    let line = "npm run dev";
    let told = "{\"cwd\":\"/exemplo/proj-a\",\"tab_id\":\"t1\"}\nRead its output with read_terminal {\"tab_id\": \"t1\"}";
    let server = Tool {
        command: Some(line.into()),
        ..moe(
            "run_in_terminal",
            json!({"command": line}),
            told,
            ToolStatus::Done,
        )
    };
    let long = format!("{{\"ids\":\"{}\"}}", "a1b2c3d4e5".repeat(30));
    let wrote = Tool {
        diffs: vec![Diff {
            path: "/exemplo/proj-a/ids.json".into(),
            old: None,
            new: long.as_str().into(),
            at: None,
        }],
        ..tool(
            "w",
            "edit",
            "Write /exemplo/proj-a/ids.json",
            ToolStatus::Done,
        )
    };
    vec![
        Item::User {
            text: "Liga o servidor e deixa rodando.".into(),
            images: vec![],
            files: vec![],
            at: 0,
            system: None,
        },
        Item::Tool(wrote),
        Item::Tool(server),
        Item::Agent {
            text: "O servidor está de pé.".into(),
            images: vec![],
        },
    ]
}

pub const HELPERS: [&str; 3] = ["Achar os usos", "Escrever os testes", "Ler as definições"];

/// A script that started three agents, and nothing else in its turn yet.
pub fn helpers() -> Vec<Item> {
    use ToolStatus::{Done, Running};
    let script = Tool {
        name: Some("script".into()),
        command: Some("await Promise.all([agent({name: 'Achar os usos', prompt})])".into()),
        ..tool("h", "execute", "Divide o trabalho", Running)
    };
    let one = |(n, task): (usize, &&str)| {
        let is = if n == 2 { Done } else { Running };
        Item::Tool(tool(
            &format!("h/{}", n + 1),
            "other",
            &format!("Agent: {task}"),
            is,
        ))
    };
    let ask = Item::User {
        text: "Tira o preço das telas. Usa quem precisar.".into(),
        images: vec![white_picture()],
        files: vec![],
        at: 0,
        system: None,
    };
    [ask, Item::Tool(script)]
        .into_iter()
        .chain(HELPERS.iter().enumerate().map(one))
        .collect()
}

/// The call that started the run `id`.
pub fn run(id: &str) -> Tool {
    let said = format!("run_task {id} `nextest` accepted: queued in test.");
    let input = json!({"name": "nextest", "args": "-p proj-a"});
    moe("run_task", input, &said, ToolStatus::Done)
}

/// What Moe says when it ends.
pub fn run_ended(id: &str) -> Item {
    note(&format!(
        "[moe] task {id} `nextest` finished OK in 3m 31s (2212 passed, 20 skipped). summary: /q/{id}.summary.txt · log: /q/{id}.txt"
    ))
}

fn note(said: &str) -> Item {
    system("note", said)
}

fn system(kind: &str, said: &str) -> Item {
    Item::User {
        text: said.into(),
        images: vec![],
        files: vec![],
        at: 0,
        system: Some(kind.into()),
    }
}

pub(super) fn asked(said: &str) -> Item {
    Item::User {
        text: said.into(),
        images: vec![],
        files: vec![],
        at: 1_700_000_000,
        system: None,
    }
}

pub(super) fn said(text: &str) -> Item {
    Item::Agent {
        text: text.into(),
        images: vec![],
    }
}

/// A piece of a design, with its details or only its picture.
fn design(layer: Option<&str>, facts: &str) -> Img {
    let meta = DesignMeta {
        doc: "loja".into(),
        doc_name: "Loja".into(),
        frame: 11,
        frame_name: "Carrinho".into(),
        layer: layer.map(|l| (22, l.into())),
        facts: facts.into(),
        context: String::new(),
    };
    let mut img = picture();
    img.design = Some(Arc::new(meta));
    img
}

pub(super) fn picture() -> Img {
    Img::new("image/svg+xml", DRAWING.as_bytes().to_vec())
}

/// A piece of a screen with a white ground, wider than the conversation.
fn white_picture() -> Img {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1580" height="600"><rect width="1580" height="600" fill="#ffffff"/><rect x="240" y="120" width="1120" height="180" rx="16" fill="#f2f2f2"/><rect x="280" y="180" width="420" height="24" fill="#333333"/><rect x="240" y="360" width="1120" height="160" rx="16" fill="#f2f2f2"/></svg>"##;
    drawing(svg)
}

/// Taller than its place, and smaller than the words that say it is coming.
pub(super) fn tall_picture() -> Img {
    Img::new("image/png", b"tall".to_vec())
}

pub(super) fn small_picture() -> Img {
    Img::new("image/png", b"small".to_vec())
}

pub(super) fn views() -> Vec<Item> {
    // A small drawn screen per step, each with more of its bar filled, so that no two are the same picture.
    let screen = |done: u32| {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400"><rect width="640" height="400" fill="#dfe3ea"/><rect x="40" y="40" width="560" height="56" rx="12" fill="#4a5568"/><rect x="40" y="130" width="{}" height="200" rx="16" fill="#7aa2f7"/></svg>"##,
            done * 140
        );
        drawing(&svg)
    };
    let step = |label: &str, shown: Option<u32>, ok| ViewStep {
        label: label.into(),
        picture: shown.map(screen),
        ok,
        ..ViewStep::default()
    };
    vec![
        asked("Teste o carrinho e guarde o que viu"),
        Item::View {
            title: "Compra com cupom".into(),
            by: "Claude Code".into(),
            at: 1_700_000_000,
            steps: vec![
                step("Abrir a loja", Some(1), None),
                step("Pôr um item no carrinho", Some(2), Some(true)),
                step("Esperar o frete", None, Some(true)),
                step("Aplicar o cupom: o total não mudou", Some(3), Some(false)),
            ],
        },
    ]
}

/// Pictures whose bytes are only at the Host: alone, and several together.
pub(super) fn pictures() -> Vec<Item> {
    // As the Host sends it: the hash without the bytes.
    let far = |img: Img| -> Img {
        let sent = serde_json::to_value(img).expect("a picture is written");
        serde_json::from_value(sent).expect("a picture is read")
    };
    let said = |images: Vec<Img>| Item::Agent {
        text: "Veja.".into(),
        images,
    };
    let all = [picture(), tall_picture(), small_picture()];
    vec![
        asked("Mostre as telas"),
        said(all.map(far).into()),
        asked("E a primeira?"),
        said(vec![far(picture())]),
    ]
}

const PLAN: &str = "**O que mudou:** agora há uma cópia antes da troca.

## O que eu entendi
Os pedidos de antes de junho estão com o endereço velho da loja, e você quer o novo.

## O que muda para você
Os 214 pedidos antigos passam a mostrar o endereço novo. A tela é a mesma.

## Passos
1. **Guardar uma cópia** dos pedidos (LOJ-12). Eu faço. Pronto quando a cópia abrir.
2. **Trocar o endereço** (LOJ-13). Um agente faz. Pronto quando nenhum pedido tiver o velho.

## Impacto
- **Quem sente:** quem atende os pedidos antigos, por um minuto.
- **Dá para voltar atrás?** Sim, pela cópia, em dois minutos.
- **O que pode dar errado:** um pedido ficar sem endereço. Confiro a conta antes e depois.

## Fica de fora
Os pedidos novos, que já estão certos.

## Você decide
- **Avisar quem comprou?** O aviso sai por e-mail, e não dá para desfazer.
  - (x) Não avisar
  - ( ) Avisar depois da troca";

/// The artifacts of the conversations of this Host, one of each kind and one whose chart cannot be read.
pub(super) fn made() -> Vec<Artifact> {
    let one = |id: &str, kind: &str, title: &str, version, content: &str| Artifact {
        id: id.into(),
        kind: kind.into(),
        title: title.into(),
        content: content.into(),
        version,
    };
    vec![
        one(
            "painel",
            "html",
            "Um painel da loja",
            2,
            "<h1>Loja</h1>\n<p>Três vendas hoje.</p>",
        ),
        one(
            "plano",
            "markdown",
            "Plano da vitrine, com um nome comprido que não cabe na linha do cartão",
            1,
            "# Vitrine\n\nPrimeiro as **fotos**, depois os preços.\n\n- azul\n- verde",
        ),
        one("mapa", "svg", "Mapa da loja", 1, DRAWING),
        one(
            "vendas",
            "chart",
            "Vendas do mês",
            3,
            r#"{"type":"bar","title":"Vendas","data":[{"label":"a","value":3},{"label":"b","value":5}]}"#,
        ),
        one("quebrado", "chart", "Gráfico quebrado", 1, "{"),
        one(
            "troca",
            "diff",
            "Troca da cor",
            1,
            "--- a/loja.css\n+++ b/loja.css\n@@ -1,2 +1,2 @@\n-cor: azul;\n+cor: verde;\n\n fim",
        ),
        one("fluxo", "mermaid", "Fluxo do pedido", 1, "graph TD; a-->b"),
        one(
            "conta",
            "code",
            "Conta do frete",
            1,
            "fn frete() -> u32 {\n    7\n}",
        ),
        one(
            "conta",
            "code",
            "Conta do frete",
            2,
            "fn frete() -> u32 {\n    9\n}",
        ),
        one(
            "plano-estoque",
            "markdown",
            "Estoque na vitrine",
            1,
            "Um passo só.",
        ),
        one(
            "plano-pedidos",
            "markdown",
            "Endereço dos pedidos antigos",
            1,
            "Trocar tudo de uma vez.",
        ),
        one(
            "plano-pedidos",
            "markdown",
            "Endereço dos pedidos antigos",
            2,
            PLAN,
        ),
    ]
}

pub(super) fn artifacts() -> Vec<Item> {
    let card = |a: Artifact| Item::Artifact {
        id: a.id,
        version: a.version,
        plan: None,
    };
    // The plans have a conversation of their own.
    let made = || made().into_iter().filter(|a| !a.id.starts_with("plano-"));
    let all = made().map(card);
    let mut first = asked("Desenhe a loja");
    if let Item::User { images, .. } = &mut first {
        *images = vec![design(Some("Botão"), "120 × 40"), design(None, "")];
    }
    let end = Item::Tool(edit());
    [first].into_iter().chain(all).chain([end]).collect()
}

/// One the person approved in the conversation, and one that waits for them.
pub(super) fn plans() -> Vec<Item> {
    // The last one is an issue in draft, and the one before it a plan from before the drafts.
    let plan = |id: &str, version, answer| Item::Artifact {
        id: id.into(),
        version,
        plan: Some(Plan {
            cards: vec![12, 13],
            answer,
            issue: (id == "plano-pedidos").then_some(40),
        }),
    };
    let yes = PlanAnswer {
        go: true,
        at: 1_767_200_000,
        said: Some("pode ir".into()),
        picks: vec![],
    };
    vec![
        asked("Mostre o estoque na vitrine"),
        plan("plano-estoque", 1, Some(yes)),
        said("O estoque já aparece na vitrine."),
        asked("Agora troque o endereço dos pedidos antigos"),
        plan("plano-pedidos", 1, None),
        plan("plano-pedidos", 2, None),
        said("O plano está ao lado. Nada começou ainda."),
    ]
}

pub(super) fn blob() -> BlobData {
    BlobData {
        mime: "image/svg+xml".into(),
        data: picture().to_block()["data"]
            .as_str()
            .unwrap_or_default()
            .into(),
    }
}

fn changed(path: &str, old: Option<&str>, new: &str) -> Diff {
    Diff {
        path: format!("/exemplo/proj-a/{path}"),
        old: old.map(Into::into),
        new: new.into(),
        at: old.map(|_| (98, 98)),
    }
}

/// A tool that changed a file and made another: three lines come and one goes.
fn edit() -> Tool {
    Tool {
        diffs: vec![
            changed(
                "src/loja.rs",
                Some("fn total() -> u32 {\n    let frete = 7;\n    soma() + frete\n}\n"),
                "fn total() -> u32 {\n    let frete = frete();\n    let taxa = 2;\n    soma() + frete\n}\n",
            ),
            changed("src/novo.rs", None, "fn novo() {}\n"),
        ],
        ..tool(
            "e1",
            "edit",
            "Edit /exemplo/proj-a/src/loja.rs",
            ToolStatus::Done,
        )
    }
}

/// Tools closed and open, alone and together, that ended, failed and run.
pub(super) fn steps() -> Vec<Item> {
    use ToolStatus::{Done, Failed, Running};
    let look = Tool {
        images: vec![picture()],
        ..tool("r2", "read", "Read /exemplo/proj-a/tela.png", Done)
    };
    let sub = |name: &str, done, failed| SubagentStep {
        id: name.into(),
        name: name.into(),
        detail: Some("/exemplo/proj-a/src".into()),
        done,
        failed,
    };
    let agent = Tool {
        subagent_steps: vec![
            sub("Read", true, false),
            sub("Grep", true, true),
            sub("Bash", false, false),
        ],
        output: "Achei dois lugares.".into(),
        ..tool("a1", "other", "Agent: Procurar os usos", Done)
    };
    vec![
        asked("Arrume a loja"),
        command("c0", "ls", "Cargo.toml\nsrc", Done),
        Item::Tool(tool("r0", "read", "Read /exemplo/proj-a/src/loja.rs", Done)),
        said("Vou mudar a loja."),
        Item::Tool(edit()),
        said("Agora a tela."),
        Item::Tool(look),
        said("E os usos."),
        Item::Tool(agent),
        Item::TurnEnd {
            secs: 75,
            stop: "end_turn".into(),
        },
        asked("Rode os testes"),
        command("c1", "cargo test", "erro: não compila", Failed),
        said("Falhou; vejo onde."),
        Item::Tool(Tool {
            command: Some("const loja = await file('src/loja.rs').lines(1, 3);\nloja".into()),
            name: Some("script".into()),
            output: "use std::io;".into(),
            ..tool("s1", "execute", "Ver o começo da loja", Done)
        }),
        Item::Tool(Tool {
            output: "use std::io;\n\nfn loja() {".into(),
            ..tool("s1/1", "read", "Read /exemplo/proj-a/src/loja.rs", Done)
        }),
        said("Agora vai."),
        command("c2", "cargo test --all", "", Running),
    ]
}

/// How the commands of [`in_sight`] are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ends {
    Runs,
    Well,
    Badly,
}

/// A turn by the one tool there is: a script, and its steps as tools of their own.
pub(super) fn in_sight(ends: Ends) -> Vec<Item> {
    use ToolStatus::{Done, Failed, Running};
    let step = |n: u8, kind: &str, title: &str, output: &str| Tool {
        output: output.into(),
        ..tool(&format!("s/{n}"), kind, title, Done)
    };
    let script = Tool {
        command: Some("const loja = await file('src/loja.rs').lines(1, 6);\nloja".into()),
        name: Some("script".into()),
        ..tool("s", "execute", "Ver como o total é somado", Done)
    };
    let new = "//! O frete de uma compra.\n\n/// Por quilo, em centavos.\nconst QUILO: u32 = 350;\n\npub fn frete(peso: u32, longe: bool) -> u32 {\n    let base = peso * QUILO;\n    if longe {\n        base * 2\n    } else {\n        base\n    }\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn longe_custa_o_dobro() {\n        assert_eq!(frete(2, true), 1400);\n    }\n}\n";
    let wrote = Tool {
        diffs: vec![changed("src/frete.rs", None, new)],
        ..step(3, "edit", "Write /exemplo/proj-a/src/frete.rs", "")
    };
    let mut edited = edit();
    edited.id = "s/4".into();
    edited.diffs.truncate(1);
    let built: String = (1..=14)
        .map(|n| format!("   Compiling peca-{n} v0.1.0\n"))
        .collect();
    let ran = |n: u8, line: &str, output: &str, status| {
        let id = format!("s2/{n}");
        command(&id, line, output, status)
    };
    let tests =
        "running 3 tests\ntest frete::longe_custa_o_dobro ... ok\ntest soma_os_itens ... ok";
    let mut all = vec![
        asked("O total não soma o frete. Arrume e rode os testes."),
        said("Vou olhar onde o `total` é somado."),
        Item::Tool(script),
        Item::Tool(step(
            1,
            "read",
            "Read /exemplo/proj-a/src/loja.rs (1-6)",
            "use std::io;\n\nfn total() -> u32 {\n    let frete = 7;\n    soma() + frete\n}",
        )),
        Item::Tool(step(
            2,
            "search",
            "Grep frete",
            "3 lines in 2 files\nsrc/loja.rs:4:     let frete = 7;\nsrc/loja.rs:5:     soma() + frete\nsrc/tela.rs:9: // frete",
        )),
        Item::Tool(wrote),
        Item::Tool(edited),
        said("O frete agora tem conta própria. Rodo a compilação e os testes."),
    ];
    match ends {
        Ends::Runs => {
            all.push(ran(1, "cargo build --all-targets", &built, Running));
            all.push(ran(2, "cargo test frete", "", Running));
        }
        Ends::Well => {
            all.push(ran(1, "cargo build --all-targets", &built, Done));
            all.push(ran(2, "cargo test frete", tests, Done));
            all.push(ran(3, "cargo fmt", "", Done));
            all.push(said(
                "Pronto: o total soma o frete, e os três testes passam.",
            ));
        }
        Ends::Badly => {
            let why = "error[E0308]: mismatched types\n  --> src/loja.rs:99:17\n   |\n99 |     let frete = frete();\n   |                 ^^^^^^^ expected 2 arguments, found 0\n\nerror: could not compile `loja` (lib) due to 1 previous error";
            all.push(ran(
                1,
                "cargo build --all-targets",
                &format!("{built}{why}"),
                Failed,
            ));
            all.push(Item::Tool(Tool {
                status: Failed,
                ..step(5, "read", "Read /exemplo/proj-a/src/uma/pasta/bem/comprida/com/nome/que/nao/cabe/na/linha/entrega.rs", "No such file or directory")
            }));
            all.push(said(
                "Faltavam os dois argumentos. O arquivo da entrega não existe.",
            ));
            all.push(ran(2, "cargo test frete", tests, Done));
            all.push(said("Ainda não compila: a loja chama `frete` sem o peso."));
        }
    }
    if ends != Ends::Runs {
        all.push(Item::TurnEnd {
            secs: 75,
            stop: "end_turn".into(),
        });
    }
    all
}

fn on_the_board(status: ToolStatus) -> Item {
    let input = json!({"card": 12, "lane": "validating", "note": "Pronto para conferir: a lista rola sem pular."});
    Item::Tool(moe(
        "board_move",
        input,
        "card is now in validating",
        status,
    ))
}

/// What was done on the board, and runs in each state.
pub(super) fn cards() -> Vec<Item> {
    let runs = ["r1", "r2", "r3", "r4", "r5"].map(|id| Item::Tool(run(id)));
    let mut all = vec![
        asked("Siga com o card"),
        on_the_board(ToolStatus::Done),
        on_the_board(ToolStatus::Failed),
        note("[moe] card EXA-12 \"Medir a rolagem\" moved building → ready: conferido"),
    ];
    all.extend(runs);
    all.push(run_ended("r9"));
    all.push(on_the_board(ToolStatus::Running));
    all
}

/// Five runs: one with a total, one with none, one that waits, one that ended and one that failed.
pub(super) fn runs() -> SessionTasks {
    let one = |id: &str, label: &str, kind, state: State| TaskItem {
        id: id.into(),
        label: label.into(),
        args: "-p proj-a".into(),
        kind,
        state,
        why: None,
        progress: None,
        secs: 72,
        ended_ago: state.ended().then_some(40),
        session: Some("s0".into()),
        card: None,
        host: None,
        slot: None,
        moe: false,
        log: None,
        result: None,
        errors: vec![],
    };
    let going = |phase: &str, total| Progress {
        phase: phase.into(),
        item: None,
        done: Some(1_116),
        total,
    };
    let mine = vec![
        TaskItem {
            progress: Some(going("Testing", Some(2_232))),
            ..one("r1", "nextest", Kind::Test, State::Running)
        },
        TaskItem {
            progress: Some(going("Clippy", None)),
            ..one("r2", "clippy", Kind::Lint, State::Running)
        },
        TaskItem {
            why: Some(Why::Behind {
                queue: "test".into(),
                place: 2,
                head: Some("PRB-31".into()),
                head_card: Some(31),
            }),
            ..one("r3", "nextest", Kind::Test, State::Queued)
        },
        TaskItem {
            result: Some("2212 passed, 20 skipped".into()),
            ..one("r4", "nextest", Kind::Test, State::Done)
        },
        TaskItem {
            errors: [
                "error[E0308]: mismatched types",
                " --> src/loja.rs:12:5",
                "e3",
                "e4",
                "e5",
            ]
            .map(String::from)
            .into(),
            ..one("r5", "clippy", Kind::Lint, State::Failed)
        },
    ];
    SessionTasks {
        mine,
        queues: vec![QueueSum {
            kind: Kind::Test,
            running: 1,
            cap: 3,
            waiting: 2,
            last: None,
        }],
        heavy: (2, 5, 1),
        ..SessionTasks::default()
    }
}

pub(super) fn file(name: &str, size: u64) -> FileRef {
    FileRef {
        path: format!("/exemplo/proj-a/{name}"),
        name: name.into(),
        size,
        kind: FileKind::File,
        unreachable: false,
    }
}

fn permission(questions: Vec<moe_core::Question>, answer: Option<&str>) -> Item {
    Item::Permission(Permission {
        rpc_id: RpcId::Num(1),
        title: "cargo test".into(),
        command: Some("cargo test".into()),
        tool: None,
        target: None,
        session_always: false,
        options: vec![],
        answer: answer.map(Into::into),
        questions,
        picked: vec![],
        page: 0,
        other: vec![],
        skipped: vec![],
        cursor: 0,
        council: None,
    })
}

/// What the box of a conversation offers.
pub(super) fn composer(asleep: bool) -> Composer {
    let model = |id: &str, name: &str, efforts: &[&str]| ModelOpt {
        id: id.into(),
        name: name.into(),
        efforts: efforts.iter().map(|e| (*e).into()).collect(),
    };
    let engine = |agent: &str, name: &str, models| Engine {
        agent: agent.into(),
        name: name.into(),
        models,
        accounts: vec![],
    };
    let some = &["low", "medium", "high"];
    Composer {
        agent: "claude".into(),
        account: None,
        model: Some("grande".into()),
        effort: Some("high".into()),
        perm_mode: "default".into(),
        perm_modes: moe_core::permrules::MODES.map(Into::into).into(),
        unstarted: false,
        engines: vec![
            engine(
                "claude",
                "Claude Code",
                vec![
                    model("grande", "Modelo grande", some),
                    model("leve", "Modelo leve", &[]),
                ],
            ),
            engine("codex", "Codex", vec![model("outro", "Outro", some)]),
        ],
        commands: with_builtin(
            own(|key| moe_i18n::I18n::new(moe_i18n::Lang::PtBr).t(key)),
            &[Cmd {
                name: "revisar".into(),
                description: "Lê as mudanças e aponta o que falta".into(),
                hint: "[arquivo]".into(),
            }],
        ),
        suggestion: None,
        // Far away, so that it does not wake while a test looks.
        asleep_until: asleep.then_some(4_000_000_000),
        queued: vec![],
        watches: vec![],
        branch: Some("main".into()),
        context: Some(serde_json::from_str(CONTEXT).unwrap()),
        script: Some(false),
    }
}

/// What the panel of the ring shows, as the Host sends it.
const CONTEXT: &str = r#"{
    "used": 50000, "size": 200000,
    "parts": [
        {"name": "System prompt", "tokens": 5000, "kind": "used"},
        {"name": "MCP tools", "tokens": 9000, "kind": "used"},
        {"name": "Messages", "tokens": 36000, "kind": "used"},
        {"name": "MCP tools (deferred)", "tokens": 12000, "kind": "deferred"},
        {"name": "Free space", "tokens": 150000, "kind": "free"}
    ],
    "idle": {"below_threshold": {"min_tokens": 100000}},
    "limits": [{"window": "5h", "share": 0.42}, {"window": "7d", "share": 0.85}],
    "cost": [1.25, "USD"], "tokens": 320000, "turns": 12, "secs": 754
}"#;

/// The agent asks to run a command.
pub fn wants_to_run() -> Item {
    let Item::Permission(asked) = permission(vec![], None) else {
        unreachable!()
    };
    let option = |id: &str, name: &str, kind: &str| moe_core::PermOption {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
    };
    Item::Permission(Permission {
        tool: Some("Bash".into()),
        target: Some("cargo test".into()),
        options: vec![
            option("sim", "Permitir uma vez", "allow_once"),
            option("nao", "Recusar", "reject_once"),
        ],
        ..asked
    })
}

/// The agent asks one question of one answer and another of several.
pub fn asks_a_form() -> Item {
    let one = |words: &str, multi, options: [(&str, &str); 2]| moe_core::Question {
        header: String::new(),
        question: words.into(),
        multi,
        options: options.map(|(l, a)| (l.into(), a.into())).into(),
        previews: vec![],
    };
    let Item::Permission(mut asked) = permission(
        vec![
            one(
                "Qual cor a loja usa?",
                false,
                [("Azul", "A de hoje"), ("Verde", "A da marca nova")],
            ),
            one("Onde ela aparece?", true, [("Topo", ""), ("Rodapé", "")]),
        ],
        None,
    ) else {
        unreachable!()
    };
    asked.options = vec![moe_core::PermOption {
        id: "nao".into(),
        name: "Recusar".into(),
        kind: "reject_once".into(),
    }];
    Item::Permission(asked)
}

/// Everything that is neither a step nor a card.
pub(super) fn things() -> Vec<Item> {
    let step = |content: &str, status| Step {
        content: content.into(),
        status,
    };
    let question = moe_core::Question {
        header: "Cor".into(),
        question: "Qual cor?".into(),
        multi: false,
        options: vec![("Azul".into(), String::new())],
        previews: vec![],
    };
    vec![
        Item::Chapter {
            title: "Primeira parte".into(),
        },
        system("orchestrator", "Siga o plano do card.\n\nCom calma."),
        Item::User {
            text: "Uma linha do pedido.\n".repeat(20),
            images: vec![
                picture(),
                design(Some("Botão"), "120 × 40"),
                design(None, ""),
            ],
            files: vec![file("dados.csv", 2_048)],
            at: 1_700_000_000,
            system: None,
        },
        Item::Thought {
            text: "Pensei no caminho.\nE em outro.".into(),
            at: 0,
            ms: 65_000,
        },
        Item::Plan(vec![
            step("Ler", StepStatus::Done),
            step("Mudar", StepStatus::Running),
            step("Conferir tudo", StepStatus::Pending),
        ]),
        said(&format!(
            "Veja:\n\n```svg\n{DRAWING}\n```\n\n```chart\n{}\n```\n\n```chart\n{}\n```\n\n```chart\n{}\n```\n\n```mermaid\ngraph TD; a-->b\n```\n\nFim.",
            r#"{"type":"bar","title":"Vendas","data":[{"label":"a","value":3},{"label":"b","value":5}]}"#,
            r#"{"type":"area","title":"Visitas","data":[{"label":"seg","value":3},{"label":"ter","value":9},{"label":"qua","value":5}]}"#,
            r#"{"type":"pie","title":"Origem","data":[{"label":"busca","value":60},{"label":"rede","value":30},{"label":"outros","value":10}]}"#
        )),
        permission(vec![], Some("Permitir")),
        permission(vec![question.clone()], Some("Azul")),
        permission(vec![question], None),
        Item::Orchestrator {
            decision: Decision::Continue(Next::Verify),
            sent: true,
        },
        Item::Orchestrator {
            decision: Decision::Continue(Next::Resume),
            sent: false,
        },
        Item::Artifact {
            id: "painel".into(),
            version: 2,
            plan: None,
        },
        Item::Files {
            caption: "As telas".into(),
            files: vec![
                file("tela.svg", 900),
                file("sumiu.png", 900),
                file("nota.pdf", 9_000),
            ],
        },
        Item::BotReply {
            bot: "b".into(),
            name: "Revisor".into(),
            avatar: None,
            text: "Está **certo**.".into(),
            at: 0,
            tools: 0,
            post: None,
        },
        Item::Migrated {
            from: "claude".into(),
            to: "codex".into(),
            left: None,
        },
        Item::Compact {
            done: true,
            from: 150_000,
            to: Some(20_000),
            idle: false,
            summary: None,
            leaving: None,
        },
        Item::Error {
            text: "You've hit your limit · resets 9pm".into(),
        },
        Item::Error {
            text: "the agent exited".into(),
        },
        Item::Unknown,
        Item::Compact {
            done: false,
            from: 0,
            to: None,
            idle: false,
            summary: None,
            leaving: Some("Codex".into()),
        },
    ]
}

/// Two steps together, the last of them still running.
pub(super) fn working() -> Vec<Item> {
    vec![
        asked("Rode os testes"),
        command("w0", "ls", "Cargo.toml", ToolStatus::Done),
        command("w1", "cargo test --all", "", ToolStatus::Running),
    ]
}

/// The agent was just asked, and a thought before that is closed.
pub(super) fn thinking() -> Vec<Item> {
    vec![
        asked("Oi"),
        Item::Thought {
            text: "Uma saudação.".into(),
            at: 0,
            ms: 4_000,
        },
        said("Olá!"),
        asked("Arrume a loja"),
    ]
}

/// The same, after its first steps: the agent says what a command is for, which names the thought before it and what goes on after it (card
/// MOE-1429).
pub(super) fn thinking_after_steps() -> Vec<Item> {
    let steps = vec![
        Item::Thought {
            text: "A vitrine vem primeiro.".into(),
            at: 0,
            ms: 3_000,
        },
        Item::Tool(Tool {
            command: Some("ls -la vitrine && cat vitrine/ordem.txt".into()),
            output: "mesa.png".into(),
            ..tool("t0", "execute", "Ver o que há na vitrine", ToolStatus::Done)
        }),
        command("t1", "wc -l vitrine/ordem.txt", "3", ToolStatus::Done),
    ];
    [thinking(), steps].concat()
}

/// Two messages wait for the agent: one it will read in this turn, and one with a picture and no hurry.
pub(super) fn queue() -> Vec<QueuedMessage> {
    let one = |id: u64, text: &str, steering| QueuedMessage {
        id,
        text: text.into(),
        images: 0,
        files: 0,
        system: None,
        steering,
        changing: false,
        pictures: Vec::new(),
    };
    vec![
        one(7, "Use a cor nova.", true),
        QueuedMessage {
            images: 1,
            pictures: vec![picture()],
            files: 2,
            ..one(8, "Depois confira a vitrine.", false)
        },
        // What Moe wrote itself is not shown.
        QueuedMessage {
            system: Some("note".into()),
            ..one(9, "[moe] nota interna", false)
        },
    ]
}

/// A chat with the companion and a project: who goes on, who answers whom, and who failed.
pub(super) fn group() -> Vec<Item> {
    let asked = |text: &str, at| Item::User {
        text: text.into(),
        images: vec![],
        files: vec![],
        at,
        system: None,
    };
    let replied = |bot: &str, name: &str, text: &str, at, tools| Item::BotReply {
        bot: bot.into(),
        name: name.into(),
        avatar: None,
        text: text.into(),
        at,
        tools,
        post: None,
    };
    let start = 1_700_000_000;
    vec![
        asked("Alguém mexeu na vitrine?", start),
        asked("Ela abriu diferente hoje.", start + 60),
        replied("fujoshi", "Fujoshi", "Eu **não** fui.", start + 90, 0),
        replied(
            "project:/exemplo/proj-a",
            "proj-a",
            "Fui eu: troquei a cor do botão.",
            start + 120,
            3,
        ),
        asked(
            "> ↪ proj-a: Fui eu: troquei a cor do botão.\nPode manter.",
            start + 900,
        ),
        Item::Error {
            text: "Não há projeto chamado \"proj-z\" aqui.".into(),
        },
        replied("ana", "Ana", "Gostei também.", start + 960, 0),
    ]
}

/// The Hub: what the person wrote, what a project posted with its buttons, an answered post and, with `waits`, what calls for them.
pub(super) fn hub(waits: bool) -> Vec<Item> {
    let start = 1_700_000_000;
    let asked = |text: &str, at| Item::User {
        text: text.into(),
        images: vec![],
        files: vec![],
        at,
        system: None,
    };
    let posted = |project: &str, text: &str, at, post: Option<Post>| Item::BotReply {
        bot: format!("project:/exemplo/{project}"),
        name: project.into(),
        avatar: None,
        text: text.into(),
        at,
        tools: 0,
        post: post.map(Box::new),
    };
    let card = |id: i64| {
        Some(PostCard {
            id,
            code: format!("EXA-{id}"),
        })
    };
    let options = |all: &[&str]| all.iter().map(|o| o.to_string()).collect::<Vec<_>>();
    let mut out = vec![
        asked("@proj-a como está a vitrine?", start),
        posted(
            "proj-a",
            "No ar. A cor nova passou nos testes, falta você olhar no celular.",
            start + 90,
            None,
        ),
        posted(
            "proj-b",
            "O relatório que você pediu está pronto. Mando para o time hoje?",
            start + 600,
            Some(Post {
                card: card(12),
                options: options(&["Mandar agora", "Esperar amanhã"]),
                ..Post::default()
            }),
        ),
        posted(
            "proj-a",
            "Posso trocar o fornecedor de frete?",
            start + 1200,
            Some(Post {
                card: None,
                options: options(&["Pode", "Não"]),
                done: Some("Pode".into()),
                ..Post::default()
            }),
        ),
    ];
    if waits {
        out.extend([
            posted(
                "proj-c",
                "Apagar os pedidos antigos\n\nNão dá para desfazer: preciso do seu sim.",
                start + 2000,
                Some(Post {
                    card: card(31),
                    options: options(&["Li as consequências, pode seguir"]),
                    wait: Some(Wait::Card),
                    ..Post::default()
                }),
            ),
            posted(
                "proj-d",
                "Rodar um comando\n```\ncargo test\n```",
                start + 2060,
                Some(Post {
                    card: None,
                    options: options(&["Permitir uma vez", "Recusar"]),
                    wait: Some(Wait::Ask {
                        session: "s1".into(),
                        index: 0,
                    }),
                    ..Post::default()
                }),
            ),
        ]);
    }
    out
}

/// Two projects talking in the Hub: a run long enough to fold.
pub(super) fn hub_talk() -> Vec<Item> {
    let said = |from: &str, to: &str, text: &str, at| Item::BotReply {
        bot: format!("project:/exemplo/{from}"),
        name: from.into(),
        avatar: None,
        text: text.into(),
        at,
        tools: 0,
        post: Some(Box::new(Post {
            to: Some(to.into()),
            ..Post::default()
        })),
    };
    let at = 1_700_000_000;
    let mut out = hub(false);
    out.extend([
        said(
            "proj-a",
            "proj-b",
            "A API de frete já responde com o prazo?",
            at + 3000,
        ),
        said(
            "proj-b",
            "proj-a",
            "> ↪ proj-a: A API de frete já responde com o prazo?\nAinda não, falta a região Norte.",
            at + 3060,
        ),
        said(
            "proj-a",
            "proj-b",
            "Pode mandar só o Sudeste hoje?",
            at + 3120,
        ),
        said("proj-b", "proj-a", "Mando.", at + 3180),
        said(
            "proj-a",
            "proj-b",
            "Obrigado, vou ligar na vitrine.",
            at + 3240,
        ),
        said("proj-b", "proj-a", "Está no ar.", at + 3300),
        said(
            "proj-a",
            "proj-b",
            "> ↪ proj-b: **O menu** recolhido `NavLink`, é bug ou é de prop…\nÉ bug nosso. Corrijo?",
            at + 3360,
        ),
        Item::User {
            text: "sim, pode corrigir".into(),
            images: vec![],
            files: vec![],
            at: at + 3420,
            system: None,
        },
        Item::BotReply {
            bot: moe_core::group_chat::FUJOSHI.into(),
            name: moe_core::group_chat::FUJOSHI_NAME.into(),
            avatar: None,
            text: "Passo seu ok adiante.\n\n@proj-a pode corrigir o menu, do jeito que você propôs. Avise o @proj-b, e o **@Ana** olha depois.".into(),
            at: at + 3480,
            tools: 0,
            post: None,
        },
    ]);
    out
}
