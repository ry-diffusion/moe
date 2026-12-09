# `moe-ui` and `moe-host` crates and the platform trait (amends ADR 0049 section 2)

Status: accepted
Date: 2026-12-09
Card: #350

## Context

ADR 0049 section 2 maps the `moe` crate into `moe-ui` (wasm-safe views), `moe-host` (daemon-only core, no `gpui`) and a native shell. Card #350 is the end of phase 1 step 7. Reading the code first showed the map cannot be applied by moving files alone: `struct Moe` (`crates/moe/src/app/mod.rs`) is one GPUI entity with about 130 fields, domain and view state mixed. The host logic is `impl Moe` over `Context<Moe>` (`app/*`, `orchestra/{cards,autopilot,coordinator,council,leases,integrate,consequences}`, roughly 60 `cx.spawn` sites), and the views read `Moe` fields directly. A `moe-host` without `gpui` needs its own runtime and a `Host`/`Ui` state split, which is a rewrite. The orchestrator and user agreed to split the work: this card does the scaffolding and the modules that were already free of `gpui` and of `Moe`; the rest is #353, #354 and #355.

## Decision

**Crates (final names): `moe-ui`, `moe-host`, `moe` (the native shell).**

| Crate | Holds now | Depends on |
|---|---|---|
| `moe-ui` | `platform` (the trait below), `theme`, `shimmer`, `spinner`, `tiles`; re-exports `moe_core::{ansi, text}` | `gpui`, `moe-core`, `serde`, `tracing` |
| `moe-host` | `store`, `session` (with `Session::can_send`/`apply_transcript` and `stop_agent`), `pending`, `settings`, `accounts`, `checks`, `design_link`, `checkpoint`, `limits`, `memory`, `resources`, `iostats`, `keep_awake`, `moe_cards`, `platform` (process groups, shell, open, keep-awake guard), `orchestra::{worktree, notices, personas, picks, resume, tmp_sweep}` and the per-project settings in `orchestra/mod.rs` | `moe-db`, `moe-acp`, `moe-core`, `moe-figcraft`, `rusqlite`, `sysinfo`, `futures`, `toml`, `serde*`; never `gpui` or `moe-ui` |
| `moe-core` (grew) | `ansi`, `text` and the `ph!` icon macro | unchanged (still wasm-safe) |
| `moe` | window, tray, menus, notifications, terminal and design panels, every view, `app/*`, the rest of `orchestra/*` (`gates`, `prompts`, `cards`, `autopilot`, ...), `native_platform.rs`, the Windows tray | everything above |

- **Moves are re-exports, not rewrites.** The shell declares `use moe_host::{store, session, ...}` and `use moe_ui::{...}` at its crate root, so `crate::store::read` and the rest keep resolving. `pub(crate)` and `pub(super)` became `pub` on moved items. Lints that only fire for public items in a library (`implicit_hasher`) are allowed at the crate root of `moe-host` instead of changing signatures.
- **`ansi`, `text` and `ph!` live in `moe-core`, not `moe-ui`** (ADR 0049 listed them under `moe-ui`): host code (gate logs, card notices) uses them and `moe-host` must not depend on `moe-ui`. `moe-ui` re-exports the first two.
- **`theme::apply_theme_with(appearance, window, cx)`** takes the saved Appearance value; the shell keeps `crate::theme::apply_theme`, which reads the setting. The UI crate never reads the settings file.
- **`gpui` features.** The workspace entry is `default-features = false` with `gpui-pre, component, assets, x11, syntect`, which is gpui-kit's default minus `web-threads`. The native shell adds `web-threads` back, so its feature set is unchanged. Reason: `web-threads` pulls `wasm_thread`, which needs nightly (`#![feature]`), so `cargo check --target wasm32-unknown-unknown -p moe-ui` could not pass on stable. ADR 0049 already decided to ship the wasm client single-threaded first.
- **wasm gate.** `-p moe-ui` is in the wasm32 `cargo check` of `.moe/worktree.toml` and `.github/workflows/ci.yml`, from the first commit that adds the crate.
- **`moe-host` has no `gpui`: proved by a test.** `crates/moe-host/tests/no_gpui.rs` runs `cargo tree` and fails if `gpui` or `moe-ui` is in the tree.

**The platform trait** (`moe_ui::platform::Platform`, installed with `platform::install(cx, ..)`, read with `platform::platform(cx)`):

