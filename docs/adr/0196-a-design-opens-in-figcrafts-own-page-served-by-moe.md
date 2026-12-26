# A design opens in FigCraft's own page, served by Moe

Status: accepted
Date: 2026-12-26
Card: MOE-1312

## Context

The person wants a View called "Design" that runs FigCraft as WebAssembly, also from a phone or a tablet. Plan and proof:
`docs/plans/2026-12-26-figcraft-as-a-view.md`.

## Decision

1. **The page is FigCraft's published release, never compiled here.** v0.21.0, with address, size and SHA-256 in
   `moe-daemon/src/design/install.rs`, downloaded at the person's press, which says the size. The server is the release's on Linux and, on
   an Apple silicon Mac, the same version built with no change by a fork. An Intel Mac has none. Saving needs `figcraft-cli`, which on Linux
   comes only inside the app's archive (about 140 MB).
2. **The page is never Moe.** CSP `sandbox` without `allow-same-origin`: no cookie, no storage, `/v1` refuses its `Origin: null`. It costs
   the browser cache, so 14.8 MB at each open. Accepted for now.
3. **The socket is let in by a ticket alone** (`/view/s/<ticket>/`): made over `/v1` for one device, one file and view or edit, good once
   and for two minutes (the page is fetched, then asks for one tap). It is the only route that takes `Origin: null`. A revoke or a change of scope closes it. Each ticket has its own FigCraft
   share link, revoked when the socket ends, so a token learned before is worth nothing.
4. **`figcraft-server` listens on loopback**, started when a design opens and stopped after a minute with no user. No new open port.
5. **Saving is a button, for the control scope.** Over the file only while its SHA-256 is the one last read or written here; else refused,
   and a copy beside it is offered. Also refused over the file when the installed app is newer than the pin.
6. A phone gets the view link on `embed`. A read device only ever gets view links.

## Left

- The page inside the interface (an iframe), designs through another computer (`/v1/to`), and agents joined to the same file.
- The server keeps its own copy of each version of a file it took in; nothing removes them yet.
- A socket that drops needs a new ticket: the person opens the design again.
