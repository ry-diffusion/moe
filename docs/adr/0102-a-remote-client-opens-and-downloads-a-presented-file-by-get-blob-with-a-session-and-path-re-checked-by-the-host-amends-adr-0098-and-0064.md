# A remote client opens and downloads a presented file by `GetBlob` with a session and a path, re-checked by the host on every request (amends ADR 0098 item 5 and ADR 0064)

Status: accepted
Date: 2026-12-18
Card: #727

## Context

ADR 0098 item 5 left the cards of `present_files` dead in a remote client: Open and Download are disabled with a note, because a remote client has no approved way to read the host's files. ADR 0064's amendment (card #724) gave the browser `GetBlob` (control only), which takes a SHA-256 and never a path. The council chose (option A) to serve a presented file as a blob, never as a path of the host, keeping `files_local` for the desktop. The agent is not trusted: a path in `Item::Files` could have been swapped for a symlink after it was presented.

## Decision

1. **Wire (additive).** `Command::GetBlob` gains two optional fields, `session_id` and `path`, skipped when absent: `{sha256}` is byte-for-byte what it was (the v1 golden does not change) and `sha256` now defaults to empty so a file request needs no hash. A request with `path` must carry `session_id` and no `sha256`; a hash request must carry neither. No new reply type: the answer is `Reply::Blob(BlobData)` with `mime` and `data`. The protocol version stays 1; an older daemon refuses the unknown shape as `bad_request`, and the client then shows the "not available" note. A new golden covers the file form.
2. **The host turns a path into a blob.** For a file request the host finds the session, takes its folder (the cwd, the same root `present_files` used), and runs `moe_core::present::check(root, path)` **on every request**, with no cache of an earlier answer: no `..`, canonical path inside the canonical folder, a regular file. The path the client sends is only a name the host re-checks; it is never opened before `check` accepts it and `check` returns the canonical path that is read.
3. **Limits, before reading.** One file per request, at most `BLOB_MAX_BYTES` (8 MiB, the same cap as other blobs) judged on the file's metadata before any byte is read, and again on the bytes read (the read is bounded at the limit plus one, so a file that grows after the check is still refused). The host keeps a window of the file requests it served: at most 40 in 60 seconds across clients, over which it answers `rate_limited`-style `bad_request` ("too many files asked for, wait a moment"). The card's own cap stays 20 files per Download all (ADR 0098 item 2) and the client asks one at a time. A file between 8 MiB and 50 MiB is still presented and is shown on a remote client as too large to fetch.
4. **Scope.** `GetBlob` stays `control` for both forms (ADR 0064 amendment); a `read` device is `forbidden`, audited `denied`. Reading a host file is the more sensitive form, so the policy test names the file form too.
5. **Nothing of the host comes back.** The reply carries the bytes and a type (by extension for pictures and svg, else sniffed, else `application/octet-stream`); the error texts name the path the client sent, never the canonical path or the folder. The refusal for a path outside the folder is one message for "outside", "missing" and "not a file", so a probe cannot map the host's disk.
6. **Client.** In the browser and any remote client (`files_local` false) Open and Download send the file `GetBlob` and hand the bytes to the platform's save (Open saves too, as the browser has no host app to open it with); a refusal or an old daemon shows "not available". Pictures of an `Item::Files` are drawn from a blob, not a path. `files_local` and the desktop's `present_open_local` / `present_download_local` are not touched. Old transcripts keep their `Item::Files`.

## Options considered

A new command and reply for files (rejected: a second door beside `GetBlob`, a new policy row, breaking golden; the council wanted no new reply type). Registering a file's hash at `present_files` time and serving it by hash (rejected: the hash would have to live somewhere across restarts, and the file could be swapped after; re-checking the path at each request is what the mitigations ask for). Requiring the path to appear in an `Item::Files` of the session (rejected: the transcript may not be loaded in memory for an old session; the folder rule is the same boundary the agent faces).

## Consequences

Easier: one door for bytes, one path rule (`present::check`), the remote cards work. Harder: a `control` device can read any regular file of up to 8 MiB inside any session's folder it can name (it can already run a shell, ADR 0064 item 1, so no new reach); a swap between the check and the read is narrowed by reading the canonical path, not closed. Rollback: stop sending the file form; the host's refusal is a `bad_request` for older clients and nothing else changes.
