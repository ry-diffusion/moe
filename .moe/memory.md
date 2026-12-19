# Moe project memory

## Testes
- Use `cargo nextest run -p <crate>` (com `-E 'test(<filtro>)'` para os testes que o seu card mexe), não `cargo test`: o nextest roda os testes em paralelo e isolados, como a gate.
- Não rode a suíte inteira de um crate grande (`moe`, `moe-host`) nem `--workspace`: a gate do Moe roda tudo em validating.
- Builds sem debuginfo: `CARGO_PROFILE_DEV_DEBUG=0`.
