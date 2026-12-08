# DB access goes through the moe-io thread

Status: accepted
Date: 2026-12-08
Card: #301

## Context

The UI thread calls store::read and store::with synchronously. Writes wait up to busy_timeout (5 s) behind the writer; the log shows main-thread stalls of 100+ ms and heartbeat gaps up to 63 s. ADR 0040 gives reads a read-only connection; this ADR changes who uses the connections, not that rule.

## Decision

The writer thread is renamed "moe-io" and is the owner of the writer connection. store::call(what, closure) queues a closure on it, in order after every save and delete, and returns a future the UI awaits on the gpui executor. store::read_async runs reads on a second thread, "moe-io-read", that owns the read-only connection of ADR 0040, so a long write never delays a read. Every op logs what, ms and queue wait; an op or wait over 250 ms raises a "slow IO" toast until 10 s pass without one. A call is an ordering barrier for save coalescing. Quit calls store::flush, which drains the queue. The sync store::read/with stay until each UI call site is migrated (later phases), then the UI thread stops using them; background threads may keep them. Schema unchanged.

## Options considered

One thread for reads and writes: simpler, but a big save would delay reads. A pool of readers: more threads for no gain. Keeping sync calls on the UI thread: the stalls remain.

## Consequences

Call sites on the UI thread become async (cx.spawn + await) and see results one tick later. Ordering of writes is the queue's order. Quit must flush. Remaining phases: move UI hot paths, the remaining call sites, then name all std::thread::spawn and add the clippy lint.
