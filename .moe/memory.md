# Moe project memory

## Testes
- Use `cargo nextest run -p <crate>` (com `-E 'test(<filtro>)'` para os testes que o seu card mexe), não `cargo test`: o nextest roda os testes em paralelo e isolados, como a gate.
- Não rode a suíte inteira de um crate grande (`moe`, `moe-host`) nem `--workspace`: a gate do Moe roda tudo em validating.
- Não rode clippy no card: ele saiu das gates (card #972). O orquestrador roda uma vez na develop antes do push e corrige tudo num commit só.
- Builds sem debuginfo: `CARGO_PROFILE_DEV_DEBUG=0`.

## Imagens da UI
- Captura de tela do sistema é proibida (screencapture, captura de janela, CGWindowList, ScreenCaptureKit): um teste em `crates/moe-snapshot/tests/no_screen_capture.rs` falha se aparecer no código.
- Para ver a UI, use a ferramenta MCP `snapshot_ui` (modo `scene`, dados fictícios: proj-a, Pessoal, Loja, "EU", example.com). Ela devolve o caminho de um PNG num diretório temporário; nunca commite a imagem. O modo `window` (card #817) desenha o estado da janela aberta (tela, tamanho, escala, tema, publicados pelo app em `$TMPDIR/moe-window-state.json`) com os mesmos dados fictícios; só com `user_asked: true` (o usuário pediu em palavras). Apague o PNG depois de ler.
- `snapshot_ui` roda o binário `moe-snapshot`: `MOE_SNAPSHOT_BIN`, ao lado do executável do Moe (bundle com `MOE_BUNDLE_SNAPSHOT=1`) ou `<worktree>/target/debug/moe-snapshot`. No worktree: `cargo build -p moe-snapshot --features snapshot`. Direto: `target/debug/moe-snapshot --screen settings/engines --theme dark --size 1400x900`.
- Nos testes de UI, o antes/depois sai de `moe_ui::snapshot::snapshot(Frame { .. }, |_, cx| cx.new(..))` (só com `cfg(test)` ou a feature `snapshot`), sempre com dados fictícios. As cenas completas ficam em `moe_snapshot::render`.

## Tarefas pesadas (run_task, ADR 0116)
- Build, teste, lint, typecheck, bench, bundle, migrações e deploy rodam só pela tool MCP `run_task {name, args}`; rodar `cargo build`/`cargo nextest`/`npm test` direto no shell é recusado.
- As tarefas ficam em `.moe/tasks.toml` (`[[task]] name, cmd` com `${args}`); o Moe tem padrões para Rust e Node. Comandos leves (git, ls, rg, cargo fmt, cargo metadata) seguem livres.
- O run_task responde na hora com o lugar na fila: encerre o turno e espere a mensagem de fim (primeiros erros + caminho do log `.txt`). O estado de todas as filas está em `$TMPDIR/moe-queues-<uid>/status.txt`.
