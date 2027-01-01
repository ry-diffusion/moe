# An agent draws in a page of its own, joined to the file the person has open

Status: accepted
Date: 2027-01-01
Card: MOE-1585

## Context

ADR 0196 serves FigCraft's published page behind a one-use ticket, and ADR 0204 draws it in the Host's engine and ends with "Agents may later drive the same page by FigCraft's commands". Agents draw today with `figcraft-cli mcp --headless`, a program of its own that each engine has to be told about, and the person sees the result only after it is saved.

Measured on the pinned v0.21.0, in the real engine with no window (card MOE-1585): the page's channel (`window.figcraft`) has 802 commands and answers with nobody looking; the first answer comes about five seconds after the page is opened, and a command takes 30 to 150 ms. Two pages on one file are two participants of a live session, and undo is kept by participant: one undid and only its own layer went. `text.loadFont {data}` takes the bytes of Moe's typeface and draws it; loaded after the file is joined it makes an undo step for each file and fits the text boxes of everybody again.

Two things were found on the way. Saving compared the disk with what was last read by *any* page of the file, so a page that held an older copy could write over a change made outside once another page had read it. And what a script of the engine answers, when it is an object, may ask for real input (`insert`, `press`).

## Decision

1. **One page for each agent and file**, with no window, opened by the same engine from the same door and a ticket of its own. It is not a View: nobody is shown it, and it takes the place of none. The person's View is another participant of the same live session, so they see each change as it is made, on every client that looks at the View, and the undo of one is never the undo of the other. The page goes after ten minutes without a call, or when the engine or the session's place is needed; what was drawn stays in the server's copy, and only that agent's undo history goes with it.
2. **Three tools**: `design_run` (a list of FigCraft commands on a file, in order, until one fails; `document.inspect` reads the layers, `help` lists the commands), `design_picture` (a PNG in the temporary folder) and `design_save`. They answer when the server has the change.
3. **How a command travels**: the tool call goes by the sessions socket, where the caller is proven and its role checked; the daemon checks the file and the commands; the engine runs a fixed script of Moe in its own world of the page, which hands over JSON by the page's `dataset` and an event; Moe's script in the page (`IN`) gives it to `window.figcraft`. What an agent writes is always data, never script. The answer comes back in pieces, each with a mark in front, so nothing in a design is read as an order to the engine.
4. **What it may reach.** Files: one `.figcraft` inside the folder the agent works in (the project, or the worktree of its card), by a plain path, with links followed. Commands: a closed list of groups, by name, looked into inside `command.batch`; what joins, hosts, publishes, opens, saves, imports plugins or libraries, changes preferences or reads a file by its path is not in it. Under that is the wall of ADR 0196 and 0204, which does not depend on the list: an opaque origin, a CSP whose `connect-src` is the door alone, and a door that answers the page and a ticketed socket. A test gives the real page, past the list, the commands that would connect, open a window or read the disk, and nothing came out. One thing only the list holds: a CSP does not stop a page from going to another address itself, and the engine lets its pages reach this computer's own ports; so what follows a link is not in the list.
5. **The contract of files holds**: an agent that may not change the file may read it and take its picture; any other command, a new file and a save are refused with the contract's own words. Saving is the save of the person, with the same refusals.
6. **A page is tied to the copy it joined.** Saving, from a View or from an agent, is refused when the file on the disk is not the one that copy came from, even when another page has read the newer one. An agent is not let into a newer copy while the person looks at an older one, or another agent draws in it: it is told who that is, and to ask them to close the View or the agent to call with `reload`. An agent whose page is in an older copy than the others, or was opened again in a newer one, is told so, and its call draws and saves nothing. No agent's page is closed for another's sake, as what it drew and did not save would go without a word.
7. **Moe's typeface is loaded before the file is joined**, in every page of a design that the engine opens, from the files Moe already carries: no download, no undo step, no change to the file.
8. **No setting.** `figcraft-cli` is untouched and is the way back until this passed on the Mac and on a phone; an agent that is not told to use these tools changes nothing.

## Options considered

Driving the person's own page, as ADR 0204 foresaw: one participant, so the agent's undo takes back what the person did, and its selection and its page move under their hands. Rejected by what the card asks.

`figcraft-cli mcp --attach` or the control socket: need the FigCraft app or a second program on each computer. Talking the live protocol from Rust: no page at all, and a second implementation of FigCraft's engine. A list of what is refused instead of what is allowed: a new version of the page would open what nobody looked at. A file that is changed outside being taken in by itself: what was drawn and not saved would be lost without a word.

## Consequences

An agent of any engine draws with nothing installed but the editor the person downloads once: a Claude, a Codex and an Antigravity, told only what to draw, did it in one file at the same time. Each agent at work on a design is one more page of WebAssembly in the engine, of about 200 MB. So they are counted: one for each agent and file, closed after ten minutes with no command, and four at most on a computer (about 800 MB), where the one unused the longest goes first.

A worker draws in the file of its worktree. The person sees it live only for files of the project's own folder, as `design_open` already says. A new version of FigCraft needs the list of commands looked at again: a test holds it against the names of the pinned one. Read-only devices, which get the page itself and not a View, see Moe's typeface only as far as item 7 goes.
