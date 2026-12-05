# Pending queues and coordinator notices are saved in one setting (pending_queues)

Status: accepted
Date: 2026-12-05
Card: #232

## Context

Card #232. Session.queued (messages waiting for the agent), Session.queue (prompts buffered while it connects), Moe.coord_queue (notes for a busy coordinator) and Moe.coord_later (the #214 digest) lived only in memory, while sleeps and sleep_cut were saved. A message queued for a sleeping agent, or a notice held for the digest, was lost without a trace when Moe restarted (update, Autopilot restart, crash): the sleep came back, the queue did not. ADR 0002 makes SQLite the source of truth, so this state belongs there.

## Decision

One settings key, pending_queues, holds a JSON object keyed by session key (ids change between runs): queued (ordered messages with text, images and system flag), prompts (buffered ACP blocks), coord_queue (ordered notes) and coord_later (digest items). No schema change. The app rewrites it whenever a queue changes and the text differs from the last write. Rows are cleared only after the hand-over: a queued message leaves the stored copy after send_user/send_system has put it in the transcript and the session was saved, so a crash mid-delivery keeps it (at worst it is delivered twice, never zero times). Before the first non-empty write, moe.db is copied once to backups/moe-pre-pending-<unix seconds>.db and the setting pending_backup records it (ADR 0035 pattern); a failed copy only logs, since the key is additive and old builds ignore it. At startup, after sessions load, the stored digest is folded once into the coordinator's coord_queue (no timer is re-armed, so it is not sent twice), then idle coordinators are flushed and sessions with queued messages get send_queued (a sleeping agent keeps them until it wakes). Entries for sessions that no longer exist are logged and dropped. notify_coordinator and note_routine log at debug when the project has no live coordinator.

## Options considered

1) A column or table per queue: a migration for small, short-lived data. 2) Store inside the session row: queue edits would rewrite the row and its transcript save path (ADR 0035) for no gain, and coordinator notes are not per-session state of a worker. 3) One setting (chosen): additive, one small write per change, no touch to the transcript path.

## Consequences

Queue images are stored inline as base64 in the setting (queues are short; a large pasted image makes that write bigger until delivered). A downgrade ignores the key. A restored digest goes out as a plain note rather than after its remaining delay. Queue edits write the setting synchronously on the UI thread, like save_sleeps; it is a few KB.