| Method | Native (`crates/moe/src/native_platform.rs`) | Wasm entry (later) |
|---|---|---|
| `pick_paths(cx, PickPaths) -> Task<Option<Vec<PathBuf>>>` | `cx.prompt_for_paths` | File System Access API (the web platform returns an error today) |
| `pick_new_path(cx, dir, name) -> Task<Option<PathBuf>>` | `cx.prompt_for_new_path` | a download |
| `read_clipboard(cx) -> Option<ClipboardItem>` | `cx.read_from_clipboard` | `None` (only the async read exists, in a secure context) |
| `open_path(&OsStr)`, `open_in_app(dir, app)` | `platform::open_path` / `open_in_app` | no-op or `Err` |
| `installed_editors()` | the macOS/Linux/Windows lookup | empty |

`Unsupported` is the default (pickers cancel, clipboard empty, opening fails), so a UI test needs no setup. Clipboard writes are not in the trait: they work on every target. Every call site that used `cx.prompt_for_*`, `read_from_clipboard` or `platform::open_*` in the shell now goes through it (`app/send.rs`, `app/projects.rs`, `app/plugins.rs`, `view/{chrome,iobox,artifacts,sidebar_menus}.rs`, `panels/{design,taskmgr}.rs`, `settings_window.rs`); `main.rs` keeps the direct calls for its own menu actions.

**Tests never touch the real data dir** (found the hard way: after the store moved to `moe-host`, `cfg(test)` no longer applied to the shell's tests, which then opened the user's real `moe.db`, wrote about 100 fake cards, 17 sessions, settings and backups, and were stopped within one session; the orchestrator is cleaning that up). Now:

- `moe_db::forbid_real_data_dir(path)` panics under `cfg(test)` or the new `moe-db` `test-support` feature when `path` is inside the real data dir. Every `Db::open*` calls it. Tests: `open_refuses_the_real_data_dir_in_tests`, `open_read_only_refuses_the_real_data_dir_in_tests` (moe-db), `opening_the_real_database_panics` (shell).
- `moe-host` has a `test-support` feature (on in the shell's dev-dependencies, which turns on `moe-db/test-support`). Under it or `cfg(test)`, the store opens one in-memory database and `moe_host::settings::data_dir()` is a per-process temp dir, so backups (`moe-pre-*`), transcripts saved aside, profiles, worktrees and the tmp-sweep marker follow the same switch. Tests: `tests_never_get_the_real_data_dir` (host), `the_host_data_dir_is_not_the_real_one` (shell). Verified: a full `cargo test --workspace` left `backups/`, `cards`, `sessions` and `settings` of the live data dir unchanged.
- Not covered: crates that call `moe_db::data_dir()` themselves (`moe-acp` run dir and socket, `moe-mcp`, `moe-plugins`, `moe-bench`, the shell's read-only free-space probes). They do not write the database; if one starts to, it should take the same switch.

## What stays in `moe` and who moves it

- **#353** splits `struct Moe` into `Host` and `Ui` state with a `gpui`-free host runtime (executor, timers, change notifications instead of `cx.notify`).
- **#354** moves `app/*` and `orchestra/*` (`gates` and `prompts` stay for now: they need `autopilot::free_bytes`, `adr` and `consequences`) into `moe-host`.
- **#355** makes the views read only the `Client` and the mirrors (`SessionMirror`, the board mirror), turns `MOE_HOST_SESSIONS` on, and moves `view/*`, `panels/*`, `board_view`, `toast`, `mention`, `slash`, `suggest`, `search`, `settings_*` and `autopilot_dialog` into `moe-ui`. Until then, "no direct `Moe` field access in the UI" cannot hold; `toast`, `mention`, `slash`, `suggest`, `search` and the views still take `&Moe`/`Session`.

## Performance (card step 4)

Required levels: startup screen about 0.9 s, CPU about 1% with an agent working, quit under 0.5 s. This card changes no runtime code path except: a `platform(cx)` lookup (a global read plus an `Rc` clone) at each picker, clipboard read or open, never per frame; `installed_editors` still caches in a `OnceLock`; `theme::apply_theme` is a one-line wrapper. Crate boundaries add no cost to a debug or release build of the same code; they change compile units, not the call graph. The worker did not restart the user's Moe and did not run a second instance (single data dir), so **no before/after numbers were measured by the worker**. The orchestrator measures after the restart; record them here when known: before: ___, after: ___.

## Consequences

- `cargo check --target wasm32-unknown-unknown -p moe-ui` is green and gated; a platform-only call added to `moe-ui` fails CI at once.
- `moe-host` is proved free of `gpui`, but is small: the large `impl Moe` code still compiles in `moe`, so incremental builds of the shell are about as slow as before until #354 and #355.
- The Windows build was not compiled here (no Windows toolchain in the worker): `crates/moe-host/src/platform/windows.rs` and the `windows-sys` dependency moved with their code, and `shutdown_tray` stayed in the shell (`platform/mod.rs`), so a Windows CI run is the first check.
- The history has one commit (`cb1d535`) whose shell tests would hit the real data dir; the next commit adds the guard. Do not bisect through it with `cargo test -p moe`.
