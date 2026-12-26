# Moe project memory

## Testes
- Use `cargo nextest run -p <crate>` (com `-E 'test(<filtro>)'` para os testes que o seu card mexe), não `cargo test`: o nextest roda os testes em paralelo e isolados, como a gate.
- Não rode a suíte inteira de um crate grande (`moe`, `moe-host`) nem `--workspace`: a gate do Moe roda tudo em validating.
- Não rode clippy no card: ele saiu das gates (card #972). O orquestrador roda uma vez na develop antes do push e corrige tudo num commit só.
- Builds sem debuginfo: `CARGO_PROFILE_DEV_DEBUG=0`.

## Imagens da UI
- Captura de tela do sistema é proibida (screencapture, captura de janela, CGWindowListCreateImage, ScreenCaptureKit): um teste em `crates/moe-core/tests/no_screen_capture.rs` falha se aparecer no código.
- Para ver a UI, use a ferramenta MCP `snapshot_ui`: desenha uma cena da interface de verdade, sem janela, com dados fictícios (proj-a, Pessoal, Loja, "EU", example.com), e devolve o caminho de um PNG num diretório temporário. Apague depois de ler; nunca commite a imagem.
- Ela roda o `moe-rune-fixture`: `MOE_SNAPSHOT_BIN`, ao lado do executável do Moe ou `<worktree>/target/debug/moe-rune-fixture`. No worktree: `run_task {name: "build", args: "-p moe-rune --bins"}`. Direto: `target/debug/moe-rune-fixture --scene settings-general --theme dark --at 3 --size 1280x800 --snap saida.png`. As cenas estão em `scenes`, em `crates/moe-rune/src/app.rs`.

## Tarefas pesadas (run_task, ADR 0116)
- Build, teste, lint, typecheck, bench, bundle, migrações e deploy rodam só pela tool MCP `run_task {name, args}`; rodar `cargo build`/`cargo nextest`/`npm test` direto no shell é recusado.
- As tarefas ficam em `.moe/tasks.toml` (`[[task]] name, cmd` com `${args}`); o Moe tem padrões para Rust e Node. Comandos leves (git, ls, rg, cargo fmt, cargo metadata) seguem livres.
- O run_task responde na hora com o lugar na fila: encerre o turno e espere a mensagem de fim (primeiros erros + caminho do log `.txt`). O estado de todas as filas está em `$TMPDIR/moe-queues-<uid>/status.txt`.
