# A file over one frame goes up in pieces: `UploadChunk` and `UploadFinish`, kept in memory and checked by the host (amends ADR 0064 and 0103, card #730)

Status: accepted
Date: 2026-12-18
Card: #730

## Context

ADR 0064 item 6 caps a frame at 1 MiB. With base64 one `UploadBlob` or `UploadFile` carries about 768 KiB, so an ordinary screenshot does not pass and the 8 MiB per file and 16 MiB per message of cards #724 and #728 never apply over the wire. ADR 0103 left chunked upload for a later card.

## Decision

1. **Commands (additive).** `UploadChunk { upload_id, index, data }` (standard base64 of one piece, answered with `Ack`) and `UploadFinish { upload_id, name, mime, chunks, size, sha256, image }` (answered with `BlobStored`, like the one-frame commands). `image: true` stores a picture as `UploadBlob` does (for `Send.images`); otherwise it is an `UploadFile`. `upload_id` is 1 to 64 of letters, digits, `-`, `_`, `.`, chosen by the client. Existing commands and fields are unchanged; the golden gets `command_upload_chunk` and `command_upload_finish` (json and msgpack) and the old ones stay byte-identical.
2. **Scope.** Both need `control`; a `read` device gets `forbidden`, audited as `denied` (the `policy.rs` match has no wildcard). The audit target is `upload:<id>`, never bytes.
3. **Where.** The daemon's connection answers pieces itself (`moe-daemon/src/uploads.rs`); the Host never sees a piece. At `UploadFinish` the whole is rebuilt and handed to the Host as the one-frame `UploadFile` or `UploadBlob` it stands for, so the 8 MiB file limit, the name and mime rules, the stash and the per-message limits (16 MiB, 8 files, ADR 0103) are the same code, not a copy.
4. **Judged on the host, not by the page.** Pieces must arrive as 0, 1, 2, ... with no gap or repeat; a piece out of order, empty or not base64 drops the upload. The running total may not pass 8 MiB (the piece that would pass it drops the upload). `UploadFinish` must match the number of pieces, the byte size and the SHA-256 of the whole, else `bad_request`; the upload is gone whatever the outcome. Piece 0 of an id already open starts it over.
5. **Memory only.** Nothing is written to disk until the finish has passed and a `Send` names the file (ADR 0103 item 4). A device may hold at most **4** open uploads (`busy` beyond that), and an upload with no piece for **60 s** is dropped from memory (swept on every piece and on every connection's turn). Worst case per device is 4 × 8 MiB.
6. **Client.** The web app sends a file in one frame up to 700 KiB and above that in 512 KiB pieces plus the finish, over the same socket and in order; a failed piece removes the attachment with the host's message. The in-process desktop does not use pieces (no frame cap).
7. **Not in this card.** Chunked download (`GetBlob` stays one frame), resuming after a lost connection beyond restarting with piece 0, and a per-device byte budget across uploads.

## Options considered

One `UploadStart` plus `UploadChunk` plus `UploadEnd`: rejected, a third command for what the finish can carry (name, size, hash) and the first piece can open. Writing pieces to a temp file: rejected, abandoned uploads would pile up on disk, and the stash is memory by design (ADR 0103). Raising the frame cap: rejected, it is the daemon's defence against a device filling memory with one frame (ADR 0064 item 6).

## Consequences

Easier: a screenshot or any file up to 8 MiB passes from the browser. Harder: the daemon holds up to 32 MiB per device for up to a minute. Rollback: an older daemon answers `unknown_command` to a piece, so a newer page fails visibly on files above 700 KiB and works below.
