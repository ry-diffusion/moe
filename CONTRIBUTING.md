# Contributing

## Build and test

```sh
cargo build --workspace
cargo test --workspace
# or, faster, with cargo-nextest (what the gates use; see docs/testing.md)
cargo nextest run --workspace
```

Plugins are TypeScript and have their own checks:

```sh
cd plugins && bun install
cd backboard && bunx tsc -p tsconfig.json && node logic.test.mjs
cd ../scm && bunx tsc -p tsconfig.json && node logic.test.mjs
```

`./scripts/build-plugins.sh` builds the plugins into `assets/plugins`, where `bundle.sh` picks them up. It builds only the plugins whose content changed; `sh scripts/build-plugins.test.sh` tests that.

## Changes

- Keep a change to one concern, with a test for new behaviour.
- Every change that lands on `develop` raises the version (ADR 0016): `scripts/release.sh patch --no-tag` for a feature, `minor --no-tag` for anything else; a change to documentation only does not. Whoever integrates runs it after the merge, never inside a card's branch, where parallel cards would conflict on `VERSION`.
- Commit messages are short and imperative, with a scope prefix when it helps: `fix(tray): count WIP cards like the board`, `feat(tray): menu bar item with Moe's state`.
- Decisions that are not obvious from the code get an ADR in [`docs/adr`](docs/adr): one decision per file, numbered, with status, context, decision and consequences. Accepted ADRs are not rewritten; a new one supersedes them.

## License

Contributions are licensed under AGPL-3.0-only, like the rest of the project.
