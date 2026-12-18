# Any file can be attached from the browser composer: `UploadFile`, saved by the host into the session's upload folder (amends ADR 0064 and 0099, card #728)

Status: accepted
Date: 2026-12-18
Card: #728

## Context

Card #724 left the browser composer with pictures only (`UploadBlob`, image mimes, 8 MiB, ADR 0064 amendment). Card #728 opens it to any file. A file differs from a picture in that the agent reads it from disk, so the host must put it somewhere, under a name, and a client must never choose where. `Send.files` already carries host paths (`FileRef`, card #493); an uploaded file must not reuse that field with a client path.

## Decision

1. **Command.** New `UploadFile { name, mime, data }` (standard base64), answered with `BlobStored { sha256 }`. `UploadBlob` is unchanged, so the image limit and the image-only mime list stay as they were. `Send` gains `uploads: Vec<String>` (SHA-256 hashes of uploaded files; omitted from the wire when empty, so older frames and the existing golden `command_send` stay byte-identical). The golden gets one new case, `command_upload_file`, written deliberately with `UPDATE_GOLDEN`.
2. **Limits, judged in the daemon's host, not only the page.** At most **8 MiB per file** (the blob cap, judged on the base64 text before decoding) and **16 MiB per message** across all its uploaded files; at most **8 files per message**; an empty file is refused. The stash keeps 32 uploads, like pictures. Over the wire the 1 MiB frame cap (ADR 0064 item 6) is still the tighter limit, about 768 KiB of raw bytes per upload; raising it needs chunked upload, a separate card. The page refuses over-limit files before encoding, but the host's check is the one that counts.
3. **Types.** Any type is accepted as data: the host never executes, opens or interprets an upload. The file is written with mode 0600 (no execute bit). The declared mime is kept only if it is a plain `type/subtype` of at most 127 characters, otherwise `application/octet-stream`; it is a label for the screen and decides nothing.
4. **Where the agent finds it.** At `Send` the host writes each stashed file to `<data dir>/uploads/<session id>/<n>-<name>` and puts that host-made path in the message's `FileRef`s, exactly as a local attachment (the agent gets a `resource_link`). `<n>` is a counter that makes the name unique (`create_new`, so an existing file is never overwritten), and the folder is created 0700. The client sends only a name, never a path.
5. **Name.** Sanitised in the host: the basename after splitting on `/` and `\` (so `../x`, `/etc/passwd` and `C:\a\b.txt` become `x`, `passwd`, `b.txt`), control characters and NUL removed, leading dots removed, cut to 100 bytes on a character boundary, and `file` when nothing is left.
6. **Scope.** `UploadFile` needs `control` (same arm as `UploadBlob`); a `read` device gets `forbidden`, audited as `denied`. The match on `Command` in `policy.rs` has no wildcard, so the command did not compile until it was decided.
7. **Not in this card.** Chunked upload, downloading a file back (`GetBlob` stays picture-sized and hash-named), and the existing `Send.files` by host path, which a `control` device may still name (control is already a shell on the host, ADR 0064 item 1).

## Options considered

A `name` on `UploadBlob` and any mime there: rejected, it widens a command whose image-only rule is documented and tested. Writing at upload time: rejected, the session is not known yet and abandoned uploads would pile up on disk; the stash is memory and bounded, the disk is touched only when a `Send` names the file. Keeping the client's path: rejected, a path from a client is the thing this ADR exists to avoid.

## Consequences

Easier: one flow for any file; the agent sees a normal attachment. Harder: files accumulate under `uploads/<session>/` (removed with the session's data in a later cleanup card; small and per-session). Rollback: an older daemon ignores `uploads` and does not know `UploadFile` (it answers `unknown_command`), so a newer page against an older daemon fails visibly.

## Amendment (card #730, ADR 0104)

Item 2's "chunked upload, a separate card" is done: files above one frame go up as `UploadChunk` pieces plus `UploadFinish` (ADR 0104), with the same 8 MiB and 16 MiB limits.

## Amendment (card #731)

The folder is `<data dir>/uploads/<session key>/`, not the numeric id (item 4): the id is handed out again at each launch, the key (`store::new_key`, 16 hex characters) never changes. A name that is not exactly 16 characters of `[0-9a-f]` is refused as a folder name. Deleting a session removes its folder; archiving keeps it, since the transcript still points at the files. A sweep at startup removes key-named folders whose key is not in the database, only when the read succeeded and brought at least one session. Removal checks the canonical path under the canonical `uploads` folder, uses `symlink_metadata` and removes a symlink as a link, never its target. Numeric folders made by card #728 before this change are neither moved nor removed (the transcript points at them); the sweep only logs them.
