# The agent presents files with `present_files`: an `Item::Files` that keeps paths, a path rule inside the session's folder, and an `Item::Unknown` for kinds a build does not know (amends ADR 0064 item on remote reads, none removed)

Status: accepted
Date: 2026-12-16
Card: #699

## Context

Users asked for what Claude Desktop does at the end of an answer: a picture shows in the conversation and any other file is a card to open or download. Moe only showed a path in the text. The agent is not trusted, so a tool that takes paths from it is a trust boundary: a path could be `../../.ssh/id_rsa`, an absolute path elsewhere, or a symlink in the worktree that leaves it. The transcript is stored in session_chunks (ADR 0035, 0045, 0060) and crosses the wire as events (ADR 0049, 0063); an old build reading a transcript with an item kind it lacks fails the whole read. A remote client (ADR 0064, 0087) has no approved way to read files of the host.

## Decision

1. A sessions MCP tool `present_files {paths, caption?}` for any session, served by the Host's one handler (`mcp_serve`, so the app and the daemon answer the same). It puts an `Item::Files { caption, files: Vec<FileRef> }` in the calling session's transcript. The item keeps the resolved absolute path, name and size, never the bytes; a file deleted later is shown as "file not found".
2. The path rule lives in `moe_core::present` and runs on the Host when the tool is called, and again in the shell before it reads a picture, opens or copies a file: no `..` component anywhere (even one that would stay inside), the path is resolved with `canonicalize` (so symlinks are followed) and must start with the canonical session folder (the cwd, which is the worktree for a worker), it must be a regular file, at most 50 MB per file and 20 files per call; one bad path refuses the whole call with a message that tells the agent what to do. The session's temp directory is not accepted (the whole system temp would be too wide); an agent copies the file into its folder first.
3. The chat draws pictures (png, jpg, gif, webp, svg) through the existing `image_block` / `image_strip` and their large view, and every other file (or a picture that is gone) as a card with icon, name, type, size, Open and Download; two or more files add Download all. Open and Download are `ShellActions::present_open` and `present_download`: the shell opens through the platform with the path as one argument and copies with `std::fs::copy`; nothing builds a command line from a file name, and `moe-ui` never opens or reads a file itself for this item.
4. `Item::Unknown` is the fallback of every reader: `lenient_item` / `lenient_items` read an item of a kind the build lacks as `Unknown` (drawn as nothing, indices kept). It is applied where items are read from storage (`Items`, session_chunks slices) and from the wire (`ItemAppended`, `ItemUpdated`, `IndexedItem`). Builds from before this one do not have it, so they still cannot read a transcript that holds `Files`; builds from this one on can read any later kind.
5. Remote: the item travels as any other, but a client that does not hold the files (`ShellReads::files_local` false, the websocket transport) draws the cards with Open and Download disabled and a note, and reads nothing. No new protocol: a file read path approved by the daemon is a later decision (it must apply the same path rule on the host).
6. A switch without migration: `MOE_NO_PRESENT_FILES=1` at start makes the tool answer "turned off"; saved items stay readable and drawn.

## Options considered

Allow cwd plus the system temp dir (rejected: the system temp holds other programs' files). Store the bytes in the transcript (rejected: 50 MB per file, and the agent could exfiltrate by presenting then reading). Let the remote client fetch through a new stream (rejected here: needs the daemon's own approval and the same rule, a separate card). Mirror the Item enum to derive a lenient Deserialize (rejected: 20 duplicated variants that drift); an untagged wrapper at the read boundaries does it with no copy of the enum.

## Consequences

Easier: agents can show results; one place (`moe_core::present`) for the rule, tested for symlink, `..`, absolute outside, size and count. Harder: a reader that is not behind `lenient_item` (a new place that deserializes `Item` directly) fails on an unknown kind, so new read sites must use it; an old build still cannot open a transcript with `Files`. A swapped file between present and open is caught by the second check, not by the first. Open and Download do nothing in a remote client until the daemon has an approved read path.
