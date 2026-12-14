# Gates and workers respect a turned-off sccache, and a watchdog stops a serialised server

Status: accepted
Date: 2026-12-14
Card: #637

## Context

On 2026-12-14 an sccache server that had run for 8 h with a full cache (4 GiB of 4 GiB) ran one compilation at a time: one rustc child, clients at 0% CPU. Every gate and integrate compiled on one core and timed out (#604 twice, #628, #630, #624). `sccache --stop-server` fixed it at once. The user had turned sccache off in ~/.cargo/config.toml on 2026-12-11, but cargo_worker_env injected RUSTC_WRAPPER whenever the binary existed.

## Decision

1. Precedence, first match wins: `sccache = true|false` in .moe/worktree.toml (project beats global); a RUSTC_WRAPPER in Moe's environment (empty = off); the nearest cargo config (.cargo/config.toml from the work dir upwards, then $CARGO_HOME) that defines build.rustc-wrapper (empty = off); a cargo config exists but defines no wrapper = off; no cargo config at all = on, as before (the default of someone who never configured anything is unchanged). This applies to cargo_worker_env (workers, gates, integrate gates) and to the worker prompt. 2. Before a gate that uses sccache, a watchdog (orchestra/sccache.rs) runs `sccache --show-stats`; only if the server answers, and the process table shows exactly one rustc child of the server (one active compilation) and more than 4 `sccache rustc` clients older than 60 s, it runs `--stop-server`, logs a warning with the counts, and the gate goes on (a new server starts by itself). Two or more active compilations, few or young clients, no server or more than one server: nothing is touched. sccache 0.18 reports neither active compilations nor waiting clients in --show-stats, hence the process table. A third trigger covers a server that still answers `--show-stats` with a full cache but hangs cargo's target-info probe: any `sccache rustc -vV` (or `-V`) client older than 30 s counts as a hang by itself, with no rustc child or waiting count needed, and the server is stopped and the stop logged at warn.

## Options considered

Always trust the cargo config only (no worktree.toml key): rejected, the project needs its own off switch. Restart the server on a timer: rejected, it kills healthy builds. Drop sccache for gates: rejected, shared compiled crates save most of a cold gate.

## Consequences

A user with a cargo config that never mentions rustc-wrapper (only a linker, say) now gets no sccache from Moe; setting `sccache = true` in .moe/worktree.toml or a rustc-wrapper restores it. A stop kills in-flight compiles of other builds sharing the server; they fail once and the next run recovers. The threshold (4 clients, 60 s) is a constant in sccache.rs.

The 4 GiB `SCCACHE_CACHE_SIZE` ceiling (cache at 4 GiB of 4 GiB on 2026-12-14) is only a suspect for the hang: it is not proven and is left unchanged. Clearing the on-disk cache is destructive and is not part of the watchdog.
