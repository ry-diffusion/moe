# A design is a View, drawn by the Host's own engine from a door of its own

Status: accepted
Date: 2026-12-27
Card: MOE-1312

## Context

ADR 0196 serves FigCraft's page (WebAssembly) from Moe, and left "the page inside the interface" open. It opened in the system's browser, on the Mac only with remote access on, and a phone had to run 14.8 MB of WebAssembly with WebGPU. Views (ADR 0197) came later: a page the Host's engine draws and every client sees and touches. The person expected the design to be one of them. FigCraft's `#join=` asks before it goes in, on purpose; its source (v0.21.0) has a control channel, `?control`, that does not.

## Decision

1. `OpenDesignFile {view: true}` from who may control makes a View of the file, one per file, that opens when somebody looks. A device that only reads still gets the page with a view link, as in ADR 0196. 2. The engine gets the page at a listener of its own (`Role::Design`), on loopback and on a free port, that answers the page of a design and its ticketed socket and nothing else: no `/v1`, no pairing, no files of Moe. It is there with remote access off, because nothing of it is remote. 3. Moe serves a script with that page, named by its hash in the CSP, that goes into the file through `?control` and closes the empty document. The address, which holds a ticket good once, is never told to a client. 4. On Linux the engine draws WebGL by the processor (`enable-unsafe-swiftshader`): its pages are only this computer's. 5. A View that does not open says why, on its page and in the log.

## Options considered

An iframe in Rune: a second page inside the interface on each client, and the phone runs FigCraft. FigCraft's `?host=parent`: no server, but it needs the same origin, which would give the page Moe's cookie. Pressing "Enter" in its dialog: works, and breaks when the dialog changes.

## Consequences

A phone sees and touches a design without WebGPU, and the download stays on the Host. The first open on a Linux Host without a graphics card takes about five seconds, and it moves at about six pictures a second. The engine's programs must be of the same wire version as the daemon: the update of a server checks it. Agents may later drive the same page by FigCraft's commands.
