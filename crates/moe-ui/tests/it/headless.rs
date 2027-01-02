//! The real program without a window: every state is drawn, and the numbers of `docs/research/rune-stage-0.md`.

use std::path::Path;
use std::process::Command;

use moe_kit::check::broken;
use moe_kit::{WINDOW, WINDOW_MIN};
use moe_ui::app::app;
use moe_ui::fixture::{Scenario, state};
use moe_ui::parts::part;
use rune::Env;

const PROGRAM: &str = env!("CARGO_BIN_EXE_moe-ui-fixture");

fn out(name: &str) -> String {
    Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(name)
        .display()
        .to_string()
}

/// Runs the program with Rune's headless flags and returns what it said.
fn run(args: &[&str]) -> String {
    said(Command::new(PROGRAM).args(args))
}

fn said(program: &mut Command) -> String {
    let done = program.output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(
        done.status.success(),
        "{program:?}: {}: {said}",
        done.status
    );
    said
}

const FRAME: f64 = 1.0 / 30.0;

/// The screens of the group chat, of a new app and of the panes beside a conversation, which are checked in every size and theme.
const EVERY_WAY: &[&str] = &[
    "group",
    "group-turned",
    "group-waits",
    "group-failed",
    "group-alone",
    "hub-empty",
    "hub",
    "hub-waits",
    "hub-old",
    "hub-talk",
    "group-offline",
    "bot",
    "bot-waits",
    "bot-failed",
    "bot-empty",
    "bot-offline",
    "new-menu-remote",
    "more-account",
    "long-names",
    "one-project",
    "columns",
    "columns-two",
    "columns-terminal",
    "columns-narrow",
    "columns-plan",
    "tabs",
    "tasks-full",
    "progress",
    "antigravity",
    "antigravity-asks",
    "moe-style",
    "moe-style-ended",
    "moe-style-failed",
    "moe-style-lost",
    "moe-style-asks",
    "moe-style-steps",
    "moe-style-cards",
    "moe-style-typed",
    "idea",
    "idea-plan",
    "idea-waits",
    "idea-failed",
    "idea-again-failed",
    "idea-offline",
    "idea-making",
    "idea-refused",
    "setup",
    "setup-waits",
    "setup-failed",
    "setup-offline",
    "panels",
    "panels-apart",
    "panels-menu",
    "terminal",
    "changes-open",
    "changes-long",
    "changes-blast",
    "changes-impact",
    "changes-base",
    "tasks",
    "tasks-ask",
    "tasks-file",
    "activity",
    "terminal-close",
    "terminal-wait",
    "terminal-failed",
    "terminal-empty",
    "terminal-offline",
    "terminal-never",
    "changes-wait",
    "changes-failed",
    "changes-empty",
    "changes-offline",
    "changes-never",
    "tasks-wait",
    "tasks-failed",
    "tasks-empty",
    "tasks-offline",
    "tasks-never",
    "activity-wait",
    "activity-failed",
    "activity-empty",
    "activity-offline",
    "activity-never",
    "run-output",
    "artifact-page",
    "artifact-text",
    "plan-review",
    "plan-approved",
    "artifact-drawing",
    "artifact-chart",
    "artifact-bad-chart",
    "artifact-diff",
    "artifact-switch",
    "side",
    "manager",
    "manager-asks",
    "design",
    "design-large",
    "design-wide",
    "views",
    "view-live",
    "view-share",
    "view-share-out",
    "view-size",
    "view-shared",
    "view-shared-link",
    "view-shared-turns",
    "view-needs",
    "view-design",
    "design-drawn",
    "view-own",
    "view-served",
    "project-views",
    "view-saved",
    "view-new",
    "results",
    "plugin",
    "plugin-menu",
    "machines-free",
    "machines-full",
    "machines-full-open",
    "machines-unused-limit",
    "machines-project-full",
    "machines-move",
    "machines-offline",
    "settings-empty-devices",
    "board-held",
    "board-drafts",
    "card-draft",
    "card-draft-later",
    "card-draft-approved",
    "board",
    "board-columns",
];

/// What a phone and a tablet upright have to show whole (MOE-1278).
const PHONE: &[&str] = &[
    "move-ask",
    "move-names",
    "move-waits",
    "move-account",
    "move-no-engine",
    "move-refused",
    "move-gone",
    "move-goes",
    "move-went",
    "move-left",
    "move-closed",
    "move-came",
    "move-lacks",
    "overview",
    "overview-line",
    "overview-line-lost",
    "overview-many",
    "columns",
    "tabs",
    "moe-style",
    "moe-style-ended",
    "moe-style-failed",
    "moe-style-lost",
    "moe-style-asks",
    "moe-style-steps",
    "moe-style-cards",
    "moe-style-typed",
    "computers",
    "computers-fell",
    "computers-settings",
    "ready",
    "list",
    "project",
    "board",
    "card",
    "conversation",
    "view",
    "question",
    "permission",
    "inbox",
    "docs",
    "issue-talk",
    "issue-code",
    "issue-review",
    "issue-ready",
    "issue-landed",
    "issue-no-code",
    "issue-reviewing",
    "issue-refused",
    "issue-disagreement",
    "issue-line",
    "settings-general",
    "settings-inside",
];

/// The rules of every screen (`moe_kit::check`), in both themes; the smallest window is where things are cut and pushed out.
fn keeps_the_rules(scene: &str, secs: f64) {
    let mut ways = vec![(WINDOW, false), (WINDOW_MIN, true)];
    if EVERY_WAY.contains(&scene) {
        ways.extend([(WINDOW, true), (WINDOW_MIN, false)]);
    }
    if PHONE.contains(&scene) {
        ways.extend([((390.0, 844.0), true), ((744.0, 1024.0), false)]);
    }
    if scene.starts_with("columns") || scene == "tabs" || scene.starts_with("overview") {
        ways.extend([((2560.0, 1080.0), true), ((1280.0, 800.0), false)]);
    }
    for (size, dark) in ways {
        let scenes = app(state(Scenario::Ready)).spec.scenes;
        let mut state = state(Scenario::Ready);
        scenes.iter().find(|s| s.0 == scene).unwrap().1(&mut state);
        let mut rt = app(state).headless_runtime(size, Env::new(dark, 1.0));
        for _ in 0..(secs / FRAME) as usize {
            rt.frame(FRAME);
        }
        let found = broken(&rt, part);
        assert!(
            found.is_empty(),
            "in {scene}, {size:?}, dark: {dark}: {found:#?}"
        );
    }
}

