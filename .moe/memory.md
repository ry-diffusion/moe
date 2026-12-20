# Moe project memory

## Testes
- Use `cargo nextest run -p <crate>` (com `-E 'test(<filtro>)'` para os testes que o seu card mexe), não `cargo test`: o nextest roda os testes em paralelo e isolados, como a gate.
- Não rode a suíte inteira de um crate grande (`moe`, `moe-host`) nem `--workspace`: a gate do Moe roda tudo em validating.
- Builds sem debuginfo: `CARGO_PROFILE_DEV_DEBUG=0`.

## Tarefas pesadas (run_task, ADR 0116)
- Build, teste, lint, typecheck, bench, bundle, migrações e deploy rodam só pela tool MCP `run_task {name, args}`; rodar `cargo build`/`cargo nextest`/`npm test` direto no shell é recusado.
- As tarefas ficam em `.moe/tasks.toml` (`[[task]] name, cmd` com `${args}`); o Moe tem padrões para Rust e Node. Comandos leves (git, ls, rg, cargo fmt, cargo metadata) seguem livres.
- O run_task responde na hora com o lugar na fila: encerre o turno e espere a mensagem de fim (primeiros erros + caminho do log `.txt`). O estado de todas as filas está em `$TMPDIR/moe-queues-<uid>/status.txt`.
