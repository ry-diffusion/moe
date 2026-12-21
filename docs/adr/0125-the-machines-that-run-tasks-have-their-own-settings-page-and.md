# The machines that run tasks have their own Settings page, and only the desktop crate can write their file (amends ADR 0124)

Status: accepted
Date: 2026-12-21
Card: #917

## Context

ADR 0124 keeps the machines run_task may use in the private file task-hosts.toml and left a Settings page for later. The list is an opt-in of the user: an agent that could write it could send code to any host. Connections already has "Connect to another Moe", which is about another Moe's sessions and board, not about running tasks.

## Decision

1. Settings has a page Machines, after Connections, whose text says how it differs from Connections. 2. The function that writes the file is in the desktop crate (crates/moe/src/machines_file.rs). The Host, its MCP tools and the daemon cannot depend on that crate, and no command of the protocol writes the list. 3. The file is the only truth: the page reads it again every 2 seconds while on display, applies each change to what is on disk at that moment, and refuses when the line changed meanwhile. 4. parse_hosts is the only validation, before and after the edit; a file it refuses is never written. 5. toml_edit keeps the comments and the other lines; a comment on the removed line itself goes with it. The write is a 0600 temporary file renamed over the old one, and the file as it was before the first change is kept once as task-hosts.toml.bak. 6. Opening the page uses no network. Test connection runs one ssh with BatchMode and a limit of 30 seconds, only on a click. 7. TaskItem carries the machine's name (host), so the page shows what runs there from the existing tasks view.

## Options considered

A section inside Connections: puts two different things called "another machine" side by side, and is harder to find. The writer in moe-host beside the reader: one MCP tool away from an agent. The list in SQLite: a second truth next to the file. Importing ~/.ssh/config: rejected in ADR 0124, it names production servers.

## Consequences

The user manages the list without editing a file, and editing it by hand still works. An agent with a shell can still edit any file of the user, as before; this only guarantees that Moe offers no tool for it. The pages after Connections move by one index. The browser client shows the page as desktop only. Rollback: remove the page; the file keeps its format.