/// The screens in five parts, each a test: they run at once, and what changed can be drawn alone.
fn part_of(scene: &str) -> &'static str {
    let starts = |all: &[&str]| all.iter().any(|w| scene.starts_with(w));
    if starts(&[
        "board",
        "inbox",
        "docs",
        "source",
        "sheet",
        "migrate",
        "one-project",
    ]) {
        "board"
    } else if starts(&["settings", "machines"]) {
        "settings"
    } else if starts(&[
        "columns", "tabs", "panel", "terminal", "changes", "tasks", "activity", "design", "side",
        "manager", "plugin", "artifact",
    ]) {
        "beside"
    } else if starts(&[
        "conversation",
        "moe-style",
        "view",
        "steps",
        "cards",
        "things",
        "working",
        "thinking",
        "queue",
        "move-",
        "group",
        "bot",
        "permission",
        "question",
        "attached",
        "reply",
        "mentions",
        "map",
        "step-",
        "older",
        "plan",
        "detail",
        "picture",
        "rewind",
        "find",
        "context",
        "commands",
        "idea",
        "setup",
    ]) {
        "talk"
    } else {
        "rest"
    }
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn every_state_is_drawn_board() {
    every_state_is_drawn("board");
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn every_state_is_drawn_settings() {
    every_state_is_drawn("settings");
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn every_state_is_drawn_beside() {
    every_state_is_drawn("beside");
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn every_state_is_drawn_rest() {
    every_state_is_drawn("rest");
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn every_state_is_drawn_talk() {
    every_state_is_drawn("talk");
}

fn every_state_is_drawn(of: &str) {
    // What has to be there, with " + " between the parts: the words that only this scene shows are looked at nowhere else.
    let states = [
        ("ready", "3", "session-s0"),
        (
            "computers",
            "3",
            "machine-2 + Oficina + Sem ligação agora + m1-session-d-1-s0",
        ),
        (
            "computers-fell",
            "3",
            "machine-1 + Notebook + Sem ligação agora + m1-session-d-1-s0",
        ),
        ("computers-settings", "3", "set-of-1 + Notebook"),
        ("conversation", "3", "item-4999"),
        ("view", "3", "Compra com cupom + picture-open-view-1-0"),
        ("card", "3", "card-state + Comentários e atividade"),
        ("no-answer", "1", "sessions-loading"),
        ("no-answer", "11", "sessions-waiting"),
        ("failed", "3", "sessions-failed"),
        ("conversation-no-answer", "1", "conversation-loading"),
        ("conversation-no-answer", "11", "conversation-waiting"),
        ("conversation-failed", "3", "conversation-failed"),
        ("reduced", "3", "item-4999"),
        ("empty", "3", "sessions-empty"),
        ("conversation-empty", "3", "conversation-empty"),
        ("offline", "3", "connection-trouble"),
        ("lost-link", "3", "connection-trouble"),
        ("search", "3", "commands-option-session-open"),
        ("search-found", "3", "commands-option-session:s9"),
        ("search-none", "3", "Nada com essas palavras"),
        ("many", "3", "session-s0"),
        ("columns", "3", "column-s0 + column-s2 + precisa de você"),
        (
            "columns-two",
            "3",
            "column-s0 + column-s2 + Executar este comando?",
        ),
        ("columns-terminal", "3", "column-s0 + term-tab-"),
        (
            "columns-plan",
            "3",
            "column-s0 + column-s1 + Nada começa antes do seu sim.",
        ),
        ("tabs", "3", "column-s1 + board-page + code-tab-src/loja.rs"),
        ("columns-narrow", "3", "column-s9 + tabs-waiting + tab-add"),
        (
            "tab-new",
            "3",
            "tab-query + tab-page-board + commands-option-project:/exemplo/proj-b",
        ),
        ("projects-failed", "3", "projects-failed"),
        ("hidden", "3", "sidebar-toggle"),
        ("summary", "3", "3 arquivos mudados"),
        ("search-talks", "3", "arquivada · trecho com guarda-chuva"),
        ("search-waits", "1", "Buscando nas conversas"),
        (
            "search-failed",
            "3",
            "A busca nas conversas falhou + falha de exemplo",
        ),
        ("slow", "11", "O Moe ainda não confirmou + Mover o projeto."),
        (
            "refused",
            "3",
            "O projeto não foi movido + Esse projeto saiu da lista.",
        ),
        ("moved", "3", "Projeto movido"),
        ("help", "3", "help-search"),
        ("more", "3", "more-reload + Convidado + more-account-join"),
        (
            "more-account",
            "3",
            "Olá, Ana! + Ana Clara Moreira + more-account-page + more-account-leave",
        ),
        ("long-names", "3", "Maria Eduarda"),
        ("one-project", "3", "go-board + team"),
        ("tasks-full", "3", "composer-tasks"),
        ("progress", "3", "Baixando o modelo"),
        ("antigravity", "3", "talk-column"),
        ("antigravity-asks", "3", "talk-column"),
        // What is at the end, where the conversation opens.
        (
            "moe-style",
            "3",
            "Compiling peca-14 + Aguardando o resultado",
        ),
        ("moe-style-ended", "3", "14 linhas + 3 linhas + Sem saída"),
        ("moe-style-failed", "3", "Falha ao ler"),
        ("moe-style-lost", "3", "Sem resposta"),
        ("moe-style-asks", "3", "Permitir uma vez"),
        ("moe-style-steps", "3", "cargo test --all"),
        ("moe-style-cards", "3", "2º + Esperando exemplo/proj-a#7"),
        (
            "moe-style-typed",
            "3",
            "No terminal + servidor pronto em 212 ms",
        ),
        ("new-menu", "3", "new-chat"),
        ("session-menu", "3", "talk-rename"),
        ("session-menu-remote", "3", "Só dá para fazer no computador"),
        ("row-menu", "3", "talk-archive"),
        ("open-in", "3", "open-in-zed"),
        ("delete", "3", "Não dá para desfazer"),
        ("delete-many", "3", "Apagar 2 sessões?"),
        (
            "replace",
            "3",
            "Trocar o orquestrador? + vai para as arquivadas",
        ),
        (
            "stops",
            "3",
            "Parar o que está em segundo plano? + • Servidor de testes na porta 4000 + stops-yes",
        ),
        ("selection", "3", "2 selecionados"),
        ("renaming", "3", "rename"),
        ("archived", "3", "Arquivada"),
        // Each kind of item, closed and open (their parts are in the tree only when they are on screen).
        ("steps", "3", "tool-16"),
        ("steps-open", "3", "output-14"),
        ("scripts", "3", "tool-13 + input-13 + output-13"),
        ("cards", "3", "2º + Esperando exemplo/proj-a#7"),
        ("finding", "3", "1 / 2"),
        ("find-failed", "3", "A busca falhou + falha de exemplo"),
        ("rewind", "3", "rewind-both + O Moe guarda antes uma cópia"),
        ("rewind-chat", "3", "rewind-chat + Não há checkpoint"),
        (
            "rewind-old-host",
            "3",
            "rewind-both + O Moe guarda antes uma cópia",
        ),
        ("things-old-host", "3", "item-18"),
        ("working", "3", "cargo test --all + 1h01m"),
        (
            "broken",
            "3",
            "Erro de conexão + the agent exited + message-retry-4",
        ),
        ("pictures-wait", "3", "Carregando imagem… + Imagem 3"),
        (
            "artifacts",
            "3",
            "Um painel da loja + HTML · v2 + Documento · v1 + Gráfico · v3 + Mermaid · v1",
        ),
        ("artifact-page", "3", "artifact-open-1 + Três vendas hoje"),
        ("artifact-text", "3", "copy-artifact + Primeiro as"),
        (
            "plan-review",
            "3",
            "artifact-start + artifact-no + Dá para voltar atrás + Issue #40 · Espera por você · v2 + Issue #40 · Mudou · v1 + Pode começar #40",
        ),
        ("plan-approved", "3", "Você aprovou às + pode ir"),
        ("artifact-drawing", "3", "artifact-open-3 + Diagrama · v1"),
        ("artifact-chart", "3", "Vendas do mês + \"artifact-chart\""),
        ("artifact-bad-chart", "3", "Não deu pra ler o JSON"),
        ("artifact-diff", "3", "+cor: verde; + -cor: azul;"),
        ("run-output", "3", "task-log-r1 + aqui está só o fim"),
        ("side", "3", "side-send"),
        ("manager", "3", "use-measure"),
        ("manager-asks", "3", "doubt-yes"),
        (
            "design",
            "3",
            "design-frame-11 + design-preview + design-install + design-open-design/loja.figcraft",
        ),
        (
            "design-large",
            "3",
            "frame-stage + Vou tentar. + comment-reply",
        ),
        ("design-wide", "3", "frame-stage + frame-send"),
        ("views", "3", "view-1 + view-3 + o agente está usando"),
        (
            "view-live",
            "3",
            "view-screen + view-give + view-address + bar-name + Pedidos do dia",
        ),
        ("view-share", "3", "Compartilhar esta View + share-yes"),
        ("view-share-out", "3", "share-join"),
        (
            "view-size",
            "3",
            "view-size-free + view-ratio-16-9 + view-high-1080",
        ),
        (
            "view-shared",
            "3",
            "view-share + view-point-1 + view-point-2",
        ),
        (
            "view-shared-turns",
            "3",
            "Com a vez: Bia + Na fila: Caio + share-next + share-back + share-mode-each",
        ),
        (
            "view-shared-link",
            "3",
            "moe.example.com/v/ + Bia + Caio + share-copy + share-end",
        ),
        (
            "view-needs",
            "3",
            "view-needs + set-browser-engine-get + 141",
        ),
        (
            "view-design",
            "3",
            "view-screen + view-live-7 + design-save-design/loja.figcraft + bar-name + loja (Design)",
        ),
        (
            "design-drawn",
            "3",
            "design-live + view-screen + design-whole + design-save-design/loja.figcraft + Yara desenha · loja.figcraft",
        ),
        (
            "view-served",
            "3",
            "vitest abriu uma página + open-view- + Baixar",
        ),
        (
            "project-views",
            "3",
            "part-views + view-new-in + view-live-1 + view-new + Loja: vitrine",
        ),
        (
            "view-new",
            "3",
            "bar-name + Nova aba + view-new-page + view-new-address + web-port-5173 + design-open-design/loja.figcraft",
        ),
        (
            "results",
            "3",
            "results-list + view-saved-1 + Entrar com a senha errada",
        ),
        (
            "view-saved",
            "3",
            "bar-name + view-saved-page + Falhou no passo 29 de 29 + picture-open-view-step + result-why + loja.spec.ts:41",
        ),
        ("plugin", "3", "Uma venda falhou + plugin-notice-0"),
        ("plugin-menu", "3", "plugin-does-0 + agent-band-0"),
        (
            "view-own",
            "3",
            "web-back + web-address-box + web-outside + view-close + exemplo.com/pedidos",
        ),
        ("artifact-switch", "3", "artifact-switch-0"),
        (
            "move-ask",
            "3",
            "Mover conversa para… + move-to-1 + move-to-2 + Sem ligação agora + 3 itens ficam aqui + move-to-go",
        ),
        (
            "move-names",
            "3",
            "5000 itens ficam aqui + fotos/vitrine-0001.png",
        ),
        (
            "move-waits",
            "3",
            "Ainda não dá para mover + Um terminal está aberto + Faltam 4 coisas para liberar.",
        ),
        (
            "move-account",
            "3",
            "Em Notebook a conta é outra + move-to-words + move-to-whole + Não mover",
        ),
        (
            "move-no-engine",
            "3",
            "Notebook não tem o Claude Code + Mover com resumo",
        ),
        (
            "move-refused",
            "3",
            "move-to-refused + Termine a junção que ficou no meio",
        ),
        (
            "move-gone",
            "3",
            "Notebook está sem ligação agora. + move-to-go + Cancelar",
        ),
        ("move-no-project", "3", "move-to-failed + Abra o projeto"),
        (
            "move-goes",
            "3",
            "Levando para Notebook + 42% + move-stop + composer-locked + mudando",
        ),
        ("move-went", "3", "Continua em Notebook + move-open"),
        (
            "move-away",
            "3",
            "A mudança parou no meio + move-finish + move-back + parada",
        ),
        (
            "move-left",
            "3",
            "Ninguém está levando a conversa agora. + move-back",
        ),
        (
            "move-closed",
            "3",
            "Não dá mais para trazer de volta + move-finish",
        ),
        (
            "move-came",
            "3",
            "A conversa chegou + composer-locked + chegou",
        ),
        (
            "move-lacks",
            "3",
            "Este computador não tem o Claude Code. + composer-lacks-choose",
        ),
        ("move-menu", "3", "session-s1"),
        ("plan", "3", "Primeira parte + Medir de novo"),
        ("detail-menu", "3", "detail-verbose + detail-scripts"),
        ("picture", "3", "picture-copy + tela.svg"),
        ("cards-open", "3", "run-8"),
        ("things", "3", "item-18"),
        ("things-open", "3", "Guardando tudo o que importa"),
        ("thinking", "3", "thinking"),
        ("thinking-long", "3", "\"thinking\" + 1h01m"),
        ("starting", "3", "Iniciando Claude Code… + 1h01m"),
        ("queue", "3", "Entra depois deste passo"),
        (
            "group",
            "3",
            "usou 3 ferramentas + who-2 + proj-a está digitando",
        ),
        ("group-turned", "3", "usou 3 ferramentas"),
        ("group-waits", "1", "members-loading"),
        ("group-waits", "11", "members-waiting"),
        ("group-failed", "3", "members-failed + falha de exemplo"),
        ("group-alone", "3", "members-alone"),
        ("group-offline", "3", "connection-trouble + members-loading"),
        ("bot", "3", "bot-send + @Revisora"),
        ("bot-waits", "1", "bots-loading"),
        ("bot-waits", "11", "bots-waiting"),
        ("bot-failed", "3", "bots-failed + falha de exemplo"),
        ("bot-empty", "3", "Nenhum bot."),
        ("bot-offline", "3", "Sem conexão"),
        (
            "new-menu-remote",
            "3",
            "Só dá para fazer no computador + new-idea",
        ),
        ("idea", "3", "idea-plan + Ou comece de um exemplo"),
        ("idea-plan", "3", "jogo-de-ia + idea-go"),
        ("idea-waits", "1", "plan-loading"),
        ("idea-waits", "11", "plan-waiting"),
        ("idea-failed", "3", "plan-failed + falha de exemplo"),
        ("idea-again-failed", "3", "plan-failed + idea-go"),
        ("idea-offline", "3", "jogo-de-ia + Sem conexão"),
        ("idea-making", "3", "create-working"),
        ("idea-refused", "3", "O projeto não foi criado"),
        ("setup", "3", "setup-run-2 + setup-copy-2 + setup-ok-3"),
        ("setup-waits", "1", "setup-loading"),
        ("setup-waits", "11", "setup-waiting"),
        ("setup-failed", "3", "setup-failed + falha de exemplo"),
        ("setup-offline", "3", "setup-loading + Sem conexão"),
        ("permission", "3", "Permitir uma vez"),
        ("question", "3", "Qual cor a loja usa?"),
        ("model-menu", "3", "Modelo leve"),
        ("mode-menu", "3", "Planejamento"),
        ("machine-menu", "3", "machine-owner + machine-set"),
        (
            "machine-menu-two",
            "3",
            "Dona da sessão + machine-owner + Tarefas e compilação + tasks-on-1",
        ),
        (
            "context",
            "3",
            "Ferramentas MCP + Limites de uso + 85% + 12 turnos",
        ),
        ("asleep", "3", "Acordar agora"),
        ("commands", "3", "/remember + Lê as mudanças"),
        (
            "attached",
            "3",
            "notas.md + Tirar planilha.csv + Lendo… + detach-0",
        ),
        ("reply", "3", "Respondendo a + reply-cancel"),
        ("mentions", "3", "@src/main.rs + @docs/manual.md"),
        ("mentions-failed", "3", "A busca falhou: falha de exemplo"),
        ("mentions-group", "3", "@Fujoshi + Companhia do chat"),
        ("map", "3", "struct Pedido + map-insert"),
        ("step-whole", "3", "whole-part-11-1"),
        ("older", "3", "conversation-older"),
        ("older-failed", "3", "older-failed"),
        (
            "twins",
            "3",
            "project-/exemplo/proj-a + m1-session-d-1-s0 + Notebook",
        ),
        ("twins-there", "3", "m1-project-/exemplo/proj-a"),
        ("twins-where", "3", "runs-on-0 + runs-on-1"),
        (
            "twins-off",
            "3",
            "Notebook está sem ligação + waits-on-0 + waits-wait",
        ),
        ("twins-waits", "3", "waits-0 + Espera Notebook"),
        ("project-menu", "3", "project-stop"),
        ("project-menu-remote", "3", "Só dá para fazer no computador"),
        ("group-menu", "3", "group-rename"),
        ("project-move", "3", "move-group-0"),
        ("project-branch", "3", "switch-ajuste/lista"),
        ("project-edit", "3", "project-icon-pick"),
        ("project-code-taken", "3", "PRB já é o código de proj-b"),
        ("project-remove", "3", "A pasta e as sessões continuam"),
        ("group-name", "3", "group-save"),
        ("notices", "3", "há 10 min · Falta pouco"),
        ("github", "3", "github-form"),
        (
            "board",
            "3",
            "Entrada + card-at-40 + Espera EXA-40 + member-51 + paused-lane",
        ),
        (
            "docs",
            "3",
            "file-in-docs/adr/0002-precos.md + O servidor soma",
        ),
        (
            "diagram",
            "3",
            "Diagramas + stateDiagram-v2 + O que não encaixa",
        ),
        (
            "source",
            "3",
            "folder-in-docs + files-search + code-tabs + src › loja.rs + Linha 1, coluna 1",
        ),
        (
            "source-edit",
            "3",
            "loja.rs • + code-save + Item::preco + Linha 1, coluna 1",
        ),
        (
            "source-clash",
            "3",
            "code-keep-mine + code-keep-theirs + code-keep-both + Item::preco",
        ),
        (
            "source-shut",
            "3",
            "Fechar “loja.rs” sem salvar? + code-shut-no + code-shut-yes",
        ),
        (
            "source-compare",
            "3",
            "code-diff + code-compare + i.valor + i.preco",
        ),
        (
            "source-find",
            "3",
            "code-find-words + 1 / 2 + code-find-next + Linha 1, coluna 1",
        ),
        (
            "source-copy",
            "3",
            "EXA-12 + 2 arquivos mudaram + cards/exa-12 + code-tab-docs/specs/carrinho.md + talk-aside",
        ),
        (
            "source-symbols",
            "3",
            "symbols-search + symbols-of-struct + symbol-total + 6 usam + sem uso + Os mais usados primeiro + symbols-pick",
        ),
        (
            "source-symbol",
            "3",
            "symbol-source + symbol-used-Pedido::fechar + 6 usos podem quebrar, em 5 arquivos + Talvez usem · 1 + Nos testes · 2 + symbol-uses-Item",
        ),
        (
            "source-symbol-many",
            "3",
            "61 usos podem quebrar, em 5 arquivos + 10 são testes + src/loja 36 + Quem usa · 51 + Mostrar mais 26 + Fora de função",
        ),
        ("source-map-off", "3", "map-make + 60 MB"),
        (
            "source-map-getting",
            "3",
            "map-stop + 23 de 61 MB + Cancelar",
        ),
        ("source-map-reading", "3", "map-stop + Lendo o projeto"),
        (
            "source-map-failed",
            "3",
            "map-make + O download não terminou",
        ),
        (
            "source-map-none",
            "3",
            "O mapa não funciona neste computador",
        ),
        ("docs-empty", "3", "files-pick + docs/state-machines"),
        (
            "welcome",
            "3",
            "welcome-with-claude + Pronto + Falta entrar + Não instalado + home-project-add + welcome-done",
        ),
        (
            "welcome-install",
            "3",
            "curl -fsSL https://exemplo.invalid/agy.sh | bash + welcome-copy",
        ),
        ("welcome-sign-in", "3", "codex login + welcome-copy"),
        (
            "overview",
            "3",
            "overview-needs + overview-later-81 + overview-agent-s1 + sem novidade há 11 min + overview-plan-79 + 1 de 4",
        ),
        ("overview-many", "3", "overview-more + Mostrar mais 6"),
        (
            "overview-quiet",
            "3",
            "overview-none + Ninguém trabalhando + overview-ask",
        ),
        ("overview-empty", "3", "overview-none"),
        ("overview-asleep", "3", "Espera o limite do plano. Volta às"),
        (
            "overview-lost",
            "3",
            "overview-age + como estava há 7 min + Quem trabalhava",
        ),
        ("overview-line", "3", "overview-line + 3 esperam por você"),
        (
            "overview-line-lost",
            "3",
            "overview-line + 2 trabalhando + 3 esperam por você + como estava há 7 min",
        ),
        (
            "overview-line-quiet",
            "3",
            "overview-line + Ninguém trabalhando",
        ),
        (
            "docs-diary",
            "3",
            "diary-search + diary-of-done + Hoje · + Ontem · + Os preços vêm do servidor + Falta escolher a cor do botão.",
        ),
        ("list", "3", "session-s0"),
        ("project", "3", "rail-list"),
        (
            "helper-contract",
            "3",
            "contract-line + Mate · contrato + contract-change + Pode mudar: src/loja, docs/specs/carrinho.md + Garantido + Só avisado + Nunca: Bash(git push*)",
        ),
        (
            "helper-contract-change",
            "3",
            "O que Davi pode mudar + Arquivos e pastas + contract-save",
        ),
        (
            "helpers",
            "3",
            "helper-h0 + helper-follow-h1 + Procura quem usa o preço + terminou",
        ),
        (
            "source-nothing",
            "3",
            "files-pick + code-follow-all + Seguir o trabalho dos agentes",
        ),
        ("source-copies", "3", "tree-card-12 + EXA-12 + tree-proj-a"),
        ("servers", "3", "server-moe + conectado"),
        ("settings-inside", "3", "set-side"),
        ("inbox", "3", "inbox-body + EXA-14 + inbox-asks"),
        (
            "board-columns",
            "3",
            "Entrada + card-at-40 + Espera EXA-40 + Pacote + member-51 + paused-lane",
        ),
        ("board-long", "3", "401 + issues-done"),
        (
            "board-drafts",
            "3",
            "Rascunho + Vitrine nova, com o estoque à vista + Parte de EXA-81 + Ficou para depois",
        ),
        (
            "card-draft",
            "3",
            "issue-answers + issue-pick-0-0 + issue-start + issue-no + card-parts + issue-part-82 + issue-part-84",
        ),
        ("card-draft-later", "3", "issue-answers + issue-start"),
        (
            "card-draft-approved",
            "3",
            "issue-answers + Você aprovou às",
        ),
        ("board-empty", "3", "Nenhuma issue ainda"),
        ("board-no-answer", "1", "board-loading"),
        ("board-no-answer", "11", "cards-waiting"),
        ("board-failed", "3", "cards-failed + falha de exemplo"),
        (
            "board-card",
            "3",
            "card-state + Entrada → Fazendo + 1 teste não passou",
        ),
        (
            "board-consequences",
            "3",
            "Quem é afetado + o carrinho muda de lugar + 4/5",
        ),
        (
            "board-design",
            "3",
            "Ligar um frame ao EXA-12 + frame-9 + Carrinho",
        ),
        ("board-drag", "3", "card-at-40 + drop"),
        ("board-menu", "3", "card-session + Parar e devolver"),
        (
            "board-edit",
            "3",
            "Espera por + agent-codex + card-edit-save",
        ),
        (
            "board-accept",
            "3",
            "Aceitar as consequências do EXA-14? + card-accept-yes",
        ),
        (
            "board-refused",
            "3",
            "A issue não foi movida + A coluna em que a issue está",
        ),
        ("panels", "3", "panel-tab-side + panel-close-activity"),
        (
            "panels-apart",
            "3",
            "panel-close-manager + panel-close-side + panel-close-activity",
        ),
        ("panels-menu", "3", "Em coluna própria + panel-popup"),
        ("terminal", "3", "term-rows + term-new + term-close"),
        (
            "changes-open",
            "3",
            "comment-edit-5 + changes-review + diff-line-4 + changes-copy",
        ),
        ("changes-long", "3", "Este diff é mais longo + diff-line-4"),
        (
            "changes-blast",
            "3",
            "Risco médio + changes-audit + touched-src/loja/vitrine.rs",
        ),
        (
            "changes-impact",
            "3",
            "4 outros arquivos + total é usado por + touched-total-src/main.rs:17 + E mais 3 (testes: 1, talvez: 1) + Ninguém mais usa: com_frete, DESCONTO_MAXIMO",
        ),
        (
            "changes-base",
            "3",
            "commit-base-yes + Esta é a branch base",
        ),
        (
            "tasks",
            "3",
            "task-term-r1 + task-cancel-r1 + project-task-nextest + tasks-edit",
        ),
        ("tasks-ask", "3", "Rodar publicar? + run-task-yes"),
        (
            "tasks-file",
            "3",
            "tasks-save + tasks-theirs + .moe/tasks.toml",
        ),
        (
            "activity",
            "3",
            "sub-9 + made-7 + 1 para reconectar + activity-commit",
        ),
        // Each pane while it waits, takes long, fails, has nothing, loses the connection after it was read, and never had one.
        (
            "terminal-close",
            "3",
            "Fechar zsh? + close-tab-yes + não dá para desfazer",
        ),
        ("terminal-wait", "1", "lacks-term-failed"),
        (
            "terminal-wait",
            "11",
            "tabs-retry + O terminal está demorando",
        ),
        ("terminal-failed", "3", "tabs-retry + O terminal não veio"),
        ("terminal-empty", "3", "term-empty + term-new"),
        ("terminal-offline", "4", "connection-trouble + term-rows"),
        (
            "terminal-never",
            "3",
            "connection-trouble + lacks-term-failed",
        ),
        ("changes-wait", "1", "lacks-changes-failed"),
        ("changes-wait", "11", "changes-retry"),
        ("changes-failed", "3", "changes-retry"),
        ("changes-empty", "3", "Nenhuma alteração"),
        (
            "changes-offline",
            "4",
            "connection-trouble + change-src/loja/pedido.rs",
        ),
        (
            "changes-never",
            "3",
            "connection-trouble + lacks-changes-failed",
        ),
        ("tasks-wait", "1", "lacks-tasks-project-failed"),
        ("tasks-wait", "11", "project-tasks-retry"),
        ("tasks-failed", "3", "project-tasks-retry + tasks-retry"),
        (
            "tasks-empty",
            "3",
            "Este projeto não tem tarefas + tasks-none",
        ),
        (
            "tasks-offline",
            "4",
            "connection-trouble + project-task-nextest",
        ),
        (
            "tasks-never",
            "3",
            "connection-trouble + lacks-tasks-project-failed",
        ),
        ("activity-wait", "1", "lacks-activity-failed"),
        ("activity-wait", "11", "digest-retry"),
        ("activity-failed", "3", "digest-retry"),
        ("activity-empty", "3", "Os conectores aparecem"),
        (
            "activity-offline",
            "4",
            "connection-trouble + sub-9 + made-7",
        ),
        (
            "activity-never",
            "3",
            "connection-trouble + lacks-activity-failed",
        ),
        ("settings-general", "3", "set-appearance + set-keep-awake"),
        (
            "settings-work",
            "3",
            "set-thinking-display + set-tasks-full",
        ),
        (
            "settings-engines",
            "3",
            "set-default-engine + set-signin-a1",
        ),
        ("settings-bots", "3", "@Revisora + @Fujoshi + set-bot-add"),
        (
            "settings-rules",
            "3",
            "Responda em português + set-rules-save",
        ),
        (
            "settings-plugins",
            "3",
            "set-of-plugin-notas + set-plugin-add",
        ),
        (
            "settings-devices",
            "3",
            "Na malha: abre em qualquer aparelho que entra em oficina + Tablet da sala + set-revoke-all + Entra por oficina + set-pair-as-control",
        ),
        (
            "settings-own",
            "3",
            "set-own-photo + set-own-add-google + set-own-finger + set-own-computer-vps + set-own-code-bia + set-own-invite",
        ),
        (
            "settings-account",
            "3",
            "Sua conta + Confirme no navegador + set-account-open + set-account-leave",
        ),
        (
            "settings-connections",
            "3",
            "set-push-save + set-of-github-/exemplo/proj-a",
        ),
        (
            "settings-devices-open",
            "3",
            "set-computer-oficina + set-machines-add + 1 rodando, 1 na fila + set-remote-accept + set-connect-save",
        ),
        ("settings-permissions", "3", "set-edit-rule-1"),
        ("settings-advanced", "3", "set-blast-radius + set-run-task"),
        ("settings-empty-rules", "3", "set-rules-none"),
        ("settings-empty-plugins", "3", "set-plugins-none"),
        (
            "settings-empty-devices",
            "3",
            "Só abre aqui + set-pair-here-as-control + Parear + set-machines-add",
        ),
        ("settings-empty-permissions", "3", "set-permissions-empty"),
        ("settings-no-answer", "1", "set-loading"),
        ("settings-no-answer", "11", "set-waiting"),
        ("settings-failed", "3", "set-failed"),
        ("settings-refused", "3", "set-notifications + notice"),
        ("settings-pairing", "3", "set-pair-text + set-pair-cancel"),
        ("settings-revoke", "3", "set-sure-yes + Celular"),
        (
            "settings-machine-ready",
            "3",
            "set-tested-oficina + loginctl",
        ),
        ("settings-machine-new", "3", "set-save-machine-/"),
        (
            "machines-free",
            "3",
            "Livre: nenhum agente agora, o limite é 4 + Processador 12% + Outros projetos (4)",
        ),
        (
            "machines-full",
            "3",
            "Livre: nenhum projeto usa este Mac + Cheia: 7 agentes, o limite é 6 + 4 rodando, 13 na fila",
        ),
        (
            "machines-full-open",
            "3",
            "Esperando para rodar: build EXA-28 + Configurar",
        ),
        (
            "machines-unused-limit",
            "3",
            "Não muda nada agora: nenhum projeto usa este Mac + set-save-workers-local/",
        ),
        (
            "machines-project-full",
            "3",
            "Tem vaga, mas o proj-a está no limite dele, 4 de 4",
        ),
        (
            "machines-move",
            "3",
            "set-sure-yes + 4 agentes estão trabalhando",
        ),
        ("machines-offline", "3", "connection-trouble + set-loading"),
        (
            "board-held",
            "3",
            "card-limit-40 + Espera vaga: o proj-a está no limite dele, 4 de 4",
        ),
        ("settings-rule-edit", "3", "set-save-rule-0"),
        ("settings-remote-host", "3", "set-only-here"),
        ("settings-offline", "3", "connection-trouble + set-loading"),
        (
            "sheet-queue",
            "3",
            "queue-switch + autopilot-switch + council-switch + Ligue o Autopilot também + set-in-limit- + board-team",
        ),
        ("issue-talk", "3", "issue-tabs + issue-worker + Rodada 1"),
        ("issue-code", "3", "issue-code + Esta linha mudou + Revisor"),
        (
            "issue-review",
            "3",
            "issue-integrate + issue-fold-1 + Pediu mudança + Rodar de novo + Para integrar faltam 4 coisas",
        ),
        ("issue-reviewing", "3", "ainda revisa. + Rodando"),
        (
            "issue-ready",
            "3",
            "Tudo certo. Só falta você integrar. + Pronta para integrar",
        ),
        ("issue-conflict", "3", "Há conflito com main."),
        ("issue-merging", "3", "Integrando + Juntando e testando."),
        ("issue-merge-failed", "3", "A integração falhou."),
        (
            "issue-landed",
            "3",
            "issue-undo + 3.8.0 + 9d4e2aa + Como chegou aqui",
        ),
        ("issue-beside", "3", "issue-box-title + issue-integrate"),
        // The column of the issue is not the active one, and has its code all the same.
        ("issue-beside-code", "3", "issue-code + issue-diff-1"),
        ("issue-no-tests", "3", "Este projeto não tem testes."),
        ("issue-disagreement", "3", "issue-integrate"),
        (
            "issue-refused",
            "3",
            "Recusada. Voltou para rascunho. + issue-answers",
        ),
        ("issue-no-code", "3", "Esta issue ainda não tem código."),
        ("issue-large", "3", "issue-code + carrinho"),
        (
            "issue-remote",
            "3",
            "Só dá para fazer no computador onde o Moe roda.",
        ),
        ("issue-line", "3", "issue-line-save + issue-line-cancel"),
        ("issue-ask-change", "3", "issue-box-title"),
        ("issue-refuse", "3", "card-refuse-yes + card-refuse-no"),
        ("card-talk-empty", "3", "card-talk-empty + card-marks"),
        ("card-talk-thinking", "3", "comment-thinking + card-impact"),
        (
            "card-talk-answered",
            "3",
            "Conselho de UX + Fica embaixo, então.",
        ),
        (
            "card-talk-failed",
            "3",
            "comment-retry-2 + card-impact-retry",
        ),
        ("card-talk-many", "3", "card-talk-older"),
        ("card-talk-offline", "3", "card-talk-offline"),
        ("sheet-queue-remote", "3", "only-here + gate-switch"),
        ("sheet-no-answer", "11", "Lendo as configurações do projeto"),
        (
            "sheet-failed",
            "3",
            "As configurações do projeto não foram lidas + falha de exemplo",
        ),
        ("sheet-offline", "3", "project-settings + Sem conexão"),
        (
            "sheet-team",
            "3",
            "team-orchestrator-engine + team-worker-by-effort + team-product-profile",
        ),
        ("sheet-team-remote", "3", "only-here + team-worker-engine"),
        (
            "sheet-team-failed",
            "3",
            "As configurações do projeto não foram lidas",
        ),
        ("sheet-rules", "3", "rules-text + min_free_gb + rules-save"),
        (
            "sheet-rules-empty",
            "3",
            "Este projeto ainda não tem regras",
        ),
        (
            "sheet-rules-refused",
            "3",
            "As regras não foram salvas + falta fechar as aspas + meia frase",
        ),
        ("sheet-rules-remote", "3", "only-here + rules-text"),
        ("sheet-base", "3", "base-main + base-ajuste/lista"),
        ("sheet-base-empty", "3", "Ninguém escolheu o branch base"),
        (
            "sheet-watch",
            "3",
            "watcher-w1 + watcher-pause-w2 + trigger-review + Quem espera é uma sessão",
        ),
        ("sheet-watch-empty", "3", "watchers-none"),
        ("sheet-watch-no-answer", "11", "Lendo os PRs vigiados"),
        ("decisions", "3", "decision-2 + overturn-2 + Revertida"),
        ("decisions-empty", "3", "council-none"),
        ("decisions-no-answer", "11", "Lendo as decisões do conselho"),
        (
            "decisions-failed",
            "3",
            "As decisões do conselho não foram lidas",
        ),
        (
            "migrate",
            "3",
            "migrate-to-codex + pick-migrate-claude-opus-5 + migrate-yes",
        ),
        ("hub-empty", "3", "Os recados dos seus projetos"),
        ("hub", "3", "Respondido: Pode"),
        ("hub-waits", "3", "post-option-5-0 + post-open-5"),
        ("hub-talk", "3", "hub-more-4"),
        ("hub-old", "3", "old-chat-s4"),
    ];
    for (scene, _) in app(state(Scenario::Ready)).spec.scenes {
        assert!(states.iter().any(|s| s.0 == *scene), "{scene} is not here");
    }
    let states: Vec<_> = states.into_iter().filter(|s| part_of(s.0) == of).collect();
    // One program per scene and theme, two scenes at a time (`threads-required` in .config/nextest.toml).
    let next = std::sync::atomic::AtomicUsize::new(0);
    let draw = |(scene, at, expected): (&str, &str, &str)| {
        keeps_the_rules(scene, at.parse().unwrap());
        let images = ["light", "dark"].map(|theme| {
            let name = format!("{scene}-{at}-{theme}");
            let (png, tree) = (out(&format!("{name}.png")), out(&format!("{name}.json")));
            // The page of the machines is longer than a window, and what is under the edge is what it is about.
            let size = match scene.starts_with("machines-") && scene != "machines-move" {
                true => "1200x2000".into(),
                false
                    if ["columns", "columns-terminal", "columns-plan", "tabs"].contains(&scene) =>
                {
                    "2560x1080".into()
                }
                false => format!("{}x{}", WINDOW.0, WINDOW.1),
            };
            run(&[
                "--scene", scene, "--theme", theme, "--at", at, "--size", &size, "--snap", &png,
                "--tree", &tree,
            ]);
            let tree = std::fs::read_to_string(&tree).unwrap();
            for part in expected.split(" + ") {
                assert!(tree.contains(part), "{name} has no {part}");
            }
            // An image of one flat colour packs into a few KB.
            let png = std::fs::read(&png).unwrap();
            assert!(png.len() > 10_000, "{name}: {} bytes", png.len());
            png
        });
        assert_ne!(images[0], images[1], "{scene} is the same in both themes");
    };
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                while let Some(state) =
                    states.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    draw(*state);
                }
            });
        }
    });
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn the_plus_of_a_project_is_drawn_under_the_pointer() {
    let script = out("over-project.json");
    std::fs::write(
        &script,
        r#"[{"t":1.5,"type":"move","key":"project-/exemplo/proj-a"}]"#,
    )
    .unwrap();
    for theme in ["light", "dark"] {
        let images = [true, false].map(|over| {
            let png = out(&format!("new-in-{over}-{theme}.png"));
            let mut args = vec![
                "--scene", "ready", "--theme", theme, "--at", "3", "--snap", &png,
            ];
            if over {
                args.extend(["--script", &script]);
            }
            run(&args);
            std::fs::read(&png).unwrap()
        });
        assert_ne!(images[0], images[1], "{theme}: nothing shows");
    }
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn the_consequences_of_the_open_card_are_reached_by_scrolling() {
    let script = out("to-consequences.json");
    std::fs::write(
        &script,
        r#"[{"t":2.0,"type":"wheel","x":600,"y":400,"dy":-420}]"#,
    )
    .unwrap();
    let images = ["light", "dark"].map(|theme| {
        let png = out(&format!("board-consequences-end-{theme}.png"));
        run(&[
            "--scene",
            "board-consequences",
            "--theme",
            theme,
            "--at",
            "4",
            "--snap",
            &png,
            "--script",
            &script,
        ]);
        let still = out(&format!("board-consequences-top-{theme}.png"));
        run(&[
            "--scene",
            "board-consequences",
            "--theme",
            theme,
            "--at",
            "4",
            "--snap",
            &still,
        ]);
        (std::fs::read(&png).unwrap(), std::fs::read(&still).unwrap())
    });
    assert!(images.iter().all(|(end, top)| end != top), "nothing moved");
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
// It needs a graphics card, which the Linux machines of the gates do not have.
#[cfg(target_os = "macos")]
fn the_lens_is_drawn_when_asked_for() {
    let png = out("glass.png");
    said(Command::new(PROGRAM).env("MOE_GLASS", "lens").args([
        "--scene",
        "conversation",
        "--at",
        "3",
        "--snap",
        &png,
    ]));
    assert!(std::fs::metadata(&png).unwrap().len() > 10_000);
}

/// `cargo nextest run --release -p moe-ui --features rune/tooling --run-ignored only -E 'test(measure)' --no-capture`
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_scroll_of_5000_items() {
    let script = out("scroll.json");
    let steps = r#"[{"t":0.5,"type":"scroll","x":740,"y":400,"dy":60000,"dur":3.0},{"t":4.0,"type":"scroll","x":740,"y":400,"dy":-30000,"dur":3.0}]"#;
    std::fs::write(&script, steps).unwrap();
    // One after the other, so that a busy machine slows both.
    for glass in ["solid", "frosted"].repeat(3) {
        let tree = out("scrolled.json");
        let said = said(Command::new(PROGRAM).env("MOE_GLASS", glass).args([
            "--scene",
            "conversation",
            "--script",
            &script,
            "--fps",
            "120",
            "--frames",
            "900",
            "--out",
            &out("frames"),
            "--every",
            "900",
            "--tree",
            &tree,
        ]));
        println!("{glass}: {said}");
        assert!(
            !std::fs::read_to_string(&tree)
                .unwrap()
                .contains("item-4999"),
            "it never scrolled"
        );
    }
}

/// Linux only: the most memory the program held while it drew that conversation once.
#[test]
#[cfg(target_os = "linux")]
#[ignore = "a measurement, not a check"]
fn measure_the_memory() {
    let mut child = Command::new(PROGRAM)
        .args([
            "--scene",
            "conversation",
            "--at",
            "3",
            "--snap",
            &out("memory.png"),
        ])
        .spawn()
        .unwrap();
    let mut peak = String::new();
    while child.try_wait().unwrap().is_none() {
        let status =
            std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap_or_default();
        peak = status
            .lines()
            .find(|l| l.starts_with("VmHWM"))
            .map_or(peak, Into::into);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    println!("{peak}");
}

/// Run without `--features rune/tooling` for the size of what would ship.
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_size_of_the_program() {
    println!(
        "{PROGRAM}: {} bytes",
        std::fs::metadata(PROGRAM).unwrap().len()
    );
}
