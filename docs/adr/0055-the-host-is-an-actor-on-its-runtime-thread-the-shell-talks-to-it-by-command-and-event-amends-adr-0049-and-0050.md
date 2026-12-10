# The Host is an actor on its Runtime thread; the shell talks to it by Command and Event (amends ADR 0049 and 0050)

Status: proposed
Date: 2026-12-10
Card: #454
Amends: ADR 0049, ADR 0050 (by reference; nothing in them is rewritten)

## Context

After #450–#453 the host logic is sync `impl Host` in `moe-host`, but `Host` still lives by value in the `Moe` entity (`Moe.host`). Every async step (holder spawn, `open_session`, event consumption, steer replies, integrate, council) is a gpui `cx.spawn` that ends in `this.update(..)` to reach `host`. The phase 2 daemon (ADR 0049) must run Host with no UI, so the owner of Host's state has to stop being a gpui entity. Measured in this tree (2026-12-10):

- about 174 `cx.spawn` / `this.update` sites in `crates/moe`;
- 583 `.host.` accesses in 61 shell files, 180 of them on `host.sessions` (views read sessions, cards and caches straight from Host);
- `Host` holds a `RefCell` (`board_prefs`) and gpui-free but `!Sync` pieces, so it cannot be shared across threads as it is;
- the in-process `Hub` (`moe_proto`, `crates/moe/src/client.rs`, `app/read.rs`) is pumped from the `Moe` entity; commands are answered on the UI thread.

## Options

| | Actor (chosen) | `Arc<Mutex<Host>>` | Shared cells (per-field `Arc<RwLock>` / `ArcSwap`) |
|---|---|---|---|
| Who owns state | One thread, `&mut self`, no locks | Whoever holds the lock | Each cell, separately |
| Atomic check-and-set (#314 lease/epoch, generation guards ADR 0031/0033) | Free: one message at a time. The DB part stays an awaited check-and-set on moe-io | Safe only if every caller holds the lock across the whole check and the await; holding a std mutex across an await is a deadlock risk, an async mutex stalls the UI | Cross-field invariants (session + queue + pending_queues) have no single lock; races between cells |
| UI stalls | None: the UI never waits for Host | A long host step (integrate bookkeeping, a transcript apply) holds the lock and freezes paint | Short, but torn reads across cells |
| Remote client (phase 2) | Same path as local: Command in, Event out | Remote needs a second path, or the daemon wraps the mutex in an actor anyway | Same as mutex |
| Cost | Views must stop reading `host.*` and read mirrors; every cross-thread type must be `Send` | Smallest diff today | Medium diff, hardest to reason about |

Decision: the actor. The mutex is the smallest change now but keeps the UI coupled to host latency and gives the daemon a different API from the local app, which is the thing ADR 0049 wants to avoid. Shared cells fail on invariants that span fields (a send touches the session, its queue, `pending_queues` and the holder generation together).

## Decision

1. **Host runs on its Runtime thread and owns all of its state.** `Runtime` (`moe-host`, `host.rs`) grows from an executor into the actor loop: a single mailbox of `Command`s (from `moe-proto`, plus internal host messages such as a holder event or a finished task) processed one at a time with `&mut Host`. Futures the host spawns do their I/O and send their result back as a mailbox message; they never touch `Host`. This replaces `cx.spawn` + `this.update`.
2. **The shell talks to Host only through Commands and Events over `Client`/`Hub`.** `Transport::InProcess` stays the only transport in this phase; the WebSocket transport (phase 2) is additive. Host-private data the UI needs but the protocol has no event for gets a new additive event kind (ADR 0049 compatibility rules: no `PROTOCOL` bump).
3. **The UI keeps read models fed by Events**: `SessionMirror` and `BoardMirror` (already in `client.rs`), extended with the cards cache, plugin/MCP/settings snapshots and the project list. Views read mirrors, never `Host`. There is no `Arc<Mutex<Host>>`, and no `Rc`/`RefCell` in Host after the move (`board_prefs` becomes a plain field).
4. **The shell keeps only** window, tray, menus, keep-awake and its restart bridge (ADR 0054), notifications, the terminal and design panels, composer and other view state. Keep-awake's decision stays on Host (it already is in `Host`); the IOKit guard is `Send` and moves with it, the bridge still runs before relaunch.
5. **Invariants that must not change** and are tested at every stage: generation guards (ADR 0031/0033), reattach (ADR 0042), the #314 lease/epoch check-and-set, the stored formats of `pending_queues` (ADR 0038) and `session_chunks` (ADR 0035/0045), no schema change, so rollback is a plain revert. Tests already in the tree and kept green per commit: the #343 tests, `host_runs_without_gpui`, `no_gpui`, `pending_queues_save_reload_compare`, `leases_save_reload_compare`, the `connect` host tests for the guards and the reattach plan, and the #347/#348 parity tests.
6. **Stages, one domain per commit, each gated**: (a) sessions/connect/send, (b) orchestra (cards, autopilot, council, integrate), (c) settings/plugins/MCP. Each stage is expand → migrate → contract: first the mailbox message and the event/mirror exist next to the old path, then the shell call sites move, then the old `this.update` path is deleted.
7. **`MOE_HOST_SESSIONS`** becomes the default only when the #347/#348 parity tests pass on the stage that makes mirrors the only read path. Until then it stays as is.

## Consequences

- The cost is real and front-loaded: 583 `.host.` reads in 61 files have to become mirror reads before Host can leave the entity. That is why the move is staged, and why stage (a) is larger than the other two.
- Anything Host returns synchronously today (`read_command`, `session_info`, `card_view_of`) becomes a request/reply over the mailbox; reads that views do per frame must come from mirrors, never a round trip.
- Event volume rises: streaming updates need the existing coalescing (`Change::Frame`, 16 ms) to survive as an event batch.
- `moe-host` must stay free of `gpui` (`no_gpui` test). The actor uses `smol`/`futures`, already dependencies.
- Rollback: per-domain commits, no data migration.

## Performance

Targets: startup about 1 s, idle CPU 2–3 %, quit under 0.5 s, no UI stall during sends or integrates. To be measured on a throw-away HOME and data dir, before and after each stage (as #453 did, ADR 0053). Measured so far: none (this ADR is written before stage (a)); before: ___, after: ___.

## Follow-ups (agreed on card #454)

This card delivers the decision only. The implementation is split into gated cards, each keeping the guard, reattach, #314 lease and stored-format tests green:

1. Mirrors first (additive): views read `SessionMirror`/`BoardMirror` and new events instead of `host.*`; Host does not move yet. Split per view group.
2. Stage (a): sessions/connect/send on the Runtime mailbox.
3. Stage (b): orchestra.
4. Stage (c): settings/plugins/MCP.

`MOE_HOST_SESSIONS` stays unchanged until the #347/#348 parity tests pass. Performance numbers are measured on the follow-ups. Status moves to accepted when stage 1 lands.
